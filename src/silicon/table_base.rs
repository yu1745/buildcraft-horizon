//! Host-independent `TileLaserTableBase`: energy storage, target, rolling average, ledger words
//! and the rule that a zero target clears power and average. Work package 25 builds its tables on
//! this; only the assembly table has behaviour in this package.

use super::laser::AverageLong;

/// `TileLaserTableBase.avgPower = new AverageLong(120)`.
pub const AVERAGE_WINDOW: usize = 120;
/// `TileLaserTableBase.MJ_FLOW_ROUND` (0.1 MJ).
pub const MJ_FLOW_ROUND: i64 = 100_000;
/// The four non-assembly laser table ids, reserved for package 25.
pub const RESERVED_TABLES: [&str; 4] = [
    "buildcraftsilicon:charging_table",
    "buildcraftsilicon:integration_table",
    "buildcraftsilicon:advanced_crafting_table",
    "buildcraftsilicon:programming_table",
];

/// The energy and ledger state every laser table shares.
#[derive(Clone, Debug)]
pub struct LaserTableBase {
    pub power: i64,
    pub target: i64,
    pub average: AverageLong,
}

impl LaserTableBase {
    pub fn new() -> Self {
        Self { power: 0, target: 0, average: AverageLong::new(AVERAGE_WINDOW) }
    }

    pub fn from_power(power: i64) -> Self {
        let mut base = Self::new();
        base.power = power.max(0);
        base
    }

    /// `getDirectPowerRequested`: `max(0, target - power)`.
    pub fn requested(&self) -> i64 {
        (self.target - self.power).max(0)
    }

    /// The MJ capacity: `max(power, target)`.
    pub fn capacity(&self) -> i64 {
        self.power.max(self.target).max(0)
    }

    /// The `api2LaserPort.insert`: take at most the current request and push it into the
    /// average when executed.
    pub fn receive(&mut self, offered: i64) -> i64 {
        let accepted = offered.max(0).min(self.requested());
        if accepted > 0 {
            self.power += accepted;
            self.average.push(accepted);
        }
        accepted
    }

    /// `TileLaserTableBase.update`: advance the ring, then clear while there is no target.
    pub fn tick(&mut self) {
        if self.target <= 0 {
            self.power = 0;
            if !self.average.is_zero() {
                self.average.clear();
            }
            return;
        }
        self.average.tick();
    }

    pub fn set_target(&mut self, target: i64) {
        self.target = target.max(0);
    }

    /// `TileLaserTableBase.writePayload`'s MJ flow rounding (0.1 MJ units).
    pub fn ledger_average(&self) -> i32 {
        let average = self.average.get_average();
        let rounded = average.round() as i64;
        let div = rounded / MJ_FLOW_ROUND;
        let rem = rounded % MJ_FLOW_ROUND;
        (div + i64::from(rem > MJ_FLOW_ROUND / 2)) as i32
    }

    pub fn ledger_average_micro(&self) -> i64 {
        i64::from(self.ledger_average()) * MJ_FLOW_ROUND
    }
}

impl Default for LaserTableBase {
    fn default() -> Self {
        Self::new()
    }
}

