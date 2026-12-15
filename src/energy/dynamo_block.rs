//! The MJ dynamo (`buildcraftenergy:mj_dynamo`): `BlockDynamoMJ`, `TileDynamoMJ`,
//! `ContainerDynamoMJ` and its client half on top of `dynamo.rs`.
//!
//! Facing is a block-state property here (the R0 engine does the same) rather than the block
//! entity's saved `currentDirection`, so the shell is a static model turned by the blockstate and
//! the client's moving parts read `Facing` from the update tag. The rest of the saved data keeps
//! BCCE's names: `heat`, `progress`, `progressPart`, `currentFE` and `mj.stored` (microMJ).
//!
//! The battery is written by other blocks through [`MjInput`]: it reads the block entity's saved
//! compound and writes it back with `merge_data` inside the caller's transaction, so an aborted
//! push changes nothing. The buffer is exposed through the game's `ENERGY` on the output face
//! only, and the client is told when a stroke starts, the pumping changes, the heat stage turns
//! or the block is turned.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::gui;
use crate::mj::{self, MICRO};
use crate::util::{self, Pos};

use super::dynamo::{self, Dynamo, FeSink, BASE_RATE, MAX_FE, MAX_MJ};
use super::piston::{self, PistonAnimation};
use super::engine::{self, Stage};
use super::render;
use super::MjHandler;

pub const BLOCK: &str = "buildcraftenergy:mj_dynamo";
pub const MENU: &str = "buildcraftenergy:mj_dynamo";

pub static IRON_GEAR: OnceLock<ItemKey> = OnceLock::new();
pub static GOLD_GEAR: OnceLock<ItemKey> = OnceLock::new();
static BLOCK_KEY: OnceLock<BlockKey> = OnceLock::new();
static CHAIN: usize = dynamo::MAX_CHAIN;

fn iron_bonus() -> i64 {
    2 * MICRO
}

fn gold_bonus() -> i64 {
    3 * MICRO
}

fn gear_bonus(key: ItemKey) -> Option<i64> {
    if Some(key) == IRON_GEAR.get().copied() {
        Some(iron_bonus())
    } else if Some(key) == GOLD_GEAR.get().copied() {
        Some(gold_bonus())
    } else {
        None
    }
}

/// Whether the block at `pos` is a dynamo.
pub fn is_dynamo(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    level.block_state(host, pos).is_some_and(|state| Some(state.block()) == BLOCK_KEY.get().copied())
}

/// The way the dynamo at `pos` faces.
pub fn facing_of(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> Option<usize> {
    util::property(host, level, pos, "facing").and_then(|name| util::direction(&name))
}

fn offset(pos: Pos, side: usize) -> Pos {
    std::array::from_fn(|axis| pos[axis] + util::NORMAL[side][axis])
}

/// The face of the block that touches the dynamo, as the receiver sees the query.
fn touching(side: usize) -> Option<Direction> {
    Some(Direction::ALL[side ^ 1])
}

/// Where a push goes: past the dynamos of the same direction, up to three, to the first block
/// that answers `ENERGY` with a buffer (`getFeReceiver`).
fn resolve(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    facing: usize,
) -> Option<Capability<dyn EnergyHandler>> {
    let mut at = offset(pos, facing);
    for length in 0..=CHAIN {
        match facing_of(&*host, level, at) {
            Some(next) if is_dynamo(&*host, level, at) => {
                if length == CHAIN || next != facing {
                    return None;
                }
                at = offset(at, facing);
            }
            _ => {
                let cap = level.capability(host, &ENERGY, at, touching(facing))?;
                return (cap.capacity(host) > 0).then_some(cap);
            }
        }
    }
    None
}

fn is_facing_receiver(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, facing: usize) -> bool {
    resolve(host, level, pos, facing).is_some()
}

/// The first of `candidates` that takes power. With `current`, the walk starts after it, as
/// BCCE's `attemptRotation` does from the current direction; without one it starts at the first,
/// as a fresh placement does (`currentDirection` is unset).
fn first_receiver(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    current: Option<usize>,
    candidates: impl IntoIterator<Item = usize>,
) -> Option<usize> {
    let candidates: Vec<usize> = candidates.into_iter().collect();
    let start = current
        .and_then(|current| candidates.iter().position(|side| *side == current))
        .map_or(0, |index| index + 1);
    (0..candidates.len())
        .map(|step| candidates[(start + step) % candidates.len()])
        .find(|facing| is_facing_receiver(host, level, pos, *facing))
}

/// What a burn moves, from the gear slots (`ConverterUpgradeInventory`).
fn rate(items: &[Option<ItemStack>]) -> i64 {
    dynamo::rate_micro(items, |stack| gear_bonus(stack.item()), |stack| i64::from(stack.count()))
}

fn gears(items: &[Option<ItemStack>]) -> i32 {
    items.iter().take(dynamo::UPGRADE_SLOTS).filter(|slot| slot.as_ref().is_some_and(|stack| gear_bonus(stack.item()).is_some())).count() as i32
}

/// The saved compound as the simulation wants it.
fn load(nbt: &Compound) -> Dynamo {
    let mut dynamo = Dynamo::new();
    if let Some(heat) = util::double(nbt, "heat") {
        if heat.is_finite() {
            dynamo.heat = heat.max(engine::MIN_HEAT);
        }
    }
    dynamo.fe = util::int(nbt, "currentFE").clamp(0, MAX_FE);
    let stored = match nbt.get(&"mj".into()) {
        Some(Tag::Compound(battery)) => util::long(battery, "stored"),
        _ => 0,
    };
    dynamo.mj = stored.clamp(0, MAX_MJ);
    dynamo.progress = util::float(nbt, "progress").clamp(0.0, 1.0);
    dynamo.part = util::int(nbt, "progressPart").clamp(0, 2) as u8;
    dynamo.pumping = util::byte(nbt, "Pumping") != 0;
    dynamo.stage = Dynamo::stage_of(dynamo.heat);
    dynamo
}

/// Writes the simulation into the saved compound, with the keys the client's tag sends.
fn save(nbt: &mut Compound, dynamo: &Dynamo, rate: i64, facing: usize, powered: bool, gears: i32) {
    util::put(nbt, "heat", Tag::Double(dynamo.heat.to_bits()));
    util::put(nbt, "progress", Tag::Float(dynamo.progress.to_bits()));
    util::put(nbt, "progressPart", Tag::Int(i32::from(dynamo.part)));
    util::put(nbt, "currentFE", Tag::Int(dynamo.fe));
    util::put(
        nbt,
        "mj",
        Tag::Compound(Compound::from([("stored".into(), Tag::Long(dynamo.mj))])),
    );
    util::put(nbt, "Stage", Tag::Int(dynamo.stage as i32));
    util::put(nbt, "Pumping", Tag::Byte(i8::from(dynamo.pumping)));
    util::put(nbt, "Facing", Tag::Int(facing as i32));
    util::put(nbt, "Speed", Tag::Float(dynamo.piston_speed().to_bits()));
    util::put(nbt, "Redstone", Tag::Byte(i8::from(powered)));
    util::put(nbt, "Output", Tag::Long(dynamo.output));
    util::put(nbt, "Rate", Tag::Long(rate));
    util::put(nbt, "Gears", Tag::Int(gears));
    util::put(nbt, "Ticks", Tag::Long(util::long(nbt, "Ticks").saturating_add(1)));
}

/// The menu's data slots; `gui::dynamo` reads these back.
fn menu_data(dynamo: &Dynamo, rate: i64, gears: i32, owner: &str, out: &mut Vec<i32>) {
    out.clear();
    util::words(dynamo.mj, out);
    util::words(rate, out);
    out.push(dynamo.fe);
    out.push(MAX_FE);
    out.push(i32::try_from(rate / crate::mj::micro_per_fe()).unwrap_or(i32::MAX));
    out.push((dynamo.heat * 100.0) as i32);
    out.push(dynamo.stage as i32);
    out.push(i32::from(dynamo.pumping));
    out.push(i32::from(dynamo.output > 0 || dynamo.fe > 0));
    out.push(i32::try_from(dynamo.output).unwrap_or(i32::MAX));
    out.push(gears);
    out.push(i32::from(!owner.is_empty()));
    super::pack_name(owner, out);
}

/// Who is about to own a placed or newly opened dynamo, until its next tick can write the name
/// into the saved data without a reload (a `merge_data` here would trim the item list and open the
/// menu with no container slots: docs/wp03.md, rule 1).
static OWNERS: LazyLock<Mutex<HashMap<(String, Pos), String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The dynamos whose neighbours changed since their last tick: `BlockDynamoMJ.neighborChanged`
/// calls `rotateIfInvalid` there and then; the hook here has no capabilities, so the next tick asks.
static NEIGHBOURS: LazyLock<Mutex<HashSet<(String, Pos)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

fn defer_owner(host: &mut dyn ServerHost, player: PlayerRef, pos: Pos) {
    let Some(name) = player.name(&*host) else { return };
    OWNERS.lock().unwrap().insert((host.dimension().to_owned(), pos), name);
}

/// The face a push leaves by, and the buffer it fills.
struct FeSinkAt<'a> {
    host: &'a mut dyn ServerHost,
    cap: Capability<dyn EnergyHandler>,
    rate: i64,
}

impl<'a> FeSinkAt<'a> {
    fn new(host: &'a mut dyn ServerHost, level: LevelRef, pos: Pos, facing: usize, rate: i64) -> Option<Self> {
        let cap = resolve(host, level, pos, facing)?;
        Some(Self { host, cap, rate })
    }
}

impl FeSink for FeSinkAt<'_> {
    /// What one push would leave there now: asked by inserting and undoing it, as BCCE simulates
    /// `receiveEnergy`; a buffer with room may still refuse this face.
    fn room(&mut self) -> i64 {
        self.insert(self.rate / crate::mj::micro_per_fe(), false)
    }

    fn insert(&mut self, fe: i64, execute: bool) -> i64 {
        let offered = fe.clamp(0, self.rate / crate::mj::micro_per_fe()).min(i64::from(u32::MAX)) as u32;
        if offered == 0 {
            return 0;
        }
        let cap = &self.cap;
        let moved = self.host.transaction(|host, tx| {
            let moved = cap.insert(host, tx, offered);
            if execute { Ok(moved) } else { Err(moved) }
        });
        let (Ok(moved) | Err(moved)) = moved;
        i64::from(moved.min(offered))
    }
}

/// No receiver: the dynamo still burns into its buffer, but starts no stroke.
struct NoSink;

impl FeSink for NoSink {
    fn room(&mut self) -> i64 {
        0
    }

    fn insert(&mut self, _: i64, _: bool) -> i64 {
        0
    }
}

/// One dynamo's animation on the client.
#[derive(Clone, Copy, Default)]
struct Anim {
    piston: PistonAnimation,
    phase: f32,
    previous: f32,
    seen: Option<Snapshot>,
}

#[derive(Clone, Copy, PartialEq)]
struct Snapshot {
    progress: f32,
    part: i32,
    pumping: bool,
    speed: f32,
}

static ANIMS: LazyLock<Mutex<HashMap<Pos, Anim>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// A new level came up: no dynamo of the old one is remembered.
pub fn reset() {
    ANIMS.lock().unwrap().clear();
    OWNERS.lock().unwrap().clear();
    NEIGHBOURS.lock().unwrap().clear();
}

/// `TileDynamoMJ`'s MJ input: every face but the output.
struct MjInput {
    at: BlockSide,
}

impl MjInput {
    fn stored(&self, host: &mut dyn ServerHost) -> i64 {
        host.block_entity(self.at.level, self.at.pos)
            .and_then(|entity| entity.data(&*host))
            .and_then(|nbt| match nbt.get(&"mj".into()) {
                Some(Tag::Compound(battery)) => Some(util::long(battery, "stored")),
                _ => None,
            })
            .unwrap_or(0)
            .clamp(0, MAX_MJ)
    }

    fn write(&self, host: &mut dyn ServerHost, stored: i64) -> bool {
        let Some(entity) = host.block_entity(self.at.level, self.at.pos) else { return false };
        let data = Compound::from([(
            "mj".into(),
            Tag::Compound(Compound::from([("stored".into(), Tag::Long(stored.clamp(0, MAX_MJ)))])),
        )]);
        let written = entity.merge_data(host, data).unwrap_or(false);
        if written {
            gui::menu::reloaded(host, self.at.level, self.at.pos);
        }
        written
    }
}

impl MjHandler for MjInput {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        self.stored(host)
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        MAX_MJ
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let mut battery = mj::MjBattery::with_stored(MAX_MJ, self.stored(host));
        let excess = battery.add_checking(micro, true);
        let accepted = micro.max(0) - excess.max(0);
        if accepted > 0 && !self.write(host, battery.stored()) {
            return 0;
        }
        accepted
    }

    fn can_insert(&self) -> bool {
        true
    }
}

/// The output face's `ENERGY`: it gives, never takes (`FeStorage`).
struct FeOutput {
    at: BlockSide,
}

impl FeOutput {
    fn current(&self, host: &mut dyn ServerHost) -> i32 {
        host.block_entity(self.at.level, self.at.pos)
            .and_then(|entity| entity.data(&*host))
            .map_or(0, |nbt| util::int(&nbt, "currentFE").clamp(0, MAX_FE))
    }

    fn rate(&self, host: &mut dyn ServerHost) -> u32 {
        host.block_entity(self.at.level, self.at.pos)
            .and_then(|entity| entity.data(&*host))
            .map_or(BASE_RATE, |nbt| util::long(&nbt, "Rate").max(BASE_RATE))
            .div_euclid(crate::mj::micro_per_fe())
            .try_into()
            .unwrap_or(u32::MAX)
    }

    fn take(&self, host: &mut dyn ServerHost, amount: u32, execute: bool) -> u32 {
        let held = self.current(host).max(0) as u32;
        let taken = amount.min(held).min(self.rate(host));
        if execute && taken > 0 {
            let Some(entity) = host.block_entity(self.at.level, self.at.pos) else { return 0 };
            let data = Compound::from([("currentFE".into(), Tag::Int((held - taken) as i32))]);
            if entity.merge_data(host, data).unwrap_or(false) {
                gui::menu::reloaded(host, self.at.level, self.at.pos);
            } else {
                return 0;
            }
        }
        taken
    }
}

impl EnergyHandler for FeOutput {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.current(host).max(0) as u32
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> u32 {
        MAX_FE as u32
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: u32) -> u32 {
        0
    }

    fn extract(&self, host: &mut dyn ServerHost, _: &Transaction, amount: u32) -> u32 {
        self.take(host, amount, true)
    }
}

/// The dynamo's block entity.
pub struct DynamoPart;

/// BCCE's `getSlotLimit` for the upgrade inventory: one gear a slot. The host asks this for every
/// click and quick move into a menu slot (`MenuSlotRulesEvent.max_stack`).
pub struct DynamoSlots;

#[mod_api::horizon_part]
impl MenuPart for DynamoSlots {
    fn menu_slot_rules(&self, _: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.menu == MENU && event.container == MenuContainer::Main && event.slot < dynamo::UPGRADE_SLOTS {
            event.max_stack = 1;
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for DynamoPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for DynamoPart {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(host) = side else {
            gui::menu::on_load(side, event);
            return;
        };
        gui::menu::on_load(HostSide::Server(&mut *host), event);
    }

    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        if gear_bonus(event.stack.item()).is_none() {
            return Some(false);
        }
        let empty = event.entity.items.get(event.slot as usize).is_none_or(|stack| stack.is_none());
        Some(empty)
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let pos = event.pos;
        let name = host.dimension();
        let Some(level) = host.level(name) else { return };
        let Some(mut facing) = facing_of(&*host, level, pos) else { return };
        let mut dynamo = load(&event.entity.nbt);
        // `rotateIfInvalid`: after a neighbour change, a dynamo that no longer faces a receiver turns
        // to the next of `ROTATE_FACING` that is one. A wrench turn is the player's choice
        // (`manuallySelectedDirection`) and is left alone.
        let key = (name.to_owned(), pos);
        if NEIGHBOURS.lock().unwrap().remove(&key)
            && util::byte(&event.entity.nbt, "Manual") == 0
            && !is_facing_receiver(host, level, pos, facing)
            && let Some(found) = first_receiver(host, level, pos, Some(facing), crate::core::rotate::ROTATE_FACING)
            && found != facing
            && host.set_block_property(pos, "facing", util::SIDES[found])
        {
            facing = found;
        }
        let rate = rate(&event.entity.items);
        let gears = gears(&event.entity.items);
        let powered = level.has_neighbor_signal(host, pos);
        // A placement or the first open asked for an owner; the saved data takes the name here,
        // where a write needs no reload.
        let pending_owner = OWNERS.lock().unwrap().remove(&key);
        let before_owner = util::text(&event.entity.nbt, "Owner").unwrap_or_default();
        let owner_changed = pending_owner.as_deref().is_some_and(|pending| pending != before_owner);
        if let Some(owner) = pending_owner {
            util::put(&mut event.entity.nbt, "Owner", Tag::String(owner.as_str().into()));
        }
        let owner = util::text(&event.entity.nbt, "Owner").unwrap_or_default();
        let before = dynamo;
        let before_rate = util::long(&event.entity.nbt, "Rate");
        let before_facing = util::int(&event.entity.nbt, "Facing");
        let before_gears = util::int(&event.entity.nbt, "Gears");
        let before_sync = (
            util::int(&event.entity.nbt, "Stage"),
            util::int(&event.entity.nbt, "Facing"),
            util::int(&event.entity.nbt, "progressPart"),
            util::byte(&event.entity.nbt, "Pumping"),
            util::float(&event.entity.nbt, "Speed").to_bits(),
        );
        // Only a powered dynamo with something in its buffer looks for where to push it.
        let mut sink = (powered && dynamo.fe > 0).then(|| FeSinkAt::new(host, level, pos, facing, rate)).flatten();
        match sink.as_mut() {
            Some(sink) => dynamo.tick(powered, rate, sink),
            None => dynamo.tick(powered, rate, &mut NoSink),
        }
        drop(sink);
        let started_stroke = dynamo.part == 1 && before.part == 0;
        let nbt = &mut event.entity.nbt;
        save(nbt, &dynamo, rate, facing, powered, gears);
        let after_sync = (
            dynamo.stage as i32,
            facing as i32,
            i32::from(dynamo.part),
            i8::from(dynamo.pumping),
            dynamo.piston_speed().to_bits(),
        );
        let changed = dynamo != before || rate != before_rate || facing as i32 != before_facing
            || gears != before_gears || owner_changed;
        let mut data = Vec::with_capacity(gui::dynamo::DATA_SLOTS);
        menu_data(&dynamo, rate, gears, &owner, &mut data);
        let data_changed = data != event.entity.data;
        if data != event.entity.data {
            event.entity.data = data;
        }
        if changed || data_changed {
            *event.reply = BlockEntityTickReply::Changed;
        }
        if before_sync != after_sync || started_stroke {
            host.block_entity_sync(pos);
        }
        gui::menu::grown(host, event);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let nbt = &event.entity.nbt;
        let mut tag = Compound::new();
        util::put(&mut tag, "Stage", Tag::Int(util::int(nbt, "Stage")));
        util::put(&mut tag, "Facing", Tag::Int(util::int(nbt, "Facing")));
        util::put(&mut tag, "Speed", Tag::Float(util::float(nbt, "Speed").to_bits()));
        util::put(&mut tag, "Progress", Tag::Float(util::float(nbt, "progress").to_bits()));
        util::put(&mut tag, "Part", Tag::Int(util::int(nbt, "progressPart")));
        util::put(&mut tag, "Pumping", Tag::Byte(util::byte(nbt, "Pumping")));
        Some(tag)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, _: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        let nbt = &event.entity.nbt;
        let snapshot = Snapshot {
            progress: util::float(nbt, "Progress"),
            part: util::int(nbt, "Part"),
            pumping: util::byte(nbt, "Pumping") != 0,
            speed: util::float(nbt, "Speed"),
        };
        let mut anims = ANIMS.lock().unwrap();
        let anim = anims.entry(event.pos).or_default();
        if anim.seen.is_none() {
            anim.phase = snapshot.progress;
            anim.previous = anim.phase;
        }
        if anim.seen != Some(snapshot) {
            anim.phase = anim.piston.synchronize(anim.phase, snapshot.progress, snapshot.pumping);
            anim.seen = Some(snapshot);
        }
        let speed = f64::from(snapshot.speed);
        anim.previous = anim.phase;
        anim.phase = anim.piston.tick(anim.phase, snapshot.pumping, speed);
    }

    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let nbt = &event.entity.nbt;
        let (facing, stage) = (util::int(nbt, "Facing").clamp(0, 5) as usize, util::int(nbt, "Stage").clamp(0, 4) as usize);
        let (phase, previous, pumping) = ANIMS.lock().unwrap().get(&event.pos).map_or(
            (util::float(nbt, "Progress"), util::float(nbt, "Progress"), util::byte(nbt, "Pumping") != 0),
            |anim| (anim.phase, anim.previous, anim.seen.is_some_and(|seen| seen.pumping)),
        );
        let progress = piston::interpolated_progress(previous, phase, event.draw.partial());
        render::draw_dynamo(event.draw, facing, stage, piston::render_progress(progress));
        if !pumping && phase == 0.0 && previous == 0.0 {
            event.draw.keep();
        }
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| gui::screen(&gui::dynamo::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        gui::frame::draw(host, event.draw, event.origin, event.data, &gui::dynamo::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        gui::frame::click(host, event.at, event.right, &gui::dynamo::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        gui::frame::tooltip(host, event.at, event.lines, &gui::dynamo::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        gui::frame::press(host, event, &gui::dynamo::SCREEN);
    }
}

/// The dynamo's block: how it is opened.
pub struct DynamoBlock;

#[mod_api::horizon_part]
impl BlockPart for DynamoBlock {
    fn neighbor_changed(&self, _: &mut dyn LevelTicksHost, event: &mut NeighborChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        NEIGHBOURS.lock().unwrap().insert((event.dimension.key().id().to_owned(), pos));
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        claim(host, player, level, event.click.pos);
        gui::menu::open(host, event.click, level)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        // BCCE's `onActivated`: the wrench turns it (PASS), a pipe item places (PASS), anything
        // else leaves the click to the empty hand, which opens the menu.
        if event.click.stack.is_some_and(|stack| crate::core::wrench::is_wrench(host, stack)) {
            return Some(InteractionResult::Pass);
        }
        host.player(event.click.player)?.level(host)?;
        Some(InteractionResult::TryWithEmptyHand)
    }
}

/// `TileBC_Neptune` records who placed it; opening the menu claims an unowned one. The name is
/// deferred to the next tick: a `merge_data` in the opening callback reloads the block entity and
/// trims its empty item list, and the menu would open with no container slots
/// (docs/wp03.md, rule 1).
fn claim(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: Pos) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some(nbt) = entity.data(&*host) else { return };
    if util::text(&nbt, "Owner").is_some_and(|name| !name.is_empty()) {
        return;
    }
    defer_owner(host, player, pos);
}

/// The dynamo's item: `onPlacedBy` turns a new one to its first receiver and records the owner.
pub struct DynamoItem;

#[mod_api::horizon_part]
impl ItemPart for DynamoItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let Some(level) = host.level(host.dimension()) else { return };
        if !is_dynamo(&*host, level, event.pos) {
            return;
        }
        // `TileEngineBase_BC8.onPlacedBy`: `currentDirection` starts unset and `rotateIfInvalid`
        // walks BCCE's rotate order; a dynamo has no "clicked face" preference.
        if let Some(found) = first_receiver(host, level, event.pos, None, crate::core::rotate::ROTATE_FACING) {
            let _ = host.set_block_property(event.pos, "facing", util::SIDES[found]);
        }
        if let Some(placer) = event.placer {
            claim(host, placer, level, event.pos);
        }
    }
}

/// Registers the block, its block entity, its item, its menu and both capabilities.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let _ = BLOCK_KEY.set(block);
    let item = r.item_key(BLOCK);
    let _ = IRON_GEAR.set(r.item_key("buildcraftcore:gears/gear_iron"));
    let _ = GOLD_GEAR.set(r.item_key("buildcraftcore:gears/gear_gold"));
    gui::menu::declare(BLOCK, MENU, gui::menu::Rules::default());
    let mut container = gui::menu::Rules::default().container(dynamo::UPGRADE_SLOTS, MENU);
    // `EnumAccess.NONE`: the four upgrade slots are the GUI's alone (no hopper, no pipe).
    container.faces = [(); 6].map(|_| Vec::new());
    r.block_container(&block, container);
    r.menu_part(MENU, DynamoSlots);
    let entity = r.block_entity_type("mj_dynamo").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, DynamoPart).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, DynamoBlock);
    r.item_part(item, DynamoItem);
    r.block_capability(&super::MJ, &block, |host, at, state, _| {
        let states = host.block_states();
        let facing = state.property(&states, "facing").ok().flatten().and_then(util::direction)?;
        // The output face is FE only; every other face is an MJ input (`getCapability`).
        (at.side != Some(Direction::ALL[facing])).then(|| Box::new(MjInput { at }) as Box<dyn MjHandler>)
    });
    r.block_capability(&ENERGY, &block, |host, at, state, _| {
        let states = host.block_states();
        let facing = state.property(&states, "facing").ok().flatten().and_then(util::direction)?;
        (at.side == Some(Direction::ALL[facing])).then(|| Box::new(FeOutput { at }) as Box<dyn EnergyHandler>)
    });
    Ok(())
}

/// The stored compound's `mj` amount, for the debug command.
pub fn mj_stored(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<i64> {
    host.block_entity(level, pos).and_then(|entity| entity.data(&*host)).map(|nbt| {
        match nbt.get(&"mj".into()) {
            Some(Tag::Compound(battery)) => util::long(battery, "stored"),
            _ => 0,
        }
    })
}

/// The FE buffer, for the debug command.
pub fn fe_stored(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<i32> {
    host.block_entity(level, pos).and_then(|entity| entity.data(&*host)).map(|nbt| util::int(&nbt, "currentFE"))
}

/// The current rate, from the gear slots: for the debug command.
pub fn rate_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<i64> {
    let entity = host.block_entity(level, pos)?;
    let nbt = entity.data(&*host)?;
    Some(util::long(&nbt, "Rate"))
}

/// The last output, for the debug command.
pub fn output_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<i64> {
    host.block_entity(level, pos).and_then(|entity| entity.data(&*host)).map(|nbt| util::long(&nbt, "Output"))
}

/// The heat, for the debug command.
pub fn heat_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<f64> {
    host.block_entity(level, pos).and_then(|entity| entity.data(&*host)).map(|nbt| util::double(&nbt, "heat").unwrap_or(engine::MIN_HEAT))
}

/// The stage, for the debug command.
pub fn stage_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Stage> {
    heat_at(host, level, pos).map(Dynamo::stage_of)
}
