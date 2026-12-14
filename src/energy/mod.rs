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
pub mod advance;
pub mod dynamo;
pub mod dynamo_block;
pub mod mj;
pub mod piston;
pub mod render;
pub mod tank_gui;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::fluid::{items, store};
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

/// The simulation behind an engine type.
fn simulation(kind: &str) -> Option<Kind> {
    match kind {
        "wood" => Some(Kind::Redstone),
        "stone" => Some(Kind::Stirling),
        "iron" => Some(Kind::Combustion),
        "creative" => Some(Kind::Creative),
        "fe" => Some(Kind::Fe),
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
fn chain_length(kind: &'static str) -> usize {
    simulation(kind).map_or(2, |kind| Engine::new(kind).max_chain_length())
}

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
    chain: usize,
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
        let chain = chain_length(kind);
        let mut at = offset(pos, facing);
        for length in 0..=chain {
            let Some(Ahead::Engine(next_kind, next_facing)) = Ahead::at(&*host, level, at) else {
                break;
            };
            // The final non-engine endpoint holds the last slot; an engine there means the pair
            // is too different or the chain is one link too long.
            if length >= chain || next_kind != kind || next_facing != facing {
                return Self { host, mj: None, fe: None, room: 0, pulsed: false, chain, at, level, facing };
            }
            at = offset(at, facing);
        }
        let pulsed = Ahead::at(&*host, level, at) == Some(Ahead::WoodenPipe);
        Self { host, mj: None, fe: None, room: 0, pulsed, chain, at, level, facing }
    }

    /// Whether the block takes power, and how much one push gets in (`getPortToPower`).
    fn find(&mut self) -> bool {
        // The target is asked through the face of its own that touches the engine.
        let side = Some(Direction::ALL[self.facing ^ 1]);
        let (level, at) = (self.level, self.at);
        if let Some(handler) = level.capability(self.host, &MJ, at, side) {
            // "How much it can still take" is an insert that is rolled back, not a capacity
            // subtraction: a receiver may have per-tick limits below its capacity.
            let mut room = 0;
            let _ = self.host.transaction(|host, tx| {
                room = handler.insert(host, tx, i64::MAX);
                Err::<(), ()>(())
            });
            self.room = room.max(0);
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

/// `TileEngineBase_BC8.rotateIfInvalid`: keep a facing that still takes power, otherwise walk
/// `VanillaRotationHandlers.ROTATE_FACING` from the current direction and take the first receiver.
fn rotate_if_invalid(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &'static str, facing: usize) -> Option<usize> {
    let mut here = GameReceiver::new(host, level, pos, kind, facing);
    if here.find() && here.takes() {
        return None;
    }
    let order = crate::core::rotate::ROTATE_FACING;
    let index = order.iter().position(|side| *side == facing).unwrap_or(0);
    for step in 1..order.len() {
        let side = order[(index + step) % order.len()];
        let mut target = GameReceiver::new(host, level, pos, kind, side);
        if target.find() && target.takes() {
            return (side != facing).then_some(side);
        }
    }
    None
}

/// The first receiver of BCCE's placement scan: `currentDirection` is null, and
/// `OrderedEnumMap.next(null)` starts after DOWN in `ROTATE_FACING`.
fn placement_facing(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &'static str) -> usize {
    let order = crate::core::rotate::ROTATE_FACING;
    let down = order.iter().position(|side| *side == 0).unwrap_or(2);
    for step in 1..=order.len() {
        let side = order[(down + step) % order.len()];
        let mut target = GameReceiver::new(host, level, pos, kind, side);
        if target.find() && target.takes() {
            return side;
        }
    }
    1
}

/// The Stirling engine's fuel slot (`TileEngineStone_BC8`'s), read before a tick and written
/// back after it.
struct Supply<'a> {
    fuel: &'a mut [Option<ItemStack>],
    burn: i32,
    taken: bool,
    lava: bool,
}

impl engine::Supply for Supply<'_> {
    fn fuel_item(&mut self, take: bool) -> i32 {
        if take && self.burn > 0 && self.fuel.first().is_some_and(Option::is_some) {
            self.taken = true;
        }
        self.burn
    }

    fn fuel_item_is(&mut self, id: &str) -> bool {
        id == "minecraft:lava_bucket" && self.lava
    }

    fn fuel_fluid(&mut self, _: i32, _: bool) -> Option<(&'static engine::Fuel, i32)> {
        None
    }

    fn coolant(&mut self, _: i32, _: bool) -> i32 {
        0
    }
}

/// The three tanks of a combustion engine, loaded once for a tick so reading or writing one does
/// not decode the attachment on every milli bucket.
#[derive(Default)]
struct IronTanks {
    fuel: Option<(String, i32)>,
    coolant: Option<(String, i32)>,
    residue: i32,
    solid_coolant: bool,
}

impl IronTanks {
    fn load(host: &mut dyn ServerHost, pos: Pos) -> Self {
        let Some(stored): Option<Vec<(String, Option<store::GameStack>)>> = store::read(host, pos, iron_spec(), |tanks| tanks.save()) else {
            return Self::default();
        };
        let mut out = Self::default();
        for (name, stack) in stored {
            let Some(stack) = stack else { continue };
            match name.as_str() {
                "fuel" => out.fuel = Some((stack.fluid.0, stack.amount.min(i32::MAX as u64) as i32)),
                "coolant" => out.coolant = Some((stack.fluid.0, stack.amount.min(i32::MAX as u64) as i32)),
                "residue" => out.residue = stack.amount.min(i32::MAX as u64) as i32,
                _ => {}
            }
        }
        out
    }

    fn save(&self, host: &mut dyn ServerHost, pos: Pos) {
        let _ = store::edit(host, pos, iron_spec(), |tanks| {
            let mut put = |index: usize, value: Option<(&str, i32)>| {
                let stack = value.filter(|(_, amount)| *amount > 0).map(|(id, amount)| store::GameStack {
                    fluid: store::FluidId(id.to_owned()),
                    components: None,
                    amount: u64::from(amount as u32),
                });
                if let Some(tank) = tanks.get_mut(index) {
                    tank.set_fluid(stack);
                }
            };
            put(0, self.fuel.as_ref().map(|(id, amount)| (id.as_str(), *amount)));
            put(1, self.coolant.as_ref().map(|(id, amount)| (id.as_str(), *amount)));
            put(2, (self.residue > 0).then_some((engine::RESIDUE, self.residue)));
        });
    }
}

impl engine::Supply for IronTanks {
    fn fuel_item(&mut self, _: bool) -> i32 {
        0
    }

    fn fuel_present(&mut self) -> bool {
        self.fuel.as_ref().is_some_and(|(_, amount)| *amount > 0)
    }

    fn fuel_fluid(&mut self, millibuckets: i32, execute: bool) -> Option<(&'static engine::Fuel, i32)> {
        let (id, amount) = self.fuel.as_ref()?;
        let fuel = engine::find_fuel(id)?;
        let taken = millibuckets.min(*amount).max(0);
        if execute && taken > 0 {
            let left = *amount - taken;
            if left > 0 {
                self.fuel = Some((id.clone(), left));
            } else {
                self.fuel = None;
            }
        }
        Some((fuel, taken))
    }

    fn coolant_kind(&mut self) -> Option<(f64, i32)> {
        let (id, amount) = self.coolant.as_ref()?;
        if *amount <= 0 {
            return None;
        }
        Some((engine::find_coolant(id)?, *amount))
    }

    fn coolant(&mut self, millibuckets: i32, execute: bool) -> i32 {
        let Some((id, amount)) = self.coolant.clone() else { return 0 };
        let taken = millibuckets.min(amount).max(0);
        if execute && taken > 0 {
            let left = amount - taken;
            self.coolant = (left > 0).then_some((id, left));
        }
        taken
    }

    fn coolant_is_alternative(&self) -> bool {
        self.solid_coolant || self.coolant.as_ref().is_some_and(|(id, _)| id != "minecraft:water")
    }

    fn residue_room(&mut self) -> i32 {
        10_000 - self.residue
    }

    fn residue(&mut self, millibuckets: i32, execute: bool) -> i32 {
        let taken = millibuckets.min(self.residue_room()).max(0);
        if execute {
            self.residue += taken;
        }
        taken
    }
}

/// The combustion engine's three tanks for `bc engine`: `(fluid, amount)` by fuel, coolant and
/// residue. A test reads one tick's state without opening the menu.
pub fn tank_levels(host: &mut dyn ServerHost, pos: Pos) -> [(String, i32); 3] {
    let tanks = IronTanks::load(host, pos);
    [
        tanks.fuel.unwrap_or_default(),
        tanks.coolant.unwrap_or_default(),
        (engine::RESIDUE.to_owned(), tanks.residue),
    ]
}

/// A test command's tank write (`bc tank`): one tank to `fluid` and `amount`, or empty for
/// `minecraft:empty` and zero. The engine's own tick still reads and writes the same attachment.
pub fn set_tank(host: &mut dyn ServerHost, pos: Pos, index: usize, fluid: &str, amount: i32) -> bool {
    if index > 2 {
        return false;
    }
    let changed = store::edit(host, pos, iron_spec(), |tanks| {
        let Some(tank) = tanks.get_mut(index) else { return };
        let stack = (amount > 0 && fluid != "minecraft:empty" && !fluid.is_empty()).then(|| store::GameStack {
            fluid: store::FluidId(fluid.to_owned()),
            components: None,
            amount: amount.min(10_000) as u64,
        });
        tank.set_fluid(stack);
    }).is_some();
    if changed {
        IDLE.get_mut().remove(&pos);
    }
    changed
}

/// The combustion engine's tanks, as `TileEngineIron_BC8` declares them.
fn iron_spec() -> &'static store::MachineSpec {
    static SPEC: OnceLock<&'static store::MachineSpec> = OnceLock::new();
    SPEC.get_or_init(|| {
        Box::leak(Box::new(store::MachineSpec::new(vec![
            store::TankSpec::new("fuel", 10_000).io(true, false).only(|stack| engine::find_fuel(&stack.fluid.0).is_some()),
            store::TankSpec::new("coolant", 10_000).io(true, false).only(|stack| engine::find_coolant(&stack.fluid.0).is_some()),
            store::TankSpec::new("residue", 10_000).io(true, true).only(|stack| stack.fluid.0 == engine::RESIDUE),
        ])))
    })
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
    engine.paid_ticks = util::double(nbt, "BurnTime").unwrap_or(0.0).max(0.0);
    engine.active_power = util::long(nbt, "ActivePower").max(0);
    engine.active_heat = util::long(nbt, "ActiveHeat").max(0);
    engine.residue_mb = util::double(nbt, "Residue").unwrap_or(0.0).max(0.0);
    engine.residue_blocked = util::byte(nbt, "ResidueBlocked") != 0;
    engine.output_index = util::int(nbt, "CurrentOutputIndex").clamp(0, engine::CREATIVE_OUTPUTS.len() as i32 - 1) as usize;
    engine.current_fe = util::int(nbt, "CurrentFE").clamp(0, 10_000);
    engine.free_power_given = util::byte(nbt, "FreePowerGiven") != 0;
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
    util::put(nbt, "BurnTime", Tag::Double(engine.paid_ticks.to_bits()));
    util::put(nbt, "ActivePower", Tag::Long(engine.active_power));
    util::put(nbt, "ActiveHeat", Tag::Long(engine.active_heat));
    util::put(nbt, "Residue", Tag::Double(engine.residue_mb.to_bits()));
    util::put(nbt, "ResidueBlocked", Tag::Byte(i8::from(engine.residue_blocked)));
    util::put(nbt, "CurrentOutputIndex", Tag::Int(engine.output_index as i32));
    util::put(nbt, "CurrentFE", Tag::Int(engine.current_fe));
    util::put(nbt, "FreePowerGiven", Tag::Byte(i8::from(engine.free_power_given)));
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
    out.push(kind_index(engine.kind));
    out.push(0);
    out.push(i32::from(!owner.is_empty()));
    out.push(0);
    pack_name(owner, out);
}

fn kind_index(kind: Kind) -> i32 {
    match kind {
        Kind::Redstone => 0,
        Kind::Stirling => 1,
        Kind::Combustion => 2,
        Kind::Creative => 3,
        Kind::Fe => 4,
    }
}

/// The data slots of each engine type: the base twenty-four, then the three tanks of the
/// combustion engine or the FE buffer and upgrades of the FE engine.
pub const IRON_DATA_SLOTS: usize = 51;
pub const FE_DATA_SLOTS: usize = 30;

fn menu_data_for(
    host: &mut dyn ServerHost,
    pos: Pos,
    kind: &'static str,
    engine: &Engine,
    owner: &str,
    tanks: Option<&IronTanks>,
    out: &mut Vec<i32>,
) {
    menu_data(engine, owner, out);
    match kind {
        "iron" => {
            let loaded;
            let tanks = match tanks {
                Some(tanks) => tanks,
                None => {
                    loaded = IronTanks::load(host, pos);
                    &loaded
                }
            };
            out.push(tanks.fuel.as_ref().map_or(0, |(_, amount)| *amount));
            out.push(tanks.coolant.as_ref().map_or(0, |(_, amount)| *amount));
            out.push(tanks.residue);
            for id in [
                tanks.fuel.as_ref().map(|(id, _)| id.as_str()),
                tanks.coolant.as_ref().map(|(id, _)| id.as_str()),
                (tanks.residue > 0).then_some(engine::RESIDUE),
            ] {
                crate::gui::data::pack_text(id.unwrap_or(""), 8, out);
            }
        }
        "fe" => {
            out.push(engine.current_fe);
            out.push(10_000);
            out.push(engine.fe_consumption_rate());
            util::words(engine.fe_mj_per_tick(), out);
        }
        _ => {}
    }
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

// The module is single-threaded (the host runs every hook on its one thread), and a
// `std::sync::Mutex` lock or a `thread_local!` access each cost more than a whole engine tick
// here, so the hot tables are plain single-threaded globals (`util::Local`).
static ANIMS: crate::util::Local<BTreeMap<Pos, Anim>> = crate::util::Local::new(BTreeMap::new());
/// Engines a test holds still, to read one value at a time (`bc freeze`).
static FROZEN: crate::util::Local<BTreeSet<Pos>> = crate::util::Local::new(BTreeSet::new());
/// The redstone input last told by a neighbour change, and the engines that can be skipped
/// until the next one (`BC8` caches `isRedstonePowered` the same way).
static POWERED: crate::util::Local<BTreeMap<(String, Pos), bool>> = crate::util::Local::new(BTreeMap::new());
/// Idle engines, by position only: the NBT check is the real gate, so an engine at the same
/// position in another dimension can only cost one extra full tick, never a skipped one.
static IDLE: crate::util::Local<BTreeSet<Pos>> = crate::util::Local::new(BTreeSet::new());
/// Engines a neighbour woke since their last full tick, by position for the same reason.
static WAKE: crate::util::Local<BTreeSet<Pos>> = crate::util::Local::new(BTreeSet::new());
/// Engines whose neighbour changed: `rotateIfInvalid` runs on the next tick, where capabilities
/// can be read (`neighbor_changed` only has the tick host).
static ROTATE: crate::util::Local<BTreeSet<(String, Pos)>> = crate::util::Local::new(BTreeSet::new());
/// Engines whose coolant tank was last filled from a solid coolant (the `ice_cool` trigger).
static SOLID: crate::util::Local<BTreeSet<(String, Pos)>> = crate::util::Local::new(BTreeSet::new());

pub fn is_frozen(pos: Pos) -> bool {
    FROZEN.get().contains(&pos)
}

pub fn set_frozen(pos: Pos, frozen: bool) {
    let held = FROZEN.get_mut();
    if frozen {
        held.insert(pos);
    } else {
        held.remove(&pos);
    }
}

/// A new level came up: no engine of the old one is remembered, and none is held.
pub fn reset() {
    ANIMS.get_mut().clear();
    FROZEN.get_mut().clear();
    POWERED.get_mut().clear();
    IDLE.get_mut().clear();
    WAKE.get_mut().clear();
    ROTATE.get_mut().clear();
    SOLID.get_mut().clear();
    dynamo_block::reset();
}

/// The engine's redstone input: the last neighbour notification, or a fresh read when none came.
fn powered_at(host: &dyn ServerHost, level: LevelRef, pos: Pos, name: &str) -> bool {
    if let Some(powered) = POWERED.get().get(&(name.to_owned(), pos)).copied() {
        return powered;
    }
    let powered = level.has_neighbor_signal(host, pos);
    POWERED.get_mut().insert((name.to_owned(), pos), powered);
    powered
}

fn set_powered(name: &str, pos: Pos, powered: bool) {
    POWERED.get_mut().insert((name.to_owned(), pos), powered);
    IDLE.get_mut().remove(&pos);
    WAKE.get_mut().insert(pos);
}

fn can_idle(engine: &Engine, powered: bool) -> bool {
    !powered
        && !engine.pumping
        && engine.part == 0
        && engine.power == 0
        && engine.burn_time == 0
        && engine.paid_ticks == 0.0
        && engine.penalty_cooling == 0
        && engine.heat <= engine::MIN_HEAT
        && !engine.residue_blocked
}

/// The saved state of an engine that can be skipped: the same fields `can_idle` reads. If any
/// of them changed behind the cache (a test's `/data merge`, a reloaded machine), the engine
/// must tick again.
fn nbt_can_idle(nbt: &Compound) -> bool {
    // One reusable key: a lookup per field without allocating one, and without naming the SDK's
    // key type (a clone of any stored key serves as the template).
    let Some(mut key) = nbt.keys().next().cloned() else { return true };
    macro_rules! get {
        ($name:literal) => {{
            key.0.clear();
            key.0.extend($name.encode_utf16());
            nbt.get(&key)
        }};
    }
    let power = match get!("Power") {
        Some(Tag::Long(value)) => *value,
        Some(Tag::Int(value)) => i64::from(*value),
        _ => 0,
    };
    let pumping = match get!("Pumping") {
        Some(Tag::Byte(value)) => *value,
        _ => 0,
    };
    let heat = match get!("Heat") {
        Some(Tag::Double(bits)) => f64::from_bits(*bits),
        _ => engine::MIN_HEAT,
    };
    let burn = match get!("Burn") {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    };
    let paid = match get!("BurnTime") {
        Some(Tag::Double(bits)) => f64::from_bits(*bits),
        _ => 0.0,
    };
    let penalty = match get!("Penalty") {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    };
    let blocked = match get!("ResidueBlocked") {
        Some(Tag::Byte(value)) => *value,
        _ => 0,
    };
    let part = match get!("Part") {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    };
    let progress = match get!("Progress") {
        Some(Tag::Float(bits)) => f32::from_bits(*bits),
        _ => 0.0,
    };
    power == 0
        && pumping == 0
        && heat <= engine::MIN_HEAT
        && burn == 0
        && paid == 0.0
        && penalty == 0
        && blocked == 0
        && part == 0
        && progress == 0.0
}

fn is_iron_at(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let states = host.block_states();
    level
        .block_state(host, pos)
        .and_then(|state| state.property(&states, "type").ok().flatten())
        .is_some_and(|kind| kind == "iron")
}

/// `BCEnergyRecipes.registerSolidCoolant`: ice, packed ice and blue ice become water.
pub(crate) fn solid_coolant(host: &dyn ServerHost, stack: &ItemStack) -> Option<(String, i32)> {
    let id = stack.item().id(host);
    engine::SOLID_COOLANTS
        .iter()
        .find(|(item, _)| *item == id)
        .map(|(item, water)| ((*item).to_owned(), *water))
}

/// Puts a solid coolant's water into the coolant tank if the whole amount fits.
pub(crate) fn add_solid_coolant(host: &mut dyn ServerHost, pos: Pos, water: i32) -> bool {
    let moved = host.transaction(|host, _tx| {
        let mut accepted = 0;
        let _ = store::edit(host, pos, iron_spec(), |tanks| {
            let Some(tank) = tanks.get_mut(1) else { return };
            let held = tank.amount().min(10_000) as i32;
            if tank.fluid().is_some_and(|stack| stack.fluid.0 != "minecraft:water") {
                return;
            }
            if held + water > 10_000 {
                return;
            }
            let stack = store::GameStack {
                fluid: store::FluidId("minecraft:water".to_owned()),
                components: None,
                amount: (held + water) as u64,
            };
            tank.set_fluid(Some(stack));
            accepted = water;
        });
        (accepted > 0).then_some(()).ok_or(())
    });
    if moved.is_ok() {
        SOLID.get_mut().insert((host.dimension().to_owned(), pos));
    }
    moved.is_ok()
}

/// The engine advancements BCCE unlocks from the block entity's own tick.
fn grant_progress(host: &mut dyn ServerHost, level: LevelRef, owner: &str, engine: &mut Engine) {
    match engine.kind {
        Kind::Redstone => {
            let now = level.game_time(host).unwrap_or(0);
            if now.rem_euclid(16) == 0
                && engine.pumping
                && !engine.free_power_given
                && advance::grant(host, owner, "buildcraftcore:free_power")
            {
                engine.free_power_given = true;
            }
        }
        Kind::Stirling => {
            if engine.burned_lava {
                let _ = advance::grant(host, owner, "buildcraftenergy:lava_power");
            }
            if engine.operational_risen {
                let _ = advance::grant(host, owner, "buildcraftenergy:powering_up");
            }
        }
        Kind::Combustion => {
            if engine.cooled_alternative {
                let _ = advance::grant(host, owner, "buildcraftenergy:ice_cool");
            }
            if engine.operational_risen {
                let _ = advance::grant(host, owner, "buildcraftenergy:powering_up");
            }
        }
        Kind::Creative | Kind::Fe => {}
    }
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

    /// Slot 0 is the Stirling fuel slot; slots 1..4 are the FE upgrades.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        let kind = util::int(&event.entity.nbt, "Type");
        Some(match (kind, event.slot) {
            (1, 0) => true,
            (4, 1..=4) => {
                Some(event.stack.item()) == dynamo_block::IRON_GEAR.get().copied()
                    || Some(event.stack.item()) == dynamo_block::GOLD_GEAR.get().copied()
            }
            _ => false,
        })
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let pos = event.pos;
        // The fast idle path: no host call at all. `neighbor_changed` puts a power or rotation
        // change into `WAKE`, and an open menu or a trimmed item list (a `/data merge block`)
        // falls through to the full path once.
        if IDLE.get().contains(&pos)
            && !WAKE.get().contains(&pos)
            && !gui::menu::open_at(pos)
            && event.entity.items.len() == 5
            && nbt_can_idle(&event.entity.nbt)
        {
            return;
        }
        // The hook is told no level: the one the host is in is the engine's.
        let name = host.dimension().to_owned();
        let Some(level) = host.level(&name) else { return };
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
            gui::menu::grown(host, event);
            return;
        };
        let key = (name.clone(), pos);
        WAKE.get_mut().remove(&pos);
        let powered = powered_at(&*host, level, pos, &name);
        // An engine with nothing to do and no signal is skipped: its neighbour hook wakes it
        // again (`POWERED`), and a menu still sees its saved state.
        if IDLE.get().contains(&pos)
            && !powered
            && !gui::menu::open_at(pos)
            && nbt_can_idle(&event.entity.nbt)
        {
            // A `/data merge block` trims the item list and, unlike a load, does not mark it
            // short: pad the five container slots before skipping the tick again.
            gui::menu::padded(host, event, 5);
            return;
        }
        IDLE.get_mut().remove(&pos);
        if is_frozen(pos) {
            // Held still, it still tells its menu what it holds.
            let held = load_engine(&event.entity.nbt, simulation);
            let tanks = (kind == "iron").then(|| IronTanks::load(host, pos));
            let nbt = &mut event.entity.nbt;
            let owner = util::text(nbt, "Owner").unwrap_or_default();
            let mut data = Vec::with_capacity(64);
            menu_data_for(host, pos, kind, &held, &owner, tanks.as_ref(), &mut data);
            event.entity.data = data;
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }
        let time = level.game_time(host).unwrap_or(0);
        let mut engine = load_engine(&event.entity.nbt, simulation);
        let first = engine.stats.ticks == 0;
        // `rotateIfInvalid` runs once after a neighbour change, not every tick. A wrench turn
        // (`Manual`) keeps its direction.
        let rotate = ROTATE.get_mut().remove(&key);
        let manual = util::byte(&event.entity.nbt, "Manual") != 0;
        if rotate && !manual
            && let Some(found) = rotate_if_invalid(host, level, pos, kind, facing)
            && host.set_block_property(pos, "facing", util::SIDES[found])
        {
            facing = found;
            POWERED.get_mut().remove(&key);
        }
        let mut fuel = std::mem::take(&mut event.entity.items);
        let (was_pumping, was_part, was_stage) = (engine.pumping, engine.part, engine.stage);
        let biome = level.biome_at(host, pos)
            .and_then(|id| level.biome_properties(host, &id))
            .map_or(1.0, |properties| properties.temperature);
        let mut taken = false;
        let mut iron = None;
        let mut exploded = false;
        {
            match simulation {
                Kind::Redstone | Kind::Creative => {
                    let mut supply = engine::NoSupply;
                    let mut target = GameReceiver::new(host, level, pos, kind, facing);
                    engine.tick(powered, time, biome, &mut supply, &mut target);
                }
                Kind::Stirling => {
                    let stack = fuel.first().and_then(Option::as_ref);
                    let burn = stack.and_then(|stack| host.item_burn_time(stack.item())).unwrap_or(0);
                    let lava = stack.is_some_and(|stack| stack.item().id(&*host) == "minecraft:lava_bucket");
                    let mut supply = Supply { fuel: &mut fuel, burn, taken: false, lava };
                    let mut target = GameReceiver::new(host, level, pos, kind, facing);
                    engine.tick(powered, time, biome, &mut supply, &mut target);
                    taken = supply.taken;
                }
                Kind::Combustion => {
                    let mut tanks = IronTanks::load(host, pos);
                    tanks.solid_coolant = util::byte(&event.entity.nbt, "SolidCoolant") != 0
                        || SOLID.get().contains(&key);
                    let mut target = GameReceiver::new(host, level, pos, kind, facing);
                    engine.tick(powered, time, biome, &mut tanks, &mut target);
                    exploded = engine.exploded;
                    iron = Some(tanks);
                }
                Kind::Fe => {
                    engine.upgrade_mj = fuel
                        .iter()
                        .skip(1)
                        .take(4)
                        .flatten()
                        .map(|stack| {
                            if Some(stack.item()) == dynamo_block::IRON_GEAR.get().copied() {
                                2 * MICRO
                            } else if Some(stack.item()) == dynamo_block::GOLD_GEAR.get().copied() {
                                3 * MICRO
                            } else {
                                0
                            }
                        })
                        .sum();
                    let mut supply = engine::NoSupply;
                    let mut target = GameReceiver::new(host, level, pos, kind, facing);
                    engine.tick(powered, time, biome, &mut supply, &mut target);
                }
            }
        }
        event.entity.items = fuel;
        if exploded {
            let [x, y, z] = pos.map(f64::from);
            // The host's blast rays charge a block's resistance on every 0.3-block step, not once
            // per block as vanilla does. An engine's own resistance 10 therefore eats a 4-power
            // blast before it leaves the engine cell and the explosion removes nothing (the
            // engine is removed by the following call anyway). Remove the engine first so the
            // BCCE 4-block explosion is the one players see and the acceptance can measure.
            let _ = level.remove_block(host, pos, false);
            let blast = level.explode(
                host,
                None,
                [x + 0.5, y + 0.5, z + 0.5],
                engine.explosion_range(),
                false,
                ExplosionInteraction::Block,
                ExplosionSettings {
                    calculator: Some(ExplosionCalculator {
                        explodes_blocks: true,
                        damages_entities: true,
                        knockback_multiplier: None,
                        immune_blocks: None,
                    }),
                    ..ExplosionSettings::default()
                },
            );
            if let Err(error) = blast {
                util::log(host, format_args!("engine pos={pos:?} explosion failed: {error:?}"));
            }
            util::log(host, format_args!("engine pos={pos:?} EXPLODED heat={:.1}", engine.heat));
            IDLE.get_mut().remove(&pos);
            POWERED.get_mut().remove(&key);
            return;
        }
        if let Some(tanks) = &iron {
            tanks.save(host, pos);
        }
        // The Stirling engine's fuel slot gave up one of what it held.
        if taken
            && let Some(slot) = event.entity.items.first_mut()
            && let Some(stack) = slot.take()
        {
            let remainder = host.item_crafting_remainder(&stack);
            let left = stack.shrink(1);
            *slot = left.or(remainder);
        }
        let nbt = &mut event.entity.nbt;
        let solid_left = iron.as_ref().is_some_and(|tanks| tanks.solid_coolant)
            && iron.as_ref().is_some_and(|tanks| tanks.coolant.as_ref().is_some_and(|(_, amount)| *amount > 0));
        util::put(nbt, "SolidCoolant", Tag::Byte(i8::from(solid_left)));
        if !solid_left {
            SOLID.get_mut().remove(&key);
        }
        save_engine(nbt, &engine, facing);
        if let Some(nbt_owner) = util::text(nbt, "Owner") {
            grant_progress(host, level, &nbt_owner, &mut engine);
        }
        let owner = util::text(nbt, "Owner").unwrap_or_default();
        let mut data = Vec::with_capacity(64);
        menu_data_for(host, pos, kind, &engine, &owner, iron.as_ref(), &mut data);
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
        if can_idle(&engine, powered) {
            IDLE.get_mut().insert(pos);
        } else {
            IDLE.get_mut().remove(&pos);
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
        {
            let anim = ANIMS.get_mut().entry(event.pos).or_default();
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
    }

    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let nbt = &event.entity.nbt;
        let (facing, stage) = (util::int(nbt, "Facing").clamp(0, 5) as usize, stage_of(nbt));
        let kind = TYPES[util::int(nbt, "Type").clamp(0, 4) as usize].0;
        let (phase, previous, pumping) = ANIMS.get().get(&event.pos).map_or(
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

    /// `quickMoveStack` for the three engine menus (`ContainerEngineIron_BC8` moves player stacks
    /// into its tanks; FE and Stirling only into their own slots).
    fn menu_quick_move(&self, host: &mut dyn ServerHost, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        if event.slot < event.container_slots {
            return Flow::Continue;
        }
        let kind = util::int(&event.entity.nbt, "Type");
        let pos = event.pos;
        let player = gui::menu::player_at(pos).and_then(|uuid| host.player(uuid));
        let creative = player.and_then(|player| player.is_creative(&*host)).unwrap_or(false);
        match kind {
            2 => {
                for index in 0..3 {
                    if let Some(moved) = tank_gui::into_tank(host, pos, index, event.stack, creative) {
                        apply_quick_move(host, event.stack, moved, player);
                        return Flow::Cancel;
                    }
                }
                Flow::Cancel
            }
            4 => {
                let gear = |stack: &ItemStack| {
                    Some(stack.item()) == dynamo_block::IRON_GEAR.get().copied()
                        || Some(stack.item()) == dynamo_block::GOLD_GEAR.get().copied()
                };
                if !gear(event.stack) {
                    return Flow::Cancel;
                }
                for slot in 1..5usize {
                    if event.entity.items.get(slot).map_or(true, |held| held.is_none()) {
                        let mut one = event.stack.clone();
                        one.set_count(1);
                        if event.entity.items.len() <= slot {
                            event.entity.items.resize(slot + 1, None);
                        }
                        event.entity.items[slot] = Some(one);
                        event.stack.set_count(event.stack.count() - 1);
                        return Flow::Cancel;
                    }
                }
                Flow::Cancel
            }
            1 => {
                let burn = host.item_burn_time(event.stack.item()).unwrap_or(0);
                if burn > 0 && event.entity.items.first().map_or(true, |held| held.is_none()) {
                    let stack = event.stack.clone();
                    if event.entity.items.is_empty() {
                        event.entity.items.resize(5, None);
                    }
                    event.entity.items[0] = Some(stack);
                    event.stack.set_count(0);
                }
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }
}

fn apply_quick_move(host: &mut dyn ServerHost, stack: &mut ItemStack, moved: tank_gui::Transfer, player: Option<PlayerRef>) {
    if let Some(extra) = moved.extra
        && let Some(player) = player
    {
        let _ = player.give_stack(host, extra);
    }
    match moved.carried {
        Some(left) => *stack = left,
        None => {
            let _ = stack.set_count(0);
        }
    }
}

/// The engine's block: how it is opened.
pub struct EngineBlock;

#[mod_api::horizon_part]
impl BlockPart for EngineBlock {
    /// `BlockEngineBase_BC8.neighborChanged`: remember the input and ask the engine to look for a
    /// receiver on its next tick. Capabilities are not available here.
    fn neighbor_changed(&self, level: &mut dyn LevelTicksHost, event: &mut NeighborChangedEvent) {
        let Some(engine) = ENGINE.get().copied() else { return };
        if event.state.block() != engine {
            return;
        }
        let name = event.dimension.key().id();
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        set_powered(name, pos, level.has_neighbor_signal(pos));
        ROTATE.get_mut().insert((name.to_owned(), pos));
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        (placed(&*host, level, event.click.pos).is_some_and(|(kind, _)| matches!(kind, "stone" | "iron" | "fe")))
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
        let level = host.player(event.click.player)?.level(host)?;
        let (kind, _) = placed(&*host, level, event.click.pos)?;
        if event.click.stack.is_some_and(|stack| crate::core::wrench::is_wrench(host, stack)) {
            if kind == "creative"
                && host.player(event.click.player).and_then(|player| player.is_secondary_use_active(&*host)) != Some(true)
            {
                let mut engine = load_engine(&host.block_entity(level, event.click.pos)?.data(&*host)?, Kind::Creative);
                engine.output_index = (engine.output_index + 1) % engine::CREATIVE_OUTPUTS.len();
                let mut data = Compound::new();
                util::put(&mut data, "CurrentOutputIndex", Tag::Int(engine.output_index as i32));
                let entity = host.block_entity(level, event.click.pos)?;
                let _ = entity.merge_data(host, data);
                gui::menu::reloaded(&*host, level, event.click.pos);
                IDLE.get_mut().remove(&event.click.pos);
                if let Some(player) = host.player(event.click.player) {
                    let line = Text::translate(
                        "chat.pipe.power.iron.mode",
                        vec![Text::literal((engine.creative_output() / MICRO).to_string())],
                    );
                    let _ = player.action_bar(host, line);
                }
                return Some(InteractionResult::SuccessServer);
            }
            return Some(InteractionResult::Pass);
        }
        // `TileEngineIron_BC8.onActivated`: a fluid container goes to the internal handler
        // (fuel, then coolant; an empty one drains residue) and claims the click whether it
        // moves anything. A solid coolant is no fluid container: it opens the menu, and only
        // the tank widgets and shift-clicks take it.
        if kind == "iron"
            && let Some(stack) = event.click.stack
            && (stack.item().id(&*host) == "minecraft:bucket"
                || stack.item().id(&*host).ends_with("_bucket")
                || items::contents(stack).is_some())
        {
            let Some(player) = host.player(event.click.player) else { return Some(InteractionResult::Pass) };
            let _ = tank_gui::interact(host, event.click.pos, stack, player);
            IDLE.get_mut().remove(&event.click.pos);
            return Some(InteractionResult::SuccessServer);
        }
        // Anything else in hand on a Stirling engine: its menu, as an empty hand's. A block item
        // held against it still places (the answer does not use the click up).
        matches!(kind, "stone" | "iron" | "fe").then_some(InteractionResult::TryWithEmptyHand).or(Some(InteractionResult::Pass))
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
    let facing = placement_facing(host, level, at, kind);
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
        ModContainer { slots: 5, inputs: vec![0], menu: Some(MENU.to_owned()), ..Default::default() },
    );
    // The combustion engine is the only type with tanks; the other four answer nothing.
    let _ = store::declare_if_ref(r, entity, block, is_iron_at, iron_spec());
    r.block_capability(&MJ, &block, |host, at, state, _| {
        let states = host.block_states();
        let facing = state
            .property(&states, "facing")
            .ok()
            .flatten()
            .and_then(util::direction)?;
        (at.side == Some(Direction::ALL[facing])).then(|| Box::new(EnginePort { at }) as Box<dyn MjHandler>)
    });
    r.block_capability(&ENERGY, &block, |host, at, state, _| {
        let states = host.block_states();
        let kind = state.property(&states, "type").ok().flatten()?;
        let facing = state.property(&states, "facing").ok().flatten().and_then(util::direction)?;
        (kind == "fe" && at.side != Some(Direction::ALL[facing]))
            .then(|| Box::new(FePort { at }) as Box<dyn EnergyHandler>)
    });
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
        let Some((kind, _)) = placed(&*host, self.at.level, self.at.pos) else { return 0 };
        let Some(kind) = simulation(kind) else { return 0 };
        let mut engine = Engine::new(kind);
        if kind == Kind::Creative {
            engine.output_index = host
                .block_entity(self.at.level, self.at.pos)
                .and_then(|entity| entity.data(host))
                .map_or(0, |data| util::int(&data, "CurrentOutputIndex").max(0) as usize)
                .min(engine::CREATIVE_OUTPUTS.len() - 1);
        }
        engine.max_power()
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: i64) -> i64 {
        0
    }

    fn can_insert(&self) -> bool {
        false
    }
}

/// The FE engine's input buffer (`TileEngineFE.FeStorage`): the sides except the output face take
/// FE, and the write is part of the caller's transaction.
struct FePort {
    at: BlockSide,
}

impl FePort {
    fn stored(&self, host: &mut dyn ServerHost) -> i32 {
        host.block_entity(self.at.level, self.at.pos)
            .and_then(|entity| entity.data(host))
            .map_or(0, |data| util::int(&data, "CurrentFE").clamp(0, 10_000))
    }
}

impl EnergyHandler for FePort {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.stored(host).max(0) as u32
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> u32 {
        10_000
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        if amount == 0 {
            return 0;
        }
        let _ = tx;
        let stored = self.stored(host);
        let accepted = i64::from(stored + amount.min(10_000) as i32).min(10_000) - i64::from(stored);
        let accepted = accepted.clamp(0, i64::from(amount)) as u32;
        if accepted == 0 {
            return 0;
        }
        let Some(entity) = host.block_entity(self.at.level, self.at.pos) else { return 0 };
        let mut data = Compound::new();
        util::put(&mut data, "CurrentFE", Tag::Int(stored + accepted as i32));
        if entity.merge_data(host, data).is_err() {
            return 0;
        }
        accepted
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: u32) -> u32 {
        0
    }
}
