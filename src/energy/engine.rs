//! The BC8 engine simulation of `TileEngineBase_BC8` and its three engines, as plain Rust.
//! Amounts are microMJ (`MICRO_MJ_PER_MJ` to a MJ), heat is in degrees, time in ticks.
//! Host independent: the game is reached only through the `Receiver` and `Supply` traits.

use crate::mj::MICRO;

pub const HEAT_PER_MJ: f64 = 0.0023;
pub const MIN_HEAT: f64 = 20.0;
pub const IDEAL_HEAT: f64 = 100.0;
pub const MAX_HEAT: f64 = 250.0;
/// Water cools this many degrees per milli bucket (`BCEnergyRecipes`).
pub const WATER_DEGREES_PER_MB: f64 = 0.0023;
pub const MAX_COOLANT_PER_TICK: i32 = 40;
pub const COMBUSTION_COOLDOWN_RATE: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Redstone,
    Stirling,
    Combustion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Blue,
    Green,
    Yellow,
    Red,
    Overheat,
}

/// A registered fuel: what one milli bucket gives (`FuelProfile`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fuel {
    /// Ticks a bucket of it burns.
    pub ticks_per_bucket: i32,
    pub mj_per_tick: i64,
    pub heat_mj_per_tick: i64,
}

/// BCCE's classic fuels: `oil` at 3 MJ for 10,000 ticks a bucket, `fuel` at 6 MJ for 100,000.
pub const OIL: Fuel = Fuel {
    ticks_per_bucket: 10_000,
    mj_per_tick: 3,
    heat_mj_per_tick: 3,
};
pub const FUEL: Fuel = Fuel {
    ticks_per_bucket: 100_000,
    mj_per_tick: 6,
    heat_mj_per_tick: 6,
};

/// What an engine pushes into, as `MjPort` reaches it. Amounts are microMJ.
pub trait Receiver {
    /// How much of `offered` goes in; `execute` leaves it there.
    fn insert(&mut self, offered: i64, execute: bool) -> i64;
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

    fn pulsed(&self) -> bool {
        self.pulsed
    }
}

/// What the engine has to burn, as the inventories and tanks give it.
pub trait Supply {
    /// The Stirling engine's fuel slot: the burn time of the item in it, 0 for none;
    /// `take` removes one item when there is one.
    fn fuel_item(&mut self, take: bool) -> i32;
    /// The combustion engine's fuel tank: up to `millibuckets` of one fuel, and how many went.
    fn fuel_fluid(&mut self, millibuckets: i32, execute: bool) -> Option<(Fuel, i32)>;
    /// The combustion engine's coolant tank: how much coolant went.
    fn coolant(&mut self, millibuckets: i32, execute: bool) -> i32;
}

/// A supply with nothing in it.
pub struct NoSupply;

impl Supply for NoSupply {
    fn fuel_item(&mut self, _: bool) -> i32 {
        0
    }

    fn fuel_fluid(&mut self, _: i32, _: bool) -> Option<(Fuel, i32)> {
        None
    }

    fn coolant(&mut self, _: i32, _: bool) -> i32 {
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
    pub burn_time: i32,
    pub total_burn_time: i32,
    pub esum: i64,
    /// Combustion: ticks of burn already paid for by consumed fuel.
    pub paid_ticks: f64,
    pub active_power: i64,
    pub active_heat: i64,
    pub penalty_cooling: i32,
    pub was_powered: bool,
    pub stats: Stats,
}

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
            stats: Stats::default(),
        }
    }

    pub fn max_power(&self) -> i64 {
        match self.kind {
            Kind::Redstone => MICRO,
            Kind::Stirling => 1000 * MICRO,
            Kind::Combustion => 10_000 * MICRO,
        }
    }

    pub fn max_power_extracted(&self) -> i64 {
        match self.kind {
            Kind::Redstone => MICRO,
            Kind::Stirling => MICRO,
            Kind::Combustion => 500 * MICRO,
        }
    }

    /// `deltaFuelLeft`, 0 to 100: how much of the item burning is left, and 0 when nothing is.
    pub fn fuel_left(&self) -> i32 {
        if self.total_burn_time > 0 {
            (self.burn_time.saturating_mul(100) / self.total_burn_time).clamp(0, 100)
        } else {
            0
        }
    }

    pub fn explosion_range(&self) -> f32 {
        match self.kind {
            Kind::Redstone => 0.0,
            Kind::Stirling => 2.0,
            Kind::Combustion => 4.0,
        }
    }

    pub fn heat_level(&self) -> f64 {
        (self.heat - MIN_HEAT) / (MAX_HEAT - MIN_HEAT)
    }

    pub fn compute_stage(&self) -> Stage {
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
            Kind::Combustion => match self.stage {
                Stage::Blue => 0.04,
                Stage::Green => 0.05,
                Stage::Yellow => 0.06,
                Stage::Red => 0.07,
                Stage::Overheat => 0.0,
            },
            other => {
                let speed = (0.16 * self.heat_level()).max(0.01) as f32;
                if other == Kind::Redstone {
                    speed / 2.0
                } else {
                    speed
                }
            }
        }
    }

    fn active(&self) -> bool {
        self.penalty_cooling <= 0
    }

    fn should_explode_on_overheat(&self) -> bool {
        match self.kind {
            Kind::Redstone => false,
            Kind::Stirling => self.stirling_explodes,
            Kind::Combustion => true,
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

    fn power_to_extract(&mut self, receiver: &mut dyn Receiver, execute: bool) -> i64 {
        let available = self.extract_power(0, self.max_power_extracted(), false);
        if available <= 0 {
            return 0;
        }
        let accepted = receiver
            .insert(available, false)
            .clamp(0, available);
        if execute && accepted > 0 {
            self.extract_power(accepted, accepted, true);
        }
        accepted
    }

    fn send_power(&mut self, receiver: &mut dyn Receiver) {
        let offered = self.power_to_extract(receiver, false);
        if offered <= 0 {
            return;
        }
        let accepted = receiver
            .insert(offered, true)
            .clamp(0, offered);
        if accepted > 0 {
            self.extract_power(accepted, accepted, true);
        }
    }

    fn update_heat_level(&mut self, powered: bool, supply: &mut dyn Supply) {
        match self.kind {
            Kind::Redstone => {
                self.heat = (self.heat - 0.2).max(MIN_HEAT);
            }
            Kind::Stirling => {
                let level = self.power as f64 / self.max_power() as f64;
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
                    let per_mb = WATER_DEGREES_PER_MB;
                    let required = (extra / per_mb).ceil() as i32;
                    let amount = required.min(MAX_COOLANT_PER_TICK);
                    let drained = supply.coolant(amount, true);
                    self.heat -= (drained as f64 * per_mb).min(extra);
                }
                if self.heat <= MIN_HEAT {
                    if self.penalty_cooling > 0 {
                        self.penalty_cooling -= 1;
                    }
                    self.heat = MIN_HEAT;
                }
            }
        }
    }

    fn engine_update(&mut self, powered: bool, game_time: i64) {
        if !powered && self.power >= MICRO {
            self.power -= MICRO;
        }
        match self.kind {
            Kind::Redstone => {
                if powered {
                    self.add_power(MICRO / 20);
                    if game_time % 16 == 0 && self.heat_level() < 0.8 {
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
                        let error = 3 * self.max_power() / 8 - self.power;
                        let limit = (MICRO - MICRO / 3) * 20;
                        self.esum = (self.esum + error).clamp(-limit, limit);
                        let output = stirling_output(self.power, self.esum);
                        self.output = output;
                        self.add_power(output);
                    }
                }
            }
            Kind::Combustion => {}
        }
    }

    /// One server tick, `TileEngineBase_BC8.update` without its network calls.
    pub fn tick(
        &mut self,
        powered: bool,
        game_time: i64,
        supply: &mut dyn Supply,
        receiver: &mut dyn Receiver,
    ) {
        if self.exploded {
            return;
        }
        self.stats.ticks += 1;
        self.update_heat_level(powered, supply);
        self.stage = self.compute_stage();
        let overheat = self.stage == Stage::Overheat;
        if overheat {
            self.stats.overheat_ticks += 1;
        }
        self.engine_update(powered, game_time);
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
            if self.power_to_extract(receiver, false) > 0 {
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
            self.burn(powered, supply);
            self.explode_if_overheated();
        }
    }

    fn explode_if_overheated(&mut self) -> bool {
        if self.stage == Stage::Overheat && self.should_explode_on_overheat() {
            self.exploded = true;
            self.pumping = false;
            return true;
        }
        false
    }

    /// `TileEngineStone_BC8.burn` and `TileEngineIron_BC8.burn`.
    fn burn(&mut self, powered: bool, supply: &mut dyn Supply) {
        match self.kind {
            Kind::Redstone => {}
            Kind::Stirling => {
                if self.burn_time == 0 && powered {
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
                let mut remaining = 1.0_f64;
                let mut generated = 0.0_f64;
                let mut generated_heat = 0.0_f64;
                if self.paid_ticks > 0.0 {
                    let used = remaining.min(self.paid_ticks);
                    generated += used * self.active_power as f64;
                    generated_heat += used * self.active_heat as f64;
                    self.paid_ticks -= used;
                    remaining -= used;
                }
                while remaining > 1e-9 {
                    let Some((fuel, taken)) = supply.fuel_fluid(1, true) else {
                        break;
                    };
                    if taken <= 0 {
                        break;
                    }
                    self.active_power = fuel.mj_per_tick * MICRO;
                    self.active_heat = fuel.heat_mj_per_tick * MICRO;
                    let per_mb = f64::from(fuel.ticks_per_bucket) / 1000.0;
                    let used = remaining.min(per_mb);
                    generated += used * self.active_power as f64;
                    generated_heat += used * self.active_heat as f64;
                    remaining -= used;
                    self.paid_ticks = per_mb - used;
                }
                if generated > 0.0 {
                    self.output = generated.round() as i64;
                    self.add_power(self.output);
                    self.heat += generated_heat * HEAT_PER_MJ / MICRO as f64;
                }
                if self.paid_ticks < 1e-9 {
                    self.paid_ticks = 0.0;
                }
            }
        }
    }
}

/// `TileEngineStone_BC8.getCurrentOutput`: a PI controller holding the buffer at 3/8 full.
fn stirling_output(power: i64, esum: i64) -> i64 {
    let max = MICRO;
    let min = MICRO / 3;
    let error = 3 * 1000 * MICRO / 8 - power;
    (error + esum / 20).clamp(min, max)
}

/// A supply in memory: a fuel slot, a fuel tank and a coolant tank.
#[derive(Clone, Debug, PartialEq)]
pub struct Tanks {
    pub items: i32,
    pub item_burn_time: i32,
    pub fuel: Option<(&'static Fuel, i32)>,
    pub coolant: i32,
    pub coolant_taken: i32,
}

impl Default for Tanks {
    fn default() -> Self {
        Self {
            items: 0,
            item_burn_time: 0,
            fuel: None,
            coolant: 0,
            coolant_taken: 0,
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

    fn fuel_fluid(&mut self, millibuckets: i32, execute: bool) -> Option<(Fuel, i32)> {
        let (fuel, held) = self.fuel?;
        let taken = millibuckets.min(held).max(0);
        if execute && taken > 0 {
            let left = held - taken;
            self.fuel = (left > 0).then_some((fuel, left));
        }
        Some((*fuel, taken))
    }

    fn coolant(&mut self, millibuckets: i32, execute: bool) -> i32 {
        let taken = millibuckets.min(self.coolant).max(0);
        if execute {
            self.coolant -= taken;
            self.coolant_taken += taken;
        }
        taken
    }
}
