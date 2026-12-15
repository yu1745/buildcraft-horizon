//! `buildcraftfactory:tank`: BCCE's `BlockTank` and `TileTank`.
//!
//! One block holds one 16 000 mB tank in work package 05's `store` attachment. A vertical run of
//! tanks is one fluid handler (`TileTank.getAllTanks` is one slot, `fill`/`drain` walk the column):
//! every face of every tank answers with the column that tank is in, recomputed on each call.
//! Nothing is cached across calls; `tick` only carries the consequences of a write to the next
//! level tick (the comparator signal, the menu data, `setChanged`).

pub mod column;
pub mod commands;
pub mod gui;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::fluid::{store, table};
use crate::util::{self, Pos};

pub const BLOCK: &str = "buildcraftfactory:tank";
pub const MENU: &str = "buildcraftfactory:tank";
pub const CAPACITY: u32 = 16_000;
/// The owner's name in the block entity, as the Stirling engine keeps it.
const OWNER: &str = "Owner";

static BLOCK_KEY: OnceLock<BlockKey> = OnceLock::new();

pub fn block() -> BlockKey {
    *BLOCK_KEY.get().expect("the tank block is registered")
}

/// The declaration work package 05's `store` keeps: one tank named `tank`.
pub fn spec() -> &'static store::MachineSpec {
    store::declared(block()).expect("the tank's tank declaration")
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Comparator levels, by dimension and position. `BlockPart::analog_output` only gets a
/// `LevelHost`, which cannot read attachments, so the level a write computed is kept here. It is
/// a derived value: the attachment remains the only truth, and every write recomputes it.
static SIGNAL: LazyLock<Mutex<BTreeMap<(String, Pos), u8>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub(crate) fn signal(dimension: &str, pos: Pos) -> u8 {
    lock(&SIGNAL).get(&(dimension.to_owned(), pos)).copied().unwrap_or(0)
}

/// `FluidType.getLightLevel` of the fluid registered as `id`.
fn light_of(host: &dyn Host, id: &str) -> u8 {
    host.fluid_key(id)
        .and_then(|key| host.fluid_states().type_properties(key))
        .map_or(0, |properties| properties.light_level.min(15))
}

/// Work carried to the level's tick: `joined` recomputes `joined_below`, `balance` runs
/// `balanceTankFluids`, and `touched` refreshes the comparator, the block entity and the menu.
#[derive(Default)]
struct Pending {
    joined: BTreeMap<String, BTreeSet<Pos>>,
    balance: BTreeMap<String, BTreeSet<Pos>>,
    touched: BTreeMap<String, BTreeSet<Pos>>,
    /// The tanks whose menu was opened, and for how many more ticks an unwatched one is kept (the
    /// viewer joins the menu only after the click that opened it).
    menus: BTreeMap<String, BTreeMap<Pos, u8>>,
    /// Inventory slots to empty: a shift-clicked stack that went into the tank whole.
    emptied: Vec<(u128, u32, ItemStack)>,
}

static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(|| Mutex::new(Pending::default()));

/// The most tanks one level tick carries any of these consequences for.
const PER_TICK: usize = 256;

fn enqueue(map: fn(&mut Pending) -> &mut BTreeMap<String, BTreeSet<Pos>>, dimension: &str, pos: Pos) {
    let mut pending = lock(&PENDING);
    map(&mut pending).entry(dimension.to_owned()).or_default().insert(pos);
}

pub fn joined(dimension: &str, pos: Pos) {
    enqueue(|pending| &mut pending.joined, dimension, pos);
}

pub fn balance(dimension: &str, pos: Pos) {
    enqueue(|pending| &mut pending.balance, dimension, pos);
}

pub fn touch(dimension: &str, pos: Pos) {
    enqueue(|pending| &mut pending.touched, dimension, pos);
}

/// Ticks a menu just opened may go without a viewer before its tank is no longer watched.
const MENU_GRACE: u8 = 10;

fn watch(dimension: &str, pos: Pos) {
    lock(&PENDING).menus.entry(dimension.to_owned()).or_default().insert(pos, MENU_GRACE);
}

/// Empties inventory slot `slot` of `player` at the end of the tick if it still holds `left`.
pub(crate) fn empty_slot(player: u128, slot: u32, left: ItemStack) {
    lock(&PENDING).emptied.push((player, slot, left));
}

/// The local tank at `pos`: `(fluid, amount, capacity)`.
pub(crate) fn local(host: &mut dyn ServerHost, pos: Pos) -> Option<(Option<store::GameStack>, u64, u64)> {
    store::read(host, pos, spec(), |tanks| {
        let tank = tanks.get(0)?;
        Some((tank.fluid().cloned(), tank.amount(), tank.capacity()))
    })
    .flatten()
}

pub(crate) fn local_amount(host: &mut dyn ServerHost, pos: Pos) -> u64 {
    local(host, pos).map_or(0, |(_, amount, _)| amount)
}

pub(crate) fn local_fluid(host: &mut dyn ServerHost, pos: Pos) -> Option<store::GameStack> {
    local(host, pos).and_then(|(fluid, _, _)| fluid)
}

/// `ItemFragileFluidContainer.addFluidDrops`: 500 mB a shard, the last one carrying the rest.
/// The pre-remove hook has no `Host` to build the stack's components through, so the same
/// `custom_data.fluid` shape is written directly; wp01's shard part reads it unchanged.
pub(crate) fn shards(fluid: &str, amount: u32) -> Vec<ItemStack> {
    let Some(item) = crate::core::items::FRAGILE_KEY.get().copied() else { return Vec::new() };
    let mut out = Vec::new();
    for part in crate::fluid::drops::shard_amounts(u64::from(amount)) {
        let mut saved = Compound::new();
        saved.insert("id".into(), Tag::String(fluid.into()));
        saved.insert("amount".into(), Tag::Int(i32::try_from(part).unwrap_or(i32::MAX)));
        let mut data = Compound::new();
        data.insert("fluid".into(), Tag::Compound(saved));
        let mut components = Compound::new();
        components.insert("minecraft:custom_data".into(), Tag::Compound(data));
        let mut stack = ItemStack::of(item);
        if stack.set_components(components).is_ok() {
            out.push(stack);
        }
    }
    out
}

/// Every tank block in the vertical run through `pos`, bottom to top, whether or not its column
/// joins `pos`; `pos`'s index in the run. The run stops at the first non-tank block.
fn run(host: &mut dyn ServerHost, pos: Pos) -> Option<(Vec<Pos>, usize)> {
    let dimension = host.dimension().to_owned();
    let level = host.level(&dimension)?;
    let key = block();
    let mut bottom = pos;
    let mut steps = 0;
    while level.block(&*host, [bottom[0], bottom[1] - 1, bottom[2]]) == Some(key) && steps < 512 {
        bottom[1] -= 1;
        steps += 1;
    }
    let mut positions = Vec::new();
    let mut current = bottom;
    let mut this = None;
    steps = 0;
    while level.block(&*host, current) == Some(key) && steps < 512 {
        if current == pos {
            this = Some(positions.len());
        }
        positions.push(current);
        current[1] += 1;
        steps += 1;
    }
    Some((positions, this?))
}

fn slots(host: &mut dyn ServerHost, positions: &[Pos]) -> Vec<column::Slot<store::GameStack>> {
    positions
        .iter()
        .map(|pos| {
            let (fluid, amount, capacity) = local(host, *pos).unwrap_or((None, 0, u64::from(crate::config::get().tank_capacity)));
            column::Slot::new(fluid, amount, capacity.max(1))
        })
        .collect()
}

fn equivalent(first: &store::GameStack, second: &store::GameStack) -> bool {
    store::equivalent(first, second)
}

/// The column that joins the tank at `pos`: its members bottom to top, their slots, and `pos`'s
/// index among the members.
pub(crate) fn column(host: &mut dyn ServerHost, pos: Pos) -> Option<(Vec<Pos>, Vec<column::Slot<store::GameStack>>, usize)> {
    let (run, this) = run(host, pos)?;
    let slots = slots(host, &run);
    let mut eq = equivalent;
    let (low, high) = column::connected(&slots, this, &mut eq);
    Some((run[low..=high].to_vec(), slots[low..=high].to_vec(), this - low))
}

pub(crate) fn fill_local(host: &mut dyn ServerHost, pos: Pos, fluid: &store::GameStack, amount: u64) -> u64 {
    store::edit(host, pos, spec(), |tanks| match tanks.get_mut(0) {
        Some(tank) => tank.fill(&store::GameStack { amount, ..fluid.clone() }, false),
        None => 0,
    })
    .unwrap_or(0)
}

pub(crate) fn drain_local(host: &mut dyn ServerHost, pos: Pos, fluid: &store::GameStack, amount: u64) -> u64 {
    store::edit(host, pos, spec(), |tanks| {
        tanks
            .get_mut(0)
            .and_then(|tank| tank.drain_fluid(&store::GameStack { amount, ..fluid.clone() }, false))
            .map_or(0, |drained| drained.amount)
    })
    .unwrap_or(0)
}

/// One move of `balanceTankFluids`, both writes in one transaction: the source gives exactly what
/// the target takes, or neither changed.
fn move_local(host: &mut dyn ServerHost, from: Pos, to: Pos, fluid: &store::GameStack, amount: u64) -> u64 {
    if amount == 0 || from == to {
        return 0;
    }
    host.transaction(|host, _| -> Result<u64, ()> {
        let drained = drain_local(host, from, fluid, amount);
        if drained == 0 {
            return Err(());
        }
        let filled = fill_local(host, to, fluid, drained);
        if filled != drained {
            return Err(());
        }
        Ok(filled)
    })
    .unwrap_or(0)
}

/// `TileTank.balanceTankFluids` for the tank at `pos`.
fn balance_at(host: &mut dyn ServerHost, pos: Pos) {
    let Some((positions, slots, this)) = column(host, pos) else { return };
    let dimension = host.dimension().to_owned();
    let mut eq = equivalent;
    let gas = slots.iter().find_map(|slot| slot.fluid.as_ref()).is_some_and(|fluid| table::is_gas(&fluid.fluid.0));
    let Some(moves) = column::balance_plan(&slots, this, gas, &mut eq) else { return };
    for (from, to, amount) in moves {
        let Some(fluid) = slots[from].fluid.clone() else { continue };
        let moved = move_local(host, positions[from], positions[to], &fluid, amount);
        if moved == 0 {
            // A refused move leaves the rest of the column as it is; every millibucket stays where
            // it was, and the next balance pass tries again.
            break;
        }
        touch(&dimension, positions[from]);
        touch(&dimension, positions[to]);
    }
}

/// `BlockTank.canJoinTankBelow`: the tank below is in the same column (`canTanksConnect`), so two
/// fluids that keep apart are drawn as two tanks.
fn joined_below(host: &mut dyn ServerHost, pos: Pos) -> Option<bool> {
    column(host, pos).map(|(_, _, this)| this > 0)
}

fn fix_joined(host: &mut dyn ServerHost, pos: Pos) {
    let dimension = host.dimension().to_owned();
    let Some(level) = host.level(&dimension) else { return };
    let Some(want) = joined_below(host, pos) else { return };
    set_property(host, level, pos, "joined_below", if want { "true" } else { "false" });
}

/// Property `name` of the tank at `pos` becomes `value`, if it is another.
fn set_property(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, name: &str, value: &str) {
    let Some(state) = level.block_state(&*host, pos).filter(|state| state.block() == block()) else { return };
    if level.block_property(&*host, pos, name).is_some_and(|now| now == value) {
        return;
    }
    let states = host.block_states();
    let Ok(state) = state.with(&states, name, value) else { return };
    let _ = level.set_block(&mut *host, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE);
}

/// What the client is told of the menu: amount and capacity as three 16-bit words each, the
/// fluid's id as characters, then the owner's name. The tank has no item slots; the one declared
/// container slot is hidden (the host requires at least one).
pub const FLUID_SLOTS: usize = 32;
pub const OWNER_SLOTS: usize = 16;
pub const DATA_SLOTS: usize = 6 + FLUID_SLOTS + OWNER_SLOTS;

fn owner_of(host: &dyn Host, entity: BlockEntityRef) -> String {
    entity
        .data(host)
        .and_then(|data| match data.get(&OWNER.into()) {
            Some(Tag::String(name)) => name.to_string().ok(),
            _ => None,
        })
        .unwrap_or_default()
}

fn menu_data(host: &mut dyn ServerHost, pos: Pos) -> Option<Vec<i32>> {
    let (_, slots, _) = column(host, pos)?;
    let capacity: u64 = slots.iter().map(|slot| slot.capacity).sum();
    let fluid = slots.iter().find_map(|slot| slot.fluid.clone());
    let amount: u64 = match &fluid {
        Some(fluid) => slots
            .iter()
            .filter_map(|slot| slot.fluid.as_ref())
            .filter(|held| store::equivalent(held, fluid))
            .map(|held| held.amount)
            .sum(),
        None => 0,
    };
    let dimension = host.dimension().to_owned();
    let level = host.level(&dimension);
    let entity = level.and_then(|level| host.block_entity(level, pos));
    let owner = entity.map_or_else(String::new, |entity| owner_of(host, entity));
    let mut data = Vec::with_capacity(DATA_SLOTS);
    util::words(i64::try_from(amount).unwrap_or(i64::MAX), &mut data);
    util::words(i64::try_from(capacity).unwrap_or(i64::MAX), &mut data);
    crate::gui::data::pack_text(fluid.as_ref().map_or("", |fluid| fluid.fluid.0.as_str()), FLUID_SLOTS, &mut data);
    crate::gui::data::pack_text(&owner, OWNER_SLOTS, &mut data);
    Some(data)
}

/// What a write at `pos` means for its surroundings: the comparator level, the light it gives off, and
/// `setChanged`. Called once a tick for a tank whose contents changed.
fn refresh(host: &mut dyn ServerHost, pos: Pos) {
    let dimension = host.dimension().to_owned();
    let Some(level) = host.level(&dimension) else { return };
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some((fluid, amount, _)) = local(host, pos) else { return };
    let signal = column::comparator(amount, u64::from(crate::config::get().tank_capacity));
    {
        let mut table = lock(&SIGNAL);
        let key = (dimension, pos);
        if signal == 0 { table.remove(&key) } else { table.insert(key, signal) };
    }
    // `BlockTank.getLightEmission`. The light is a state of the block, not an answer of
    // `light_emission`: a client lights its own copy again only where a block changes, so an
    // answer that changed with the contents alone lit the server's level and not the client's.
    let light = fluid.filter(|_| amount > 0).map_or(0, |fluid| light_of(&*host, &fluid.fluid.0));
    set_property(host, level, pos, "light", &light.to_string());
    let _ = entity.set_changed(host);
}

/// The menus that are open: the column may have changed at any of its tanks, so each is told what
/// it shows every tick it is watched (`ContainerTank.broadcastChanges`).
fn tell_menus(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let open: Vec<(Pos, u8)> = match lock(&PENDING).menus.get(name) {
        Some(menus) if !menus.is_empty() => menus.iter().map(|(pos, left)| (*pos, *left)).collect(),
        _ => return,
    };
    for (pos, left) in open {
        let entity = host.block_entity(level, pos);
        let watched = entity.is_some_and(|entity| entity.viewers(&*host).is_some_and(|viewers| !viewers.is_empty()));
        let keep = match (entity, watched) {
            (Some(entity), true) => {
                if let Some(data) = menu_data(host, pos) {
                    let _ = entity.set_data_slots(host, data);
                }
                1
            }
            (Some(_), false) => left.saturating_sub(1),
            (None, _) => 0,
        };
        if let Some(menus) = lock(&PENDING).menus.get_mut(name) {
            if keep == 0 { menus.remove(&pos) } else { menus.insert(pos, keep) };
        }
    }
}

fn empty_slots(host: &mut dyn ServerHost) {
    for (id, slot, left) in std::mem::take(&mut lock(&PENDING).emptied) {
        let Some(player) = host.player(id) else { continue };
        let holds = player
            .inventory_slots(&*host)
            .is_some_and(|slots| slots.iter().any(|(at, stack)| *at == slot && *stack == left));
        if holds {
            let _ = player.set_inventory_slot(host, slot, None);
        }
    }
}

/// `Hooks::level_tick_post`: carry the consequences of last tick's writes, at most `PER_TICK` of
/// each kind per level. A still world has empty maps and costs one lock and a length check.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, _dimension: &str) {
    let Some(name) = level.dimension().id(host) else { return };
    let (join, balance_now, touched) = {
        let mut pending = lock(&PENDING);
        let take = |map: &mut BTreeMap<String, BTreeSet<Pos>>| {
            let Some(mut set) = map.remove(&name) else { return Vec::new() };
            let out: Vec<Pos> = set.iter().copied().take(PER_TICK).collect();
            for pos in &out {
                set.remove(pos);
            }
            if !set.is_empty() {
                map.insert(name.to_owned(), set);
            }
            out
        };
        (take(&mut pending.joined), take(&mut pending.balance), take(&mut pending.touched))
    };
    for pos in join {
        fix_joined(host, pos);
    }
    for pos in balance_now {
        balance_at(host, pos);
    }
    for pos in touched {
        refresh(host, pos);
    }
    tell_menus(host, level, &name);
    empty_slots(host);
    commands::stress_tick(host, level, &name);
}

pub fn block_changed(dimension: &str, pos: Pos, old: BlockState, new: BlockState) {
    let key = block();
    if (old.block() == key) == (new.block() == key) {
        return;
    }
    let above = [pos[0], pos[1] + 1, pos[2]];
    joined(dimension, pos);
    joined(dimension, above);
    if new.block() == key {
        balance(dimension, pos);
        touch(dimension, pos);
    } else {
        lock(&SIGNAL).remove(&(dimension.to_owned(), pos));
    }
}

pub fn unloaded(dimension: Option<&str>) {
    let mut pending = lock(&PENDING);
    match dimension {
        Some(name) => {
            pending.joined.remove(name);
            pending.balance.remove(name);
            pending.touched.remove(name);
            pending.menus.remove(name);
        }
        None => {
            pending.joined.clear();
            pending.balance.clear();
            pending.touched.clear();
            pending.menus.clear();
            pending.emptied.clear();
        }
    }
    drop(pending);
    let mut table = lock(&SIGNAL);
    match dimension {
        Some(name) => table.retain(|(found, _), _| found != name),
        None => table.clear(),
    }
    drop(table);
    commands::stress_reset();
}

/// `Hooks::right_click_block`: a fluid container in a hand against any tank is BCCE's
/// `TileTank.onActivated`, including the `fluid_storage` advancement when the clicked tank itself
/// gained fluid. A refused bucket still claims the click and never pours into the world.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let server = match host {
        HostSide::Server(server) => server,
        HostSide::Client(client) => return claim(client, event),
    };
    let dimension = event.click.dimension.key().id();
    let Some(level) = server.level(dimension) else { return Flow::Continue };
    let pos: Pos = event.click.pos;
    if level.block(&*server, pos) != Some(block()) {
        return Flow::Continue;
    }
    let before = local_amount(server, pos);
    let flow = crate::fluid::util::right_click_block(HostSide::Server(&mut *server), event);
    if flow == Flow::Cancel && local_amount(server, pos) > before {
        award_storage(server, event.click.player);
    }
    flow
}

/// `TileTank.onActivated` answers `SUCCESS` to every click, so a block item in hand opens the menu
/// and is not placed: the client has to say so too, or it goes on to the item's own use. With sneak
/// held the block is passed over and the item is used.
fn claim(client: &dyn ClientHost, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let Some(level) = client.level(&event.click.dimension.key().id()) else { return Flow::Continue };
    if level.block(client, event.click.pos) != Some(block()) {
        return Flow::Continue;
    }
    let sneaking = client.player(event.click.player).and_then(|player| player.is_secondary_use_active(client));
    if sneaking == Some(true) && event.click.stack.is_some() {
        return Flow::Continue;
    }
    *event.cancellation_result = InteractionResult::Success;
    Flow::Cancel
}

struct Always;

impl CriterionTest for Always {
    fn test(&self, _: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
        Ok(true)
    }
}

fn award_storage(host: &mut dyn ServerHost, player: u128) {
    let Ok(trigger) = Identifier::parse("buildcraftfactory:fluid_stored") else { return };
    let Some(player) = host.player(player) else { return };
    let _ = player.trigger_criterion(host, &trigger, std::sync::Arc::new(Always));
}

/// The tank's saved items are a list of none, and the server sends a menu as many container slots
/// as the list is long: the client, which counts the one slot the menu declares, then puts the
/// whole inventory one slot off (docs/wp03.md, rule 1). Only a write of a stack grows the list.
fn size_items(host: &mut dyn ServerHost, entity: BlockEntityRef) {
    let any = ItemStack::of(crate::fluid::items::keys().empty_bucket);
    let _ = host.transaction(|host, tx| -> Result<(), ()> {
        entity.set_item_slot(host, tx, 0, Some(any)).map_err(|_| ())?;
        entity.set_item_slot(host, tx, 0, None).map_err(|_| ())?;
        Ok(())
    });
}

pub struct Entity;

#[mod_api::horizon_part]
impl BlockPart for Entity {}

#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_on_load(&self, mut side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = &mut side {
            let host = &mut **host;
            if let Some(pos) = event.entity.position(&*host) {
                let dimension = host.dimension().to_owned();
                store::refresh(host, pos);
                // The first tick after a chunk loads sees every tank of the column; balancing
                // here would read a half-loaded stack.
                balance(&dimension, pos);
                touch(&dimension, pos);
            }
        }
        crate::gui::menu::on_load(side, event);
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        crate::fluid::render::client_tick(host, event.pos, event.state.block());
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let partial = f64::from(event.draw.partial());
        let Some(own) = crate::fluid::render::shown(event.pos, 0, partial) else { return };
        let Some(level) = host.level(host.dimension()) else { return };
        let connected = |face: usize| {
            let at = std::array::from_fn::<i32, 3, _>(|axis| event.pos[axis] + util::NORMAL[face][axis]);
            if level.block(host, at) != Some(block()) {
                return false;
            }
            let Some(neighbour) = crate::fluid::render::shown(at, 0, partial) else { return false };
            if neighbour.0 != own.0 || neighbour.1 <= 0.0 {
                return false;
            }
            let face = if table::is_gas(&neighbour.0) { face ^ 1 } else { face };
            neighbour.1 >= f64::from(crate::config::get().tank_capacity) || face == 1
        };
        let down = connected(0);
        let up = connected(1);
        let mut hidden = 0u8;
        if down {
            hidden |= 1;
        }
        if up {
            hidden |= 1 << 1;
        }
        let min = if down { MIN_CONNECTED } else { MIN };
        let max = if up { MAX_CONNECTED } else { MAX };
        let light = event.draw.light();
        event.draw.set_light(light | 0xf000);
        crate::fluid::render::tank(&mut *event.draw, event.pos, 0, crate::config::get().tank_capacity, min, max, hidden);
        event.draw.set_light(light);
    }

    /// `TileTank.addDrops`: this block's tank only (not the column), as `fragile_fluid_shard`s of
    /// 500 mB each, the last one carrying the remainder.
    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos: Pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(stored) = store::held_in(level, pos) {
            for (_, fluid) in stored.tanks {
                let Some(fluid) = fluid else { continue };
                if fluid.amount == 0 || fluid.fluid.0.is_empty() {
                    continue;
                }
                event.drops.extend(shards(&fluid.fluid.0, u32::try_from(fluid.amount).unwrap_or(u32::MAX)));
            }
        }
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&gui::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &gui::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &gui::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &gui::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &gui::SCREEN);
    }

    fn menu_quick_move(&self, host: &mut dyn ServerHost, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        gui::quick_move(host, event)
    }
}

pub struct TankBlock;

#[mod_api::horizon_part]
impl BlockPart for TankBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let below = [event.context.pos.x, event.context.pos.y - 1, event.context.pos.z];
        let joined = level.block_state(below).is_some_and(|state| state.block() == block());
        Some(level.state_with_property(event.state, "joined_below", if joined { "true" } else { "false" }))
    }

    fn neighbor_changed(&self, _: &mut dyn LevelTicksHost, event: &mut NeighborChangedEvent) {
        joined(event.dimension.key().id(), [event.pos.x, event.pos.y, event.pos.z]);
    }

    fn use_item_on(&self, _: &mut dyn ServerHost, _: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        // Whatever is in the hand, the tank's menu opens (`TileTank.onActivated`); the client has
        // claimed the click (`claim`), so no block goes down with it.
        Some(InteractionResult::TryWithEmptyHand)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        let pos: Pos = event.click.pos;
        // The data slots have to be there before the host builds the menu.
        if let Some(data) = menu_data(host, pos)
            && let Some(entity) = host.block_entity(level, pos)
        {
            let _ = entity.set_data_slots(host, data);
            size_items(host, entity);
            watch(&host.dimension().to_owned(), pos);
        }
        crate::gui::menu::open(host, event.click, level)
    }

    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, _: &dyn LevelHost, event: &mut AnalogOutputEvent) {
        event.output = i32::from(signal(event.dimension.key().id(), [event.pos.x, event.pos.y, event.pos.z]));
    }
}

pub struct TankItem;

#[mod_api::horizon_part]
impl ItemPart for TankItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let pos: Pos = event.pos;
        let dimension = host.dimension().to_owned();
        if let Some(player) = event.placer
            && let Some(name) = player.name(&*host)
        {
            let level = host.level(&dimension);
            if let Some(level) = level
                && let Some(entity) = host.block_entity(level, pos)
            {
                let mut owner = Compound::new();
                owner.insert(OWNER.into(), Tag::String(name.as_str().into()));
                let _ = entity.merge_data(host, owner);
            }
        }
        joined(&dimension, pos);
        balance(&dimension, pos);
        touch(&dimension, pos);
    }
}

fn provider(host: &mut dyn ServerHost, at: BlockSide) -> Option<Box<dyn ResourceHandler<FluidResource>>> {
    if at.level.block(&*host, at.pos)? != block() {
        return None;
    }
    Some(Box::new(Column { pos: at.pos }) as Box<dyn ResourceHandler<FluidResource>>)
}

pub struct Column {
    pos: Pos,
}

impl Column {
    fn size_of(&self, host: &mut dyn ServerHost) -> Option<(Vec<Pos>, Vec<column::Slot<store::GameStack>>, usize)> {
        column(host, self.pos)
    }
}

impl ResourceHandler<FluidResource> for Column {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        if index != 0 {
            return None;
        }
        let (_, slots, _) = self.size_of(host)?;
        let first = slots.iter().find_map(|slot| slot.fluid.clone())?;
        let amount: u64 = slots
            .iter()
            .filter_map(|slot| slot.fluid.as_ref())
            .filter(|held| store::equivalent(held, &first))
            .map(|held| held.amount)
            .sum();
        store::resource_of(host, &store::GameStack { amount, ..first })
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((_, slots, _)) = self.size_of(host) else { return 0 };
        let first = slots.iter().find_map(|slot| slot.fluid.clone());
        let Some(first) = first else { return 0 };
        let amount: u64 = slots
            .iter()
            .filter_map(|slot| slot.fluid.as_ref())
            .filter(|held| store::equivalent(held, &first))
            .map(|held| held.amount)
            .sum();
        u32::try_from(amount).unwrap_or(u32::MAX)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, _: &FluidResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((_, slots, _)) = self.size_of(host) else { return 0 };
        u32::try_from(slots.iter().map(|slot| slot.capacity).sum::<u64>()).unwrap_or(u32::MAX)
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> bool {
        if index != 0 {
            return false;
        }
        let Some(fluid) = store::fluid_of(host, resource) else { return false };
        if fluid.0.is_empty() {
            return false;
        }
        let Some((_, slots, _)) = self.size_of(host) else { return false };
        let wanted = store::GameStack { fluid, components: store::components_of(resource), amount: 1 };
        slots
            .iter()
            .filter_map(|slot| slot.fluid.as_ref())
            .all(|held| store::equivalent(held, &wanted))
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        let wanted = store::GameStack {
            fluid,
            components: store::components_of(resource),
            amount: u64::from(amount),
        };
        let Some((positions, slots, this)) = self.size_of(host) else { return 0 };
        let gas = table::is_gas(&wanted.fluid.0);
        let mut eq = equivalent;
        let Some(plan) = column::fill_plan(&slots, this, &wanted, u64::from(amount), gas, &mut eq) else { return 0 };
        let mut filled = 0u64;
        let dimension = host.dimension().to_owned();
        for (at, take) in plan {
            let went = fill_local(host, positions[at], &wanted, take);
            filled += went;
            touch(&dimension, positions[at]);
            if went < take {
                break;
            }
        }
        u32::try_from(filled).unwrap_or(u32::MAX)
    }

    fn extract(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        let wanted = store::GameStack { fluid, components: store::components_of(resource), amount: u64::from(amount) };
        let Some((positions, slots, this)) = self.size_of(host) else { return 0 };
        let gas = table::is_gas(&wanted.fluid.0);
        let mut eq = equivalent;
        let plan = column::extract_plan(&slots, this, &wanted, u64::from(amount), gas, &mut eq);
        let mut drained = 0u64;
        let dimension = host.dimension().to_owned();
        for (at, take) in plan {
            drained += drain_local(host, positions[at], &wanted, take);
            touch(&dimension, positions[at]);
        }
        u32::try_from(drained).unwrap_or(u32::MAX)
    }

    fn insert_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        self.insert(host, tx, 0, resource, amount)
    }

    fn extract_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        self.extract(host, tx, 0, resource, amount)
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let _ = BLOCK_KEY.set(block);
    let kind = r.block_entity_type("tank").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, Entity).map_err(|error| format!("{error:?}"))?;
    r.block_entity_capability_before_game(&FLUIDS, &kind, provider);
    r.block_part(block, TankBlock);
    store::declare(
        r,
        kind,
        block,
        store::MachineSpec::new(vec![store::TankSpec::new("tank", CAPACITY).configured(|| crate::config::get().tank_capacity)]),
    );
    let item = r.item_key("buildcraftfactory:tank");
    r.item_part(item, TankItem);
    gui::register(r)
}

/// The render boxes of `RenderTank`.
pub const MIN: [f64; 3] = [0.13, 0.01, 0.13];
pub const MAX: [f64; 3] = [0.86, 0.99, 0.86];
pub const MIN_CONNECTED: [f64; 3] = [0.13, 0.0, 0.13];
pub const MAX_CONNECTED: [f64; 3] = [0.86, 0.999_99, 0.86];
