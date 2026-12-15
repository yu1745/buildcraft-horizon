//! The BC8 engine simulation of `TileEngineBase_BC8` and its five engines, as plain Rust.
//! Amounts are microMJ (`MICRO_MJ_PER_MJ` to a MJ), heat is in degrees, time in ticks.
//! Host independent: the game is reached only through the `Receiver` and `Supply` traits.

use crate::mj::MICRO;

pub const HEAT_PER_MJ: f64 = 0.0023;
pub const MIN_HEAT: f64 = 20.0;
pub const IDEAL_HEAT: f64 = 100.0;
pub const MAX_HEAT: f64 = 250.0;
pub const WATER_DEGREES_PER_MB: f64 = 0.0023;
pub const MAX_COOLANT_PER_TICK: i32 = 40;
pub const COMBUSTION_COOLDOWN_RATE: f64 = 0.05;
pub const FE_HEAT_RATE: f64 = 0.06;
pub const FE_COOLDOWN_RATE: f64 = 0.01;
/// `ConverterUpgradeInventory.BASE_RATE`: the four MJ a tick an FE engine makes with no gear.
pub const FE_BASE_RATE: i64 = 4 * MICRO;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Redstone,
    Stirling,
    Combustion,
    Creative,
    Fe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Blue,
    Green,
    Yellow,
    Red,
    Overheat,
    Black,
}

/// A registered combustion fuel (`FuelProfile`): what one milli bucket gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fuel {
    pub id: &'static str,
    /// Ticks a bucket of it burns.
    pub ticks_per_bucket: i32,
    pub power_per_tick: i64,
    pub heat_per_tick: i64,
    /// Residue in milli buckets a bucket of it leaves behind.
    pub residue_per_bucket: i32,
}

/// `BCEnergyRecipes`: every fuel, in definition-id order (`fuel/buildcraftenergy/...` beats the
/// classic `fuel/classic/...` entries because the engine asks the registry in id order).
pub const FUELS: [Fuel; 27] = [
    Fuel { id: "buildcraftenergy:fuel_gaseous", ticks_per_bucket: 3750, power_per_tick: 8000000, heat_per_tick: 8000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_gaseous_heat_1", ticks_per_bucket: 3750, power_per_tick: 10000000, heat_per_tick: 12000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_gaseous_heat_2", ticks_per_bucket: 3750, power_per_tick: 12000000, heat_per_tick: 16000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_light", ticks_per_bucket: 15000, power_per_tick: 6000000, heat_per_tick: 6000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_light_heat_1", ticks_per_bucket: 15000, power_per_tick: 7500000, heat_per_tick: 9000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_light_heat_2", ticks_per_bucket: 15000, power_per_tick: 9000000, heat_per_tick: 12000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_dense", ticks_per_bucket: 90000, power_per_tick: 4000000, heat_per_tick: 4000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_dense_heat_1", ticks_per_bucket: 90000, power_per_tick: 5000000, heat_per_tick: 6000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_dense_heat_2", ticks_per_bucket: 90000, power_per_tick: 6000000, heat_per_tick: 8000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_mixed_light", ticks_per_bucket: 10000, power_per_tick: 3000000, heat_per_tick: 3000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_mixed_light_heat_1", ticks_per_bucket: 10000, power_per_tick: 3750000, heat_per_tick: 4500000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_mixed_light_heat_2", ticks_per_bucket: 10000, power_per_tick: 4500000, heat_per_tick: 6000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_mixed_heavy", ticks_per_bucket: 19200, power_per_tick: 5000000, heat_per_tick: 5000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_mixed_heavy_heat_1", ticks_per_bucket: 19200, power_per_tick: 6250000, heat_per_tick: 7500000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:fuel_mixed_heavy_heat_2", ticks_per_bucket: 19200, power_per_tick: 7500000, heat_per_tick: 10000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:oil_dense", ticks_per_bucket: 30000, power_per_tick: 4000000, heat_per_tick: 4000000, residue_per_bucket: 500 },
    Fuel { id: "buildcraftenergy:oil_dense_heat_1", ticks_per_bucket: 30000, power_per_tick: 5000000, heat_per_tick: 6000000, residue_per_bucket: 500 },
    Fuel { id: "buildcraftenergy:oil_dense_heat_2", ticks_per_bucket: 30000, power_per_tick: 6000000, heat_per_tick: 8000000, residue_per_bucket: 500 },
    Fuel { id: "buildcraftenergy:oil_distilled", ticks_per_bucket: 37500, power_per_tick: 1000000, heat_per_tick: 1000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:oil_distilled_heat_1", ticks_per_bucket: 37500, power_per_tick: 1250000, heat_per_tick: 1500000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:oil_distilled_heat_2", ticks_per_bucket: 37500, power_per_tick: 1500000, heat_per_tick: 2000000, residue_per_bucket: 0 },
    Fuel { id: "buildcraftenergy:oil_heavy", ticks_per_bucket: 40000, power_per_tick: 2000000, heat_per_tick: 2000000, residue_per_bucket: 333 },
    Fuel { id: "buildcraftenergy:oil_heavy_heat_1", ticks_per_bucket: 40000, power_per_tick: 2500000, heat_per_tick: 3000000, residue_per_bucket: 333 },
    Fuel { id: "buildcraftenergy:oil_heavy_heat_2", ticks_per_bucket: 40000, power_per_tick: 3000000, heat_per_tick: 4000000, residue_per_bucket: 333 },
    Fuel { id: "buildcraftenergy:oil", ticks_per_bucket: 10000, power_per_tick: 3000000, heat_per_tick: 3000000, residue_per_bucket: 125 },
    Fuel { id: "buildcraftenergy:oil_heat_1", ticks_per_bucket: 10000, power_per_tick: 3750000, heat_per_tick: 4500000, residue_per_bucket: 125 },
    Fuel { id: "buildcraftenergy:oil_heat_2", ticks_per_bucket: 10000, power_per_tick: 4500000, heat_per_tick: 6000000, residue_per_bucket: 125 },
];

/// BCCE's classic oil, kept as the named fuel the older tests use.
pub const OIL: Fuel = FUELS[24];
/// BCCE's dense fuel (the `fuel/buildcraftenergy/fuel_dense` profile wins over the classic one).
pub const FUEL: Fuel = FUELS[6];

// BCEnergyRecipes.registerClassicFuel 和 FuelProfile.clean，三档原油等功率且无残渣。
const CLASSIC_OIL: Fuel = Fuel { residue_per_bucket: 0, ..OIL };
const CLASSIC_FUELS: [Fuel; 4] = [
    CLASSIC_OIL,
    Fuel { id: "buildcraftenergy:oil_heat_1", ..CLASSIC_OIL },
    Fuel { id: "buildcraftenergy:oil_heat_2", ..CLASSIC_OIL },
    Fuel { ticks_per_bucket: 100_000, power_per_tick: 6_000_000, heat_per_tick: 6_000_000, ..FUEL },
];

/// The fuel a registered fluid id names, if any.
pub fn find_fuel(id: &str) -> Option<&'static Fuel> {
    let fuels: &[Fuel] = if crate::config::get().classic_oil { &CLASSIC_FUELS } else { &FUELS };
    fuels.iter().find(|fuel| fuel.id == id)
}

/// Coolant fluids: `BCEnergyRecipes.registerCoolant`, degrees a milli bucket takes.
pub fn find_coolant(id: &str) -> Option<f64> {
    (id == "minecraft:water").then_some(WATER_DEGREES_PER_MB)
}

/// Solid coolants: `(item id, water milli buckets one item becomes)`.
pub const SOLID_COOLANTS: [(&str, i32); 3] = [
    ("minecraft:ice", 1_500),
    ("minecraft:packed_ice", 2_000),
    ("minecraft:blue_ice", 3_000),
];

/// The residue fluid every dirty fuel leaves (`BCEnergyFluids.oilResidue[0]`).
pub const RESIDUE: &str = "buildcraftenergy:oil_residue";

/// What an engine pushes into, as `MjPort` reaches it. Amounts are microMJ.
pub trait Receiver {
    /// How much of `offered` goes in; `execute` leaves it there.
    fn insert(&mut self, offered: i64, execute: bool) -> i64;
    /// Whether a push would go in at all (`isFacingReceiver`: the receiver takes power). Asked
    /// before a stroke starts; a receiver whose answer is known from an earlier tick costs no
    /// host call.
    fn accepts(&mut self) -> bool {
        true
    }
    /// A `REDSTONE_RECEIVER` (a wooden pipe) takes one push at the piston's midpoint; the
    /// rest take a push every tick.
    fn pulsed(&self) -> bool {
        false
    }
}

/// An engine with nothing to power.
pub struct Nothing;

impl Receiver for Nothing {
    fn insert(&mut self, _: i64, _: bool) -> i64 {
        0
    }
}

/// A buffer that takes what it has room for (a quarry's MJ battery, or the FE a bridge gives).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub capacity: i64,
    pub stored: i64,
    pub accepts_per_tick: i64,
    pulsed: bool,
    pub pushes: u64,
}

impl Battery {
    pub fn new(capacity_mj: i64, accepts_per_tick_mj: i64, pulsed: bool) -> Self {
        Self {
            capacity: capacity_mj * MICRO,
            stored: 0,
            accepts_per_tick: accepts_per_tick_mj * MICRO,
            pulsed,
            pushes: 0,
        }
    }
}

impl Receiver for Battery {
    fn insert(&mut self, offered: i64, execute: bool) -> i64 {
        let accepted = offered.min(self.capacity - self.stored).min(self.accepts_per_tick).max(0);
        if execute {
            self.stored += accepted;
            self.pushes += u64::from(accepted > 0);
        }
        accepted
    }

    fn accepts(&mut self) -> bool {
        self.accepts_per_tick > 0 && self.stored < self.capacity
    }

    fn pulsed(&self) -> bool {
        self.pulsed
    }
}

/// What the engine has to burn, as the inventories and tanks give it.
pub trait Supply {
    /// The Stirling engine's fuel slot: the burn time of the item in it, 0 for none;
    /// `take` removes one item when there is one.
    fn fuel_item(&mut self, take: bool) -> i32;
    /// The item in the fuel slot, for the lava-bucket advancement.
    fn fuel_item_is(&mut self, _id: &str) -> bool {
        false
    }
    /// Whether the combustion fuel tank holds any fuel.
    fn fuel_present(&mut self) -> bool {
        false
    }
    /// Up to `millibuckets` of the tank's one fuel, and how many went (`execute` moves them).
    fn fuel_fluid(&mut self, millibuckets: i32, execute: bool) -> Option<(&'static Fuel, i32)> {
        let _ = (millibuckets, execute);
        None
    }
    /// The coolant the tank can give: degrees per milli bucket, and how much there is.
    fn coolant_kind(&mut self) -> Option<(f64, i32)> {
        None
    }
    /// How much coolant went.
    fn coolant(&mut self, millibuckets: i32, execute: bool) -> i32 {
        let _ = (millibuckets, execute);
        0
    }
    /// Whether the coolant in the tank is not plain water (solid coolant or another fluid).
    fn coolant_is_alternative(&self) -> bool {
        false
    }
    /// Free room in the residue tank.
    fn residue_room(&mut self) -> i32 {
        0
    }
    /// Puts `millibuckets` of residue in; how much it took.
    fn residue(&mut self, millibuckets: i32, _execute: bool) -> i32 {
        let _ = millibuckets;
        0
    }
}

/// A supply with nothing in it.
pub struct NoSupply;

impl Supply for NoSupply {
    fn fuel_item(&mut self, _: bool) -> i32 {
        0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub ticks: u64,
    /// MicroMJ the engine made.
    pub generated: i64,
    /// MicroMJ its receiver took.
    pub pushed: i64,
    /// Piston strokes started.
    pub strokes: u64,
    pub overheat_ticks: u64,
}

/// One engine's state; `new` is a freshly placed one.
#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub kind: Kind,
    pub heat: f64,
    pub power: i64,
    /// 0 to 1 through a piston stroke.
    pub progress: f32,
    /// 0 idle, 1 pushing, 2 returning.
    pub part: u8,
    pub stage: Stage,
    pub pumping: bool,
    /// MicroMJ a tick the engine makes now (`currentOutput`).
    pub output: i64,
    pub exploded: bool,
    pub stirling_explodes: bool,
    pub block_damage: bool,
    /// Stirling: ticks a burning item has left.
    pub burn_time: i32,
    pub total_burn_time: i32,
    pub esum: i64,
    /// Combustion: unspent fractions of a tick already paid for by consumed fuel.
    pub paid_ticks: f64,
    pub active_power: i64,
    pub active_heat: i64,
    pub penalty_cooling: i32,
    pub was_powered: bool,
    /// Creative: `currentOutputIndex`.
    pub output_index: usize,
    /// FE: stored FE and the MJ/t its gears add.
    pub current_fe: i32,
    pub upgrade_mj: i64,
    /// Combustion residue still fractional below one mB, plus blocked backpressure.
    pub residue_mb: f64,
    pub residue_blocked: bool,
    pub current_fuel: Option<&'static Fuel>,
    /// Set when this tick's coolant was not plain water (the `ice_cool` trigger).
    pub cooled_alternative: bool,
    /// `cooled_alternative` rose from false this tick.
    pub cooled_alternative_risen: bool,
    /// Set when this tick burned a lava bucket (the `lava_power` trigger).
    pub burned_lava: bool,
    /// Set when this tick was powered and burning (the `powering_up` trigger).
    pub operational: bool,
    /// `operational` rose from false this tick.
    pub operational_risen: bool,
    was_operational: bool,
    /// `free_power` has already been granted for this engine.
    pub free_power_given: bool,
    /// Whether the fuel tank held anything at the start of this tick.
    fuel_present: bool,
    pub stats: Stats,
}

/// `TileEngineCreative.outputs`.
pub const CREATIVE_OUTPUTS: [i64; 9] = [1, 2, 4, 8, 16, 32, 64, 128, 256];

impl Engine {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            heat: MIN_HEAT,
            power: 0,
            progress: 0.0,
            part: 0,
            stage: Stage::Blue,
            pumping: false,
            output: 0,
            exploded: false,
            stirling_explodes: false,
            block_damage: true,
            burn_time: 0,
            total_burn_time: 0,
            esum: 0,
            paid_ticks: 0.0,
            active_power: 0,
            active_heat: 0,
            penalty_cooling: 0,
            was_powered: false,
            output_index: 0,
            current_fe: 0,
            upgrade_mj: 0,
            residue_mb: 0.0,
            residue_blocked: false,
            current_fuel: None,
            cooled_alternative: false,
            cooled_alternative_risen: false,
            burned_lava: false,
            operational: false,
            operational_risen: false,
            was_operational: false,
            free_power_given: false,
            fuel_present: false,
            stats: Stats::default(),
        }
    }

    pub fn max_power(&self) -> i64 {
        match self.kind {
            Kind::Redstone => MICRO,
            Kind::Stirling => 1000 * MICRO,
            Kind::Combustion => 10_000 * MICRO,
            Kind::Creative => self.creative_output() * 10_000,
            Kind::Fe => 1000 * MICRO,
        }
    }

    pub fn max_power_extracted(&self) -> i64 {
        match self.kind {
            Kind::Redstone => MICRO,
            Kind::Stirling => MICRO,
            Kind::Combustion => 500 * MICRO,
            Kind::Creative => 20 * self.creative_output(),
            Kind::Fe => self.fe_mj_per_tick(),
        }
    }

    /// `TileEngineCreative.getCurrentOutput`, in microMJ.
    pub fn creative_output(&self) -> i64 {
        CREATIVE_OUTPUTS[self.output_index.min(CREATIVE_OUTPUTS.len() - 1)] * MICRO
    }

    /// `TileEngineFE.getMjPerTick`: `ConverterUpgradeInventory.BASE_RATE` plus what its gears add.
    pub fn fe_mj_per_tick(&self) -> i64 {
        FE_BASE_RATE + self.upgrade_mj
    }

    /// `TileEngineFE.getFeConsumptionRate`: whole FE a tick, at least one.
    pub fn fe_consumption_rate(&self) -> i32 {
        let required = self.fe_mj_per_tick() / crate::mj::micro_per_fe();
        if required <= 0 { 1 } else { required.min(i64::from(i32::MAX)) as i32 }
    }

    /// `deltaFuelLeft`, 0 to 100: how much of the item burning is left, and 0 when nothing is.
    pub fn fuel_left(&self) -> i32 {
        if self.kind == Kind::Stirling && self.total_burn_time > 0 {
            (self.burn_time.saturating_mul(100) / self.total_burn_time).clamp(0, 100)
        } else {
            0
        }
    }

    pub fn explosion_range(&self) -> f32 {
        match self.kind {
            Kind::Redstone | Kind::Creative => 0.0,
            Kind::Stirling => 2.0,
            Kind::Combustion | Kind::Fe => 4.0,
        }
    }

    /// `getMaxChainLength`.
    pub fn max_chain_length(&self) -> usize {
        match self.kind {
            Kind::Redstone => 0,
            Kind::Stirling | Kind::Creative => 2,
            Kind::Combustion | Kind::Fe => 4,
        }
    }

    pub fn heat_level(&self) -> f64 {
        (self.heat - MIN_HEAT) / (MAX_HEAT - MIN_HEAT)
    }

    pub fn compute_stage(&self) -> Stage {
        if self.kind == Kind::Creative {
            return Stage::Black;
        }
        let level = self.heat_level();
        if level < 0.25 {
            Stage::Blue
        } else if level < 0.5 {
            Stage::Green
        } else if level < 0.75 {
            Stage::Yellow
        } else if level < 0.85 {
            Stage::Red
        } else {
            Stage::Overheat
        }
    }

    /// The server's piston speed: a fraction of a stroke a tick.
    pub fn piston_speed(&self) -> f32 {
        match self.kind {
            Kind::Redstone => (0.16 * self.heat_level()).max(0.01) as f32 / 2.0,
            Kind::Stirling => (0.16 * self.heat_level()).max(0.01) as f32,
            Kind::Combustion | Kind::Fe => match self.stage {
                Stage::Blue => 0.04,
                Stage::Green => 0.05,
                Stage::Yellow => 0.06,
                Stage::Red => 0.07,
                _ => 0.0,
            },
            Kind::Creative => {
                let interp = self.output_index as f64 / (CREATIVE_OUTPUTS.len() - 1) as f64;
                (0.01 + (0.08 - 0.01) * interp) as f32
            }
        }
    }

    fn active(&self) -> bool {
        self.penalty_cooling <= 0
    }

    fn should_explode_on_overheat(&self) -> bool {
        match self.kind {
            Kind::Redstone | Kind::Creative | Kind::Fe => false,
            Kind::Stirling => self.stirling_explodes,
            Kind::Combustion => true,
        }
    }

    /// `canUnlockPoweringUpAdvancement`.
    pub fn can_unlock_powering_up(&self) -> bool {
        matches!(self.kind, Kind::Stirling | Kind::Combustion)
    }

    /// `isBurning`, as its `update` reads it.
    pub fn is_burning(&self, powered: bool) -> bool {
        match self.kind {
            Kind::Redstone | Kind::Creative => powered,
            Kind::Stirling => self.burn_time > 0,
            Kind::Combustion => {
                (self.paid_ticks > 0.0 && self.active_power > 0 || self.fuel_present)
                    && self.penalty_cooling == 0
                    && powered
                    && !self.residue_blocked
            }
            Kind::Fe => self.current_fe > 0 && powered,
        }
    }

    pub fn add_power(&mut self, micro: i64) {
        let before = self.power;
        self.power = (self.power + micro).min(self.max_power());
        self.stats.generated += self.power - before;
    }

    /// `extractPower`: up to `max` out, at least `min`, or nothing.
    pub fn extract_power(&mut self, min: i64, max: i64, execute: bool) -> i64 {
        if self.power < min {
            return 0;
        }
        let actual = max.min(self.max_power_extracted());
        if actual < min {
            return 0;
        }
        let extracted = if self.power >= actual {
            if execute {
                self.power -= actual;
            }
            actual
        } else {
            let held = self.power;
            if execute {
                self.power = 0;
            }
            held
        };
        if execute {
            self.stats.pushed += extracted;
        }
        extracted
    }

    fn send_power(&mut self, receiver: &mut dyn Receiver) {
        let offered = self.extract_power(0, self.max_power_extracted(), false);
        if offered <= 0 {
            return;
        }
        let accepted = receiver.insert(offered, true).clamp(0, offered);
        if accepted > 0 {
            self.extract_power(accepted, accepted, true);
        }
    }

    /// `TileEngineIron_BC8.getBiomeTempScalar`.
    pub fn biome_scalar(temperature: f32) -> f64 {
        (((f64::from(temperature) - 1.0) * 0.5) + 1.0).clamp(0.1, 4.0)
    }

    fn update_heat_level(&mut self, powered: bool, supply: &mut dyn Supply, biome_temp: f32) {
        match self.kind {
            Kind::Redstone => {
                self.heat = (self.heat - 0.2).max(MIN_HEAT);
            }
            Kind::Stirling | Kind::Creative => {
                let max = self.max_power().max(1);
                let level = self.power as f64 / max as f64;
                self.heat = (MAX_HEAT - MIN_HEAT) * level + MIN_HEAT;
            }
            Kind::Combustion => {
                let target = if self.heat > MIN_HEAT && (self.penalty_cooling > 0 || !powered) {
                    self.heat -= COMBUSTION_COOLDOWN_RATE;
                    MIN_HEAT
                } else if self.heat > IDEAL_HEAT {
                    IDEAL_HEAT
                } else {
                    self.heat
                };
                let extra = self.heat - target;
                if extra > 0.0 {
                    let scalar = Self::biome_scalar(biome_temp);
                    if let Some((degrees, available)) = supply.coolant_kind() {
                        let per_mb = degrees / scalar;
                        if per_mb > 0.0 {
                            let required = ((extra / per_mb).ceil() as i32).max(1);
                            let amount = required.min(MAX_COOLANT_PER_TICK).min(available);
                            if amount > 0 {
                                let drained = supply.coolant(amount, true);
                                if drained > 0 {
                                    self.heat -= (f64::from(drained) * per_mb).min(extra);
                                    if supply.coolant_is_alternative() {
                                        self.cooled_alternative_risen = !self.cooled_alternative;
                                        self.cooled_alternative = true;
                                    }
                                }
                            }
                        }
                    }
                }
                if self.heat <= MIN_HEAT {
                    if self.penalty_cooling > 0 {
                        self.penalty_cooling -= 1;
                    }
                    self.heat = MIN_HEAT;
                }
            }
            Kind::Fe => {
                if self.heat > MIN_HEAT {
                    self.heat -= FE_COOLDOWN_RATE;
                }
                if self.heat < MIN_HEAT {
                    self.heat = MIN_HEAT;
                }
                let _ = (supply, biome_temp);
            }
        }
    }

    fn engine_update(&mut self, powered: bool, game_time: i64, supply: &mut dyn Supply) {
        // `TileEngineBase_BC8.engineUpdate`: after `update`'s one-MJ leak, the base class leaks
        // one microMJ a tick while unpowered. Redstone and creative set their buffer to zero below.
        if !powered {
            if self.power >= 1 {
                self.power -= 1;
            } else if self.power > 0 {
                self.power = 0;
            }
        }
        match self.kind {
            Kind::Redstone => {
                if powered {
                    self.add_power(MICRO / 20);
                    if game_time.rem_euclid(16) == 0 && self.heat_level() < 0.8 {
                        self.heat += 4.0;
                    }
                } else {
                    self.power = 0;
                }
            }
            Kind::Stirling => {
                self.output = 0;
                if self.burn_time > 0 {
                    self.burn_time -= 1;
                    if self.stage != Stage::Overheat {
                        let max = self.max_power();
                        let error = 3 * max / 8 - self.power;
                        let limit = (MICRO - MICRO / 3) * 20;
                        self.esum = (self.esum + error).clamp(-limit, limit);
                        self.output = stirling_output(self.power, self.esum, max);
                        self.add_power(self.output);
                    }
                }
            }
            Kind::Combustion => {}
            Kind::Creative => {
                self.output = self.creative_output();
                if powered {
                    self.add_power(self.output);
                } else {
                    self.power = 0;
                }
            }
            Kind::Fe => {
                self.output = 0;
            }
        }
        let _ = supply;
    }

    /// One server tick, `TileEngineBase_BC8.update` without its network calls.
    /// `biome_temp` is the biome's base temperature (1.0 is the original neutral scalar).
    pub fn tick(
        &mut self,
        powered: bool,
        game_time: i64,
        biome_temp: f32,
        supply: &mut dyn Supply,
        receiver: &mut dyn Receiver,
    ) {
        if self.exploded {
            return;
        }
        self.stats.ticks += 1;
        self.cooled_alternative = false;
        self.cooled_alternative_risen = false;
        self.burned_lava = false;
        self.fuel_present = supply.fuel_present();
        if !powered {
            // `TileEngineBase_BC8.update`: one MJ a tick, and below one MJ the buffer empties.
            if self.power > MICRO {
                self.power -= MICRO;
            } else if self.power > 0 {
                self.power = 0;
            }
        }
        self.update_heat_level(powered, supply, biome_temp);
        self.stage = self.compute_stage();
        self.engine_update(powered, game_time, supply);
        self.stage = self.compute_stage();
        let overheat = self.stage == Stage::Overheat;
        if overheat {
            self.stats.overheat_ticks += 1;
        }
        if overheat && self.explode_if_overheated() {
            return;
        }

        let pulsed = receiver.pulsed();
        if self.part != 0 {
            self.progress += self.piston_speed();
            if self.progress > 0.5 && self.part == 1 {
                self.part = 2;
                if pulsed {
                    self.send_power(receiver);
                }
            } else if self.progress >= 1.0 {
                self.progress = 0.0;
                self.part = 0;
            }
        } else if powered && self.active() {
            if self.power > 0 && receiver.accepts() {
                self.part = 1;
                self.stats.strokes += 1;
                self.pumping = true;
            } else {
                self.pumping = false;
            }
        } else {
            self.pumping = false;
        }
        if !pulsed && powered && self.active() {
            self.send_power(receiver);
        }
        if !overheat {
            self.burn(powered, supply, biome_temp);
            self.stage = self.compute_stage();
            self.explode_if_overheated();
        }
        self.operational = self.can_unlock_powering_up() && powered && self.is_burning(powered);
        self.operational_risen = self.operational && !self.was_operational;
        self.was_operational = self.operational;
    }

    fn explode_if_overheated(&mut self) -> bool {
        if self.stage == Stage::Overheat && self.should_explode_on_overheat() {
            self.exploded = true;
            self.pumping = false;
            return true;
        }
        false
    }

    /// Flushes whole milli buckets of pending residue into the visible tank.
    fn flush_pending_residue(&mut self, supply: &mut dyn Supply) -> bool {
        let Some(fuel) = self.current_fuel else { return self.residue_mb < 1.0 };
        if fuel.residue_per_bucket == 0 || self.residue_mb < 1.0 {
            return self.residue_mb < 1.0;
        }
        let free = supply.residue_room().max(0);
        if free <= 0 {
            return false;
        }
        let whole = self.residue_mb.floor().min(f64::from(free)) as i32;
        if whole <= 0 {
            return true;
        }
        let inserted = supply.residue(whole, true).clamp(0, whole);
        self.residue_mb = (self.residue_mb - f64::from(inserted)).max(0.0);
        self.residue_mb < 1.0
    }

    /// Backpressure: another mB of fuel may only be taken if its residue still fits.
    fn can_consume_fuel_with_residue(&mut self, supply: &mut dyn Supply, fuel: &'static Fuel) -> bool {
        if fuel.residue_per_bucket == 0 {
            return true;
        }
        if !self.flush_pending_residue(supply) {
            return false;
        }
        let produced = f64::from(fuel.residue_per_bucket) / 1000.0;
        if !(produced > 0.0) || !produced.is_finite() {
            return true;
        }
        let needed = (self.residue_mb + produced + 1.0e-9).floor() as i32;
        needed <= supply.residue_room().max(0)
    }

    /// `TileEngineStone_BC8.burn` and `TileEngineIron_BC8.burn`.
    fn burn(&mut self, powered: bool, supply: &mut dyn Supply, biome_temp: f32) {
        match self.kind {
            Kind::Redstone | Kind::Creative => {}
            Kind::Stirling => {
                if self.burn_time == 0 && powered && self.penalty_cooling == 0 {
                    self.burned_lava = supply.fuel_item_is("minecraft:lava_bucket");
                    let time = supply.fuel_item(false);
                    if time > 0 {
                        self.burn_time = time;
                        self.total_burn_time = time;
                        supply.fuel_item(true);
                    }
                }
            }
            Kind::Combustion => {
                self.output = 0;
                if self.penalty_cooling > 0 {
                    return;
                }
                if !powered {
                    if self.was_powered {
                        self.was_powered = false;
                        self.penalty_cooling = 10;
                    }
                    return;
                }
                self.was_powered = true;
                self.residue_blocked = false;
                let mut tick_remaining = 1.0_f64;
                let mut generated = 0.0_f64;
                let mut generated_heat = 0.0_f64;
                if self.paid_ticks > 0.0 {
                    let used = tick_remaining.min(self.paid_ticks);
                    generated += used * self.active_power as f64;
                    generated_heat += used * self.active_heat as f64;
                    self.paid_ticks -= used;
                    tick_remaining -= used;
                }
                while tick_remaining > 1.0e-9 {
                    let Some((fuel, _)) = supply.fuel_fluid(1, false) else { break };
                    self.current_fuel = Some(fuel);
                    if !self.can_consume_fuel_with_residue(supply, fuel) {
                        self.residue_blocked = true;
                        break;
                    }
                    let Some((fuel, taken)) = supply.fuel_fluid(1, true) else { break };
                    if taken <= 0 {
                        break;
                    }
                    self.active_power = fuel.power_per_tick;
                    self.active_heat = fuel.heat_per_tick;
                    self.current_fuel = Some(fuel);
                    let per_mb = f64::from(fuel.ticks_per_bucket) / 1000.0;
                    if fuel.residue_per_bucket > 0 {
                        self.residue_mb += f64::from(fuel.residue_per_bucket) / 1000.0;
                        self.flush_pending_residue(supply);
                    }
                    let used = tick_remaining.min(per_mb);
                    generated += used * self.active_power as f64;
                    generated_heat += used * self.active_heat as f64;
                    tick_remaining -= used;
                    self.paid_ticks = per_mb - used;
                }
                if generated > 0.0 {
                    self.output = generated.round() as i64;
                    self.add_power(self.output);
                    let scalar = Self::biome_scalar(biome_temp);
                    self.heat += generated_heat * HEAT_PER_MJ / MICRO as f64 * scalar;
                }
                if self.paid_ticks < 1.0e-9 {
                    self.paid_ticks = 0.0;
                }
            }
            Kind::Fe => {
                if self.current_fe <= 0 || !powered {
                    return;
                }
                let ratio = crate::mj::micro_per_fe();
                if ratio <= 0 {
                    return;
                }
                let free = (self.max_power() - self.power).max(0);
                let rate = i64::from(self.fe_consumption_rate());
                let consumed = i64::from(self.current_fe).min(rate).min(free / ratio);
                if consumed <= 0 {
                    return;
                }
                let generated = consumed * ratio;
                self.output = generated;
                self.add_power(generated);
                self.current_fe -= consumed as i32;
                self.heat = 200.0_f64.min(self.heat + FE_HEAT_RATE);
            }
        }
    }
}

/// `TileEngineStone_BC8.getCurrentOutput`: a PI controller holding the buffer at 3/8 full.
fn stirling_output(power: i64, esum: i64, max_power: i64) -> i64 {
    let error = 3 * max_power / 8 - power;
    (error + esum / 20).clamp(MICRO / 3, MICRO)
}

/// A supply in memory: a fuel slot, a fuel tank, a coolant tank and a residue tank.
#[derive(Clone, Debug, PartialEq)]
pub struct Tanks {
    pub items: i32,
    pub item_burn_time: i32,
    pub fuel: Option<(&'static Fuel, i32)>,
    pub coolant: i32,
    pub coolant_taken: i32,
    pub residue: i32,
    pub residue_taken: i32,
    pub lava: bool,
    pub alternative_coolant: bool,
}

impl Default for Tanks {
    fn default() -> Self {
        Self {
            items: 0,
            item_burn_time: 0,
            fuel: None,
            coolant: 0,
            coolant_taken: 0,
            residue: 0,
            residue_taken: 0,
            lava: false,
            alternative_coolant: false,
        }
    }
}

impl Supply for Tanks {
    fn fuel_item(&mut self, take: bool) -> i32 {
        if self.items == 0 {
            return 0;
        }
        if take {
            self.items -= 1;
        }
        self.item_burn_time
    }

    fn fuel_item_is(&mut self, id: &str) -> bool {
        id == "minecraft:lava_bucket" && self.lava
    }

    fn fuel_present(&mut self) -> bool {
        self.fuel.is_some_and(|(_, held)| held > 0)
    }

    fn fuel_fluid(&mut self, millibuckets: i32, execute: bool) -> Option<(&'static Fuel, i32)> {
        let (fuel, held) = self.fuel?;
        let taken = millibuckets.min(held).max(0);
        if execute && taken > 0 {
            let left = held - taken;
            self.fuel = (left > 0).then_some((fuel, left));
        }
        Some((fuel, taken))
    }

    fn coolant_kind(&mut self) -> Option<(f64, i32)> {
        (self.coolant > 0).then_some((WATER_DEGREES_PER_MB, self.coolant))
    }

    fn coolant(&mut self, millibuckets: i32, execute: bool) -> i32 {
        let taken = millibuckets.min(self.coolant).max(0);
        if execute {
            self.coolant -= taken;
            self.coolant_taken += taken;
        }
        taken
    }

    fn coolant_is_alternative(&self) -> bool {
        self.alternative_coolant
    }

    fn residue_room(&mut self) -> i32 {
        10_000 - self.residue
    }

    fn residue(&mut self, millibuckets: i32, execute: bool) -> i32 {
        let taken = millibuckets.min(self.residue_room()).max(0);
        if execute {
            self.residue += taken;
            self.residue_taken += taken;
        }
        taken
    }
}
