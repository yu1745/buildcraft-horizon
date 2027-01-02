//! Item pipes (`buildcrafttransport:pipe_holder`): the server's pipe manager for each level, the
//! block and its block entity, and what clients are told.
//!
//! One manager advances every pipe of a level in the level's tick (`level_tick_post`), never a
//! ticker a pipe: an idle ticker costs 11 to 23 µs a tick and a busy one 40 to 100 µs, where the
//! whole level in one callback is 1 ms for 500 stone pipes (spike-01). What clients see goes in
//! one payload a tick per player, and for a chunk a player is sent, one payload with the pipes in
//! it. The travelling items are saved as a level attachment, every few ticks when something moved
//! and when the server stops: one write for the whole level, not one a pipe.
//!
//! The parts a pipe holds (its pluggables and wires) are `plug`'s: they are told of the pipes
//! that come and go and of the level's tick from here.

pub mod client;
pub mod behaviour;
pub mod body;
pub mod fluid;
pub mod filtered;
pub mod menu;
pub mod plug;
pub mod power;
pub mod profile;
pub mod reach;
pub mod sim;
pub mod stripes;
mod wire;
pub mod world;

use std::collections::BTreeSet;
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use sim::{Item, Net, Sink};
use sim::Stack as _;
use wire::{Message, Start};

use crate::energy::MjHandler;
use crate::mj::MICRO;
use crate::util::Pos;

/// Blocks a pipe joins as it would an inventory: `update_shape` and `state_for_placement` cannot
/// ask for a capability, so this tag stands in for one. Other mods' containers join it by adding
/// themselves.
pub const INVENTORIES: &str = "buildcrafttransport:pipe_connects/items";
pub const BLOCK: &str = "buildcrafttransport:pipe_holder";
/// The kinds a pipe can be, as its `kind` property spells them (BCCE's pipe identifiers).
pub const KINDS: [&str; 47] = [
    "structure",
    "wood_item", "wood_fluid", "wood_power",
    "stone_item", "stone_fluid", "stone_power",
    "cobblestone_item", "cobblestone_fluid", "cobblestone_power",
    "quartz_item", "quartz_fluid", "quartz_power",
    "gold_item", "gold_fluid", "gold_power",
    "sandstone_item", "sandstone_fluid", "sandstone_power",
    "iron_item", "iron_fluid",
    "diamond_item", "diamond_fluid",
    "iron_power", "diamond_power", "iron_fe", "diamond_fe",
    "diamond_wood_item", "diamond_wood_fluid", "diamond_wood_power", "diamond_wood_fe",
    "clay_item", "clay_fluid",
    "void_item", "void_fluid",
    "obsidian_item", "lapis_item", "daizuli_item", "emzuli_item", "stripes_item",
    "wood_fe", "stone_fe", "cobblestone_fe", "quartz_fe", "gold_fe", "sandstone_fe",
    "forestry_propolis",
];
/// The kinds BCCE has no item for (its pipe registry leaves their items unregistered): their
/// values stay in the block's `kind` property, so no state id ever moves, but nothing places them.
pub const WITHOUT_BODY: [&str; 2] = ["lapis_item", "daizuli_item"];
/// Ticks between two saves of a level's travelling items when something moved.
pub(crate) const FLUSH_EVERY: u32 = 20;
/// Crossings at most in the payload a tick carries.
const FRAME_STARTS: usize = 1500;
/// Pipes at most a tick looks at again after they were placed or changed by a command, and
/// pipes at most a tick tells the clients of: a `/fill` of any size costs a bounded callback.
const RECONNECTS_A_TICK: usize = 64;
const WAKES_A_TICK: usize = 64;

/// One level's pipes and what the last ticks cost.
struct Level {
    name: String,
    net: Net<ItemStack>,
    // 上次调度结束时，无在途物品、持续行为或待转向管道。
    quiescent: bool,
    /// Something moved since the last save.
    dirty: bool,
    /// Ticks since the last save.
    idle: u32,
    /// Wakes sent so far: each changes the pipe's block entity, so the client asks for it again.
    wakes: i32,
    /// Pipes still to tell the clients of (`WAKES_A_TICK` a tick).
    wake_pending: Vec<Pos>,
    pulse_starts: Vec<Start>,
    /// Pipes placed or changed since the level's last tick, by a way that leaves their
    /// connections to them (`/setblock`, `/fill`, a structure): checked against what their
    /// neighbours hold at that tick, outside the block's own write.
    reconnect: BTreeSet<Pos>,
    /// What the last tick sent and what the most was: crossings, and bytes.
    starts_last: usize,
    starts_max: usize,
    bytes_last: usize,
    bytes_max: usize,
    /// Bytes of payload sent so far.
    bytes_total: usize,
    /// Obsidian pipes still waiting out BCCE's `DROP_GAP` after they loaded.
    waiting: std::collections::BTreeMap<Pos, i64>,
    /// Pipes whose behaviour changed outside a menu or wrench (an automatic turn, a filter
    /// cursor, an expired preset): written back to the block entity and synced, a few a tick.
    state_pending: BTreeSet<Pos>,
}

impl Level {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            net: Net::default(),
            quiescent: false,
            dirty: false,
            idle: 0,
            wakes: 0,
            wake_pending: Vec::new(),
            pulse_starts: Vec::new(),
            reconnect: BTreeSet::new(),
            starts_last: 0,
            starts_max: 0,
            bytes_last: 0,
            bytes_max: 0,
            bytes_total: 0,
            waiting: std::collections::BTreeMap::new(),
            state_pending: BTreeSet::new(),
        }
    }
}

#[derive(Default)]
struct Server {
    levels: Vec<Level>,
    /// Pipes whose block went away (`block_changed` comes before `pre_remove_side_effects`), by
    /// level. Those still there at the level's next tick lost their removal's side effects (a write
    /// under flag 256): their items are dropped where the pipe stood, as a removal that has them would.
    gone: BTreeSet<(String, Pos)>,
    /// Pipes changed before their level had a table (the block is written before its entity
    /// loads): their connections are checked once the level is seen.
    early: BTreeSet<(String, Pos)>,
    /// Pipes whose block entity is to be synced at the level's next tick (a menu press changed
    /// its NBT after the hook that writes it).
    sync: BTreeSet<(String, Pos)>,
}

/// Pipes whose neighbour changed (`update_shape`), by level. Kept apart from `SERVER`: a neighbour
/// may change state while the net's own tick holds that lock.
static NEIGHBOURS: Mutex<BTreeSet<(String, Pos)>> = Mutex::new(BTreeSet::new());

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(|| Mutex::new(Server::default()));
/// Each pipe item and the kind it places.
static PIPE_ITEMS: LazyLock<Mutex<Vec<(ItemKey, &'static str)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static PIPE: OnceLock<BlockKey> = OnceLock::new();
static NEWS: OnceLock<ToClient<Message>> = OnceLock::new();
/// Item entities a pipe dropped: an obsidian pipe does not suck them back for `DROP_GAP` ticks
/// (`PipeBehaviourObsidian.entityDropTime`).
static DROPPED: LazyLock<Mutex<Vec<(EntityRef, i64)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Keeps the entries that still bar a pick-up at `now` (`entityDropTime`: only the tick stored
/// for an entity matters, so an older entry of another entity goes now, not at this drop's end).
fn prune_dropped(entries: &mut Vec<(EntityRef, i64)>, now: i64) {
    entries.retain(|(_, at)| *at > now);
}

fn note_dropped(entity: EntityRef, until: i64, now: i64) {
    let mut dropped = DROPPED.lock().unwrap();
    prune_dropped(&mut dropped, now);
    dropped.push((entity, until));
}

fn was_dropped(entity: EntityRef, now: i64) -> bool {
    let mut dropped = DROPPED.lock().unwrap();
    let held = dropped.iter().any(|(known, until)| *known == entity && now < *until);
    dropped.retain(|(known, until)| *known != entity || now < *until);
    held
}
/// The last few shape and placement answers, for a test to read (`bc trace`).
static TRACE: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn traced(line: String) {
    let mut trace = TRACE.lock().unwrap();
    if trace.len() == 16 {
        trace.remove(0);
    }
    trace.push(line);
}

/// The last shape and placement answers, oldest first.
pub fn trace() -> Vec<String> {
    TRACE.lock().unwrap().clone()
}

/// The level `name`, out of the server's table while `f` runs, so the host calls `f` makes cannot
/// lock it again. A level not seen yet is read from its saved attachment first.
fn with_level<T>(
    host: &mut dyn ServerHost,
    name: &str,
    f: impl FnOnce(&mut dyn ServerHost, &mut Server, &mut Level) -> T,
) -> Option<T> {
    let mut server = SERVER.lock().unwrap();
    let index = server.levels.iter().position(|level| level.name == name).unwrap_or_else(|| {
        let mut level = Level::new(name);
        level.reconnect = std::mem::take(&mut server.early).into_iter().filter(|(found, _)| found == name).map(|(_, pos)| pos).collect();
        if let Some((next, saved)) = world::load(host) {
            level.net.next_uid = next.max(1);
            level.wakes = next.max(1).try_into().unwrap_or(i32::MAX);
            for (pos, dir, items) in saved {
                let pipe = level.net.pipes.entry(pos).or_default();
                pipe.dir = dir;
                pipe.items = items;
            }
        }
        server.levels.push(level);
        server.levels.len() - 1
    });
    let mut level = server.levels.remove(index);
    let answer = f(host, &mut server, &mut level);
    server.levels.insert(index, level);
    Some(answer)
}

/// A level already in the table; hooks that are told no host can only work on one that is.
fn with_known<T>(name: &str, f: impl FnOnce(&mut Server, &mut Level) -> T) -> Option<T> {
    let mut server = SERVER.lock().unwrap();
    let index = server.levels.iter().position(|level| level.name == name)?;
    let mut level = server.levels.remove(index);
    let answer = f(&mut server, &mut level);
    server.levels.insert(index, level);
    Some(answer)
}

fn level_name(host: &dyn ServerHost, level: LevelRef) -> Option<String> {
    level.dimension().id(host)
}

/// The pipe block's key.
pub fn block_key() -> BlockKey {
    *PIPE.get().expect("the pipe block is registered before any hook is asked")
}

/// The kind of the pipe `state`: one of `KINDS`, from the state's `kind` property.
pub fn kind_of_state(host: &dyn Host, state: BlockState) -> &'static str {
    let states = host.block_states();
    let kind = state.property(&states, "kind").ok().flatten().unwrap_or_default();
    kind_named(kind)
}

/// The pipe `state`'s kind as the simulation numbers its materials.
pub fn kind_index(level: &dyn LevelHost, state: BlockState) -> u8 {
    let kind = level.state_property(state, "kind").unwrap_or_default();
    sim::material(KINDS.iter().find(|known| **known == kind).unwrap_or(&"structure"))
}

/// What the server holds for the pipe at `pos` of the level `name`: each item with its count.
pub fn pipe_items(name: &str, pos: Pos) -> Option<Vec<(u32, Item<ItemStack>)>> {
    with_known(name, |_, level| {
        level.net.pipe(pos).map_or_else(Vec::new, |pipe| pipe.items.iter().map(|item| (item.stack.count(), item.clone())).collect())
    })
}

/// Whether an item pipe that takes power as an `IMjRedstoneReceiver` is at `pos`: a wooden,
/// diamond wooden, emzuli or obsidian item pipe. Such a pipe takes one push at a piston's
/// midpoint and holds no power, unlike the other MJ receivers (wooden pipes are also the
/// redstone engine's first choice to face).
pub fn is_wooden_item_pipe(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    level.block_state(host, pos).is_some_and(|state| {
        state.block() == block_key() && {
            let kind = kind_of_state(host, state);
            let material = sim::material(kind);
            sim::MATERIALS[material as usize].extracts
                || power::params_named(kind).is_some_and(|params| params.extracts)
                || matches!(kind, "obsidian_item" | "stripes_item")
        }
    })
}

/// The kind named by the `kind` value `kind`, unknown ones being the structure pipe's.
pub fn kind_named(kind: &str) -> &'static str {
    let kind = power::sim::canonical_kind(kind);
    KINDS.iter().find(|known| **known == kind).unwrap_or(&"structure")
}

/// The item's pipe kind, if it is one.
pub fn kind_of(item: ItemKey) -> Option<&'static str> {
    PIPE_ITEMS.lock().unwrap().iter().find(|(known, _)| *known == item).map(|(_, kind)| *kind)
}

/// The connected sides of a pipe's state from what `property` answers for the six side names.
pub fn mask_of(property: impl Fn(&str) -> Option<String>) -> u8 {
    (0..6u8).fold(0, |mask, side| mask | u8::from(property(sim::SIDES[side as usize]).as_deref() == Some("true")) << side)
}

/// Whether the pipe of kind `me` joins the block in `neighbour` (`Pipe.canBehavioursConnect`):
/// another pipe by both behaviours' rules, or anything that holds items.
pub fn accepts(level: &dyn LevelHost, me: &str, neighbour: BlockState) -> bool {
    if neighbour.block() == block_key() {
        let other = kind_named(level.state_property(neighbour, "kind").unwrap_or_default());
        return sim::connects_kinds(me, other);
    }
    if sim::flow(me) == sim::Flow::Fluid {
        // BCCE's `canConnect(face, Level, pos, tile)`: the face has a fluid capability. The shape
        // callbacks cannot ask the host for one, so the tag stands in; the level's tick corrects it.
        return sim::MATERIALS[sim::material(me) as usize].to_inventory
            && level.block_in_tag(neighbour.block(), fluid::FLUIDS_TAG) == Some(true);
    }
    if matches!(sim::flow(me), sim::Flow::Power | sim::Flow::Fe) {
        // A power pipe joins any block at placement or on a neighbour change; the level's tick
        // asks the capability and writes the exact faces (`wanted_mask`).
        return true;
    }
    if crate::energy::is_engine_block(neighbour.block()) {
        // `BCEnergy.registerCapabilities`: only the Stirling engine registers
        // `ItemHandler.BLOCK` (its fuel slot, all six faces). The other four engine types
        // answer no item handler, so an item pipe does not join them.
        return sim::MATERIALS[sim::material(me) as usize].to_inventory
            && level.state_property(neighbour, "type") == Some("stone");
    }
    sim::MATERIALS[sim::material(me) as usize].to_inventory
        && level.block_in_tag(neighbour.block(), INVENTORIES) == Some(true)
}

/// Whether the pipe at `mine` joins its neighbour at `around` on `side`: no blocking pluggable
/// on either face (`Pipe.updateConnections`), and `accepts`. `blocked` answers a position's
/// blocking faces; an empty pipe answers none, so R0's pipes join as they did.
fn clear(blocked: impl Fn(Pos) -> u8, mine: Pos, side: usize, around: Pos) -> bool {
    blocked(mine) >> side & 1 == 0 && blocked(around) >> (side ^ 1) & 1 == 0
}

/// Asks for the pipe's connections to be checked against its neighbours at the level's next tick
/// (`RECONNECTS_A_TICK` a tick): for a part that blocks or unblocks a face.
pub fn recheck(name: &str, pos: Pos) {
    let _ = with_known(name, |_, level| level.reconnect.insert(pos));
}

/// Writes a pipe's own state into the level's table (`PipeBehaviour.writeToNbt`'s fields): what
/// routing reads without asking the block entity.
pub fn set_behaviour(name: &str, pos: Pos, state: &behaviour::State) {
    let _ = with_known(name, |_, level| {
        if let Some(pipe) = level.net.pipes.get_mut(&pos) {
            level.quiescent = false;
            behaviour::to_pipe(state, pipe);
            pipe.state_dirty = false;
        }
    });
}

/// The pipe's own state from the level's table, which is the runtime truth once the block entity
/// has loaded.
pub fn state_at(name: &str, pos: Pos) -> Option<behaviour::State> {
    with_known(name, |_, level| level.net.pipe(pos).map(behaviour::from_pipe)).flatten()
}

/// Asks for a pipe's block entity to be synced at the level's next tick: a menu press changes
/// the NBT after the host has written it, and the tag clients get must be built from the new NBT.
pub fn queue_sync(name: &str, pos: Pos) {
    SERVER.lock().unwrap().sync.insert((name.to_owned(), pos));
}

/// The sides of `mask` that join another pipe, from the level's table.
pub fn pipe_sides(name: &str, pos: Pos, mask: u8) -> u8 {
    with_known(name, |_, level| {
        (0..6u8)
            .filter(|side| mask & (1 << side) != 0 && level.net.has(sim::offset(pos, *side)))
            .fold(0, |joined, side| joined | (1 << side))
    })
    .unwrap_or(0)
}

/// The kind of the pipe at `pos` in any loaded level, for a hook told only a position.
pub fn kind_at(pos: Pos) -> Option<u8> {
    SERVER.lock().unwrap().levels.iter().find_map(|level| level.net.pipe(pos).map(|pipe| pipe.kind))
}

/// The kind of the pipe at `pos` in level `name`: the same coordinates in another dimension do
/// not name it.
pub fn kind_at_level(name: &str, pos: Pos) -> Option<u8> {
    with_known(name, |_, level| level.net.pipe(pos).map(|pipe| pipe.kind)).flatten()
}

/// A pipe's own state for the test commands (`bc pipe`), from its block entity.
pub fn debug_state(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<behaviour::State> {
    let state = level.block_state(&*host, pos)?;
    let kind = sim::material(kind_of_state(&*host, state));
    if let Some(name) = level.dimension().id(&*host)
        && let Some(state) = state_at(&name, pos)
    {
        return Some(state);
    }
    let nbt = host.block_entity(level, pos)?.data(&*host)?;
    Some(behaviour::read(&*host, &nbt, kind))
}

/// Writes a pipe's state back (`bc pipe`): its block entity, the level's table and its
/// connections.
pub fn debug_store(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, state: &behaviour::State) -> bool {
    if !behaviour::store(host, level, pos, state) {
        return false;
    }
    if let Some(name) = level.dimension().id(&*host) {
        recheck(&name, pos);
    }
    true
}

/// Changes the travelling-item dye without changing the pipe's connection paint.
pub fn apply_gate_colour(name: &str, pos: Pos, dye: u8) {
    with_known(name, |_, level| {
        if let Some(pipe) = level.net.pipes.get_mut(&pos)
            && matches!(pipe.kind, sim::LAPIS_ITEM | sim::DAIZULI_ITEM)
            && pipe.colour != dye
        {
            pipe.colour = dye;
            level.state_pending.insert(pos);
        }
    });
}

/// An emzuli preset activated by a gate's action: active for this tick and
/// the next (`PipeBehaviourEmzuli.onActionActivate` adds the slot and its TTL, nothing else).
pub fn activate_preset(name: &str, pos: Pos, slot: usize) -> bool {
    with_known(name, |_, level| {
        let Some(pipe) = level.net.pipes.get_mut(&pos) else { return false };
        if pipe.kind != sim::EMZULI_ITEM || slot >= 4 {
            return false;
        }
        pipe.activate_preset(slot);
        true
    })
    .unwrap_or(false)
}

/// Tells the clients of the pipe at `pos` that its block entity changed: they ask for it again,
/// and so draw the items whose news is on its way. A pipe whose block entity is not there cannot
/// be woken; its clients get its items with the next chunk they are sent.
fn wake(host: &mut dyn ServerHost, level: LevelRef, state: &mut Level, pos: Pos) {
    state.wakes = state.wakes.wrapping_add(1) | 1;
    let mut data = Compound::new();
    data.insert("w".into(), Tag::Int(state.wakes));
    if let Some(entity) = host.block_entity(level, pos)
        && entity.merge_data(host, data).unwrap_or(false)
    {
        host.block_entity_sync(pos);
    }
}

/// The connections a pipe should have: what `update_shape` and `state_for_placement` cannot
/// ask for. Another pipe joins by both behaviours' rules, anything else by whether the game
/// answers an item handler on the face that touches the pipe, whatever block it is.
fn wanted_mask(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, kind: &'static str) -> u8 {
    let material = sim::material(kind);
    let to_inventory = sim::MATERIALS[material as usize].to_inventory;
    (0..6u8).fold(0, |mask, side| {
        let around = sim::offset(pos, side);
        let Some(neighbour) = level.block_state(host, around) else { return mask };
        if !clear(|at| plug::blocking(name, at), pos, side as usize, around) {
            return mask;
        }
        let pipe = neighbour.block() == block_key();
        let other = pipe
            .then(|| neighbour.property(&host.block_states(), "kind").ok().flatten().map(str::to_owned))
            .flatten()
            .unwrap_or_default();
        let joined = if pipe {
            sim::connects_kinds(kind, kind_named(&other))
        } else if sim::flow(kind) == sim::Flow::Fluid {
            to_inventory
                && level
                    .capability(host, &FLUIDS, around, Some(Direction::ALL[sim::opposite(side) as usize]))
                    .is_some()
        } else if matches!(sim::flow(kind), sim::Flow::Power | sim::Flow::Fe) {
            let dir = Some(Direction::ALL[sim::opposite(side) as usize]);
            if sim::flow(kind) == sim::Flow::Fe {
                level.capability(host, &ENERGY, around, dir).is_some()
            } else {
                let receiver = power::params_named(kind).is_some_and(|params| params.extracts);
                let mj = level.capability(host, &crate::energy::MJ, around, dir);
                let fe = level.capability(host, &ENERGY, around, dir);
                mj.is_some_and(|handler| handler.can_insert() || receiver) || fe.is_some()
            }
        } else if !to_inventory {
            false
        } else {
            level
                .capability(host, &ITEMS, around, Some(Direction::ALL[sim::opposite(side) as usize]))
                .is_some_and(|handler| handler.size(host) > 0)
        };
        mask | u8::from(joined) << side
    })
}
/// The paint of the pipe at `pos`, from its block entity; `None` for an unpainted pipe and for a
/// pipe whose entity is not there.
fn paint_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: u8) -> Option<u8> {
    behaviour::load(host, level, pos, kind).and_then(|state| state.paint)
}

/// The pipe's block takes the connections its neighbours give it. Nothing of the server's table
/// is held while the game is asked or written: a write calls `block_changed` back, which locks it.
fn reconnect(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) {
    let Some(me) = level.block_state(host, pos) else { return };
    // 插件会要求六个邻格重连，不能把箱子和空气写进管网。
    if me.block() != block_key() { return; }
    let kind_name = kind_of_state(&*host, me);
    let kind = sim::material(kind_name);
    let states = host.block_states();
    let mask = mask_of(|key| me.property(&states, key).ok().flatten().map(str::to_owned));
    let mut wanted = wanted_mask(host, level, name, pos, kind_name);
    if sim::flow(kind_name) != sim::Flow::Structure && wanted != 0 {
        let mine = paint_at(host, level, pos, kind);
        for side in 0..6u8 {
            if wanted & (1 << side) == 0 {
                continue;
            }
            let around = sim::offset(pos, side);
            let Some(neighbour) = level.block_state(host, around) else { continue };
            if neighbour.block() != block_key() {
                continue;
            }
            let states = host.block_states();
            let other = neighbour.property(&states, "kind").ok().flatten().unwrap_or_default();
            let other_kind = kind_named(other);
            if sim::flow(other_kind) == sim::Flow::Structure {
                wanted &= !(1 << side);
                continue;
            }
            let other = paint_at(host, level, around, sim::material(other_kind));
            if !sim::colours_connect(mine, other) {
                wanted &= !(1 << side);
            }
        }
    }
    for side in 0..6 {
        if wanted >> side & 1 != mask >> side & 1 {
            host.set_block_property(pos, sim::SIDES[side], if wanted >> side & 1 != 0 { "true" } else { "false" });
        }
    }
    let _ = with_known(name, |_, state| state.net.set_pipe(pos, kind, wanted));
    let pipes = pipe_sides(name, pos, wanted);
    fluid::set_connections(name, pos, wanted, pipes);
    power::set_connections(name, pos, wanted);
}

/// The items of the pipes in `chunk` as crossings: what a player just sent the chunk is told.
fn snapshot(state: &Level, chunk: [i32; 2]) -> Vec<Start> {
    state
        .net
        .pipes
        .iter()
        .filter(|(pos, _)| pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1])
        .flat_map(|(pos, pipe)| pipe.items.iter().map(move |item| Start { pos: *pos, item: item.clone() }))
        .collect()
}

fn send(host: &mut dyn ServerHost, players: &[PlayerRef], messages: &[Message]) {
    let Some(token) = NEWS.get() else { return };
    for message in messages {
        for player in players {
            let _ = token.send(host, *player, message);
        }
    }
}

/// What a wooden pipe did with a push of power.
struct Spent {
    /// What it took.
    micro: i64,
    /// Its first items: its clients are to be woken.
    woke: bool,
}

/// Moves the stacks of item entities that crossed an obsidian pipe into it, with no MJ cost
/// (`PipeBehaviourObsidian.onEntityCollide`). BCCE takes the whole entity's stack.
fn collisions(host: &mut dyn ServerHost, level: LevelRef, name: &str, now: i64) {
    // The engine tells `entity_inside` of a mob in a block it passes through and not of an item
    // (measured: an item summoned at a pipe's centre never came), so the pipes look for themselves.
    let boxes: Vec<Pos> = with_known(name, |_, state| {
        state
            .net
            .pipes
            .iter()
            .filter(|(_, pipe)| pipe.kind == sim::OBSIDIAN_ITEM && pipe.mask.count_ones() == 1)
            .map(|(pos, _)| *pos)
            .collect()
    })
    .unwrap_or_default();
    if boxes.is_empty() {
        return;
    }
    let mut touched: Vec<(u32, Pos)> = Vec::new();
    for pos in boxes {
        let min = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        let max = [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0];
        let Some(found) = level.entities_in(&*host, min, max) else { continue };
        for entity in found {
            let Some(item) = host.item_entity(entity) else { continue };
            if item.stack(&*host).is_none() {
                continue;
            }
            let id = entity.id();
            if !touched.iter().any(|(known, at)| *known == id && *at == pos) {
                touched.push((id, pos));
            }
        }
    }
    let mut taken: Vec<(u32, Pos, u8, ItemStack)> = Vec::new();
    for (id, pos) in touched {
        let Some(entity) = host.entity(id) else { continue };
        let Some(item) = host.item_entity(entity) else { continue };
        let Some(stack) = item.stack(&*host) else { continue };
        if was_dropped(entity, now) {
            continue;
        }
        if !with_known(name, |_, state| state.net.pipe(pos).is_some_and(|pipe| pipe.kind == sim::OBSIDIAN_ITEM)).unwrap_or(false) {
            continue;
        }
        let Some(state) = level.block_state(&*host, pos) else { continue };
        let states = host.block_states();
        if kind_named(&state.property(&states, "kind").ok().flatten().unwrap_or_default()) != "obsidian_item" {
            continue;
        }
        let mut mask = 0u8;
        for side in 0..6 {
            if state.property(&states, sim::SIDES[side]).ok().flatten().as_deref() == Some("true") {
                mask |= 1 << side;
            }
        }
        if mask.count_ones() != 1 {
            continue;
        }
        let open = sim::opposite(mask.trailing_zeros() as u8);
        entity.discard(host);
        taken.push((id, pos, open, stack));
    }
    if taken.is_empty() {
        return;
    }
    let mut woke = Vec::new();
    let _ = with_known(name, |_, state| {
        for (_id, pos, open, stack) in taken {
            let uid = state.net.next_uid;
            state.net.next_uid += 1;
            if let Some(pipe) = state.net.pipes.get_mut(&pos) {
                pipe.items.push(enter(level, pos, stack, open, sim::OBSIDIAN_SPEED, now, uid));
                state.dirty = true;
                woke.push(pos);
            }
        }
    });
    for pos in woke {
        let _ = with_known(name, |_, state| wake(host, level, state, pos));
    }
}

/// One level's tick: the pipes gone without their side effects spill, every pipe advances, the
/// new crossings are sent, and what moved is saved every few ticks.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    profile::begin(host, name);
    plug::tick(host, level, name);
    profile::mark(host, "pulses");
    let changed: Vec<Pos> = NEIGHBOURS.lock().unwrap().extract_if(.., |(found, _)| found == name).map(|(_, pos)| pos).collect();
    if !changed.is_empty() {
        let _ = with_known(name, |_, state| {
            let pipes = &state.net;
            state.reconnect.extend(changed.into_iter().filter(|pos| pipes.has(*pos)));
        });
    }
    let sleeping = with_known(name, |server, state| {
        if !server.gone.is_empty() || !server.sync.is_empty() || state.dirty
            || !state.wake_pending.is_empty() || !state.state_pending.is_empty() || !state.reconnect.is_empty()
            || !state.quiescent
        {
            return false;
        }
        state.starts_last = 0;
        state.idle = state.idle.saturating_add(1);
        true
    }).unwrap_or(false);
    if sleeping {
        profile::end(host);
        fluid::tick(host, level, name);
        power::tick(host, level, name);
        return;
    }
    let now = level.game_time(host).unwrap_or(0);
    let mut starts: Vec<Start> = Vec::new();
    let mut wake_these: Vec<Pos> = Vec::new();
    let mut spill: Vec<(Pos, Vec<ItemStack>)> = Vec::new();
    // Pipes placed or changed since the level's last tick, before anything moves in them: a
    // fixed number a tick, the rest at the next tick.
    let rechecks: Vec<Pos> = with_known(name, |_, state| {
        let taken: Vec<Pos> = state.reconnect.iter().copied().take(RECONNECTS_A_TICK).collect();
        for pos in &taken {
            state.reconnect.remove(pos);
        }
        taken
    })
    .unwrap_or_default();
    for pos in rechecks {
        reconnect(host, level, name, pos);
    }
    // Pipe menus change the block entity's NBT after the hook that writes it: the sync goes out
    // at the next tick, a fixed number at a time.
    let syncs: Vec<Pos> = {
        let mut server = SERVER.lock().unwrap();
        if server.levels.iter().any(|level| level.name == name) {
            let mine: Vec<Pos> = server.sync.iter().filter(|(found, _)| found == name).map(|(_, pos)| *pos).collect();
            let taken: Vec<Pos> = mine.into_iter().take(WAKES_A_TICK).collect();
            for pos in &taken {
                server.sync.remove(&(name.to_owned(), *pos));
            }
            taken
        } else {
            Vec::new()
        }
    };
    for pos in syncs {
        if host.block_entity(level, pos).is_some() {
            host.block_entity_sync(pos);
        }
    }
    let (messages, state_writes, actions, heads) = with_level(host, name, |host, server, state| {
        let (mine, rest): (Vec<(String, Pos)>, Vec<(String, Pos)>) =
            std::mem::take(&mut server.gone).into_iter().partition(|(found, _)| found == name);
        server.gone = rest.into_iter().collect();
        for (_, pos) in mine {
            let items = state.net.take_pipe(pos, true);
            if !items.is_empty() {
                spill.push((pos, items));
            }
        }
        let before: BTreeSet<Pos> =
            state.net.pipes.iter().filter(|(_, pipe)| !pipe.items.is_empty()).map(|(pos, _)| *pos).collect();
        let stats = (state.net.stats.extracted, state.net.stats.delivered, state.net.stats.dropped);
        // 换成带数据、染色或特殊模型的货物时，客户端回到完整的物品绘制路径。
        for start in &state.pulse_starts {
            if client::batch::cube(&start.item.stack, start.item.colour).is_none() {
                wake_these.push(start.pos);
            }
        }
        starts.append(&mut state.pulse_starts);
        profile::mark(host, "prepare");
        state.net.tick(now, &mut world::World { host, level }, &mut starts);
        profile::mark(host, "transport");
        state.quiescent = state.net.pipes.values().all(|pipe| pipe.items.is_empty()
            && !matches!(pipe.kind, sim::STRIPES_ITEM | sim::OBSIDIAN_ITEM | sim::EMZULI_ITEM));
        for pos in state.net.pipes.iter_mut().filter_map(|(pos, pipe)| {
            if pipe.state_dirty {
                pipe.state_dirty = false;
                Some(*pos)
            } else {
                None
            }
        }) {
            state.state_pending.insert(pos);
        }
        let writes: Vec<(Pos, behaviour::State)> = state
            .state_pending
            .iter()
            .take(32)
            .filter_map(|pos| state.net.pipe(*pos).map(|pipe| (*pos, behaviour::from_pipe(pipe))))
            .collect();
        for _ in 0..32 {
            // A pipe that went meanwhile leaves the queue too.
            if state.state_pending.pop_first().is_none() {
                break;
            }
        }
        state.dirty |= !state.net.work.is_empty() || !starts.is_empty()
            || stats != (state.net.stats.extracted, state.net.stats.delivered, state.net.stats.dropped);
        state.starts_last = starts.len();
        state.starts_max = state.starts_max.max(starts.len());
        for start in &starts {
            if !before.contains(&start.pos) && !wake_these.contains(&start.pos) {
                wake_these.push(start.pos);
            }
        }
        // What was left from the last tick goes first, then this tick's, as many as a tick sends.
        let mut queue = std::mem::take(&mut state.wake_pending);
        queue.append(&mut wake_these);
        state.wake_pending = queue.split_off(WAKES_A_TICK.min(queue.len()));
        wake_these = queue;
        state.idle += 1;
        profile::mark(host, "schedule");
        if state.dirty && state.idle >= FLUSH_EVERY && world::save(host, &state.net) {
            state.dirty = false;
            state.idle = 0;
        }
        profile::mark(host, "save");
        (Message::pack(host, &starts, FRAME_STARTS, false), writes, std::mem::take(&mut state.net.work), std::mem::take(&mut state.net.heads))
    })
    .unwrap_or_default();
    profile::mark(host, "pack");
    for (pos, pipe) in state_writes {
        if !behaviour::store(host, level, pos, &pipe) {
            let _ = with_known(name, |_, state| state.state_pending.insert(pos));
        }
    }
    stripes::tick(host, level, name, actions, heads);
    collisions(host, level, name, now);
    fluid::tick(host, level, name);
    power::tick(host, level, name);
    // Dropped items are entities: spawned once the table is free to be locked again.
    for (pos, items) in spill {
        for stack in items {
            Sink::drop(&mut world::World { host, level }, pos, 1, stack);
        }
    }
    for pos in &wake_these {
        let _ = with_known(name, |_, state| wake(host, level, state, *pos));
    }
    if !messages.is_empty() {
        let bytes: usize = messages.iter().map(|message| message.bytes.len()).sum();
        let players = level.online_players(host).unwrap_or_default();
        send(host, &players, &messages);
        let _ = with_known(name, |_, state| {
            state.bytes_last = bytes;
            state.bytes_max = state.bytes_max.max(bytes);
            state.bytes_total += bytes * players.len().max(1);
        });
    }
    profile::end(host);
}

/// The power an engine pushed into the wooden pipe at `pos` of `level`, spent at once on items
/// out of the inventory it faces (`PipeBehaviourWood.receivePower`): what it took, one MJ an item.
pub fn powered(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, micro: i64, execute: bool) -> i64 {
    let Some(name) = level_name(host, level) else { return 0 };
    let mut starts: Vec<Start> = Vec::new();
    let spent = with_level(host, &name, |host, _, state| {
        let now = level.game_time(host).unwrap_or(0);
        let empty = state.net.pipe(pos).is_none_or(|pipe| pipe.items.is_empty());
        let left = state.net.powered(pos, now, micro, execute, &mut world::World { host, level }, &mut starts);
        state.dirty |= execute;
        state.quiescent &= !execute;
        Spent { micro: micro.saturating_sub(left).max(0), woke: execute && empty && !starts.is_empty() }
    });
    match spent {
        Some(spent) if !spent.woke => spent.micro,
        Some(spent) => {
            let _ = with_known(&name, |_, state| wake(host, level, state, pos));
            spent.micro
        }
        None => 0,
    }
}

/// The power an engine pushed into an obsidian pipe: spent on dropped items in front of its one
/// open face, at half a MJ an item and a quarter a block (`PipeBehaviourObsidian`). What it took.
fn obsidian_powered(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, micro: i64, execute: bool) -> i64 {
    if micro <= 0 {
        return 0;
    }
    let Some(name) = level.dimension().id(&*host) else { return 0 };
    let now = level.game_time(host).unwrap_or(0);
    let Some((open, mask)) = with_known(&name, |_, state| {
        let pipe = state.net.pipe(pos)?;
        (pipe.kind == sim::OBSIDIAN_ITEM && pipe.mask.count_ones() == 1).then(|| (sim::opposite(pipe.mask.trailing_zeros() as u8), pipe.mask))
    })
    .flatten()
    else {
        return 0;
    };
    let _ = mask;
    if with_known(&name, |_, state| state.waiting.get(&pos).is_some_and(|until| now < *until)).unwrap_or(false) {
        return 0;
    }
    let normal = sim::NORMAL[open as usize];
    let centre = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    // `receivePower` returns after the first entity that gives something up: one push feeds one
    // entity, not every entity in front of the face.
    let mut accepted = None;
    for distance in 1..=4 {
        let moved = f64::from(distance);
        let min: [f64; 3] = std::array::from_fn(|axis| {
            let along = f64::from(normal[axis]) * moved;
            if normal[axis] == 0 { centre[axis] - 0.4 - f64::from(distance) } else { centre[axis] + along - 0.9 }
        });
        let max: [f64; 3] = std::array::from_fn(|axis| {
            let along = f64::from(normal[axis]) * moved;
            if normal[axis] == 0 { centre[axis] + 0.4 + f64::from(distance) } else { centre[axis] + along + 0.9 }
        });
        let Some(found) = level.entities_in(host, min, max) else { continue };
        for entity in found {
            if was_dropped(entity, now) {
                continue;
            }
            let Some(item) = host.item_entity(entity) else { continue };
            let Some(stack) = item.stack(&*host) else { continue };
            let Some(at) = entity.block_position(host) else { continue };
            let distance = (0..3).map(|axis| (at[axis] - pos[axis]).pow(2) as f64).sum::<f64>().sqrt();
            let cost = sim::obsidian_cost(distance);
            if cost <= 0 || micro < cost {
                continue;
            }
            let max = (micro / cost).max(1) as u32;
            let taken = stack.count().min(max);
            if taken == 0 {
                continue;
            }
            if execute {
                let rest = stack.with_count(stack.count() - taken);
                match rest {
                    Some(rest) => {
                        let _ = item.set_stack(host, rest);
                    }
                    None => {
                        entity.discard(host);
                    }
                }
                let uid = with_known(&name, |_, state| {
                    let uid = state.net.next_uid;
                    state.net.next_uid += 1;
                    state.dirty = true;
                    uid
                })
                .unwrap_or(1);
                if let Some(part) = stack.with_count(taken) {
                    let item = enter(level, pos, part, open, sim::OBSIDIAN_SPEED, now, uid);
                    let added = with_known(&name, |_, state| {
                        let pipe = state.net.pipes.get_mut(&pos)?;
                        pipe.items.push(item.clone());
                        Some(pipe.kind)
                    })
                    .flatten()
                    .is_some();
                    if added {
                        let _ = with_known(&name, |_, state| wake(host, level, state, pos));
                    }
                }
            }
            let spent = cost.saturating_mul(i64::from(taken));
            accepted = Some(spent.min(micro));
            break;
        }
        if accepted.is_some() {
            break;
        }
    }
    // BCCE's idle draw: a push with nothing to suck still takes one MJ.
    accepted.unwrap_or_else(|| micro.min(crate::config::get().extraction_item))
}

/// The test's `bc pipe power`: the same MJ entry an engine's push uses. Answers the power left.
pub fn power_any(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, micro: i64) -> i64 {
    if level.block_state(host, pos).is_some_and(|s| kind_of_state(host,s) == "stripes_item") {
        return micro - stripes::charge(host, level, pos, micro, true);
    }
    let obsidian = level.block_state(host, pos).is_some_and(|state| kind_of_state(host, state) == "obsidian_item");
    let fluid = level
        .block_state(host, pos)
        .is_some_and(|state| sim::flow(kind_of_state(host, state)) == sim::Flow::Fluid);
    if obsidian {
        micro - obsidian_powered(host, level, pos, micro, true)
    } else if fluid {
        let spent = host
            .transaction(|host, tx| Ok::<i64, ()>(fluid::spend_mj(host, level, pos, micro, true, Some(tx))))
            .unwrap_or(0);
        micro - spent
    } else {
        micro - powered(host, level, pos, micro, true)
    }
}

/// A pipe's block entity came into the world: its kind and connections are noted, and the items
/// saved with the level are its own again.
pub fn loaded(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(name) = level_name(host, level) else { return };
    let Some(state) = level.block_state(host, pos) else { return };
    let kind = sim::material(kind_of_state(host, state));
    let mask = {
        let states = host.block_states();
        mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned))
    };
    let saved = host.block_entity(level, pos).and_then(|entity| entity.data(&*host)).map(|nbt| behaviour::read(&*host, &nbt, kind));
    let now = level.game_time(host).unwrap_or(0);
    // A saved kind lets the update tag name a pipe whose dimension's table is not asked. An old
    // save without it gets one now, before the first menu or automatic turn writes the rest.
    if let Some(entity) = host.block_entity(level, pos)
        && let Some(mut nbt) = entity.data(&*host)
        && !matches!(nbt.get(&"kind".into()), Some(Tag::Byte(found)) if *found as u8 == kind)
    {
        crate::util::put(&mut nbt, "kind", Tag::Byte(kind as i8));
        let _ = entity.replace_data(host, nbt);
    }
    let _ = with_level(host, &name, |_, _, pipe| {
        pipe.quiescent = false;
        pipe.net.set_pipe(pos, kind, mask);
        if kind == sim::OBSIDIAN_ITEM {
            pipe.waiting.insert(pos, now + 20);
        }
        if let Some(saved) = &saved
            && let Some(entry) = pipe.net.pipes.get_mut(&pos)
        {
            behaviour::to_pipe(saved, entry);
        }
    });
    fluid::loaded(host, level, pos);
    power::loaded(host, level, pos);
}

/// The block at `pos` of the level became a pipe of `kind` and connections `mask`, or stopped
/// being a pipe (`None`).
pub fn block_changed(name: &str, pos: Pos, pipe: Option<(u8, u8)>) {
    plug::block_changed(name, pos, pipe.map(|(_, mask)| mask));
    fluid::block_changed(name, pos, pipe.map(|(kind, _)| kind));
    let _ = with_known(name, |server, level| match pipe {
        Some((kind, mask)) => {
            level.quiescent = false;
            level.net.set_pipe(pos, kind, mask);
            level.reconnect.insert(pos);
        }
        None => {
            // The removal's side effects (`pre_remove_side_effects`) come after this, and take the
            // items. Marked here: should they not, the level's next tick drops them where it stood.
            server.gone.insert((name.to_owned(), pos));
        }
    });
    // No table yet: the entity's load makes one, and this is what it is to do first.
    if pipe.is_some() {
        let mut server = SERVER.lock().unwrap();
        if !server.levels.iter().any(|level| level.name == name) {
            server.early.insert((name.to_owned(), pos));
        }
    }
}

/// The pipe's items, for a player breaking it to get: before its block goes.
pub fn take_items(name: &str, pos: Pos) -> Option<Vec<ItemStack>> {
    with_known(name, |server, level| {
        server.gone.remove(&(name.to_owned(), pos));
        level.dirty = true;
        level.net.take_pipe(pos, false)
    })
}

/// A chunk left the level: its pipes are out of the world until their entities load again.
pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    plug::chunk_unloaded(name, chunk);
    fluid::chunk_unloaded(name, chunk);
    power::chunk_unloaded(name, chunk);
    let _ = with_known(name, |_, level| {
        let mine: Vec<Pos> = level.net.pipes.keys().filter(|pos| pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]).copied().collect();
        for pos in mine {
            level.net.forget(pos);
        }
    });
}

/// A player is sent `chunk` of `level`: the crossings in it go with it.
pub fn chunk_sent(host: &mut dyn ServerHost, level: LevelRef, chunk: [i32; 2], player: PlayerRef) {
    let Some(name) = level_name(host, level) else { return };
    let starts = with_level(host, &name, |_, _, state| snapshot(state, chunk)).unwrap_or_default();
    if !starts.is_empty() {
        let messages = Message::pack(host, &starts, usize::MAX, true);
        send(host, &[player], &messages);
    }
    fluid::chunk_sent(host, level, &name, chunk, player);
    power::chunk_sent(host, level, &name, chunk, player);
}

/// The level closes: what its pipes hold is saved first, when the host is in it.
pub fn level_unload(host: &mut dyn ServerHost, name: &str) {
    plug::level_unload(name);
    fluid::level_unload(name);
    power::level_unload(name);
    if host.dimension() == name {
        let _ = with_level(host, name, |host, _, state| world::save(host, &state.net));
    }
    SERVER.lock().unwrap().levels.retain(|level| level.name != name);
}

/// The server stops before its last save: the level the host is in is saved whole.
pub fn stopping(host: &mut dyn ServerHost) {
    let name = host.dimension();
    fluid::flush_all(host);
    power::flush_all(host);
    let _ = with_level(host, &name, |host, _, state| world::save(host, &state.net));
}

pub fn stopped() {
    plug::stopped();
    fluid::stopped();
    power::stopped();
    let mut server = SERVER.lock().unwrap();
    server.levels.clear();
    server.gone.clear();
    NEIGHBOURS.lock().unwrap().clear();
}

/// Puts `stack` straight into the pipe at `pos`, entering from `side` at `speed`: a test's way to
/// load a network without inventories.
pub fn inject(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: u8, stack: ItemStack, speed: f32) -> Result<u32, String> {
    let name = level_name(host, level).ok_or("no such level")?;
    with_level(host, &name, |host, _, state| {
        let now = level.game_time(host).unwrap_or(0);
        let count = stack.count();
        let uid = state.net.next_uid;
        match state.net.pipes.get_mut(&pos) {
            Some(pipe) => {
                pipe.items.push(enter(level, pos, stack, side, speed, now, uid));
                state.quiescent = false;
                state.net.next_uid = uid + 1;
                wake(host, level, state, pos);
                state.dirty = true;
                Ok(count)
            }
            None => Err("no pipe there".to_owned()),
        }
    })
    .unwrap_or_else(|| Err("no such level".to_owned()))
}

/// BCCE's `IInjectable` on an item pipe: a machine next to a pipe injects its output from the
/// pipe side facing the machine (`BCCE InventoryUtil.addToRandomInjectable`, speed 0.08). Returns
/// how many items the pipe accepted; `None` where the neighbour is not a loaded item pipe.
pub fn inject_item(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    from: u8,
    stack: ItemStack,
) -> Option<u32> {
    let name = level_name(host, level)?;
    let state = level.block_state(&*host, pos)?;
    let kind = kind_of_state(&*host, state);
    if sim::flow(kind) != sim::Flow::Item {
        return None;
    }
    with_level(host, &name, |host, _, level_state| {
        let pipe = level_state.net.pipes.get_mut(&pos)?;
        let now = level.game_time(host).unwrap_or(0);
        let count = stack.count();
        let uid = level_state.net.next_uid;
        pipe.items.push(enter(level, pos, stack, from % 6, 0.08, now, uid));
        level_state.quiescent = false;
        level_state.net.next_uid = uid + 1;
        level_state.dirty = true;
        wake(host, level, level_state, pos);
        Some(count)
    })
    .flatten()
}

/// Every level's pipes and items, and what the last tick sent: the `bc stats` line.
pub fn stats() -> String {
    let server = SERVER.lock().unwrap();
    let (mut items, mut pipes, mut starts) = (0, 0, 0);
    let (mut extracted, mut delivered, mut dropped) = (0, 0, 0);
    let mut lines = Vec::new();
    for level in &server.levels {
        items += level.net.items();
        pipes += level.net.pipes.len();
        let stats = &level.net.stats;
        extracted += stats.extracted;
        delivered += stats.delivered;
        dropped += stats.dropped;
        starts += stats.starts;
        lines.push(format!(
            " {}[starts={} peak={} total={} bytes={} peak={} total={} dirty={} saves_in={}]",
            level.name,
            level.starts_last,
            level.starts_max,
            starts,
            level.bytes_last,
            level.bytes_max,
            level.bytes_total,
            u8::from(level.dirty),
            FLUSH_EVERY.saturating_sub(level.idle.min(FLUSH_EVERY))
        ));
    }
    format!(
        "pipes={pipes} items={items} extracted={extracted} delivered={delivered} dropped={dropped} pending={}{}",
        server.gone.len(),
        lines.join("")
    )
}

/// The pipe's block: placed with its kind and connections, keeping them as neighbours change.
pub struct PipeBlock;

#[mod_api::horizon_part]
impl BlockPart for PipeBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let kind = event.context.item.and_then(kind_of)?;
        let at = event.context.pos;
        let mut state = level.state_with_property(event.state, "kind", kind)?;
        for side in 0..6 {
            let around = std::array::from_fn::<i32, 3, _>(|axis| [at.x, at.y, at.z][axis] + sim::NORMAL[side][axis]);
            let mine = [at.x, at.y, at.z];
            let joined = level.block_state(around).is_some_and(|neighbour| {
                // Told no level: a blocking face in whichever level has a pipe there, made right
                // at the level's next tick.
                clear(plug::blocking_anywhere, mine, side, around) && accepts(level, kind, neighbour)
            });
            let tag = level.block_state(around).and_then(|neighbour| level.block_in_tag(neighbour.block(), INVENTORIES));
            traced(format!("{at:?} place {} tag={tag:?}", sim::SIDES[side]));
            state = level.state_with_property(state, sim::SIDES[side], if joined { "true" } else { "false" })?;
        }
        Some(Some(state))
    }

    fn update_shape(&self, level: &mut dyn LevelTicksHost, event: &mut UpdateShapeEvent) -> Option<BlockState> {
        let kind = kind_named(level.state_property(event.state, "kind")?);
        let side = event.direction as usize;
        let name = event.dimension.key().id();
        let mine = [event.pos.x, event.pos.y, event.pos.z];
        let around = [event.neighbour_pos.x, event.neighbour_pos.y, event.neighbour_pos.z];
        // Another mod's tank or machine is in none of the tags `accepts` reads: whether it has the
        // capability is only known in a tick, so the face keeps its state until then.
        let clear = clear(|at| plug::blocking(name, at), mine, side, around);
        let accepted = accepts(level, kind, event.neighbour);
        let holds = level.state_property(event.state, sim::SIDES[side]) == Some("true");
        let pipe = event.neighbour.block() == block_key();
        let joined = clear && (accepted || (holds && !pipe));
        if !pipe {
            NEIGHBOURS.lock().unwrap().insert((name.to_owned(), mine));
        }
        let tag = level.block_in_tag(event.neighbour.block(), INVENTORIES);
        traced(format!(
            "{:?} {} pipe={} tag={tag:?} state={:?} → {joined}",
            mine,
            sim::SIDES[side],
            event.neighbour.block() == block_key(),
            level.state_property(event.state, "east")
        ));
        let next = level.state_with_property(event.state, sim::SIDES[side], if joined { "true" } else { "false" })?;
        (next != event.state).then_some(next)
    }
}

/// A wooden pipe's MJ handler (`IMjRedstoneReceiver`): one push a stroke, at the piston's midpoint,
/// spent at once on items. It holds nothing: what it cannot spend comes back.
struct WoodPipe {
    at: BlockSide,
}

impl WoodPipe {
    /// `receivePower` of the pipe's behaviour: what it took of `micro`.
    fn push(&self, host: &mut dyn ServerHost, micro: i64, execute: bool, tx: Option<&Transaction>) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let Some(kind) = kind_at_level(&name, self.at.pos) else { return 0 };
        if kind == sim::STRIPES_ITEM { return stripes::charge(host,self.at.level,self.at.pos,micro,execute); }
        if sim::flow(sim::MATERIALS[kind as usize].id) == sim::Flow::Fluid {
            return fluid::spend_mj(host, self.at.level, self.at.pos, micro, execute, tx);
        }
        if kind_at_level(&name, self.at.pos) == Some(sim::OBSIDIAN_ITEM) {
            obsidian_powered(host, self.at.level, self.at.pos, micro, execute)
        } else {
            powered(host, self.at.level, self.at.pos, micro, execute)
        }
    }
}

impl MjHandler for WoodPipe {
    fn amount(&self, _: &mut dyn ServerHost) -> i64 {
        0
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        // `getPowerRequested`: of a push of 512 MJ, what it would take.
        self.push(host, 512 * MICRO, false, None)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        self.push(host, micro, true, Some(tx))
    }

    fn pulsed(&self) -> bool {
        true
    }
}

/// The pipe's block entity: what brings an inventory's items to it and takes them when it goes.
pub struct PipeEntity;

#[mod_api::horizon_part]
impl BlockPart for PipeEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for PipeEntity {
    fn block_entity_on_load(&self, host: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(host) = host else { return };
        let (Some(level), Some(pos)) = (event.entity.level(&*host), event.entity.position(&*host)) else { return };
        loaded(&mut *host, level, pos);
        plug::loaded(&mut *host, level, pos);
    }

    fn on_chunk_unloaded(&self, host: HostSide<'_>, event: &mut OnChunkUnloadedEvent<'_>) {
        let HostSide::Server(host) = host else { return };
        let Some(level) = event.block_entity.level(&*host) else { return };
        let Some(name) = level.dimension().id(&*host) else { return };
        let _ = with_known(&name, |_, state| state.net.forget(event.pos));
        fluid::unloaded(&name, event.pos);
        power::unloaded(&name, event.pos);
        plug::unloaded(&name, event.pos);
    }

    fn pre_remove_side_effects(&self, _level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        // Told no level, but `block_changed` came first and knows it: a pipe at the same position
        // of another dimension keeps what it holds.
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        for (fluid, components, amount) in fluid::take_fluid_any(pos) {
            event.drops.extend(fluid::shards(&fluid, components, amount));
        }
        let mut server = SERVER.lock().unwrap();
        let levels: Vec<String> =
            server.gone.iter().filter(|(_, at)| *at == pos).map(|(name, _)| name.clone()).collect();
        server.gone.retain(|(_, at)| *at != pos);
        for level in server.levels.iter_mut() {
            if !levels.is_empty() && !levels.contains(&level.name) {
                continue;
            }
            event.drops.extend(level.net.take_pipe(pos, false));
            level.dirty = true;
        }
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        // Only what clients draw by: the wake counter and the pipe's parts. The items travel in
        // the payload.
        let mut tag = Compound::new();
        if let Some(wake) = event.entity.nbt.get(&"w".into()) {
            tag.insert("w".into(), wake.clone());
        }
        // A pipe that never held a part has none of their keys, and is sent one small one: the host
        // hands a client's whole copy of the tag to every draw, and tells nobody of an empty tag.
        if event.entity.nbt.get(&"wires".into()).is_some() {
            plug::write(&plug::read(&event.entity.nbt), &mut tag);
        } else {
            tag.insert("wires".into(), Tag::ByteArray(Vec::new()));
        }
        // The pipe's own state: its facing, filters, mode and paint. The server's table knows the
        // kind (the block entity does not); a plain pipe has no such key at all.
        let kind = match event.entity.nbt.get(&"kind".into()) {
            Some(Tag::Byte(kind)) if (0..=28).contains(kind) => Some(*kind as u8),
            _ => kind_at(event.pos),
        };
        if let Some(kind) = kind
            && let Some(state) = behaviour::update_tag(&event.entity.nbt, kind)
        {
            tag.insert("i".into(), Tag::Compound(state));
        }
        if let Some(limit) = power::update_tag(&event.entity.nbt) {
            tag.insert("p".into(), Tag::Compound(limit));
        }
        Some(tag)
    }

    fn block_entity_data_received(&self, host: &dyn ClientHost, event: &mut BlockEntityDataReceivedEvent<'_>) {
        plug::render::received(host, event.entity, &event.tag);
        if let Some(pos) = event.entity.position(host) {
            behaviour::received(host, pos, &event.tag);
            power::data_received(pos, &event.tag);
            // 只有物品进入管道才会写入 w。初次安装、停靠和解绑的插件外观
            // 已由本次数据包使 keep 失效，无须为不存在的物品多画 40 刻。
            if event.tag.get(&"w".into()).is_some() {
                client::wake(pos);
            }
        }
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        let Some(player) = host.player(event.context.player) else { return };
        let Some(level) = player.level(&*host) else { return };
        let _ = menu::press(host, event, level);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        // WP30: BCCE's pipe render distance (`pipe_distance`, 64 = vanilla's own culling).
        let distance = crate::config::get().pipe_distance;
        if distance != 64 && host.camera().is_some_and(|camera| {
            (0..3).map(|i| (f64::from(event.pos[i]) + 0.5 - camera.position[i]).powi(2)).sum::<f64>() > f64::from(distance * distance)
        }) { return }
        let animated = plug::render::submit(host, event.draw, event.pos, event.state, &event.entity.nbt);
        let (name, reach) = body::submit(host, event.draw, event.pos, event.state, &event.entity.nbt);
        // The item pipe's submit keeps the block entity asleep when it holds no item. A fluid
        // pipe never holds an item, so that `keep()` would freeze its fluid drawing for good.
        if let Some(params) = power::params_named(name) {
            power::render::submit(host, event.draw, event.pos, event.state, params, &reach);
            return;
        }
        let kind = sim::material(name);
        let fluid = sim::MATERIALS.get(kind as usize).is_some_and(|material| sim::flow(material.id) == sim::Flow::Fluid);
        if !fluid {
            client::submit(event.draw, event.pos, animated || !reach.settled);
            return;
        }
        fluid::render::submit(host, event.draw, event.pos, event.state, &reach);
    }
}

fn receive(message: Message, context: &mut dyn IPayloadContext) -> Result<(), String> {
    let host = context.client_host().map_err(|error| format!("{error:?}"))?;
    if let Some(starts) = message.unpack(&*host) {
        client::received(&*host, &starts, message.snapshot);
    }
    Ok(())
}

/// Registers the pipe block, its entity, its items and the payload: from `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let pipe = r.block_key(BLOCK);
    let _ = PIPE.set(pipe);
    let entity = r.block_entity_type("pipe").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, PipeEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(pipe, PipeBlock);
    fluid::register(r)?;
    power::register_capability(r);
    power::register_payload(r);
    filtered::register(r)?;
    menu::register(r)?;
    client::batch::register(r);
    plug::register(r);
    stripes::direction::register();
    r.block_capability(&crate::energy::MJ, &pipe, |host, at, state, _| {
        plug::mj_handler(at)
            .or_else(|| { if plug::blocks_mj(at) { None } else {
                let kind = sim::material(kind_of_state(host, state));
                (sim::MATERIALS[kind as usize].extracts || matches!(kind, sim::OBSIDIAN_ITEM | sim::STRIPES_ITEM))
                    .then(|| Box::new(WoodPipe { at }) as Box<dyn MjHandler>)
            } })

    });
    *PIPE_ITEMS.lock().unwrap() = KINDS
        .iter()
        .filter(|kind| !WITHOUT_BODY.contains(kind))
        .map(|kind| match *kind {
            "forestry_propolis" => (r.item_key("buildcraftcompat:pipe_item_propolis"), *kind),
            _ => (r.item_key(&format!("buildcrafttransport:{kind}")), *kind),
        })
        .collect();
    for (key, _) in PIPE_ITEMS.lock().unwrap().clone() {
        r.item_part(key, PipeItem);
    }
    let mut handlers = r.payload_handlers();
    let mut registrar = handlers.registrar("1");
    let _ = NEWS.set(registrar.play_to_client_typed(PayloadId(wire::ID.to_owned()), receive));
    Ok(())
}

/// A pipe item's tooltip: a fluid pipe says its throughput, as `ItemPipeHolder.appendHoverText`
/// does (`buildcraft.fluid.flow.milli.long`, 10 mB/t and so on).
pub struct PipeItem;

#[mod_api::horizon_part]
impl ItemPart for PipeItem {
    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        (kind_of(event.stack.item()) == Some("forestry_propolis")).then(|| crate::compat::screen::place(host, event))
    }
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        if kind_of(event.stack.item()) == Some("diamond_item")
            && let Some(player) = event.placer
            && let Some(level) = host.level(host.dimension())
            && let Some(be) = host.block_entity(level, event.pos)
        {
            let owner = player.uuid().to_string();
            let _ = be.merge_data(host, Compound::from([("FilterOwner".into(), Tag::String(owner.as_str().into()))]));
        }
        struct PipePlaced;
        impl CriterionTest for PipePlaced {
            fn test(&self, _: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
                Ok(true)
            }
        }
        if let Some(player) = event.placer
            && let Ok(trigger) = Identifier::parse("buildcrafttransport:pipe_placed")
        {
            let _ = player.trigger_criterion(host, &trigger, std::sync::Arc::new(PipePlaced));
        }
    }

    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        let Some(kind) = kind_of(event.stack.item()) else { return };
        if let Some(params) = power::params_named(kind) {
            let tip = power::canonical_tip(kind);
            event.lines.push((
                Text::translate(tip, vec![]),
                u32::MAX,
            ));
            if crate::config::get().hide_power {
                event.lines.push((Text::translate("buildcraft.value.hidden", vec![]), u32::MAX));
                return;
            }
            let key = match params.medium {
                power::sim::Medium::Mj => "buildcraft.mj.flow.short",
                power::sim::Medium::Fe => "buildcraft.fe.flow.short",
            };
            let amount = match params.medium {
                power::sim::Medium::Mj => crate::mj::format_micro(params.base_rate),
                power::sim::Medium::Fe => (params.base_rate / 40 * crate::config::get().fe_rate).to_string(),
            };
            event.lines.push((
                Text::translate(key, vec![Text::literal(amount)]),
                u32::MAX,
            ));
            if power::client::loss_enabled()
                && let Some(loss) = power::loss_text(kind)
            {
                event.lines.push((
                    Text::translate("tip.pipe.energy_loss", vec![Text::literal(loss)]),
                    u32::MAX,
                ));
            }
            return;
        }
        let Some(params) = fluid::sim::params_named(kind) else { return };
        if params.transfer == 0 {
            return;
        }
        let settings = crate::config::get();
        let text = if settings.hide_fluid {
            Text::translate("buildcraft.value.hidden", vec![])
        } else {
            let rate = params.transfer / 10 * settings.fluid_rate * if settings.seconds { 20 } else { 1 };
            Text::translate(&settings.fluid_key("flow"), vec![Text::literal(settings.fluid_number(rate.into()))])
        };
        event.lines.push((text, u32::MAX));
    }
}

/// 复用引擎的抽取入口，单发必须先能完整收下。
pub fn pulse(pipe: &mut plug::Pipe<'_>, single: bool) -> bool {
    let (level, pos) = (pipe.level(), pipe.pos());
    let at = BlockSide { level, pos, side: None };
    let receiver = WoodPipe { at };
    let kind=pipe.kind();
    let host = pipe.host();
    if kind=="wood_item" {
        // 单件费用正好是 1 MJ，木管只能全收或全拒。活动活塞保持 submit，
        // 首段直接并入本刻的物品消息，无需额外写一次唤醒计数。
        let Some(name)=level_name(host,level) else{return false};
        let now=level.game_time(host).unwrap_or_default();
        return with_known(&name,|_,state|{
            profile::mark(host, "pull");
            let left=state.net.powered(pos,now,MICRO,true,&mut world::World{host,level},&mut state.pulse_starts);
            profile::mark(host, "pulled");
            if left==0 {state.dirty=true; state.quiescent=false;}
            left==0
        }).unwrap_or(false)
    }
    if single && receiver.push(host, MICRO, false, None) != MICRO { return false; }
    power_any(host, level, pos, MICRO) == 0
}

fn enter(level: LevelRef, pos: Pos, stack: ItemStack, side: u8, speed: f32, now: i64, uid: i64) -> Item<ItemStack> {
    let mut item = Item::enter(stack, side, speed, now, uid);
    if let Some(lens) = plug::lens(level, pos, side) { item.colour = lens.paint(None); }
    item
}

/// 仅查询一根管的在途总数，不复制物品和组件。
pub fn transit_summary(name: &str, pos: Pos) -> (Option<u8>, u64) {
    with_known(name, |_, level| {
        level.net.pipe(pos).map(|p| (p.paint, p.items.iter().map(|i| u64::from(i.stack.count())).sum()))
    }).flatten().unwrap_or_default()
}
