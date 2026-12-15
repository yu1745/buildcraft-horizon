//! `IRobotBuilderTarget` as pure data: what a robot may reserve from a builder, the energy a
//! task costs in the robots' unit (1/100 MJ), and the outcome of executing it.
//!
//! Work package 28 owns the robot entity, its pathfinding and its cargo. This module only owns
//! the contract between a builder and a robot so both can be tested without the host. The
//! rules follow BCCE's `BlueprintBuilder.reserveNextRobotTasks` and `buildRobotTaskResult`:
//! the builder's box, order, checks and permissions stay authoritative; a robot's serialized
//! task is only a hint that is re-validated against the live view before anything changes.

use std::collections::BTreeSet;

use super::snapshot::rules::{FluidAmount, Stack};
use super::task;

pub const PLACEMENT_MIN_100: i64 = 8;
pub const PLACEMENT_PER_BLOCK_100: i64 = 10;
pub const BREAKING_MIN_100: i64 = 16;
pub const BREAKING_MAX_EXTRA_100: i64 = 10_000;
pub const ROBOT_DEFAULT_SLOTS: usize = 4;
pub const ROBOT_DEFAULT_STACK: i32 = 64;
pub const ROBOT_MAX_CARRIED_ITEMS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildKind {
    Break,
    Place,
}

/// A rectangle a robot may work in, in world block coordinates (inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub low: [i32; 3],
    pub high: [i32; 3],
}

impl Zone {
    pub fn new(low: [i32; 3], high: [i32; 3]) -> Self {
        Self {
            low: [low[0].min(high[0]), low[1].min(high[1]), low[2].min(high[2])],
            high: [low[0].max(high[0]), low[1].max(high[1]), low[2].max(high[2])],
        }
    }

    pub fn contains(&self, at: [i32; 3]) -> bool {
        (0..3).all(|axis| at[axis] >= self.low[axis] && at[axis] <= self.high[axis])
    }
}

/// A task a robot reserved from a builder. `items` and `fluids` are the requirements as of
/// reservation; `execute_task` re-reads the live world and blueprint before committing, as BCCE
/// does. Robot tasks never carry fluid requirements: BCCE's `makeRobotTask` returns nothing
/// for a cell that needs a fluid, so `fluids` is kept empty and exists for the task shape.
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
/// `max(16, placement_cost + min(round(breakMj * 100), 10000))` where `breakMj` is BCCE's
/// `computeBlockBreakPower`: `floor(32 * (hardness + 1) * miningMultiplier)`, at least 1 MJ.
pub fn breaking_cost_100(from: [i32; 3], to: [i32; 3], hardness: f32, mining_multiplier: f64) -> i64 {
    let hardness = if hardness.is_finite() { f64::from(hardness).max(0.0) } else { 0.0 };
    let mining = if mining_multiplier.is_finite() { mining_multiplier.max(0.0) } else { 1.0 };
    let break_mj = (32.0 * (hardness + 1.0) * mining).floor().max(1.0);
    let extra = break_mj.round().clamp(0.0, BREAKING_MAX_EXTRA_100 as f64) as i64;
    (placement_cost_100(from, to) + extra).max(BREAKING_MIN_100)
}

/// The same item and components. `data` is the serialized item NBT, if any.
pub fn same_stack(first: &Stack, second: &Stack) -> bool {
    first.item == second.item && first.data == second.data
}

/// `StackUtil.mergeSameItems` / `RequirementStacks.mergeRequirement`: merge same item and
/// components in first-seen order, dropping empty stacks.
pub fn merge_requirements(stacks: &[Stack]) -> Vec<Stack> {
    let mut merged: Vec<Stack> = Vec::new();
    for stack in stacks {
        if stack.count <= 0 {
            continue;
        }
        if let Some(existing) = merged.iter_mut().find(|known| same_stack(known, stack)) {
            existing.count = existing.count.saturating_add(stack.count);
        } else {
            merged.push(stack.clone());
        }
    }
    merged
}

/// `BlueprintBuilder.splitRequirements`: split every stack into pieces no larger than the
/// allowed stack size, preserving order.
pub fn split_requirements(merged: &[Stack], max_stack: i32) -> Vec<Stack> {
    let limit = max_stack.max(1);
    let mut split = Vec::new();
    for stack in merged {
        let mut left = stack.count.max(0);
        while left > 0 {
            let mut copy = stack.clone();
            copy.count = limit.min(left);
            left -= copy.count;
            split.push(copy);
        }
    }
    split
}

/// A robot's cargo as pure data: fixed slots, a stack limit per item and active contents.
#[derive(Clone, Debug, PartialEq)]
pub struct Cargo {
    pub slots: usize,
    pub max_stack: i32,
    pub contents: Vec<Option<Stack>>,
}

impl Cargo {
    pub fn new(slots: usize, max_stack: i32) -> Self {
        Self { slots, max_stack: max_stack.max(1), contents: vec![None; slots] }
    }

    pub fn from_contents(slots: usize, max_stack: i32, contents: Vec<Option<Stack>>) -> Self {
        let mut cargo = Self::new(slots, max_stack);
        for (slot, stack) in contents.into_iter().enumerate().take(slots) {
            cargo.contents[slot] = stack.filter(|stack| stack.count > 0);
        }
        cargo
    }

    pub fn total_items(&self) -> i32 {
        self.contents.iter().flatten().map(|stack| stack.count.max(0)).sum()
    }

    pub fn count(&self, wanted: &Stack) -> i32 {
        self.contents
            .iter()
            .flatten()
            .filter(|stack| same_stack(stack, wanted))
            .map(|stack| stack.count.max(0))
            .sum()
    }

    pub fn has(&self, requirements: &[Stack]) -> bool {
        let merged = merge_requirements(requirements);
        merged.iter().all(|wanted| self.count(wanted) >= wanted.count)
    }

    /// Removes `requirements` across slots. Returns false and leaves the cargo untouched when
    /// anything is short.
    pub fn consume(&mut self, requirements: &[Stack]) -> bool {
        let merged = merge_requirements(requirements);
        if !merged.iter().all(|wanted| self.count(wanted) >= wanted.count) {
            return false;
        }
        for wanted in &merged {
            let mut left = wanted.count;
            for slot in &mut self.contents {
                if left <= 0 {
                    break;
                }
                let Some(stack) = slot else { continue };
                if !same_stack(stack, wanted) {
                    continue;
                }
                let take = left.min(stack.count);
                stack.count -= take;
                left -= take;
                if stack.count <= 0 {
                    *slot = None;
                }
            }
        }
        true
    }
}

/// The live builder as a robot sees it. A host adapter implements this over its runtime and
/// level; the unit tests implement it over a small in-memory world.
pub trait RobotBuilderView {
    type Saved;

    fn can_robots_build(&self) -> bool;
    fn builder_pos(&self) -> [i32; 3];
    fn contains(&self, at: [i32; 3]) -> bool;
    fn can_excavate(&self) -> bool;
    fn need_material(&self) -> bool;
    fn break_order(&self) -> &[[i32; 3]];
    fn place_order(&self) -> &[[i32; 3]];
    /// True when one of the builder's own queued tasks already owns `at`.
    fn is_busy(&self, at: [i32; 3]) -> bool;

    /// Re-reads the world at `at` and returns its classification (`task::CHECK_*`).
    fn check(&mut self, at: [i32; 3]) -> u8;
    fn is_empty(&self, at: [i32; 3]) -> bool;
    fn is_block_correct(&self, at: [i32; 3]) -> bool;
    fn can_place(&self, at: [i32; 3]) -> bool;
    fn is_ready_to_place(&self, at: [i32; 3]) -> bool;
    /// The current cell's canonical placement requirements (unmerged is fine).
    fn requirements(&self, at: [i32; 3]) -> Vec<Stack>;
    fn requires_fluid(&self, at: [i32; 3]) -> bool;
    fn hardness(&self, at: [i32; 3]) -> f32;
    /// Fluid, unbreakable block, or permission refused.
    fn break_denied(&self, at: [i32; 3]) -> bool;
    /// Placement permission refused, including the protected second half of a door or bed.
    fn place_denied(&self, at: [i32; 3]) -> bool;
    fn schematic_air(&self, at: [i32; 3]) -> bool;

    fn capture_block(&self, at: [i32; 3]) -> Self::Saved;
    fn restore_block(&mut self, at: [i32; 3], saved: Self::Saved);
    fn break_block(&mut self, at: [i32; 3]) -> bool;
    /// Performs the schematic build; may partially mutate before returning false.
    fn build_block(&mut self, at: [i32; 3]) -> bool;
}

/// Which robot owns which target; one target may only be reserved once.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Reservations {
    by_target: std::collections::BTreeMap<[i32; 3], u64>,
}

impl Reservations {
    pub fn owner(&self, target: [i32; 3]) -> Option<u64> {
        self.by_target.get(&target).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.by_target.is_empty()
    }

    pub fn len(&self) -> usize {
        self.by_target.len()
    }

    /// Claims one target for `robot`, unless any robot already owns it.
    pub fn try_reserve(&mut self, robot: u64, target: [i32; 3]) -> bool {
        if self.by_target.contains_key(&target) {
            return false;
        }
        self.by_target.insert(target, robot);
        true
    }

    /// Reserves a batch for `robot`; a target already owned by any robot or repeated in the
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
            if self.try_reserve(robot, target) {
                taken.push(target);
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

fn can_robot_work_at<V: RobotBuilderView>(
    view: &V,
    reservations: &Reservations,
    builder: [i32; 3],
    zone: Option<Zone>,
    at: [i32; 3],
) -> bool {
    is_robot_slot_target(builder, at)
        && zone.is_none_or(|zone| zone.contains(at))
        && !view.is_busy(at)
        && reservations.owner(at).is_none()
}

fn make_break_task<V: RobotBuilderView>(
    view: &mut V,
    reservations: &mut Reservations,
    robot: u64,
    at: [i32; 3],
) -> Option<RobotBuildTask> {
    if view.break_denied(at) {
        return None;
    }
    if !reservations.try_reserve(robot, at) {
        return None;
    }
    let cost_100 = breaking_cost_100(view.builder_pos(), at, view.hardness(at), 1.0);
    Some(RobotBuildTask {
        target: at,
        kind: BuildKind::Break,
        cost_100,
        items: Vec::new(),
        fluids: Vec::new(),
    })
}

fn make_place_task<V: RobotBuilderView>(
    view: &mut V,
    reservations: &mut Reservations,
    robot: u64,
    at: [i32; 3],
    cargo_slots: usize,
    max_stack: i32,
) -> Option<RobotBuildTask> {
    if view.place_denied(at) || view.requires_fluid(at) {
        return None;
    }
    let items = if view.need_material() { merge_requirements(&view.requirements(at)) } else { Vec::new() };
    if items.len() > cargo_slots || items.iter().any(|stack| stack.count > max_stack) {
        return None;
    }
    if !reservations.try_reserve(robot, at) {
        return None;
    }
    Some(RobotBuildTask {
        target: at,
        kind: BuildKind::Place,
        cost_100: placement_cost_100(view.builder_pos(), at),
        items,
        fluids: Vec::new(),
    })
}

/// `BlueprintBuilder.reserveNextRobotTasks`: first the queued excavations when excavation is
/// enabled, and if none are available a batch of ready placements in blueprint order. Every
/// bound is enforced here: zone, builder position, existing claims, busy targets, excavation
/// permission, fluids, unbreakable blocks, merged stack limits, cargo slots and carried items.
#[allow(clippy::too_many_arguments)]
pub fn reserve_batch<V: RobotBuilderView>(
    view: &mut V,
    reservations: &mut Reservations,
    robot: u64,
    zone: Option<Zone>,
    cargo_slots: usize,
    max_stack: i32,
    max_items: usize,
    max_tasks: usize,
) -> Vec<RobotBuildTask> {
    if !view.can_robots_build() || max_items == 0 {
        return Vec::new();
    }
    let builder = view.builder_pos();
    let max_tasks = max_tasks.max(1);
    let mut tasks = Vec::new();

    if view.can_excavate() {
        let order = view.break_order().to_vec();
        for at in order {
            if tasks.len() >= max_tasks {
                break;
            }
            if !can_robot_work_at(view, reservations, builder, zone, at) {
                continue;
            }
            if view.check(at) != task::CHECK_TO_BREAK {
                continue;
            }
            if let Some(task) = make_break_task(view, reservations, robot, at) {
                tasks.push(task);
            }
        }
        if !tasks.is_empty() {
            return tasks;
        }
    }

    let order = view.place_order().to_vec();
    let mut carried: Vec<Stack> = Vec::new();
    for at in order {
        if tasks.len() >= max_tasks {
            break;
        }
        if !can_robot_work_at(view, reservations, builder, zone, at) {
            continue;
        }
        if view.check(at) != task::CHECK_TO_PLACE {
            continue;
        }
        if !view.can_place(at) || !view.is_ready_to_place(at) {
            continue;
        }
        let Some(task) = make_place_task(view, reservations, robot, at, cargo_slots, max_stack) else {
            continue;
        };
        let mut next_carried = carried.clone();
        for stack in &task.items {
            merge_into(&mut next_carried, stack);
        }
        let next_carried = split_requirements(&next_carried, max_stack);
        let next_carried_items: usize = next_carried.iter().map(|stack| stack.count.max(0) as usize).sum();
        if (!tasks.is_empty() && next_carried_items > max_items) || next_carried.len() > cargo_slots {
            reservations.release(robot, Some(at));
            break;
        }
        if next_carried_items > max_items {
            reservations.release(robot, Some(at));
            continue;
        }
        tasks.push(task);
        carried = next_carried;
        if next_carried_items >= max_items || tasks.len() >= max_tasks {
            break;
        }
    }
    tasks
}

/// `BoardRobotBuilder.maxCarriedItemsBalance` uses 128 as the batch limit, and BCCE's
/// `reserveNextRobotTasks` uses the same number for its task limit when called through
/// `reserveRobotBuildTasks(robot, maxItems)`.
pub fn reserve_next<V: RobotBuilderView>(
    view: &mut V,
    reservations: &mut Reservations,
    robot: u64,
    zone: Option<Zone>,
    cargo_slots: usize,
    max_stack: i32,
    max_items: usize,
) -> Vec<RobotBuildTask> {
    reserve_batch(view, reservations, robot, zone, cargo_slots, max_stack, max_items, max_items.max(1))
}

fn merge_into(merged: &mut Vec<Stack>, stack: &Stack) {
    if stack.count <= 0 {
        return;
    }
    if let Some(existing) = merged.iter_mut().find(|known| same_stack(known, stack)) {
        existing.count = existing.count.saturating_add(stack.count);
    } else {
        merged.push(stack.clone());
    }
}

fn exact_requirements(supplied: &[Stack], expected: &[Stack]) -> bool {
    let claimed = merge_requirements(supplied);
    let canonical = merge_requirements(expected);
    claimed.len() == canonical.len()
        && canonical
            .iter()
            .all(|required| claimed.iter().any(|found| same_stack(required, found) && required.count == found.count))
}

fn execute_inner<V: RobotBuilderView>(
    view: &mut V,
    task: &RobotBuildTask,
    cargo: &mut Cargo,
) -> Outcome {
    if !view.can_robots_build() || !view.contains(task.target) || task.target == view.builder_pos() {
        return Outcome::Failed;
    }
    let builder = view.builder_pos();
    match task.kind {
        BuildKind::Break => {
            let expected = breaking_cost_100(builder, task.target, view.hardness(task.target), 1.0);
            if task.cost_100 != expected || !task.items.is_empty() || !task.fluids.is_empty() {
                return Outcome::Failed;
            }
            let result = view.check(task.target);
            if result == task::CHECK_CORRECT || view.is_empty(task.target) {
                return Outcome::Noop;
            }
            if !view.can_excavate() || view.break_denied(task.target) {
                return Outcome::Failed;
            }
            if !view.break_block(task.target) {
                return Outcome::Failed;
            }
            view.check(task.target);
            Outcome::Committed
        }
        BuildKind::Place => {
            if view.is_block_correct(task.target) {
                view.check(task.target);
                return Outcome::Noop;
            }
            let result = view.check(task.target);
            if result != task::CHECK_TO_PLACE || !view.can_place(task.target) || !view.is_ready_to_place(task.target) {
                return Outcome::Failed;
            }
            if view.requires_fluid(task.target) || !task.fluids.is_empty() {
                return Outcome::Failed;
            }
            let canonical = if view.need_material() {
                merge_requirements(&view.requirements(task.target))
            } else {
                Vec::new()
            };
            if task.cost_100 != placement_cost_100(builder, task.target)
                || !exact_requirements(&task.items, &canonical)
                || !cargo.has(&canonical)
            {
                return Outcome::Failed;
            }
            if view.schematic_air(task.target) || view.place_denied(task.target) {
                return Outcome::Failed;
            }
            let saved = view.capture_block(task.target);
            let committed = view.build_block(task.target) && view.is_block_correct(task.target);
            if !committed {
                view.restore_block(task.target, saved);
                view.check(task.target);
                return Outcome::Failed;
            }
            cargo.consume(&canonical);
            view.check(task.target);
            Outcome::Committed
        }
    }
}

/// `BlueprintBuilder.buildRobotTaskResult`. The reservation is released on every outcome,
/// including `Noop`, and nothing is mutated unless the live re-check passes.
pub fn execute_task<V: RobotBuilderView>(
    view: &mut V,
    reservations: &mut Reservations,
    robot: u64,
    task: &RobotBuildTask,
    cargo: &mut Cargo,
) -> Outcome {
    if reservations.owner(task.target).is_some_and(|owner| owner != robot) {
        return Outcome::Failed;
    }
    let outcome = execute_inner(view, task, cargo);
    reservations.release(robot, Some(task.target));
    outcome
}
