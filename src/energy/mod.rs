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

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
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
    /// What it could take now (`IMjReceiver.getPowerRequested`): a pipe's answer depends on its
    /// network's demand, which `capacity - amount` cannot say. Defaults to the free room.
    fn requested(&self, host: &mut dyn ServerHost) -> i64 {
        (self.capacity(host) - self.amount(host)).max(0)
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

static ENGINE_ITEM_KINDS: LazyLock<Mutex<Vec<(ItemKey, &'static str)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// The engine block's key, from registration.
static ENGINE: OnceLock<BlockKey> = OnceLock::new();

/// Whether `block` is the engine block. The block's `type` says which engine it is; only the
/// Stirling engine answers an `ITEMS` handler (`BCEnergy.registerCapabilities`).
pub fn is_engine_block(block: BlockKey) -> bool {
    ENGINE.get().is_some_and(|engine| *engine == block)
}

/// Engines a push passes through before it reaches what it is for (`getMaxChainLength`).
fn chain_length(kind: &'static str) -> usize {
    simulation(kind).map_or(2, |kind| Engine::new(kind).max_chain_length())
}

/// The engine `type` an item places, if it is one.
pub fn type_of_item(item: ItemKey) -> Option<&'static str> {
    ENGINE_ITEM_KINDS.lock().unwrap().iter().find(|(known, _)| *known == item).map(|(_, kind)| *kind)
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
    /// An `IMjRedstoneReceiver` pipe (wooden, diamond wooden, emzuli or obsidian): it takes its
    /// power at the piston's midpoint.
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
    /// The endpoint was resolved by an earlier tick and can be pushed to without walking the
    /// chain again; `found` says whether a capability answered then.
    cached: bool,
    found: bool,
    takes_hint: bool,
    /// `find` ran for this tick.
    resolved: bool,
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
                return Self { host, mj: None, fe: None, room: 0, pulsed: false, cached: false, found: false, takes_hint: false, resolved: false, at, level, facing };
            }
            at = offset(at, facing);
        }
        let pulsed = Ahead::at(&*host, level, at) == Some(Ahead::WoodenPipe);
        Self { host, mj: None, fe: None, room: 0, pulsed, cached: false, found: false, takes_hint: false, resolved: false, at, level, facing }
    }

    /// The same push target as an earlier tick resolved, without walking the chain again.
    fn cached(host: &'a mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &'static str, facing: usize, cache: Option<Target>) -> Self {
        match cache {
            Some(target) if target.facing == facing && target.found => Self {
                host,
                level,
                at: target.at,
                facing,
                mj: None,
                fe: None,
                room: 0,
                pulsed: target.pulsed,
                cached: true,
                found: target.found,
                takes_hint: target.takes,
                resolved: false,
            },
            _ => Self::new(host, level, pos, kind, facing),
        }
    }

    fn remember(&self) -> Target {
        Target {
            facing: self.facing,
            at: self.at,
            pulsed: self.pulsed,
            found: if self.resolved { self.mj.is_some() || self.fe.is_some() } else { self.found },
            takes: self.takes_hint,
        }
    }

    /// Whether the block takes power, and how much one push gets in (`getPortToPower`).
    fn find(&mut self) -> bool {
        self.resolved = true;
        // The target is asked through the face of its own that touches the engine.
        let side = Some(Direction::ALL[self.facing ^ 1]);
        let (level, at) = (self.level, self.at);
        if let Some(handler) = level.capability(self.host, &MJ, at, side) {
            // How full it is is only asked when a stroke would start (`accepts`): a running
            // engine's push asks the receiver inside its own transaction, so it must not pay
            // two reads a tick just to know a room it does not clamp with.
            self.room = i64::MAX;
            self.takes_hint = true;
            self.mj = Some(handler);
            return true;
        }
        if let Some(handler) = level.capability(self.host, &ENERGY, at, side) {
            self.room = i64::from(u32::MAX) * crate::mj::micro_per_fe();
            self.takes_hint = true;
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
            (None, Some(_)) => true,
            (None, None) => false,
        }
    }

    /// `getPowerToExtract(false) > 0`: a full store is no receiver, so a stroke must not start.
    /// A power pipe asks its network (its `requested`), not its free room: a pipe with no demand
    /// must not make an engine burn fuel on strokes that can take nothing.
    fn has_room(&mut self) -> bool {
        if let Some(handler) = &self.mj {
            return handler.requested(self.host) > 0;
        }
        if let Some(handler) = &self.fe {
            return handler.capacity(self.host) > handler.amount(self.host);
        }
        false
    }
}

impl Receiver for GameReceiver<'_> {
    fn accepts(&mut self) -> bool {
        // A cached target says whether the block behind it takes power at all; a full MJ store
        // still has to be asked, as `getPowerToExtract(false)` does, but the chain in front is
        // not walked again.
        if self.cached && !self.found {
            return false;
        }
        if !self.resolved && !self.find() {
            return false;
        }
        self.takes() && self.has_room()
    }

    fn insert(&mut self, offered: i64, execute: bool) -> i64 {
        // Asked of the world the first time the engine has something to push.
        if self.mj.is_none() && self.fe.is_none() {
            if !self.find() {
                return 0;
            }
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
                let amount = (accepted / crate::mj::micro_per_fe()) as u32;
                i64::from(host.transaction(|host, tx| Ok::<u32, ()>(handler.insert(host, tx, amount))).unwrap_or(0))
                    * crate::mj::micro_per_fe()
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
struct Supply {
    item: Option<ItemStack>,
    burn: i32,
    taken: bool,
    lava: bool,
}

impl engine::Supply for Supply {
    fn fuel_item(&mut self, take: bool) -> i32 {
        if take && self.burn > 0 && self.item.is_some() {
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
#[derive(Clone, Default, PartialEq)]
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

/// A test command's tank write (`bc engine_tank`): one tank to `fluid` and `amount`, or empty for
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
        let name = host.dimension().to_owned();
        wake(&name, pos, false);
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
    engine.stirling_explodes = crate::config::get().stirling_explodes;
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
    /// The server's phase when `snapshot` last changed, and the animation clock then; the piston
    /// is drawn from these at each frame, so the client needs no block entity tick per engine.
    base: f32,
    base_time: f64,
    speed: f64,
    pumping: bool,
    seen: Option<Snapshot>,
}

#[derive(Clone, Copy, PartialEq)]
struct Snapshot {
    progress: f32,
    part: i32,
    pumping: bool,
    speed: f32,
}

/// Ticks between two writes of an engine's state to its block entity
/// (`TileEngineBase_BC8.markPersistentStateIfNeeded`).
const WRITE_EVERY: u32 = 20;

/// The engine's saved fields, as the block entity holds them. Comparing the values a read gives
/// with the ones the table last wrote is how an outside write (`/data merge`, a paste) is
/// noticed at the engine's next tick; the items are read where they are used.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    heat: u64,
    power: i64,
    progress: u32,
    part: i32,
    pumping: i8,
    output: i64,
    burn: i32,
    total: i32,
    esum: i64,
    penalty: i32,
    was_powered: i8,
    paid: u64,
    active_power: i64,
    active_heat: i64,
    residue: u64,
    blocked: i8,
    index: i32,
    fe: i32,
    free: i8,
    ticks: i64,
    generated: i64,
    pushed: i64,
    strokes: i64,
    manual: i8,
    owner: u64,
    solid: i8,
}

impl Seen {
    fn of(nbt: &Compound) -> Self {
        Self {
            heat: util::double(nbt, "Heat").unwrap_or(engine::MIN_HEAT).to_bits(),
            power: util::long(nbt, "Power"),
            progress: util::float(nbt, "Progress").to_bits(),
            part: util::int(nbt, "Part"),
            pumping: util::byte(nbt, "Pumping"),
            output: util::long(nbt, "Output"),
            burn: util::int(nbt, "Burn"),
            total: util::int(nbt, "Total"),
            esum: util::long(nbt, "Esum"),
            penalty: util::int(nbt, "Penalty"),
            was_powered: util::byte(nbt, "WasPowered"),
            paid: util::double(nbt, "BurnTime").unwrap_or(0.0).to_bits(),
            active_power: util::long(nbt, "ActivePower"),
            active_heat: util::long(nbt, "ActiveHeat"),
            residue: util::double(nbt, "Residue").unwrap_or(0.0).to_bits(),
            blocked: util::byte(nbt, "ResidueBlocked"),
            index: util::int(nbt, "CurrentOutputIndex"),
            fe: util::int(nbt, "CurrentFE"),
            free: util::byte(nbt, "FreePowerGiven"),
            ticks: util::long(nbt, "Ticks"),
            generated: util::long(nbt, "Gen"),
            pushed: util::long(nbt, "Pushed"),
            strokes: util::long(nbt, "Strokes"),
            manual: util::byte(nbt, "Manual"),
            owner: util::text_hash(nbt, "Owner"),
            solid: util::byte(nbt, "SolidCoolant"),
        }
    }

    fn of_entry(entry: &Entry) -> Self {
        let engine = &entry.engine;
        Self {
            heat: engine.heat.to_bits(),
            power: engine.power,
            progress: engine.progress.to_bits(),
            part: i32::from(engine.part),
            pumping: i8::from(engine.pumping),
            output: engine.output,
            burn: engine.burn_time,
            total: engine.total_burn_time,
            esum: engine.esum,
            penalty: engine.penalty_cooling,
            was_powered: i8::from(engine.was_powered),
            paid: engine.paid_ticks.to_bits(),
            active_power: engine.active_power,
            active_heat: engine.active_heat,
            residue: engine.residue_mb.to_bits(),
            blocked: i8::from(engine.residue_blocked),
            index: engine.output_index as i32,
            fe: engine.current_fe,
            free: i8::from(engine.free_power_given),
            ticks: engine.stats.ticks as i64,
            generated: engine.stats.generated,
            pushed: engine.stats.pushed,
            strokes: engine.stats.strokes as i64,
            manual: i8::from(entry.manual),
            owner: crate::util::text_hash_of(&entry.owner),
            solid: i8::from(entry.solid_coolant),
        }
    }
}

/// Where the engine's push goes and what it met there, kept from one tick to the next so the
/// chain of engines in front is not walked again.
#[derive(Clone, Copy, PartialEq)]
struct Target {
    facing: usize,
    at: Pos,
    pulsed: bool,
    found: bool,
    takes: bool,
}

/// One engine, kept by the level that holds it. This is the truth the simulation reads; the
/// block entity is its saved copy, written when something changed and the engine rests.
struct Entry {
    engine: Engine,
    facing: usize,
    powered: bool,
    manual: bool,
    owner: String,
    solid_coolant: bool,
    /// `TileEngineIron_BC8.getBiomeTempScalar`'s input, read once when the engine loads.
    biome: f32,
    seen: Seen,
    target: Option<Target>,
    /// The block entity changed outside the table: read it before the next tick.
    reload: bool,
    /// A neighbour changed: `rotateIfInvalid` runs at the next tick.
    rotate: bool,
    dirty: bool,
    since_write: u32,
    /// Nothing has ticked it yet: its client wants a sync.
    first: bool,
    /// Its five container slots are in the item list again (a `/data merge` trims them).
    slots_padded: bool,
}

/// One dimension's engines. `active` is the set that advances this tick; an engine that can rest
/// leaves it, and only an event puts it back.
#[derive(Default)]
struct Level {
    engines: BTreeMap<Pos, Entry>,
    active: BTreeSet<Pos>,
    /// Blocks that became an engine since the last tick (a `/setblock` need not have run the
    /// block entity's load hook): read into the table by the next level tick.
    pending_load: BTreeSet<Pos>,
    /// Neighbour changes told while no tick could read a capability.
    pending_power: BTreeMap<Pos, bool>,
    pending_rotate: BTreeSet<Pos>,
    pending_solid: BTreeSet<Pos>,
    /// Engines broken while `tick` or `save_level` had the table out: putting the table back
    /// must not bring them back with it.
    removed: BTreeSet<Pos>,
}

impl Level {
    /// Puts back the table a tick took out; `self` is what the hooks told meanwhile.
    fn put_back(&mut self, mut taken: Level) {
        for pos in std::mem::take(&mut self.removed) {
            taken.engines.remove(&pos);
            taken.active.remove(&pos);
        }
        // An engine loaded meanwhile is newer than the one the table had there.
        taken.engines.append(&mut self.engines);
        self.engines = taken.engines;
        self.active.append(&mut taken.active);
        self.pending_load.append(&mut taken.pending_load);
        self.pending_solid.append(&mut taken.pending_solid);
        self.pending_rotate.append(&mut taken.pending_rotate);
        taken.pending_power.append(&mut self.pending_power);
        self.pending_power = taken.pending_power;
    }
}

static ENGINES: LazyLock<Mutex<BTreeMap<String, Level>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Engines a test holds still, to read one value at a time (`bc freeze`).
static FROZEN: LazyLock<Mutex<BTreeMap<String, BTreeSet<Pos>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static ANIMS: LazyLock<Mutex<BTreeMap<Pos, Anim>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Engines whose block entity the server is sending to clients: `/data merge block` and the
/// other saved-data writers mark them updated, and `block_entity_update_tag` is the only hook
/// that sees it (it is told the position, not the level). The next tick adopts the block
/// entity's new values in every level that holds an engine there; the game time says when the
/// mark was made, so it is kept for one server tick and then dropped.
static OUTSIDE: LazyLock<Mutex<BTreeMap<Pos, i64>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// The game time of the last level tick: `block_entity_update_tag` has no level to ask.
static LAST_TIME: AtomicI64 = AtomicI64::new(0);
/// The engine fields each table write last put in its block entity: an update tag whose values
/// are still these is our own write coming back, not an outside `/data merge`.
static WRITTEN: LazyLock<Mutex<BTreeMap<Pos, Seen>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Inside a write of the table's own: the block entity's `setChanged` notice is ours, not a
/// player's menu edit.
static WRITING: AtomicBool = AtomicBool::new(false);
/// The items the game's cooking-fuel component counts as fuel (`isValidFuel`:
/// `getBurnTime(RecipeType.SMELTING) > 0`). `can_place_item` has no host to ask, so the set is
/// collected when the server's data tables load and after every `/reload` (`tags_updated`):
/// item component definitions and data packs are in place by then.
static FUEL_ITEMS: LazyLock<Mutex<HashSet<ItemKey>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn is_frozen(dimension: &str, pos: Pos) -> bool {
    FROZEN.lock().unwrap().get(dimension).is_some_and(|held| held.contains(&pos))
}

/// Whether `item` is a Stirling-engine fuel: its cooking-fuel burn time is positive.
pub fn is_fuel(item: ItemKey) -> bool {
    FUEL_ITEMS.lock().unwrap().contains(&item)
}

/// `Hooks::tags_updated`: the data tables are built (first open and every `/reload`), so the
/// fuel items are read again from the item registry and its data-pack components. Both sides
/// keep the set: a player's menu can ask `can_place_item` on either.
pub fn tags_updated(host: HostSide<'_>, _event: &mut TagsUpdatedEvent) {
    let host: &dyn Host = match host {
        HostSide::Server(host) => host,
        HostSide::Client(host) => host,
    };
    let mut fuels = HashSet::new();
    for item in host.item_keys() {
        if host.item_burn_time(item).is_some_and(|ticks| ticks > 0) {
            fuels.insert(item);
        }
    }
    *FUEL_ITEMS.lock().unwrap() = fuels;
}

pub fn set_frozen(dimension: &str, pos: Pos, frozen: bool) {
    let mut held = FROZEN.lock().unwrap();
    if frozen {
        held.entry(dimension.to_owned()).or_default().insert(pos);
    } else if let Some(positions) = held.get_mut(dimension) {
        positions.remove(&pos);
    }
}

/// A new level came up on the client: its piston animations are not the last level's.
pub fn client_reset() {
    ANIMS.lock().unwrap().clear();
}

/// The server stopped: no engine of any level is remembered.
pub fn server_reset() {
    ENGINES.lock().unwrap().clear();
    FROZEN.lock().unwrap().clear();
    ANIMS.lock().unwrap().clear();
    OUTSIDE.lock().unwrap().clear();
    WRITTEN.lock().unwrap().clear();
    dynamo_block::reset();
}

/// A chunk left the level: its engines are not ticking any more, and the chunk was saved before
/// it unloaded. Their table rows go with it.
pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    let mut all = ENGINES.lock().unwrap();
    let Some(state) = all.get_mut(name) else { return };
    state.engines.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    state.active.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    state.pending_load.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    state.pending_power.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    state.pending_rotate.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    state.pending_solid.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    WRITTEN.lock().unwrap().retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
}

/// A level went away: drop its table. `server_stopping` has already written the engines before
/// the server's final save; a level that unloads while the server keeps running (or a crash)
/// keeps only the last 20-tick writeback, so its chunks can be at most 20 ticks old.
pub fn level_gone(name: &str) {
    ENGINES.lock().unwrap().remove(name);
    FROZEN.lock().unwrap().remove(name);
}

/// Writes every engine with something to say into its block entity. Not a `level_save` hook:
/// the host fires that after the level's chunks are already queued for writing, so a write here
/// would never reach that save. Chunks written on their own (autosave, unload when a player
/// walks away) hold the block entity as of the last 20-tick writeback, at most 20 ticks old.
pub fn save_level(host: &mut dyn ServerHost, name: &str) {
    let Some(level) = host.level(name) else { return };
    let Some(mut state) = ENGINES.lock().unwrap().remove(name) else { return };
    state.removed.clear();
    for (pos, entry) in state.engines.iter_mut() {
        if entry.dirty {
            let _ = write_entry(host, level, *pos, entry);
        }
    }
    ENGINES.lock().unwrap().entry(name.to_owned()).or_default().put_back(state);
}

/// `Hooks::server_stopping`: the server is about to stop and its final save has not run yet, so
/// every level's engines write their block entities here. This (and the 20-tick writeback) is
/// what makes the engine state durable; there is no effective per-level save hook.
pub fn save_all(host: &mut dyn ServerHost) {
    let names: Vec<String> = ENGINES.lock().unwrap().keys().cloned().collect();
    for name in names {
        save_level(host, &name);
    }
}

/// Puts an engine back in the active set, and asks the next tick to read the block entity first
/// when an event outside the table touched it.
pub fn wake(name: &str, pos: Pos, reload: bool) {
    let mut all = ENGINES.lock().unwrap();
    let level = all.entry(name.to_owned()).or_default();
    level.active.insert(pos);
    if reload && let Some(entry) = level.engines.get_mut(&pos) {
        entry.reload = true;
    }
}

/// `Hooks::block_changed` for engines: a block that became one is read into the table at the
/// next tick; one that stopped being one leaves it.
pub fn block_changed(name: &str, pos: Pos, old: BlockState, new: BlockState) {
    if WRITING.load(Ordering::Relaxed) {
        return;
    }
    let Some(engine) = ENGINE.get().copied() else { return };
    let (was, is) = (old.block() == engine, new.block() == engine);
    if was == is {
        // `BlockDataAccessor.setData` (`/data merge block`, `/data modify block`) re-sets the
        // block state and marks the block entity changed; the state may be the same but the
        // entity's saved data is not. Ask the next tick to adopt it.
        if is {
            let mut all = ENGINES.lock().unwrap();
            let state = all.entry(name.to_owned()).or_default();
            match state.engines.get_mut(&pos) {
                Some(entry) => entry.reload = true,
                None => {
                    state.pending_load.insert(pos);
                }
            }
            state.active.insert(pos);
        }
        return;
    }
    let mut all = ENGINES.lock().unwrap();
    let state = all.entry(name.to_owned()).or_default();
    if is {
        state.pending_load.insert(pos);
        state.active.insert(pos);
    } else {
        state.engines.remove(&pos);
        state.removed.insert(pos);
        state.active.remove(&pos);
        state.pending_load.remove(&pos);
        state.pending_power.remove(&pos);
        state.pending_rotate.remove(&pos);
        state.pending_solid.remove(&pos);
    }
}

/// `TileEngineIron_BC8.getBiomeTempScalar`'s input for the engine's biome.
fn biome_temperature(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> f32 {
    level
        .biome_at(host, pos)
        .and_then(|id| level.biome_properties(host, &id))
        .map_or(1.0, |properties| properties.temperature)
}

/// A wrench (or a command) turned the shell: the table takes the state's new facing, aims
/// nowhere and is marked manual, so the next tick does not turn a player's choice back.
pub fn rotated(host: &dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(name) = level.dimension().id(host) else { return };
    let Some((_, facing)) = placed(host, level, pos) else { return };
    let mut all = ENGINES.lock().unwrap();
    let state = all.entry(name).or_default();
    if let Some(entry) = state.engines.get_mut(&pos) {
        entry.facing = facing;
        entry.manual = true;
        entry.target = None;
        entry.rotate = false;
        entry.dirty = true;
    }
    state.active.insert(pos);
}

/// The engine `type` a `Kind` is, as the block's property spells it.
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Redstone => "wood",
        Kind::Stirling => "stone",
        Kind::Combustion => "iron",
        Kind::Creative => "creative",
        Kind::Fe => "fe",
    }
}

/// The five container slots exist again after a load or a `/data merge` trimmed the item list:
/// writing the last slot (empty) grows it to the container's size. Nothing else writes items.
fn ensure_slots(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    // Growing the list is the table's own bookkeeping, not a player's menu edit: its
    // `setChanged` notice must not ask for another adoption next tick.
    let previous = WRITING.swap(true, Ordering::Relaxed);
    let padded = ensure_slots_inner(host, level, pos);
    WRITING.store(previous, Ordering::Relaxed);
    padded
}

/// [`ensure_slots`] for the engines that have a menu; the redstone and the creative engine have
/// no slot to ask for, and they are written on every stroke.
fn pad_slots(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: Kind) -> bool {
    matches!(kind, Kind::Redstone | Kind::Creative) || ensure_slots(host, level, pos)
}

fn ensure_slots_inner(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    let Some(entity) = host.block_entity(level, pos) else { return false };
    // `set_item_slot` treats "slot missing" and "slot empty" alike (both are `None`), so writing
    // an empty stack to a short list is a no-change and does not grow it. A slot with an item
    // proves the list is already five long; otherwise a filler is written and cleared in one
    // transaction, which grows a short list and leaves an already-long one as it was.
    if matches!(entity.item_slot(&*host, 4), Ok(Some(_))) {
        return true;
    }
    let Some(filler) = Identifier::parse("minecraft:stone").ok().and_then(|id| host.item_key(&id)) else { return false };
    host.transaction(|host, tx| {
        let set = entity.set_item_slot(host, tx, 4, ItemStack::new(filler, 1));
        let grew = entity.item_slot(&*host, 4).ok().flatten().is_some();
        let clear = entity.set_item_slot(host, tx, 4, None);
        Ok::<bool, ()>(set.is_ok() && grew && clear.is_ok())
    })
    .unwrap_or(false)
}

/// Reads an engine from its block and block entity into a table entry, as a load or the first
/// event after a placement does.
fn load_entry(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Entry> {
    let (kind, facing) = placed(&*host, level, pos)?;
    let kind = simulation(kind)?;
    let entity = host.block_entity(level, pos)?;
    let nbt = entity.data(&*host)?;
    let engine = load_engine(&nbt, kind);
    Some(Entry {
        first: engine.stats.ticks == 0,
        engine,
        facing,
        powered: level.has_neighbor_signal(&*host, pos),
        manual: util::byte(&nbt, "Manual") != 0,
        owner: util::text(&nbt, "Owner").unwrap_or_default(),
        solid_coolant: util::byte(&nbt, "SolidCoolant") != 0,
        biome: biome_temperature(&*host, level, pos),
        seen: Seen::of(&nbt),
        target: None,
        reload: false,
        rotate: false,
        dirty: false,
        since_write: 0,
        slots_padded: false,
    })
}

/// Writes the table's state into the block entity, once. The host's notice for this write is
/// ours, so the menu handler does not wake an engine that is going to rest.
fn write_entry(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entry: &mut Entry) -> bool {
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let mut data = Compound::new();
    save_engine(&mut data, &entry.engine, entry.facing);
    util::put(&mut data, "Type", Tag::Int(type_index(kind_name(entry.engine.kind))));
    util::put(&mut data, "Manual", Tag::Byte(i8::from(entry.manual)));
    util::put(&mut data, "SolidCoolant", Tag::Byte(i8::from(entry.solid_coolant)));
    if !entry.owner.is_empty() {
        util::put(&mut data, "Owner", Tag::String(entry.owner.as_str().into()));
    }
    WRITING.store(true, Ordering::Relaxed);
    let written = entity.merge_data(host, data);
    WRITING.store(false, Ordering::Relaxed);
    if written.is_ok() {
        entry.seen = Seen::of_entry(entry);
        WRITTEN.lock().unwrap().insert(pos, entry.seen);
        entry.dirty = false;
        entry.since_write = 0;
        // `merge_data` reloads the block entity from the merged NBT, which keeps an item list
        // only up to its last occupied slot: pad the five container slots again, as a vanilla
        // `Container` reads them. Doing it here leaves no tick in which `container`/a menu sees
        // a trimmed list.
        entry.slots_padded = pad_slots(host, level, pos, entry.engine.kind);
        true
    } else {
        false
    }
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
        let name = host.dimension().to_owned();
        {
            let mut all = ENGINES.lock().unwrap();
            let level = all.entry(name.clone()).or_default();
            level.pending_solid.insert(pos);
            level.active.insert(pos);
        }
    }
    moved.is_ok()
}

/// The engine advancements BCCE unlocks from the block entity's own tick.
fn grant_progress(host: &mut dyn ServerHost, owner: &str, engine: &mut Engine, time: i64) {
    match engine.kind {
        Kind::Redstone => {
            if time.rem_euclid(16) == 0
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
            if engine.cooled_alternative_risen {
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

/// What one engine's tick did.
enum Outcome {
    Active,
    Idle,
    Gone,
}

/// `Hooks::level_tick_post` for engines. One lock takes the level's table out; the active set is
/// advanced one engine at a time (each is a plain `Engine::tick`, with the block entity read once
/// for an outside write and written only when something changed), and an engine that can rest
/// leaves the set. An idle level costs one lock and one empty-map check.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let Some(mut state) = ENGINES.lock().unwrap().remove(name) else { return };
    state.removed.clear();
    // Read the two small tables once for the whole level, not once for each engine: an empty
    // freeze set or no open menu must not cost a lock a tick per engine.
    let frozen = FROZEN.lock().unwrap().get(name).cloned().unwrap_or_default();
    let watched_positions = gui::menu::open_positions();
    let time = level.game_time(host).unwrap_or(0);
    LAST_TIME.store(time, Ordering::Relaxed);
    let outside: BTreeSet<Pos> = {
        let mut marks = OUTSIDE.lock().unwrap();
        // One server tick's worth: the marks a level did not see are for another level, and the
        // ones older than the last tick have been handled everywhere they had an engine.
        marks.retain(|_, at| *at >= time - 1);
        marks.keys().copied().collect()
    };
    // `/data merge` and the like reach `block_entity_update_tag` without a level, so the
    // position alone says "something outside changed". Wake the engine it names; a sleeping
    // engine wakes, adopts and rests again, which also restores its five menu slots after the
    // merge trimmed the item list.
    for pos in &outside {
        if state.engines.contains_key(pos) {
            state.active.insert(*pos);
        }
    }
    // Neighbour notifications came without a host that could read a capability; apply them now.
    for pos in std::mem::take(&mut state.pending_load) {
        if state.engines.contains_key(&pos) {
            continue;
        }
        if let Some(entry) = load_entry(host, level, pos) {
            state.engines.insert(pos, entry);
            state.active.insert(pos);
        }
    }
    for (pos, powered) in std::mem::take(&mut state.pending_power) {
        match state.engines.get_mut(&pos) {
            Some(entry) => {
                entry.powered = powered;
                // A placed or broken neighbour may be the engine's new push target.
                entry.target = None;
                // A `/data merge` that set `Manual` or a tank may not have reached the update
                // tag yet; a neighbour change is the moment the block entity's answer matters.
                entry.reload = true;
            }
            None => {
                if let Some(mut entry) = load_entry(host, level, pos) {
                    entry.powered = powered;
                    state.engines.insert(pos, entry);
                }
            }
        }
        state.active.insert(pos);
    }
    for pos in std::mem::take(&mut state.pending_rotate) {
        if let Some(entry) = state.engines.get_mut(&pos) {
            entry.rotate = true;
            entry.reload = true;
        }
        state.active.insert(pos);
    }
    for pos in std::mem::take(&mut state.pending_solid) {
        if let Some(entry) = state.engines.get_mut(&pos) {
            entry.solid_coolant = true;
            entry.dirty = true;
        }
        state.active.insert(pos);
    }
    let mut gone = Vec::new();
    let mut next_active = BTreeSet::new();
    while let Some(pos) = state.active.pop_first() {
        let mut entry = match state.engines.remove(&pos) {
            Some(entry) => entry,
            None => match load_entry(host, level, pos) {
                Some(entry) => entry,
                None => continue,
            },
        };
        match tick_engine(host, level, pos, &mut entry, &frozen, &outside, time) {
            Outcome::Active => {
                state.engines.insert(pos, entry);
                next_active.insert(pos);
            }
            Outcome::Idle => {
                state.engines.insert(pos, entry);
            }
            Outcome::Gone => gone.push(pos),
        }
    }
    state.active = next_active;
    for pos in &gone {
        state.engines.remove(pos);
    }
    // A menu still sees its engine every tick, resting or not (`ContainerEngineIron_BC8`).
    let watched: Vec<Pos> = state.engines.iter().filter(|(pos, _)| watched_positions.contains(*pos)).map(|(pos, _)| *pos).collect();
    for pos in watched {
        if let Some(entry) = state.engines.get(&pos) {
            send_menu(host, level, pos, entry);
        }
    }
    ENGINES.lock().unwrap().entry(name.to_owned()).or_default().put_back(state);
}

/// The menu's data slots for one engine, as the tank's `set_data_slots` writes them.
fn send_menu(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entry: &Entry) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let mut data = Vec::with_capacity(64);
    menu_data_for(host, pos, kind_name(entry.engine.kind), &entry.engine, &entry.owner, None, &mut data);
    let _ = entity.set_data_slots(host, data);
}

/// What a reader (`bc engine`, another machine asking an engine's capability) sees. A resting
/// engine is read from its block entity, which outside writes may have changed; an active one is
/// the table's, which the tick keeps current.
pub struct View {
    pub engine: Engine,
    pub facing: usize,
    pub manual: bool,
    pub owner: String,
    pub biome: f32,
    pub powered: bool,
}

impl View {
    fn of(entry: &Entry) -> Self {
        Self {
            engine: entry.engine.clone(),
            facing: entry.facing,
            manual: entry.manual,
            owner: entry.owner.clone(),
            biome: entry.biome,
            powered: entry.powered,
        }
    }
}

pub fn view(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) -> Option<View> {
    let (active, reload) = {
        let all = ENGINES.lock().unwrap();
        let Some(state) = all.get(name) else { return view_resting(host, level, name, pos) };
        (state.active.contains(&pos), state.engines.get(&pos).is_some_and(|entry| entry.reload))
    };
    if !active {
        return view_resting(host, level, name, pos);
    }
    if !reload {
        let all = ENGINES.lock().unwrap();
        return all.get(name)?.engines.get(&pos).map(View::of);
    }
    // A `/data merge` or a menu write since the last tick: take the entry out and adopt the block
    // entity now, so a debug read sees it as the next tick would.
    let mut entry = {
        let mut all = ENGINES.lock().unwrap();
        all.get_mut(name)?.engines.remove(&pos)?
    };
    let adopted = adopt(host, level, pos, &mut entry);
    let view = adopted.then(|| View::of(&entry));
    ENGINES.lock().unwrap().entry(name.to_owned()).or_default().engines.insert(pos, entry);
    view
}

/// A resting engine is read from its block entity, as the table has nothing new to say.
fn view_resting(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) -> Option<View> {
    let nbt = host.block_entity(level, pos)?.data(&*host)?;
    let (kind, facing) = placed(&*host, level, pos)?;
    let engine = load_engine(&nbt, simulation(kind)?);
    let manual = util::byte(&nbt, "Manual") != 0;
    let owner = util::text(&nbt, "Owner").unwrap_or_default();
    let solid = util::byte(&nbt, "SolidCoolant") != 0;
    if let Some(entry) = ENGINES.lock().unwrap().get_mut(name).and_then(|state| state.engines.get_mut(&pos)) {
        entry.engine = engine.clone();
        entry.facing = facing;
        entry.manual = manual;
        entry.owner = owner.clone();
        entry.solid_coolant = solid;
        entry.seen = Seen::of(&nbt);
        WRITTEN.lock().unwrap().insert(pos, entry.seen);
    }
    Some(View { engine, facing, manual, owner, biome: biome_temperature(&*host, level, pos), powered: level.has_neighbor_signal(&*host, pos) })
}

/// The block entity wins over the table: a load event, a `/data merge`, a paste or a menu write.
/// Field by field, and only the fields such a write changed (`adopt_nbt`). False when the entity or its saved data is gone.
fn adopt(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entry: &mut Entry) -> bool {
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let Some(nbt) = entity.data(&*host) else { return false };
    adopt_nbt(host, level, pos, entry, &nbt);
    true
}

/// True when the block entity held something the table had not written.
fn adopt_nbt(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entry: &mut Entry, nbt: &Compound) -> bool {
    // A changed `type` reloads the simulation with the new kind.
    if let Some((kind, facing)) = placed(&*host, level, pos)
        && let Some(kind) = simulation(kind)
    {
        if kind != entry.engine.kind {
            entry.engine = load_engine(nbt, kind);
            entry.target = None;
            entry.first = true;
        }
        entry.facing = facing;
    }
    // The block entity's copy is up to `WRITE_EVERY` ticks old. Only a field that is no longer
    // what the table last wrote was changed by someone else; taking the others too would give a
    // burning engine its spent fuel back at every neighbour update or menu click.
    let (theirs, last) = (Seen::of(nbt), entry.seen);
    let changed = theirs != last;
    if changed {
        let fresh = load_engine(nbt, entry.engine.kind);
        let engine = &mut entry.engine;
        macro_rules! take {
            ($($seen:ident => $($field:ident).+),* $(,)?) => {
                $(if theirs.$seen != last.$seen { engine.$($field).+ = fresh.$($field).+; })*
            };
        }
        take! {
            heat => heat, power => power, progress => progress, part => part, pumping => pumping,
            output => output, burn => burn_time, total => total_burn_time, esum => esum,
            penalty => penalty_cooling, was_powered => was_powered, paid => paid_ticks,
            active_power => active_power, active_heat => active_heat, residue => residue_mb,
            blocked => residue_blocked, index => output_index, fe => current_fe,
            free => free_power_given,
        }
        engine.stage = engine.compute_stage();
        if theirs.manual != last.manual {
            entry.manual = theirs.manual != 0;
        }
        if theirs.owner != last.owner {
            entry.owner = util::text(nbt, "Owner").unwrap_or_default();
        }
        if theirs.solid != last.solid {
            entry.solid_coolant = theirs.solid != 0;
        }
        entry.seen = theirs;
        WRITTEN.lock().unwrap().insert(pos, theirs);
    }
    entry.reload = false;
    entry.target = None;
    entry.slots_padded = false;
    changed
}

/// The four upgrade slots' MJ a tick: an iron gear adds 2, a gold gear 3.
fn fe_upgrade_mj(host: &mut dyn ServerHost, entity: BlockEntityRef) -> i64 {
    (1..=4u32)
        .filter_map(|slot| entity.item_slot(&*host, slot).ok().flatten())
        .map(|stack| {
            if Some(stack.item()) == dynamo_block::IRON_GEAR.get().copied() {
                2 * MICRO
            } else if Some(stack.item()) == dynamo_block::GOLD_GEAR.get().copied() {
                3 * MICRO
            } else {
                0
            }
        })
        .sum()
}

fn tick_engine(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entry: &mut Entry, frozen: &BTreeSet<Pos>, outside: &BTreeSet<Pos>, time: i64) -> Outcome {
    let mut adopted = false;
    if entry.reload || outside.contains(&pos) {
        let Some(entity) = host.block_entity(level, pos) else { return Outcome::Gone };
        let Some(nbt) = entity.data(&*host) else { return Outcome::Gone };
        adopted = adopt_nbt(host, level, pos, entry, &nbt);
    }
    if !entry.slots_padded {
        entry.slots_padded = pad_slots(host, level, pos, entry.engine.kind);
    }
    let first = entry.first;
    entry.first = false;
    if first
        && let Some((_, facing)) = placed(&*host, level, pos)
    {
        // A placement's block entity can load before its final state is written; the first
        // tick sees the state players and the client's model will use.
        entry.facing = facing;
    }
    if frozen.contains(&pos) {
        send_menu(host, level, pos, entry);
        return if can_idle(&entry.engine, entry.powered) { Outcome::Idle } else { Outcome::Active };
    }
    if entry.rotate {
        entry.rotate = false;
        if !entry.manual
            && let Some(found) = rotate_if_invalid(host, level, pos, kind_name(entry.engine.kind), entry.facing)
            && host.set_block_property(pos, "facing", util::SIDES[found])
        {
            entry.facing = found;
            entry.target = None;
            entry.dirty = true;
        }
    }
    let powered = entry.powered;
    let biome = entry.biome;
    let (was_pumping, was_part, was_stage, was_facing) =
        (entry.engine.pumping, entry.engine.part, entry.engine.stage, entry.facing);
    let kind = kind_name(entry.engine.kind);
    let entity = match entry.engine.kind {
        Kind::Stirling | Kind::Fe => match host.block_entity(level, pos) {
            Some(entity) => Some(entity),
            None => return Outcome::Gone,
        },
        _ => None,
    };
    let mut taken = false;
    match entry.engine.kind {
        Kind::Redstone | Kind::Creative => {
            let mut supply = engine::NoSupply;
            let mut target = GameReceiver::cached(host, level, pos, kind, entry.facing, entry.target);
            entry.engine.tick(powered, time, biome, &mut supply, &mut target);
            entry.target = Some(target.remember());
        }
        Kind::Stirling => {
            let item = entity.and_then(|entity| entity.item_slot(&*host, 0).ok().flatten());
            let burn = item.as_ref().and_then(|stack| host.item_burn_time(stack.item())).unwrap_or(0);
            let lava = item.as_ref().is_some_and(|stack| stack.item().id(&*host) == "minecraft:lava_bucket");
            let mut supply = Supply { item, burn, taken: false, lava };
            let mut target = GameReceiver::cached(host, level, pos, kind, entry.facing, entry.target);
            entry.engine.tick(powered, time, biome, &mut supply, &mut target);
            entry.target = Some(target.remember());
            taken = supply.taken;
        }
        Kind::Combustion => {
            let mut tanks = IronTanks::load(host, pos);
            tanks.solid_coolant = entry.solid_coolant;
            let before = tanks.clone();
            let mut target = GameReceiver::cached(host, level, pos, kind, entry.facing, entry.target);
            entry.engine.tick(powered, time, biome, &mut tanks, &mut target);
            entry.target = Some(target.remember());
            if tanks != before {
                tanks.save(host, pos);
            }
            if tanks.coolant.as_ref().is_none_or(|(_, amount)| *amount <= 0) {
                entry.solid_coolant = false;
            }
        }
        Kind::Fe => {
            entry.engine.upgrade_mj = entity.map_or(0, |entity| fe_upgrade_mj(host, entity));
            let mut supply = engine::NoSupply;
            let mut target = GameReceiver::cached(host, level, pos, kind, entry.facing, entry.target);
            entry.engine.tick(powered, time, biome, &mut supply, &mut target);
            entry.target = Some(target.remember());
        }
    }
    if entry.engine.exploded {
        let [x, y, z] = pos.map(f64::from);
        let blast = level.explode(
            host,
            None,
            [x + 0.5, y + 0.5, z + 0.5],
            entry.engine.explosion_range(),
            false,
            ExplosionInteraction::Block,
            ExplosionSettings {
                calculator: Some(ExplosionCalculator {
                    explodes_blocks: crate::config::get().block_damage,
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
        // `TileEngineBase_BC8.explodeIfOverheated`: the engine is still in place for the blast,
        // and removed after it if the explosion did not take it.
        if level.block(&*host, pos).is_some_and(is_engine_block) {
            let _ = level.remove_block(host, pos, false);
        }
        util::log(host, format_args!("engine pos={pos:?} EXPLODED heat={:.1}", entry.engine.heat));
        return Outcome::Gone;
    }
    // The Stirling engine's fuel slot gave up one of what it held.
    if taken
        && let Some(entity) = entity
        && let Ok(Some(stack)) = entity.item_slot(&*host, 0)
    {
        let remainder = host.item_crafting_remainder(&stack);
        let left = stack.shrink(1);
        let new = left.or(remainder);
        let previous = WRITING.swap(true, Ordering::Relaxed);
        let _ = host.transaction(|host, tx| {
            let _ = entity.set_item_slot(host, tx, 0, new.clone());
            Ok::<(), ()>(())
        });
        // `set_item_slot` leaves `setChanged` to the mod: tell the host (and through it
        // comparators and observers), while `WRITING` keeps our own `contents_changed` from
        // asking for a reload of the table that just made this change.
        let _ = entity.set_changed(host);
        WRITING.store(previous, Ordering::Relaxed);
        entry.dirty = true;
    }
    if !entry.owner.is_empty() {
        grant_progress(host, &entry.owner, &mut entry.engine, time);
    }
    let visual = first
        || adopted
        || entry.facing != was_facing
        || entry.engine.pumping != was_pumping
        || (entry.engine.part == 1 && was_part == 0)
        || entry.engine.stage != was_stage;
    entry.dirty |= Seen::of_entry(entry) != entry.seen;
    entry.since_write += 1;
    let resting = can_idle(&entry.engine, powered);
    if visual || (entry.dirty && (entry.since_write >= WRITE_EVERY || resting)) {
        let _ = write_entry(host, level, pos, entry);
    }
    if visual {
        host.block_entity_sync(pos);
    }
    if resting && !entry.dirty {
        Outcome::Idle
    } else {
        Outcome::Active
    }
}

/// The engine's block entity: its tick, what clients are told, its piston and its screen. Its
/// menus open through `gui::menu::open`, and it keeps to that module's rules for machines with
/// slots (`docs/architecture.md` 3.12).
pub struct EnginePart;


#[mod_api::horizon_part]
impl BlockPart for EnginePart {}

#[mod_api::horizon_part]
impl BlockEntityPart for EnginePart {
    /// The engine's item list arrived trimmed to its last occupied slot (`gui::menu`).
    fn block_entity_on_load(&self, mut side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        gui::menu::on_load(side.reborrow(), event);
        let HostSide::Server(host) = side else { return };
        let Some(level) = event.entity.level(&*host) else { return };
        let Some(pos) = event.entity.position(&*host) else { return };
        let Some(name) = level.dimension().id(&*host) else { return };
        ensure_slots(host, level, pos);
        let Some(mut entry) = load_entry(host, level, pos) else { return };
        // Give the block entity its `Type` (and the rest) before a menu can ask it a slot rule:
        // a fresh placement has no saved `Type` yet, and `/data merge` may have trimmed it.
        let _ = write_entry(host, level, pos, &mut entry);
        let mut all = ENGINES.lock().unwrap();
        let state = all.entry(name).or_default();
        state.engines.insert(pos, entry);
        state.active.insert(pos);
    }

    /// Slot 0 is the Stirling fuel slot; slots 1..4 are the FE upgrades.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        let kind = util::int(&event.entity.nbt, "Type");
        Some(match (kind, event.slot) {
            (1, 0) => is_fuel(event.stack.item()),
            (4, 1..=4) => {
                Some(event.stack.item()) == dynamo_block::IRON_GEAR.get().copied()
                    || Some(event.stack.item()) == dynamo_block::GOLD_GEAR.get().copied()
            }
            _ => false,
        })
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let seen = Seen::of(&event.entity.nbt);
        let ours = WRITING.load(Ordering::Relaxed)
            || WRITTEN.lock().unwrap().get(&event.pos) == Some(&seen);
        if !ours {
            OUTSIDE.lock().unwrap().insert(event.pos, LAST_TIME.load(Ordering::Relaxed));
        }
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

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let nbt = &event.entity.nbt;
        // The shell is the block state's model: the plate turns with it, not some ticks later with
        // the block entity's data.
        let states = host.block_states();
        let facing = event.state.property(&states, "facing").ok().flatten()
            .and_then(|name| util::SIDES.iter().position(|side| *side == name))
            .unwrap_or_else(|| util::int(nbt, "Facing").clamp(0, 5) as usize);
        let stage = stage_of(nbt);
        let kind = TYPES[util::int(nbt, "Type").clamp(0, 4) as usize].0;
        let snapshot = Snapshot {
            progress: util::float(nbt, "Progress"),
            part: util::int(nbt, "Part"),
            pumping: util::byte(nbt, "Pumping") != 0,
            speed: util::float(nbt, "Speed"),
        };
        // `ClientPistonAnimation`'s travel is a function of time since the server's last sync,
        // so the shared animation clock can draw it every frame without a client tick per engine.
        let now = event.draw.animation_time();
        let phase = {
            let mut anims = ANIMS.lock().unwrap();
            let anim = anims.entry(event.pos).or_default();
            if anim.seen != Some(snapshot) {
                anim.seen = Some(snapshot);
                anim.base = snapshot.progress.clamp(0.0, 1.0);
                anim.base_time = now;
                anim.speed = if snapshot.speed > 0.0 {
                    f64::from(snapshot.speed)
                } else {
                    STAGE_SPEED[stage]
                };
                anim.pumping = snapshot.pumping;
            }
            if anim.pumping {
                (f64::from(anim.base) + (now - anim.base_time) * anim.speed).rem_euclid(1.0) as f32
            } else {
                snapshot.progress
            }
        };
        render::draw_moving(event.draw, kind, facing, stage, piston::render_progress(phase));
        // At rest the plate is not drawn again until the server syncs, the state or the light changes.
        if !snapshot.pumping && phase == 0.0 {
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
        let player = host.players().acting_player();
        let creative = player.and_then(|player| player.is_creative(&*host)).unwrap_or(false);
        let inventory_slot = event.slot.checked_sub(event.container_slots).map(|n| if n < 27 { (9 + n) as u32 } else { (n - 27) as u32 });
        match kind {
            2 => {
                for index in 0..3 {
                    if let Some(moved) = tank_gui::into_tank(host, pos, index, event.stack, creative) {
                        apply_quick_move(host, event.stack, moved, player, inventory_slot);
                        wake(host.dimension(), pos, false);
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
                        let _ = one.set_count(1);
                        if event.entity.items.len() <= slot {
                            event.entity.items.resize(slot + 1, None);
                        }
                        event.entity.items[slot] = Some(one);
                        if event.stack.count() == 1 {
                            clear_later(player, inventory_slot, event.stack);
                        } else {
                            let _ = event.stack.set_count(event.stack.count() - 1);
                        }
                        wake(host.dimension(), pos, false);
                        return Flow::Cancel;
                    }
                }
                Flow::Cancel
            }
            1 => {
                let burn = host.item_burn_time(event.stack.item()).unwrap_or(0);
                if burn <= 0 {
                    return Flow::Cancel;
                }
                // `moveItemStackTo` merges into the same item already in the slot first, then puts
                // what is left in an empty one, up to the slot's stack limit.
                let limit = host.max_stack_size(event.stack.item()).unwrap_or(64).max(1);
                if event.entity.items.is_empty() {
                    event.entity.items.resize(5, None);
                }
                let held = event.entity.items[0].clone();
                let moved = match &held {
                    Some(held) if held.item() == event.stack.item() && held.count() < limit => {
                        limit - held.count()
                    }
                    Some(_) => 0,
                    None => limit,
                }
                .min(event.stack.count());
                if moved > 0 {
                    match &held {
                        Some(held) => {
                            let mut grown = held.clone();
                            let _ = grown.set_count(held.count() + moved);
                            event.entity.items[0] = Some(grown);
                        }
                        None => {
                            let mut stack = event.stack.clone();
                            let _ = stack.set_count(moved);
                            event.entity.items[0] = Some(stack);
                        }
                    }
                    if moved == event.stack.count() {
                        clear_later(player, inventory_slot, event.stack);
                    } else {
                        let _ = event.stack.set_count(event.stack.count() - moved);
                    }
                    wake(host.dimension(), pos, false);
                }
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }
}

/// The slot a quick move used up: the API's stack refuses a zero count, so it is emptied as the
/// tick ends, if it still holds what the move left there.
fn clear_later(player: Option<PlayerRef>, slot: Option<u32>, left: &ItemStack) {
    if let (Some(player), Some(slot)) = (player, slot) {
        crate::factory::tank::empty_slot(player.uuid(), slot, left.clone());
    }
}

fn apply_quick_move(
    host: &mut dyn ServerHost,
    stack: &mut ItemStack,
    moved: tank_gui::Transfer,
    player: Option<PlayerRef>,
    slot: Option<u32>,
) {
    if let Some(extra) = moved.extra
        && let Some(player) = player
    {
        let _ = player.give_stack(host, extra);
    }
    match moved.carried {
        Some(left) => *stack = left,
        None => {
            // The API's stack refuses a zero count: leave it and have the next level tick clear
            // the player's slot.
            clear_later(player, slot, stack);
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
        let powered = level.has_neighbor_signal(pos);
        let mut all = ENGINES.lock().unwrap();
        let state = all.entry(name.to_owned()).or_default();
        state.pending_power.insert(pos, powered);
        state.pending_rotate.insert(pos);
        state.active.insert(pos);
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        if !placed(&*host, level, event.click.pos).is_some_and(|(kind, _)| matches!(kind, "stone" | "iron" | "fe")) {
            return None;
        }
        // The host opens the menu after this hook; the item list must have its five container
        // slots by then, or a menu opened for a `/data merge`-trimmed machine has none.
        ensure_slots(host, level, event.click.pos);
        gui::menu::open(host, event.click, level)
    }

    /// A menu slot write (`BlockEntity.setChanged`): the machine's items changed, so it ticks
    /// again. The table's own writes are not the player's.
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        if WRITING.load(Ordering::Relaxed) || !is_engine_block(event.state.block()) {
            return;
        }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let Some(level) = host.level(host.dimension()) else { return };
        if placed(&*host, level, pos).is_none() {
            return;
        }
        // `/data merge` and a menu slot write land in the block entity; the next tick reads it.
        wake(host.dimension(), pos, true);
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
                wake(host.dimension(), event.click.pos, false);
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
            wake(host.dimension(), event.click.pos, false);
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
    // One five-slot container for the three menus (`iron` has three tanks, `fe` four gears,
    // `stone` one fuel slot). Externally only slot 0 is reachable (`faces`, `inputs`,
    // `outputs`: BCCE's Stirling fuel slot is `EnumAccess.BOTH` on all six faces, FE's upgrades
    // are `EnumAccess.NONE`, the other engines have no item handler); the `ITEMS` capability
    // below narrows that further to the Stirling engine alone.
    r.block_container(
        &block,
        ModContainer { slots: 5, faces: std::array::from_fn(|_| vec![0]), inputs: vec![0], outputs: vec![0], menu: Some(MENU.to_owned()) },
    );
    // `BCEnergy.registerCapabilities`: `ItemHandler.BLOCK` only for the Stirling engine. The
    // game's own provider for our block answers its five-slot container, so this is registered
    // ahead of it and answers a one-slot (Stirling) or zero-slot (the other four) handler.
    r.block_capability_before_game(&ITEMS, &block, |host, at, state, _| {
        let states = host.block_states();
        let stone = state.property(&states, "type").ok().flatten().is_some_and(|kind| kind == "stone");
        Some(Box::new(EngineItems { at, stone }) as Box<dyn ResourceHandler<ItemResource>>)
    });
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
    *ENGINE_ITEM_KINDS.lock().unwrap() = TYPES.iter().map(|(kind, item)| (r.item_key(item), *kind)).collect();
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
        self.at.level.dimension().id(&*host).and_then(|name| view(host, self.at.level, &name, self.at.pos)).map_or(0, |view| view.engine.power)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        view(host, self.at.level, &name, self.at.pos).map_or(0, |view| view.engine.max_power())
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: i64) -> i64 {
        0
    }

    fn can_insert(&self) -> bool {
        false
    }
}

/// The engine's `ITEMS` capability (`BCEnergy.registerCapabilities`: `ItemHandler.BLOCK` for
/// `ENGINE_STONE_TILE_BC8` alone). BCCE's Stirling engine has a one-slot fuel handler
/// (`invFuel`: `EnumAccess.BOTH`, all six faces); the other engine types have no item handler
/// at all. Horizon registers one container block for all five, so the handler's size is 1 for
/// the Stirling engine and 0 for the rest: hoppers, pipes and other mods see no slots there.
///
/// A zero-slot handler is not the same as no capability (`level.capability` would fall through
/// to the game's five-slot container if this provider answered `None`), so every caller that
/// asks "is there anything to reach here" checks `size > 0` (`transport::wanted_mask`).
struct EngineItems {
    at: BlockSide,
    /// Only the Stirling engine answers slots (the provider had the block state).
    stone: bool,
}

impl EngineItems {
    fn slot0(&self, host: &mut dyn ServerHost, index: usize) -> Option<(BlockEntityRef, Option<ItemStack>)> {
        if !self.stone || index != 0 {
            return None;
        }
        let entity = host.block_entity(self.at.level, self.at.pos)?;
        let slot = entity.item_slot(&*host, 0).ok().flatten();
        Some((entity, slot))
    }
}

impl ResourceHandler<ItemResource> for EngineItems {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        usize::from(self.stone)
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (_, held) = self.slot0(host, index)?;
        held.map(|stack| ItemResource::of(&stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.slot0(host, index).and_then(|(_, held)| held).map_or(0, |stack| stack.count())
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if self.slot0(host, index).is_none() || !is_fuel(resource.item()) {
            return 0;
        }
        host.max_stack_size(resource.item()).unwrap_or(1)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if amount == 0 || !is_fuel(resource.item()) {
            return 0;
        }
        let Some((entity, held)) = self.slot0(host, index) else { return 0 };
        let limit = host.max_stack_size(resource.item()).unwrap_or(1);
        let moved = match &held {
            Some(held) if resource.matches(held) => limit.saturating_sub(held.count()).min(amount),
            Some(_) => 0,
            None => limit.min(amount),
        };
        if moved == 0 {
            return 0;
        }
        let next = match held {
            Some(held) => {
                let mut stack = held.clone();
                if stack.set_count(held.count() + moved).is_err() {
                    return 0;
                }
                Some(stack)
            }
            None => resource.to_stack(moved),
        };
        if entity.set_item_slot(host, tx, 0, next).is_err() {
            return 0;
        }
        let _ = entity.set_changed(host);
        moved
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if amount == 0 {
            return 0;
        }
        let Some((entity, held)) = self.slot0(host, index) else { return 0 };
        let Some(held) = held.filter(|held| resource.matches(held)) else { return 0 };
        let taken = held.count().min(amount);
        if taken == 0 {
            return 0;
        }
        let next = crate::inventory::stack::Stack::with_count(&held, held.count() - taken);
        if entity.set_item_slot(host, tx, 0, next).is_err() {
            return 0;
        }
        let _ = entity.set_changed(host);
        taken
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
        if let Some(name) = self.at.level.dimension().id(&*host) {
            wake(&name, self.at.pos, false);
        }
        accepted
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: u32) -> u32 {
        0
    }
}
