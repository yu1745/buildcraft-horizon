//! `IRobotBuilderTarget` as pure data: what a robot may reserve from a builder, the energy a
//! task costs in the robots' unit (1/100 MJ), and the outcome of executing it.
//!
//! Work package 28 owns the robot entity, its pathfinding and its cargo. This module only owns
//! the contract between a builder and a robot so both can be tested without the host.

use std::collections::BTreeSet;

use super::snapshot::rules::{FluidAmount, Stack};

pub const PLACEMENT_MIN_100: i64 = 8;
pub const PLACEMENT_PER_BLOCK_100: i64 = 10;
pub const BREAKING_MIN_100: i64 = 16;
pub const BREAKING_MAX_EXTRA_100: i64 = 10_000;
pub const ROBOT_DEFAULT_SLOTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildKind {
    Break,
    Place,
}

/// A task a robot reserved from a builder. `items` and `fluids` are the requirements as of
/// reservation; `execute` re-reads the live world and blueprint before committing, as BCCE does.
#[derive(Clone, Debug, PartialEq)]
pub struct RobotBuildTask {
    pub target: [i32; 3],
    pub kind: BuildKind,
    pub cost_100: i64,
    pub items: Vec<Stack>,
    pub fluids: Vec<FluidAmount>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Committed,
    Noop,
    Failed,
}

/// Robot energy in 1/100 MJ: placement is `max(8, ceil(distance * 10))`.
pub fn placement_cost_100(from: [i32; 3], to: [i32; 3]) -> i64 {
    let dx = f64::from(to[0] - from[0]);
    let dy = f64::from(to[1] - from[1]);
    let dz = f64::from(to[2] - from[2]);
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    ((distance * PLACEMENT_PER_BLOCK_100 as f64).ceil() as i64).max(PLACEMENT_MIN_100)
}

/// Robot energy for excavating a block of `hardness` from `from` at `to`:
/// `max(16, placement_cost + min(round(breakMj * 100), 10000))`.
pub fn breaking_cost_100(from: [i32; 3], to: [i32; 3], hardness: f32, mining_multiplier: f64) -> i64 {
    let hardness = if hardness.is_finite() { f64::from(hardness).max(0.0) } else { 0.0 };
    let mining = if mining_multiplier.is_finite() { mining_multiplier.max(0.0) } else { 1.0 };
    let break_mj = 32.0 * (hardness + 1.0) * mining;
    let extra = (break_mj * 100.0).round().clamp(0.0, BREAKING_MAX_EXTRA_100 as f64) as i64;
    (placement_cost_100(from, to) + extra).max(BREAKING_MIN_100)
}

/// Which robot owns which target; one target may only be reserved once.
#[derive(Default)]
pub struct Reservations {
    by_target: std::collections::BTreeMap<[i32; 3], u64>,
}

impl Reservations {
    pub fn owner(&self, target: [i32; 3]) -> Option<u64> {
        self.by_target.get(&target).copied()
    }

    /// Reserves a batch for `robot`; a target already owned by another robot or repeated in the
    /// batch is left out. The builder's own position is never a target.
    pub fn reserve(
        &mut self,
        robot: u64,
        builder: [i32; 3],
        targets: impl IntoIterator<Item = ([i32; 3], BuildKind)>,
        max: usize,
    ) -> Vec<[i32; 3]> {
        let mut taken = Vec::new();
        let mut seen = BTreeSet::new();
        for (target, _) in targets {
            if taken.len() >= max || target == builder || !seen.insert(target) {
                continue;
            }
            match self.by_target.get(&target) {
                Some(owner) if *owner != robot => continue,
                Some(_) => continue,
                None => {
                    self.by_target.insert(target, robot);
                    taken.push(target);
                }
            }
        }
        taken
    }

    /// Drops every reservation held by `robot`, or only `target` when one is named.
    pub fn release(&mut self, robot: u64, target: Option<[i32; 3]>) {
        match target {
            Some(target) => {
                if self.by_target.get(&target) == Some(&robot) {
                    self.by_target.remove(&target);
                }
            }
            None => self.by_target.retain(|_, owner| *owner != robot),
        }
    }
}

pub fn is_robot_slot_target(builder: [i32; 3], target: [i32; 3]) -> bool {
    builder != target
}
