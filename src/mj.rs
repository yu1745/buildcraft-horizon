//! Minecraft Joules, BuildCraft's own energy: amounts are microMJ in an `i64` (`MjAmount`, 1 MJ to a
//! million), so an engine's buffer and its losses are whole numbers however small. The handler trait
//! and the capability key are in `energy`, where the hosts are; this file is what the host-free
//! simulations share.

/// MicroMJ to one MJ (`MjAmount.MICRO_MJ_PER_MJ`).
pub const MICRO: i64 = 1_000_000;
/// MicroMJ to one Forge Energy unit: BCCE's default `MjFeConversion.DEFAULT_MJ_PER_FE`, 1 MJ = 10 FE
/// (and so 10 EU, which Horizon's energy counts the same way).
pub const MICRO_PER_FE: i64 = MICRO / 10;

/// 世界打开时已归一化到万分之一 MJ。独立模拟沿用默认换算。
pub fn micro_per_fe() -> i64 {
    #[cfg(test)]
    { MICRO_PER_FE }
    #[cfg(not(test))]
    { crate::config::get().micro_per_fe }
}

/// A battery, as `MjBattery` holds one: a capacity in microMJ and what is in it. The capacity is
/// fixed at construction, clamped to nothing below zero. Nothing here reaches the game: a machine
/// keeps the numbers in its own storage and hands them over when it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MjBattery {
    capacity: i64,
    micro: i64,
}

impl MjBattery {
    pub fn new(capacity: i64) -> Self {
        Self { capacity: capacity.max(0), micro: 0 }
    }

    /// A battery already holding `micro`, clamped to its capacity (a save that was written by an
    /// older version could hold more).
    pub fn with_stored(capacity: i64, micro: i64) -> Self {
        let mut battery = Self::new(capacity);
        battery.set_stored(micro);
        battery
    }

    pub fn stored(&self) -> i64 {
        self.micro
    }

    pub fn capacity(&self) -> i64 {
        self.capacity
    }

    pub fn is_full(&self) -> bool {
        self.micro >= self.capacity
    }

    /// What it could take right now (`getCapacity - getStored`).
    pub fn room(&self) -> i64 {
        (self.capacity - self.micro).max(0)
    }

    /// `MjBattery.addPower`: adds without checking the capacity, saturating at `i64::MAX`. BCCE
    /// keeps this legacy call for the API's older battery users; the checked call below is what a
    /// receiver uses.
    pub fn add(&mut self, micro: i64, execute: bool) -> i64 {
        if execute && micro > 0 {
            self.micro = self.micro.saturating_add(micro);
        }
        0
    }

    /// `MjBattery.addPowerChecking`: what did not fit, so the caller keeps it.
    pub fn add_checking(&mut self, micro: i64, execute: bool) -> i64 {
        if micro <= 0 || self.capacity <= 0 || self.is_full() {
            return micro.max(0);
        }
        let free = self.room();
        let accepted = micro.min(free);
        if execute && accepted > 0 {
            self.micro += accepted;
        }
        micro - accepted
    }

    /// `extractPower(0, max)` (`extractAll` when `max` is what it holds).
    pub fn extract_all(&mut self) -> i64 {
        let held = self.micro;
        self.micro = 0;
        held
    }

    /// `extractPower(power)`: all of `power` or nothing.
    pub fn extract_exactly(&mut self, power: i64) -> bool {
        self.extract_between(power, power) > 0
    }

    /// `extractPower(min, max)`: nothing below `min`, otherwise up to `max`. Invalid bounds take
    /// nothing, so a bad call cannot turn a subtraction into free energy.
    pub fn extract_between(&mut self, min: i64, max: i64) -> i64 {
        if min < 0 || max < 0 || min > max || self.micro < min {
            return 0;
        }
        let taken = self.micro.min(max);
        self.micro -= taken;
        taken
    }

    /// Stores `micro`, clamped to the capacity.
    pub fn set_stored(&mut self, micro: i64) {
        self.micro = micro.clamp(0, self.capacity.max(0));
    }

    /// `MjBattery.tick`'s power loss: anything above twice the capacity (the legacy overfill
    /// allowance) goes at a thirty-second a tick. The checked API never gets there; an old save
    /// might.
    pub fn tick_loss(&mut self) -> i64 {
        let limit = if self.capacity > i64::MAX / 2 { i64::MAX } else { self.capacity * 2 };
        let excess = (self.micro - limit).max(0);
        if excess == 0 {
            return 0;
        }
        let lost = excess.div_euclid(32) + i64::from(excess.rem_euclid(32) != 0);
        self.micro -= lost;
        lost
    }
}

/// `MjFeConversion.feToMicroMj`: FE to microMJ, saturating where a multiplication would overflow.
pub fn fe_to_micro(fe: i64) -> i64 {
    if fe <= 0 {
        return 0;
    }
    fe.saturating_mul(micro_per_fe())
}

/// `MjFeConversion.microMjToFe`: whole FE, the rest left in the MJ side.
pub fn micro_to_fe(micro: i64) -> i64 {
    if micro <= 0 { 0 } else { micro / micro_per_fe() }
}

/// `MjFormatting.formatMicroMj` with BuildCraft's default presentation: the amount in MJ, at most
/// six decimals, trailing zeros left out and never an exponent.
pub fn format_micro(micro: i64) -> String {
    let micro = micro.max(0);
    let mut fraction = format!("{:06}", micro % MICRO);
    while fraction.ends_with('0') {
        fraction.pop();
    }
    if fraction.is_empty() {
        micro.div_euclid(MICRO).to_string()
    } else {
        format!("{}.{fraction}", micro.div_euclid(MICRO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checked_add_keeps_what_did_not_fit() {
        let mut battery = MjBattery::new(10 * MICRO);
        assert_eq!(battery.add_checking(6 * MICRO, true), 0);
        assert_eq!(battery.stored(), 6 * MICRO);
        assert_eq!(battery.add_checking(6 * MICRO, true), 2 * MICRO);
        assert_eq!(battery.stored(), 10 * MICRO);
        assert!(battery.is_full());
        assert_eq!(battery.add_checking(MICRO, true), MICRO);
        assert_eq!(battery.add_checking(0, true), 0);
        assert_eq!(battery.add_checking(-MICRO, true), 0);
    }

    #[test]
    fn a_simulated_add_changes_nothing() {
        let mut battery = MjBattery::new(10 * MICRO);
        assert_eq!(battery.add_checking(4 * MICRO, false), 0);
        assert_eq!(battery.stored(), 0);
        assert_eq!(battery.add(4 * MICRO, false), 0);
        assert_eq!(battery.stored(), 0);
    }

    #[test]
    fn extracting_below_the_minimum_takes_nothing() {
        let mut battery = MjBattery::with_stored(10 * MICRO, 5 * MICRO);
        assert_eq!(battery.extract_between(6 * MICRO, 7 * MICRO), 0);
        assert_eq!(battery.stored(), 5 * MICRO);
        assert_eq!(battery.extract_between(-1, 1), 0);
        assert_eq!(battery.extract_between(2, 1), 0);
        assert_eq!(battery.extract_between(2 * MICRO, 3 * MICRO), 3 * MICRO);
        assert_eq!(battery.stored(), 2 * MICRO);
        assert!(battery.extract_exactly(2 * MICRO));
        assert_eq!(battery.stored(), 0);
        assert!(!battery.extract_exactly(MICRO));
    }

    #[test]
    fn a_legacy_overfill_loses_a_thirty_second_a_tick() {
        let mut battery = MjBattery::new(2 * MICRO);
        battery.add(4 * MICRO, true);
        assert_eq!(battery.tick_loss(), 0);
        battery.add(MICRO, true);
        assert_eq!(battery.tick_loss(), MICRO.div_euclid(32));
        battery.set_stored(2 * MICRO);
        assert_eq!(battery.tick_loss(), 0);
    }

    #[test]
    fn a_stored_amount_is_clamped_to_the_capacity() {
        let mut battery = MjBattery::with_stored(5 * MICRO, -3);
        assert_eq!(battery.stored(), 0);
        battery.set_stored(9 * MICRO);
        assert_eq!(battery.stored(), 5 * MICRO);
    }

    #[test]
    fn fe_and_mj_convert_at_ten_fe_to_the_mj() {
        assert_eq!(fe_to_micro(10), MICRO);
        assert_eq!(fe_to_micro(1), 100_000);
        assert_eq!(fe_to_micro(-1), 0);
        assert_eq!(micro_to_fe(MICRO), 10);
        assert_eq!(micro_to_fe(99_999), 0);
        assert_eq!(micro_to_fe(-MICRO), 0);
    }

    #[test]
    fn micro_mj_is_written_plain_with_its_zeros_left_out() {
        assert_eq!(format_micro(35 * MICRO), "35");
        assert_eq!(format_micro(0), "0");
        assert_eq!(format_micro(10_000), "0.01");
        assert_eq!(format_micro(1), "0.000001");
        assert_eq!(format_micro(12_345_678), "12.345678");
        assert_eq!(format_micro(1_000 * MICRO), "1000");
        assert_eq!(format_micro(-5), "0");
    }
}
