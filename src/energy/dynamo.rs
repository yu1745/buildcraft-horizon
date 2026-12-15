//! The MJ dynamo's simulation (`TileDynamoMJ`), with no reference to the game.
//!
//! It takes Minecraft Joules into a battery and turns them into Forge Energy ten at a time: a
//! burn tick takes at most the generator's rate out of the battery, gives the same number of FE to
//! the buffer, adds heat, and remembers the output for its ledger. A powered dynamo starts a
//! piston stroke when it has both FE to push and somewhere to push it; each stroke pushes the
//! buffer into the block it faces. Unpowered, it leaks one FE a tick from the buffer (BCCE's
//! `engineUpdate`) and cools. Its heat is capped at 200 °C, below the 215.5 °C where the base
//! engine would overheat, so it never explodes.
//!
//! The numbers are `TileDynamoMJ`'s, in microMJ and whole FE.

use crate::energy::engine::Stage;
use crate::mj::MICRO;

/// The buffer's size, FE (`TileDynamoMJ.MAX_FE`).
pub const MAX_FE: i32 = 10_000;
/// The MJ battery's size, microMJ (`TileDynamoMJ.MAX_MJ`).
pub const MAX_MJ: i64 = 1_000 * MICRO;
/// Heat a burn tick adds, and its ceiling (`TileDynamoMJ.HEAT_RATE`, the 200 below the base
/// engine's 250).
pub const HEAT_RATE: f64 = 0.06;
pub const MAX_HEAT: f64 = 200.0;
/// Heat a tick takes off while above ambient (`TileDynamoMJ.COOLDOWN_RATE`).
pub const COOLDOWN_RATE: f64 = 0.01;
/// The base conversion rate, microMJ a tick (`ConverterUpgradeInventory.BASE_RATE`).
pub const BASE_RATE: i64 = 4 * MICRO;
/// How many dynamos of the same direction a push passes through (`getMaxChainLength`).
pub const MAX_CHAIN: usize = 3;
/// How many gear slots share the rate (`ConverterUpgradeInventory.UPGRADE_SLOTS`).
pub const UPGRADE_SLOTS: usize = 4;

/// What a dynamo pushes its FE into, as the game reaches it.
pub trait FeSink {
    /// How much FE it could take now.
    fn room(&mut self) -> i64;
    /// Puts up to `fe` in; `execute` leaves it there. Answers what it took.
    fn insert(&mut self, fe: i64, execute: bool) -> i64;
}

/// One dynamo's state, as its saved compound holds it.
#[derive(Clone, Copy, Debug)]
pub struct Dynamo {
    /// Degrees Celsius.
    pub heat: f64,
    /// Forge Energy in the buffer.
    pub fe: i32,
    /// MicroMJ in the battery.
    pub mj: i64,
    /// 0 to 1 through a piston stroke.
    pub progress: f32,
    /// 0 idle, 1 pushing, 2 returning.
    pub part: u8,
    pub stage: Stage,
    pub pumping: bool,
    /// FE made by the last burn tick (`currentOutput`; 0 when none).
    pub output: i64,
    /// The rate the last tick used, microMJ; `tick` sets it from the gears.
    mj_rate: i64,
}

impl PartialEq for Dynamo {
    /// Equal when what a tick can change is equal; the rate comes from the gear slots, not from
    /// this state.
    fn eq(&self, other: &Self) -> bool {
        self.heat == other.heat
            && self.fe == other.fe
            && self.mj == other.mj
            && self.progress == other.progress
            && self.part == other.part
            && self.stage == other.stage
            && self.pumping == other.pumping
            && self.output == other.output
    }
}

impl Dynamo {
    pub fn new() -> Self {
        Self {
            heat: super::engine::MIN_HEAT,
            fe: 0,
            mj: 0,
            progress: 0.0,
            part: 0,
            stage: Stage::Blue,
            pumping: false,
            output: 0,
            mj_rate: BASE_RATE,
        }
    }

    /// `getHeatLevel`: 0 at the base engine's 20 °C, 1 at its 250 °C.
    pub fn heat_level(&self) -> f64 {
        (self.heat - super::engine::MIN_HEAT) / (super::engine::MAX_HEAT - super::engine::MIN_HEAT)
    }

    /// `TileEngineBase_BC8.computePowerStage`.
    pub fn stage_of(heat: f64) -> Stage {
        let level = (heat - super::engine::MIN_HEAT) / (super::engine::MAX_HEAT - super::engine::MIN_HEAT);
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

    /// The stage's index, 0 blue to 4 overheated: the client's speed table and the renderer's
    /// strip column.
    pub fn stage_index(stage: Stage) -> usize {
        match stage {
            Stage::Blue => 0,
            Stage::Green => 1,
            Stage::Yellow => 2,
            Stage::Red => 3,
            Stage::Overheat => 4,
            Stage::Black => 5,
        }
    }

    /// `TileDynamoMJ.getPistonSpeed`: the stage's fraction of a stroke a tick.
    pub fn piston_speed(&self) -> f32 {
        match self.stage {
            Stage::Blue => 0.04,
            Stage::Green => 0.05,
            Stage::Yellow => 0.06,
            Stage::Red => 0.07,
            Stage::Overheat | Stage::Black => 0.0,
        }
    }

    /// `isBurning`: there is MJ to convert and redstone is on.
    pub fn is_burning(&self, powered: bool) -> bool {
        self.mj > 0 && powered
    }

    /// `getPowerLevel`: the buffer's share of its size.
    pub fn power_level(&self) -> f64 {
        f64::from(self.fe) / f64::from(MAX_FE)
    }

    /// `updateHeatLevel`: cools toward ambient, then recomputes the stage.
    fn cool(&mut self) {
        if self.heat > super::engine::MIN_HEAT {
            self.heat = (self.heat - COOLDOWN_RATE).max(super::engine::MIN_HEAT);
        }
        self.stage = Self::stage_of(self.heat);
    }

    /// `extractPower`: up to `max` FE out (at most the generator's rate), or nothing below `min`.
    pub fn extract_fe(&mut self, min: i64, max: i64, execute: bool) -> i64 {
        let rate = i64::from(self.max_extract());
        if min < 0 || max < min || i64::from(self.fe) < min {
            return 0;
        }
        let actual = max.min(rate);
        if actual < min {
            return 0;
        }
        let taken = i64::from(self.fe).min(actual);
        if execute && taken > 0 {
            self.fe -= i32::try_from(taken).unwrap_or(self.fe);
        }
        taken
    }

    /// The most one push or burn moves, in FE: the conversion rate (`maxPowerExtracted`).
    fn max_extract(&self) -> i32 {
        i32::try_from(self.mj_rate / crate::mj::micro_per_fe()).unwrap_or(i32::MAX)
    }

    /// The generator's rate is set by its gears; `tick` takes it so the rate is not stored twice.
    pub fn tick(&mut self, powered: bool, rate_micro: i64, sink: &mut dyn FeSink) {
        self.mj_rate = rate_micro.max(0);
        self.output = 0;
        // `engineUpdate`: an unpowered dynamo leaks one FE a tick.
        if !powered && self.fe > 0 {
            self.fe -= 1;
        }
        self.cool();
        // `update()`'s stroke: a stroke in progress advances; otherwise a powered dynamo with FE
        // to push and a receiver with room begins one.
        let offered = i64::from(self.fe).min(i64::from(self.max_extract()));
        if self.part != 0 {
            self.progress += self.piston_speed();
            if self.progress > 0.5 && self.part == 1 {
                self.part = 2;
            } else if self.progress >= 1.0 {
                self.progress = 0.0;
                self.part = 0;
            }
        } else if powered && offered > 0 && sink.room() > 0 {
            self.part = 1;
            self.pumping = true;
        } else {
            self.pumping = false;
        }
        if powered && offered > 0 {
            let accepted = sink.insert(offered, true).clamp(0, offered);
            self.fe -= i32::try_from(accepted).unwrap_or(self.fe);
            self.fe = self.fe.max(0);
        }
        self.burn(powered);
    }

    /// `TileDynamoMJ.burn`: converts the battery into the buffer, at most one rate a tick and only
    /// while there is room.
    fn burn(&mut self, powered: bool) {
        if !powered || self.fe >= MAX_FE {
            return;
        }
        let storable = (self.mj / crate::mj::micro_per_fe()).max(0);
        let max_fe = i64::from(self.max_extract())
            .min(storable)
            .min(i64::from(MAX_FE - self.fe));
        if max_fe <= 0 {
            return;
        }
        let cost = max_fe.saturating_mul(crate::mj::micro_per_fe());
        if cost > 0 && self.mj >= cost {
            self.mj -= cost;
            self.fe += i32::try_from(max_fe).unwrap_or(0);
            self.output = max_fe;
            self.heat = (self.heat + HEAT_RATE).min(MAX_HEAT);
        }
    }

}

impl Default for Dynamo {
    fn default() -> Self {
        Self::new()
    }
}

/// What the four gear slots make the rate, `ConverterUpgradeInventory.maxMicroMjPerTick`: the base
/// rate plus each installed gear's bonus, counting at most four gears, and (for old saves with
/// stacks) the rest of a stack's count against the spare upgrade capacity. `count` is how many
/// items the slot holds.
pub fn rate_micro<T>(
    slots: &[Option<T>],
    bonus: impl Fn(&T) -> Option<i64>,
    count: impl Fn(&T) -> i64,
) -> i64 {
    let mut rate = BASE_RATE;
    let mut remaining = UPGRADE_SLOTS;
    for slot in slots.iter().take(UPGRADE_SLOTS) {
        if let Some(item) = slot
            && let Some(bonus) = bonus(item)
        {
            rate += bonus;
            remaining -= 1;
        }
    }
    for slot in slots.iter().take(UPGRADE_SLOTS) {
        if remaining == 0 {
            break;
        }
        if let Some(item) = slot
            && let Some(bonus) = bonus(item)
        {
            let extra = remaining.min((count(item) - 1).max(0) as usize);
            rate += bonus * extra as i64;
            remaining -= extra;
        }
    }
    rate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Gear(i64, i64);

    fn rate(slots: &[Option<Gear>]) -> i64 {
        rate_micro(slots, |gear| Some(gear.0), |gear| gear.1)
    }

    #[test]
    fn the_base_rate_is_four_mj_a_tick_and_gears_add_to_it() {
        assert_eq!(rate(&[]), 4 * MICRO);
        assert_eq!(rate(&[None, None, None, None]), 4 * MICRO);
        let iron = Gear(2 * MICRO, 1);
        let gold = Gear(3 * MICRO, 1);
        assert_eq!(rate(&[Some(iron); 4]), 12 * MICRO);
        assert_eq!(rate(&[Some(gold); 4]), 16 * MICRO);
        assert_eq!(rate(&[Some(iron), Some(gold)]), 4 * MICRO + 5 * MICRO);
        // Only four gears count, however many slots are asked about.
        assert_eq!(rate(&[Some(gold); 9]), 16 * MICRO);
        // An old save's stacked gears still count, up to the four.
        assert_eq!(rate(&[Some(Gear(2 * MICRO, 3))]), 10 * MICRO);
        assert_eq!(rate(&[Some(Gear(3 * MICRO, 3)), Some(iron)]), 15 * MICRO);
    }

    struct Sink {
        room: i64,
        accepted: i64,
    }

    impl FeSink for Sink {
        fn room(&mut self) -> i64 {
            self.room
        }
        fn insert(&mut self, fe: i64, execute: bool) -> i64 {
            let took = fe.min(self.accepted).clamp(0, self.room);
            if execute {
                self.room -= took;
            }
            took
        }
    }

    fn charged(mj: i64) -> Dynamo {
        Dynamo { mj, ..Dynamo::new() }
    }

    #[test]
    fn a_powered_dynamo_turns_four_mj_a_tick_into_forty_fe() {
        let mut dynamo = charged(100 * MICRO);
        let mut sink = Sink { room: MAX_FE.into(), accepted: 1 << 30 };
        // The first tick has nothing in the buffer to push yet; it burns a rate.
        dynamo.tick(true, 4 * MICRO, &mut sink);
        assert_eq!(dynamo.fe, 40);
        assert_eq!(dynamo.mj, 96 * MICRO);
        assert_eq!(dynamo.output, 40);
        assert_eq!(dynamo.stage, Stage::Blue);
        assert!((dynamo.heat - 20.06).abs() < 1e-9);
        assert_eq!(dynamo.part, 0);
        assert!(!dynamo.pumping);
        // The next tick pushes the 40 FE and burns another forty.
        dynamo.tick(true, 4 * MICRO, &mut sink);
        assert_eq!(dynamo.part, 1);
        assert!(dynamo.pumping);
        assert_eq!(dynamo.fe, 40);
        assert_eq!(dynamo.mj, 92 * MICRO);
        assert_eq!(sink.room, i64::from(MAX_FE) - 40);
        // Forty FE is exactly one rate: one MJ is ten FE, no loss and no gain.
        assert_eq!(100 * MICRO - dynamo.mj, 8 * MICRO);
        assert_eq!(dynamo.fe, 40);
    }

    #[test]
    fn a_full_buffer_burns_nothing() {
        let mut dynamo = charged(100 * MICRO);
        dynamo.fe = MAX_FE;
        let mut sink = Sink { room: 0, accepted: 0 };
        dynamo.tick(true, 4 * MICRO, &mut sink);
        assert_eq!(dynamo.mj, 100 * MICRO);
        assert_eq!(dynamo.output, 0);
        assert_eq!(dynamo.heat, 20.0);
    }

    #[test]
    fn an_unpowered_dynamo_leaks_one_fe_a_tick() {
        let mut dynamo = charged(100 * MICRO);
        dynamo.fe = 5;
        let mut sink = Sink { room: 1 << 30, accepted: 1 << 30 };
        dynamo.tick(false, 4 * MICRO, &mut sink);
        assert_eq!(dynamo.fe, 4);
        assert_eq!(dynamo.mj, 100 * MICRO);
        assert_eq!(dynamo.output, 0);
        assert_eq!(sink.room, 1 << 30);
    }

    #[test]
    fn heat_rises_sixty_hundredths_a_burn_and_cools_ten_thousandths_a_tick() {
        let mut dynamo = charged(1_000 * MICRO);
        let mut sink = Sink { room: 1 << 30, accepted: 1 << 30 };
        for _ in 0..100 {
            dynamo.tick(true, 4 * MICRO, &mut sink);
        }
        assert!((dynamo.heat - (20.0 + 6.0 - 0.99)).abs() < 1e-6, "heat {}", dynamo.heat);
        assert_eq!(dynamo.stage, Stage::Blue);
        // Heat never passes 200 °C, and the base engine's overheat begins at 215.5 °C.
        dynamo.heat = 199.99;
        dynamo.tick(true, 4 * MICRO, &mut sink);
        assert_eq!(dynamo.heat, 200.0);
        assert_eq!(dynamo.stage, Stage::Red);
        dynamo.heat = 200.0;
        dynamo.mj = 0;
        for _ in 0..10 {
            dynamo.tick(true, 4 * MICRO, &mut sink);
        }
        assert!(dynamo.heat < 200.0);
    }

    #[test]
    fn the_stage_follows_the_base_engines_thresholds() {
        assert_eq!(Dynamo::stage_of(20.0), Stage::Blue);
        assert_eq!(Dynamo::stage_of(77.4), Stage::Blue);
        assert_eq!(Dynamo::stage_of(77.5), Stage::Green);
        assert_eq!(Dynamo::stage_of(135.0), Stage::Yellow);
        assert_eq!(Dynamo::stage_of(192.5), Stage::Red);
        assert_eq!(Dynamo::stage_of(215.5), Stage::Overheat);
        assert_eq!(Dynamo::stage_index(Stage::Red), 3);
    }

    #[test]
    fn a_stroke_walks_to_one_and_starts_again() {
        let mut dynamo = charged(1_000 * MICRO);
        dynamo.fe = 100;
        dynamo.part = 2;
        dynamo.progress = 0.99;
        dynamo.heat = 20.0;
        let mut sink = Sink { room: 1 << 30, accepted: 0 };
        dynamo.tick(true, 4 * MICRO, &mut sink);
        assert_eq!(dynamo.progress, 0.0);
        assert_eq!(dynamo.part, 0);
        assert_eq!(dynamo.piston_speed(), 0.04);
    }

    #[test]
    fn a_receiver_that_takes_part_keeps_the_rest() {
        let mut dynamo = charged(100 * MICRO);
        dynamo.fe = 100;
        let mut sink = Sink { room: 1 << 30, accepted: 40 };
        dynamo.tick(true, 4 * MICRO, &mut sink);
        // The push took forty; the burn put forty back.
        assert_eq!(dynamo.fe, 100 - 40 + 40);
        assert_eq!(sink.room, (1 << 30) - 40);
    }
}
