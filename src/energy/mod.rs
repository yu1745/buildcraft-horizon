//! Engines (`buildcraftcore:engine`) and Minecraft Joules.
//!
//! MJ is BuildCraft's own energy: an `i64` of microMJ behind the `MJ` capability, as `MjAmount`
//! counts it. Nothing converts it inside the capability: an engine pushes into whatever its
//! facing block answers with `MJ`, or with the game's `ENERGY` (Forge Energy) at BCCE's default
//! rate of 1 MJ = 10 FE (`mj::MICRO_PER_FE`), which is also 10 EU. Horizon's `EnergyHandler`
//! counts in `u32`, so it could not hold an engine's buffer; the rate lives only where MJ meets FE.
//!
//! The block's static model is the engine's shell (base plate and trunk) turned by `facing`; the
//! moving plate, the chamber walls and the lit strips are drawn by the block entity every frame
//! while the engine pumps and kept (`draw.keep()`) while it rests. The server decides when: a
//! client cannot cancel a kept draw, so the engine syncs its block entity when a stroke begins,
//! when pumping changes and when the heat stage turns.
//!
//! R0 ports the redstone and the Stirling engine. The combustion, creative and FE engines are
//! registered (block states, items) so their ids never move, and tick as nothing until the
//! packages that port them.

pub mod engine;
pub mod dynamo;
pub mod dynamo_block;
pub mod mj;
pub mod piston;
pub mod render;

use std::collections::{BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::gui;
use crate::mj::MICRO;
use crate::util::{self, Pos};

use engine::{Engine, Kind, Receiver};

/// BuildCraft's energy capability, in microMJ (`MjCapability`).
pub const MJ: CapabilityKey<dyn MjHandler> = CapabilityKey::new("buildcraft:mj");
pub const BLOCK: &str = "buildcraftcore:engine";
/// The menu the Stirling engine opens.
pub const MENU: &str = "buildcraftenergy:engine_stone";
/// The Stirling engine's `type`.
const STIRLING: &str = "stone";

/// What holds MJ (`IMjConnector`), amounts in microMJ. A handler keeps no borrow of the game:
/// each call is given the host.
pub trait MjHandler: Send + Sync {
    /// What it holds now (`getStored`).
    fn amount(&self, host: &mut dyn ServerHost) -> i64;
    /// How much it could hold (`getCapacity`).
    fn capacity(&self, host: &mut dyn ServerHost) -> i64;
    /// Takes up to `micro` (`receivePower` with `FluidAction.EXECUTE`): what it took.
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64;
    /// Gives up to `micro` out (`extractPower`): what it gave.
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        let _ = (host, tx, micro);
        0
    }
    /// An `IMjRedstoneReceiver` (a wooden pipe): it takes one push a piston stroke, at the
    /// stroke's midpoint, where the rest take a push every tick.
    fn pulsed(&self) -> bool {
        false
    }
    /// Whether power goes in (`MjPort.canInsert`). An engine answers false: it is a source.
    fn can_insert(&self) -> bool {
        true
    }
}

/// The engine types of the block's `type` property, in its order, and the item that places each.
const TYPES: [(&str, &str); 5] = [
    ("wood", "buildcraftcore:engine_redstone"),
    ("stone", "buildcraftenergy:engine_stone"),
    ("iron", "buildcraftenergy:engine_iron"),
    ("creative", "buildcraftcore:engine_creative"),
    ("fe", "buildcraftenergy:engine_fe"),
];
/// The index of an engine type, as the block entity saves it under `Type`.
fn type_index(kind: &str) -> i32 {
    TYPES.iter().position(|(known, _)| *known == kind).unwrap_or(0) as i32
}

/// The simulation behind an engine type, if R0 has one.
fn simulation(kind: &str) -> Option<Kind> {
    match kind {
        "wood" => Some(Kind::Redstone),
        "stone" => Some(Kind::Stirling),
        _ => None,
    }
}

static ITEMS: LazyLock<Mutex<Vec<(ItemKey, &'static str)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// The engine block's key, from registration.
static ENGINE: OnceLock<BlockKey> = OnceLock::new();

/// Whether `block` is the engine block: a pipe does not join it as an item inventory, as BCCE's
/// engines do not expose their fuel slot to pipes.
pub fn is_engine_block(block: BlockKey) -> bool {
    ENGINE.get().is_some_and(|engine| *engine == block)
}

/// Engines a push passes through before it reaches what it is for (`getMaxChainLength`).
const CHAIN: usize = 2;

/// The engine `type` an item places, if it is one.
pub fn type_of_item(item: ItemKey) -> Option<&'static str> {
    ITEMS.lock().unwrap().iter().find(|(known, _)| *known == item).map(|(_, kind)| *kind)
}

fn offset(pos: Pos, side: usize) -> Pos {
    std::array::from_fn(|axis| pos[axis] + util::NORMAL[side][axis])
}

/// The engine at `pos`: its `type`, and which way it faces.
pub fn placed(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> Option<(&'static str, usize)> {
    let states = host.block_states();
    let state = level.block_state(host, pos)?;
    let kind = state.property(&states, "type").ok().flatten()?;
    let facing = state.property(&states, "facing").ok().flatten().and_then(util::direction)?;
    Some((TYPES.iter().find(|(known, _)| *known == kind).map_or("wood", |(kind, _)| *kind), facing))
}

/// What stands where a push goes, as far as the engine cares.
#[derive(Clone, Copy, PartialEq)]
enum Ahead {
    /// An engine of a type, facing a way.
    Engine(&'static str, usize),
    /// A wooden item pipe: it takes its power at the piston's midpoint.
    WoodenPipe,
    Other,
}

impl Ahead {
    /// The block at `pos`, in one look at the world.
    fn at(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Self> {
        let state = level.block_state(host, pos)?;
        if state.block() == *ENGINE.get()? {
            return placed(host, level, pos).map(|(kind, facing)| Self::Engine(kind, facing));
        }
        Some(if crate::transport::is_wooden_item_pipe(host, level, pos) { Self::WoodenPipe } else { Self::Other })
    }
}

/// What an engine pushes into: the block it faces, over its MJ capability or the game's energy
/// (`MjAPI.MJ_RECEIVER`, then `Capabilities.ForgeEnergy.BLOCK`).
struct GameReceiver<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    at: Pos,
    facing: usize,
    mj: Option<Capability<dyn MjHandler>>,
    fe: Option<Capability<dyn EnergyHandler>>,
    room: i64,
    pulsed: bool,
}

impl<'a> GameReceiver<'a> {
    /// Where the engine's push goes: `getPortToPower`, so past the engines of its own type that
    /// face the same way. One look at the world, and no capability until the engine has power
    /// to push: an engine with nothing in it costs no lookup.
    fn new(host: &'a mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &'static str, facing: usize) -> Self {
        let mut at = offset(pos, facing);
        for _ in 0..CHAIN {
            if Ahead::at(&*host, level, at) != Some(Ahead::Engine(kind, facing)) {
                break;
            }
            at = offset(at, facing);
        }
        let pulsed = Ahead::at(&*host, level, at) == Some(Ahead::WoodenPipe);
        Self { host, mj: None, fe: None, room: 0, pulsed, at, level, facing }
    }

    /// Whether the block takes power, and how much one push gets in (`getPortToPower`).
    fn find(&mut self) -> bool {
        // The target is asked through the face of its own that touches the engine.
        let side = Some(Direction::ALL[self.facing ^ 1]);
        let (level, at) = (self.level, self.at);
        if let Some(handler) = level.capability(self.host, &MJ, at, side) {
            self.room = handler.capacity(self.host) - handler.amount(self.host);
            self.mj = Some(handler);
            return true;
        }
        if let Some(handler) = level.capability(self.host, &ENERGY, at, side) {
            // Asked in a transaction that is abandoned again.
            let mut room = 0;
            let _ = self.host.transaction(|host, tx| {
                room = handler.insert(host, tx, u32::MAX);
                Err::<(), ()>(())
            });
            self.room = i64::from(room) * crate::mj::MICRO_PER_FE;
            self.fe = Some(handler);
            return true;
        }
        false
    }

    /// `isFacingReceiver`: the receiver takes power in. The game's energy has no `canReceive` to
    /// ask (the query above says whether a push would go in now), and one with no room is no
    /// reason to turn.
    fn takes(&self) -> bool {
        match (&self.mj, &self.fe) {
            (Some(handler), _) => handler.can_insert(),
            (None, Some(_)) => self.room > 0,
            (None, None) => false,
        }
    }
}

impl Receiver for GameReceiver<'_> {
    fn insert(&mut self, offered: i64, execute: bool) -> i64 {
        // Asked of the world the first time the engine has something to push.
        if self.mj.is_none() && self.fe.is_none() && !self.find() {
            return 0;
        }
        let accepted = offered.min(self.room).max(0);
        if !execute || accepted <= 0 {
            return accepted;
        }
        let Self { host, mj, fe, room, .. } = self;
        let moved = match (mj, fe) {
            (Some(handler), None) => host.transaction(|host, tx| Ok::<i64, ()>(handler.insert(host, tx, accepted))).unwrap_or(0),
            (None, Some(handler)) => {
                // MicroMJ to whole FE, down: what is under a tenth of an MJ stays in the engine.
                let amount = (accepted / crate::mj::MICRO_PER_FE) as u32;
                i64::from(host.transaction(|host, tx| Ok::<u32, ()>(handler.insert(host, tx, amount))).unwrap_or(0))
                    * crate::mj::MICRO_PER_FE
            }
            _ => 0,
        }
        .clamp(0, accepted);
        *room -= moved;
        moved
    }

    fn pulsed(&self) -> bool {
        self.pulsed
    }
}

/// `isFacingReceiver` asked of each of `candidates` in turn: the first way that takes power.
fn first_receiver(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    kind: &'static str,
    candidates: impl IntoIterator<Item = usize>,
) -> Option<usize> {
    candidates.into_iter().find(|facing| {
        let mut target = GameReceiver::new(host, level, pos, kind, *facing);
        target.find() && target.takes()
    })
}

/// The Stirling engine's fuel slot (`TileEngineStone_BC8`'s), read before a tick and written
/// back after it.
struct Supply<'a> {
    fuel: &'a mut [Option<ItemStack>],
    burn: i32,
    taken: bool,
}

impl engine::Supply for Supply<'_> {
    fn fuel_item(&mut self, take: bool) -> i32 {
        if take && self.burn > 0 && self.fuel.first().is_some_and(Option::is_some) {
            self.taken = true;
        }
        self.burn
    }

    fn fuel_fluid(&mut self, _: i32, _: bool) -> Option<(engine::Fuel, i32)> {
        None
    }

    fn coolant(&mut self, _: i32, _: bool) -> i32 {
        0
    }
}

fn load_engine(nbt: &Compound, kind: Kind) -> Engine {
    let mut engine = Engine::new(kind);
    engine.heat = util::double(nbt, "Heat").unwrap_or(engine::MIN_HEAT);
    engine.power = util::long(nbt, "Power");
    engine.progress = util::float(nbt, "Progress");
    engine.part = util::int(nbt, "Part") as u8;
    engine.pumping = util::byte(nbt, "Pumping") != 0;
    engine.output = util::long(nbt, "Output");
    engine.burn_time = util::int(nbt, "Burn");
    engine.total_burn_time = util::int(nbt, "Total");
    engine.esum = util::long(nbt, "Esum");
    engine.penalty_cooling = util::int(nbt, "Penalty");
    engine.was_powered = util::byte(nbt, "WasPowered") != 0;
    engine.stats.ticks = util::long(nbt, "Ticks").max(0) as u64;
    engine.stats.generated = util::long(nbt, "Gen");
    engine.stats.pushed = util::long(nbt, "Pushed");
    engine.stats.strokes = util::long(nbt, "Strokes").max(0) as u64;
    engine.stage = engine.compute_stage();
    engine
}

fn save_engine(nbt: &mut Compound, engine: &Engine, facing: usize) {
    util::put(nbt, "Heat", Tag::Double(engine.heat.to_bits()));
    util::put(nbt, "Power", Tag::Long(engine.power));
    util::put(nbt, "Progress", Tag::Float(engine.progress.to_bits()));
    util::put(nbt, "Part", Tag::Int(i32::from(engine.part)));
    util::put(nbt, "Pumping", Tag::Byte(i8::from(engine.pumping)));
    util::put(nbt, "Output", Tag::Long(engine.output));
    util::put(nbt, "Burn", Tag::Int(engine.burn_time));
    util::put(nbt, "Total", Tag::Int(engine.total_burn_time));
    util::put(nbt, "Esum", Tag::Long(engine.esum));
    util::put(nbt, "Penalty", Tag::Int(engine.penalty_cooling));
    util::put(nbt, "WasPowered", Tag::Byte(i8::from(engine.was_powered)));
    util::put(nbt, "Stage", Tag::Int(engine.stage as i32));
    util::put(nbt, "Facing", Tag::Int(facing as i32));
    util::put(nbt, "Speed", Tag::Float(engine.piston_speed().to_bits()));
    util::put(nbt, "Gen", Tag::Long(engine.stats.generated));
    util::put(nbt, "Pushed", Tag::Long(engine.stats.pushed));
    util::put(nbt, "Strokes", Tag::Long(engine.stats.strokes as i64));
    util::put(nbt, "Ticks", Tag::Long(engine.stats.ticks as i64));
}

/// The menu's data slots. A long goes over the wire in three 16-bit words (`util::words`).
///
/// | slots | carry |
/// | --- | --- |
/// | 0–2 | the buffer, microMJ |
/// | 3–5 | the current output, microMJ a tick |
/// | 6 | heat, hundredths of a degree |
/// | 7 | the heat stage, 0 blue to 4 overheated |
/// | 8 | pumping |
/// | 9 | how much of the fuel is left, percent (`deltaFuelLeft`) |
/// | 10 | the buffer's size, MJ |
/// | 11 | the heat level, thousandths |
/// | 12 | free |
/// | 13 | free: it was the count of openings, which the client now hears from `gui::menu::session` |
/// | 14 | whether the engine knows its owner |
/// | 15 | free |
/// | 16–23 | the owner's name: two characters a slot, a name being at most sixteen long |
fn menu_data(engine: &Engine, owner: &str, out: &mut Vec<i32>) {
    out.clear();
    util::words(engine.power, out);
    util::words(engine.output, out);
    out.push((engine.heat * 100.0) as i32);
    out.push(engine.stage as i32);
    out.push(i32::from(engine.pumping));
    out.push(engine.fuel_left());
    out.push((engine.max_power() / MICRO) as i32);
    out.push((engine.heat_level() * 1000.0) as i32);
    out.push(0);
    out.push(0);
    out.push(i32::from(!owner.is_empty()));
    out.push(0);
    pack_name(owner, out);
}

/// A name over eight slots: each two of its bytes (Latin letters, digits and `_`), as a slot
/// carries a 16-bit word. A name is at most sixteen characters, so eight slots hold all of it.
fn pack_name(name: &str, out: &mut Vec<i32>) {
    for pair in name.as_bytes().chunks(2) {
        let high = u16::from(pair[0]) << 8;
        let low = pair.get(1).map_or(0, |byte| u16::from(*byte));
        out.push(i32::from(high | low as u16));
    }
    for _ in name.len().div_ceil(2)..8 {
        out.push(0);
    }
}

pub(crate) fn unpack_name(words: &[i32]) -> String {
    let mut name = String::new();
    for word in words {
        let word = *word as u16;
        for byte in [u8::try_from(word >> 8).unwrap_or(0), u8::try_from(word & 0xff).unwrap_or(0)] {
            if byte == 0 {
                return name;
            }
            name.push(byte as char);
        }
    }
    name
}

/// The menu's slots as the screen reads them back.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub power: i64,
    pub output: i64,
    pub heat: f64,
    pub stage: usize,
    pub pumping: bool,
    /// How much of the fuel is left, percent: 0 when nothing burns.
    pub fuel_left: i32,
    /// Who placed the engine, if anyone: empty for none.
    pub owner_name: String,
}

impl Menu {
    pub fn read(data: &[i32]) -> Option<Self> {
        if data.len() < 24 {
            return None;
        }
        Some(Self {
            power: util::long_of(data, 0),
            output: util::long_of(data, 3),
            heat: f64::from(data[6]) / 100.0,
            stage: data[7].clamp(0, 4) as usize,
            pumping: data[8] != 0,
            fuel_left: data[9].clamp(0, 100),
            owner_name: unpack_name(&data[16..24]),
        })
    }
}

/// One engine's piston on the client: its guess between the server's updates.
#[derive(Clone, Copy, Default)]
struct Anim {
    piston: piston::PistonAnimation,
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
/// Engines a test holds still, to read one value at a time (`bc freeze`).
static FROZEN: LazyLock<Mutex<BTreeSet<Pos>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));

pub fn is_frozen(pos: Pos) -> bool {
    FROZEN.lock().unwrap().contains(&pos)
}

pub fn set_frozen(pos: Pos, frozen: bool) {
    let mut held = FROZEN.lock().unwrap();
    if frozen {
        held.insert(pos);
    } else {
        held.remove(&pos);
    }
}

/// A new level came up: no engine of the old one is remembered, and none is held.
pub fn reset() {
    ANIMS.lock().unwrap().clear();
    FROZEN.lock().unwrap().clear();
    dynamo_block::reset();
}

/// Between two updates the client's own guess at a stroke's speed, by heat stage.
const STAGE_SPEED: [f64; 5] = [0.005, 0.02, 0.04, 0.08, 0.0];

fn stage_of(nbt: &Compound) -> usize {
    util::int(nbt, "Stage").clamp(0, 4) as usize
}

/// The engine's block entity: its tick, what clients are told, its piston and its screen. Its
/// menus open through `gui::menu::open`, and it keeps to that module's rules for machines with
/// slots (`ARCHITECTURE.md` 3.12).
pub struct EnginePart;


#[mod_api::horizon_part]
impl BlockPart for EnginePart {}

#[mod_api::horizon_part]
impl BlockEntityPart for EnginePart {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// The engine's item list arrived trimmed to its last occupied slot (`gui::menu`).
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        gui::menu::on_load(side, event);
    }

    /// Nothing goes into an engine's slot but a Stirling engine's fuel.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(util::int(&event.entity.nbt, "Type") == type_index(STIRLING))
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let pos = event.pos;
        // The hook is told no level: the one the host is in is the engine's.
        let name = host.dimension();
        let Some(level) = host.level(name) else { return };
        let Some((kind, mut facing)) = placed(&*host, level, pos) else { return };
        let facing_before = facing;
        // Which engine this is, for the slot's rule: written before anything else, and changed
        // with the reply, or the write would be dropped.
        let typed = util::int(&event.entity.nbt, "Type") != type_index(kind);
        let turned = util::int(&event.entity.nbt, "Facing") != facing as i32;
        if typed {
            util::put(&mut event.entity.nbt, "Type", Tag::Int(type_index(kind)));
        }
        // The client draws the moving parts by these two, whoever turns the shell (a wrench, the
        // engine's own turning): so they follow the block, not the simulation.
        if turned || typed {
            util::put(&mut event.entity.nbt, "Facing", Tag::Int(facing as i32));
            *event.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(pos);
        }
        let Some(simulation) = simulation(kind) else {
            // An engine type without a simulation yet: its slot list is still padded.
            gui::menu::grown(host, event);
            return;
        };
        if is_frozen(pos) {
            // Held still, it still tells its menu what it holds.
            let held = load_engine(&event.entity.nbt, simulation);
            let nbt = &mut event.entity.nbt;
            let mut data = Vec::with_capacity(24);
            menu_data(&held, util::text(nbt, "Owner").as_deref().unwrap_or_default(), &mut data);
            event.entity.data = data;
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }
        let time = level.game_time(host).unwrap_or(0);
        let mut engine = load_engine(&event.entity.nbt, simulation);
        let powered = level.has_neighbor_signal(host, pos);
        let first = engine.stats.ticks == 0;
        // `rotateIfInvalid`: an engine between strokes keeps the way it faces while that takes
        // power, and otherwise turns to the first of the six round from it that does: when
        // placed and then once a second (BCCE asks when a neighbour changes). A wrench's choice
        // would stand; R0 has no wrench.
        if engine.part == 0 && (first || engine.stats.ticks % 20 == 0)
            && let Some(found) = first_receiver(host, level, pos, kind, (0..6).map(|step| (facing + step) % 6))
            && found != facing
            && host.set_block_property(pos, "facing", util::SIDES[found])
        {
            facing = found;
        }
        let burn = event
            .entity
            .items
            .first()
            .and_then(Option::as_ref)
            .and_then(|stack| host.item_burn_time(stack.item()))
            .unwrap_or(0);
        let mut fuel = std::mem::take(&mut event.entity.items);
        let (was_pumping, was_part, was_stage) = (engine.pumping, engine.part, engine.stage);
        let taken = {
            let mut supply = Supply { fuel: &mut fuel, burn, taken: false };
            let mut target = GameReceiver::new(host, level, pos, kind, facing);
            engine.tick(powered, time, &mut supply, &mut target);
            supply.taken
        };
        event.entity.items = fuel;
        if engine.exploded {
            let [x, y, z] = pos.map(f64::from);
            let _ = level.explode(
                host,
                None,
                [x + 0.5, y + 0.5, z + 0.5],
                engine.explosion_range(),
                false,
                ExplosionInteraction::Block,
                ExplosionSettings::default(),
            );
            let _ = level.remove_block(host, pos, false);
            util::log(host, format_args!("engine pos={pos:?} EXPLODED heat={:.1}", engine.heat));
            return;
        }
        // The Stirling engine's fuel slot gave up one of what it held.
        if taken
            && let Some(slot) = event.entity.items.first_mut()
            && let Some(stack) = slot.take()
        {
            *slot = stack.shrink(1);
        }
        let nbt = &mut event.entity.nbt;
        save_engine(nbt, &engine, facing);
        let mut data = Vec::with_capacity(24);
        menu_data(&engine, util::text(nbt, "Owner").as_deref().unwrap_or_default(), &mut data);
        if data != event.entity.data {
            event.entity.data = data;
        }
        if first
            || facing != facing_before
            || engine.pumping != was_pumping
            || (engine.part == 1 && was_part == 0)
            || engine.stage != was_stage
        {
            // The client draws the stroke from these: when one starts, the pumping changes or the
            // stage turns.
            host.block_entity_sync(pos);
        }
        *event.reply = BlockEntityTickReply::Changed;
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let nbt = &event.entity.nbt;
        let mut tag = Compound::new();
        util::put(&mut tag, "Type", Tag::Int(util::int(nbt, "Type")));
        util::put(&mut tag, "Stage", Tag::Int(util::int(nbt, "Stage")));
        util::put(&mut tag, "Facing", Tag::Int(util::int(nbt, "Facing")));
        util::put(&mut tag, "Speed", Tag::Float(util::float(nbt, "Speed").to_bits()));
        util::put(&mut tag, "Progress", Tag::Float(util::float(nbt, "Progress").to_bits()));
        util::put(&mut tag, "Part", Tag::Int(util::int(nbt, "Part")));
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
        let speed = if snapshot.speed > 0.0 { f64::from(snapshot.speed) } else { STAGE_SPEED[stage_of(nbt)] };
        anim.previous = anim.phase;
        anim.phase = anim.piston.tick(anim.phase, snapshot.pumping, speed);
    }

    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let nbt = &event.entity.nbt;
        let (facing, stage) = (util::int(nbt, "Facing").clamp(0, 5) as usize, stage_of(nbt));
        let kind = TYPES[util::int(nbt, "Type").clamp(0, 4) as usize].0;
        let (phase, previous, pumping) = ANIMS.lock().unwrap().get(&event.pos).map_or(
            (util::float(nbt, "Progress"), util::float(nbt, "Progress"), util::byte(nbt, "Pumping") != 0),
            |anim| (anim.phase, anim.previous, anim.seen.is_some_and(|seen| seen.pumping)),
        );
        let progress = piston::interpolated_progress(previous, phase, event.draw.partial());
        render::draw_moving(event.draw, kind, facing, stage, piston::render_progress(progress));
        // At rest the plate is not drawn again until the server syncs, the state or the light changes.
        if !pumping && phase == 0.0 && previous == 0.0 {
            event.draw.keep();
        }
    }

    /// Only the Stirling engine ever opens (`EngineBlock::use_without_item`), so its screen
    /// answers for the block; the hooks go to the GUI framework with that menu (`gui::frame`).
    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| gui::screen(&gui::engine::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        gui::frame::draw(host, event.draw, event.origin, event.data, &gui::engine::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        gui::frame::click(host, event.at, event.right, &gui::engine::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        gui::frame::tooltip(host, event.at, event.lines, &gui::engine::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        gui::frame::press(host, event, &gui::engine::SCREEN);
    }
}

/// The engine's block: how it is opened.
pub struct EngineBlock;

#[mod_api::horizon_part]
impl BlockPart for EngineBlock {
    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        (placed(&*host, level, event.click.pos).is_some_and(|(kind, _)| kind == STIRLING))
            .then(|| gui::menu::open(host, event.click, level))
            .flatten()
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        // The wrench owns the click on every engine type (`TileEngineStone_BC8.onActivated`: "the
        // wrench owns both normal and sneak rotation; never open the GUI", and PASS for it;
        // `TileEngineIron_BC8` and `TileEngineFE` answer PASS too), so the item's `use_on` turns the
        // engine instead of opening a menu. `Some(Pass)` is what hands the click over: answering
        // nothing (`None`) leaves the block's own use to run, and the container declared below
        // then opens the menu on a plain click. Both were measured on a real client
        // (`evidence/wp01/probe-wrench-engine.log`).
        if event.click.stack.is_some_and(|stack| crate::core::wrench::is_wrench(host, stack)) {
            return Some(InteractionResult::Pass);
        }
        let level = host.player(event.click.player)?.level(host)?;
        // Anything else in hand on a Stirling engine: its menu, as an empty hand's. A block item
        // held against it still places (the answer does not use the click up).
        (placed(&*host, level, event.click.pos).is_some_and(|(kind, _)| kind == STIRLING))
            .then_some(InteractionResult::TryWithEmptyHand)
    }
}

/// Places an engine for an item: what a block item's `useOn` does. An engine item may not name the
/// block it places (three of the five live in another namespace than the block), so Horizon's own
/// placement does not run for them; `use_item_on_block` calls this after the block passed.
fn place(host: &mut dyn ServerHost, click: &BlockClick<'_>, level: LevelRef, kind: &'static str) -> Option<bool> {
    let (clicked, face) = (click.pos, click.hit.face);
    let replaceable = |host: &dyn ServerHost, pos: Pos| {
        let states = host.block_states();
        level.block_state(host, pos).and_then(|state| states.replaceable(state)).unwrap_or(false)
    };
    let at = if replaceable(&*host, clicked) { clicked } else { std::array::from_fn(|axis| clicked[axis] + face[axis]) };
    if !replaceable(&*host, at) {
        return Some(false);
    }
    // `onPlacedBy`: the first of the six ways, down first, that takes power, and up for none;
    // then the block the player set it against, when that takes power (`MultiBlockItem.place`).
    let against = (0..6).find(|side| util::NORMAL[*side] == face)? ^ 1;
    let facing = first_receiver(host, level, at, kind, 0..6).unwrap_or(1);
    let facing = first_receiver(host, level, at, kind, [against]).unwrap_or(facing);
    let states = host.block_states();
    let state: BlockState = states
        .of(
            host.block_key(BLOCK)?,
            &[StateConstraint::new("type", kind), StateConstraint::new("facing", util::SIDES[facing])],
        )
        .ok()?
        .into();
    // Nothing standing in the way (`BlockItem.canPlace`).
    let min = std::array::from_fn::<f64, 3, _>(|axis| f64::from(at[axis]));
    let max = std::array::from_fn::<f64, 3, _>(|axis| f64::from(at[axis]) + 1.0);
    if level.entities_in(host, min, max).is_some_and(|found| !found.is_empty()) {
        return Some(false);
    }
    if !level.set_block(host, at, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS).unwrap_or(false) {
        return Some(false);
    }
    // The engine remembers who placed it (`TileBC_Neptune`'s owner, shown by its ledger).
    let player = host.player(click.player)?;
    let mut owner = Compound::new();
    owner.insert("Owner".into(), Tag::String(player.name(&*host)?.as_str().into()));
    if let Some(entity) = host.block_entity(level, at) {
        let _ = entity.merge_data(host, owner);
    }
    Some(true)
}

/// `Hooks::use_item_on_block`, for the engine items: `Item.useOn` after the clicked block passed.
pub fn use_item_on_block(host: HostSide<'_>, event: &mut UseItemOnBlockEvent<'_>) -> Flow {
    if event.phase != UsePhase::ItemAfterBlock || event.cancelled {
        return Flow::Continue;
    }
    let HostSide::Server(host) = host else { return Flow::Continue };
    let Some(kind) = event.click.stack.and_then(|stack| type_of_item(stack.item())) else { return Flow::Continue };
    let (player, held) = (event.click.player, event.click.stack.expect("the click's item").clone());
    let Some(level) = host.level(event.click.dimension.key().id()) else { return Flow::Continue };
    if place(host, event.click, level, kind) != Some(true) {
        *event.cancellation_result = InteractionResult::Fail;
        return Flow::Cancel;
    }
    // Outside creative mode the item is used up (`BlockItem.useOn`'s `shrink`).
    let Some(player) = host.player(player) else { return Flow::Continue };
    if player.is_creative(&*host) != Some(true)
        && let Some(slot) = player.selected_slot(&*host)
    {
        let _ = match held.shrink(1) {
            Some(rest) => player.update_inventory_slot(host, slot as u32, rest),
            None => player.set_inventory_slot(host, slot as u32, None),
        };
    }
    *event.cancellation_result = InteractionResult::SuccessServer;
    Flow::Cancel
}

/// Registers the engine block, its block entity, its items and the capability: from
/// `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let _ = ENGINE.set(block);
    gui::menu::declare(BLOCK, MENU, gui::menu::Rules::default());
    let entity = r.block_entity_type("engine").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, EnginePart).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, EngineBlock);
    // The Stirling engine's fuel slot; the other types never open it (`use_without_item`) and
    // take nothing into it (`can_place_item`).
    r.block_container(
        &block,
        ModContainer { slots: 1, inputs: vec![0], menu: Some(MENU.to_owned()), ..Default::default() },
    );
    r.block_capability(&MJ, &block, |_, at, _, _| Some(Box::new(EnginePort { at }) as Box<dyn MjHandler>));
    *ITEMS.lock().unwrap() = TYPES.iter().map(|(kind, item)| (r.item_key(item), *kind)).collect();
    dynamo_block::register(r)?;
    Ok(())
}

/// An engine's MJ handler (`MjCapability` on the engine): what other machines ask of a
/// neighbour. An engine is a source, not a store: it takes nothing in and gives only by pushing.
struct EnginePort {
    at: BlockSide,
}

impl MjHandler for EnginePort {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        host.block_entity(self.at.level, self.at.pos)
            .and_then(|entity| entity.data(host))
            .map_or(0, |data| util::long(&data, "Power"))
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        placed(&*host, self.at.level, self.at.pos)
            .and_then(|(kind, _)| simulation(kind))
            .map_or(0, |kind| Engine::new(kind).max_power())
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: i64) -> i64 {
        0
    }

    fn can_insert(&self) -> bool {
        false
    }
}
