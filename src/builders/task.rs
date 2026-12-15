//! BCCE's `SnapshotBuilder` state that does not need the game.
//!
//! The builder, quarry, filler and robot interfaces all share these rules: how a cell is
//! classified, in which order cells are examined, how much energy one tick may spend, and how
//! reserved energy is converted into progress. Keeping the arithmetic here makes it testable
//! without Horizon and makes package 22/23 reuse the same engine.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

const MICRO: i64 = 1_000_000;

pub const CHECK_UNKNOWN: u8 = 0;
pub const CHECK_CORRECT: u8 = 1;
pub const CHECK_TO_BREAK: u8 = 2;
pub const CHECK_TO_PLACE: u8 = 3;

pub const MAX_QUEUED_TASKS: usize = 64;
pub const TASK_SCAN_BUDGET: usize = 2048;
pub const INITIAL_CHECKS_PER_TICK: usize = 128;
pub const CHECKS_PER_TICK: usize = 24;

pub const BATTERY_CAPACITY_MJ: i64 = 16_000;
pub const BATTERY_CAPACITY: i64 = BATTERY_CAPACITY_MJ * MICRO;
pub const MAX_WORK_MJ_PER_TICK: i64 = 512;
pub const MAX_WORK_PER_TICK: i64 = MAX_WORK_MJ_PER_TICK * MICRO;
pub const PROGRESS_PER_MJ: i64 = 2;
pub const PLACEMENT_MJ_PER_BLOCK: i64 = 10;
pub const BREAKING_ENERGY_MULTIPLIER: f64 = 1.0;
pub const MINING_BASE_MJ_PER_HARDNESS: f64 = 32.0;

pub const FLUID_TANK_CAPACITY_MB: u32 = 8_000;
pub const RESOURCE_SLOTS: usize = 27;
pub const DISPLAY_SLOTS: usize = 24;
pub const DEFERRED_SCAN_BUDGET: usize = 64;
pub const DEFERRED_INSERT_BUDGET: usize = 8;
/// Large snapshots (64³) expand positions and sort one order over several ticks.
pub const POSITIONS_PER_TICK: usize = 32_768;
pub const ORDER_CHUNK: usize = 8_192;
pub const ORDER_MERGE_PER_TICK: usize = 32_768;

/// One queued excavation. `power` is the visual/work progress; `reserved` is the physical
/// microMJ taken from the battery and refundable until the world mutation commits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub pos: [i32; 3],
    pub power: i64,
    pub reserved: i64,
}

pub type BreakTask = Work;
pub type PlaceTask = Work;

impl Work {
    pub fn advance(&mut self, target: i64, share: i64, extract: impl FnOnce(i64) -> i64) -> bool {
        let remaining = target.saturating_sub(self.power).max(0);
        let wanted = power_wanted(remaining).min(share);
        if wanted > 0 {
            let taken = extract(wanted).clamp(0, wanted);
            self.reserved = self.reserved.saturating_add(taken);
            self.power = self.power.saturating_add(progress_from_extracted(remaining, taken));
        }
        self.power >= target
    }
}

/// The same classification as `SnapshotBuilder.check`:
/// - air target: correct when the world is empty, otherwise break;
/// - non-air target: correct when built, else place if the world permits it, else break if the
///   world is non-empty, else place (a temporarily unavailable bed/door/support stays pending
///   instead of becoming an excavation of air).
pub fn classify(target_air: bool, world_empty: bool, block_correct: bool, can_place: bool) -> u8 {
    if target_air {
        if world_empty { CHECK_CORRECT } else { CHECK_TO_BREAK }
    } else if block_correct {
        CHECK_CORRECT
    } else if can_place {
        CHECK_TO_PLACE
    } else if !world_empty {
        CHECK_TO_BREAK
    } else {
        CHECK_TO_PLACE
    }
}

/// Placement target in microMJ: `floor(distance * 10 MJ)`.
pub fn place_target(builder_pos: [i32; 3], pos: [i32; 3]) -> i64 {
    let dx = f64::from(pos[0] - builder_pos[0]);
    let dy = f64::from(pos[1] - builder_pos[1]);
    let dz = f64::from(pos[2] - builder_pos[2]);
    (dx * dx + dy * dy + dz * dz).sqrt().mul_add(
        crate::config::get().builder_place as f64,
        0.0,
    ).floor() as i64
}

/// Excavation target in microMJ: `floor(32 * (hardness + 1) * miningMultiplier)` with the
/// breaking multiplier applied. BCCE's `BlockUtil.computeBlockBreakPower` already returns
/// microMJ, hence the base 32 is MJ and is scaled by `MICRO`.
pub fn break_target(hardness: f32, mining_multiplier: f64, breaking_multiplier: f64) -> i64 {
    let hardness = if hardness.is_finite() { f64::from(hardness) } else { 0.0 };
    let mining = if mining_multiplier.is_finite() { mining_multiplier } else { 1.0 };
    let breaking = if breaking_multiplier.is_finite() { breaking_multiplier } else { 1.0 };
    let base = (MINING_BASE_MJ_PER_HARDNESS * (hardness + 1.0) * mining).floor() * MICRO as f64;
    if base <= 0.0 {
        0
    } else if (breaking - 1.0).abs() < f64::EPSILON {
        base as i64
    } else {
        (base * breaking).round().max(1.0) as i64
    }
}

/// `SnapshotBuilder.getMaxPowerPerTick` after the stored-power ramp.
pub fn max_work_power(stored: i64, capacity: i64) -> i64 {
    let max = crate::config::get().builder_work;
    let stored = stored.max(0);
    let denominator = ((capacity as f64) / 2.0).max(1.0);
    let ramped = (max as f64) * ((stored as f64) + (max as f64) / 10.0) / denominator;
    ramped.min(max as f64).max(0.0) as i64
}

/// How many microMJ one task may take this tick and how much progress that buys.
/// `available` is what the battery actually gave (`extract` returns what it took).
pub fn progress_from_extracted(remaining: i64, available: i64) -> i64 {
    if remaining <= 0 || available <= 0 {
        return 0;
    }
    remaining.min(available.saturating_mul(crate::config::get().builder_progress))
}

/// The amount one task wants to extract before the battery answers, as
/// `extractProgressPower` computes `ceil(remaining / efficiency)`.
pub fn power_wanted(remaining: i64) -> i64 {
    if remaining <= 0 {
        0
    } else {
        1 + (remaining - 1) / crate::config::get().builder_progress
    }
}

/// BCCE's break order: highest priority for the row nearest the builder, then farther from the
/// box centre in XZ. `center` is the box centre in half-block units (`min + size/2`) and
/// `builder_pos` is the machine's position.
pub fn break_order_key(pos: [i32; 3], center: [f64; 3], builder_pos: [i32; 3]) -> f64 {
    let dx = f64::from(pos[0]) - center[0];
    let dz = f64::from(pos[2]) - center[2];
    (dx * dx + dz * dz) + 100_000.0
        - (pos[1] - builder_pos[1]).abs() as f64 * 100_000.0
}

/// BCCE's placement order: near the builder in XZ, then the same Y row first.
pub fn place_order_key(pos: [i32; 3], builder_pos: [i32; 3]) -> f64 {
    let dx = f64::from(pos[0] - builder_pos[0]);
    let dz = f64::from(pos[2] - builder_pos[2]);
    100_000.0 - (dx * dx + dz * dz)
        + (pos[1] - builder_pos[1]).abs() as f64 * 100_000.0
}

/// BCCE's check order: closest to the centre in 3D.
pub fn check_order_key(pos: [i32; 3], center: [f64; 3]) -> f64 {
    let dx = f64::from(pos[0]) - center[0];
    let dy = f64::from(pos[1]) - center[1];
    let dz = f64::from(pos[2]) - center[2];
    dx * dx + dy * dy + dz * dz
}

fn unique_compare(
    left: [i32; 3],
    right: [i32; 3],
    left_key: f64,
    right_key: f64,
) -> Ordering {
    left_key
        .partial_cmp(&right_key)
        .unwrap_or(Ordering::Equal)
        .then_with(|| left[0].cmp(&right[0]))
        .then_with(|| left[1].cmp(&right[1]))
        .then_with(|| left[2].cmp(&right[2]))
}

pub fn sort_break_order(positions: &[[i32; 3]], center: [f64; 3], builder_pos: [i32; 3]) -> Vec<usize> {
    let mut keyed: Vec<(f64, [i32; 3], usize)> = positions
        .iter()
        .enumerate()
        .map(|(index, pos)| (break_order_key(*pos, center, builder_pos), *pos, index))
        .collect();
    keyed.sort_by(|left, right| {
        left.0
            .partial_cmp(&right.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.1.cmp(&right.1))
    });
    keyed.into_iter().map(|(_, _, index)| index).collect()
}

pub fn sort_place_order(positions: &[[i32; 3]], builder_pos: [i32; 3]) -> Vec<usize> {
    let mut keyed: Vec<(f64, [i32; 3], usize)> = positions
        .iter()
        .enumerate()
        .map(|(index, pos)| (place_order_key(*pos, builder_pos), *pos, index))
        .collect();
    keyed.sort_by(|left, right| {
        left.0
            .partial_cmp(&right.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.1.cmp(&right.1))
    });
    keyed.into_iter().map(|(_, _, index)| index).collect()
}

pub fn sort_check_order(positions: &[[i32; 3]], center: [f64; 3]) -> Vec<usize> {
    let mut keyed: Vec<(f64, [i32; 3], usize)> = positions
        .iter()
        .enumerate()
        .map(|(index, pos)| (check_order_key(*pos, center), *pos, index))
        .collect();
    keyed.sort_by(|left, right| {
        left.0
            .partial_cmp(&right.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.1.cmp(&right.1))
    });
    keyed.into_iter().map(|(_, _, index)| index).collect()
}

pub fn order_compare(
    kind: u8,
    left: [i32; 3],
    right: [i32; 3],
    center: [f64; 3],
    builder_pos: [i32; 3],
) -> Ordering {
    let (left_key, right_key) = match kind {
        0 => (
            break_order_key(left, center, builder_pos),
            break_order_key(right, center, builder_pos),
        ),
        1 => (
            place_order_key(left, builder_pos),
            place_order_key(right, builder_pos),
        ),
        _ => (
            check_order_key(left, center),
            check_order_key(right, center),
        ),
    };
    unique_compare(left, right, left_key, right_key)
}

fn order_key(kind: u8, pos: [i32; 3], center: [f64; 3], builder_pos: [i32; 3]) -> f64 {
    match kind {
        0 => break_order_key(pos, center, builder_pos),
        1 => place_order_key(pos, builder_pos),
        _ => check_order_key(pos, center),
    }
}

#[derive(Clone, Copy, Debug)]
struct HeapEntry {
    key: f64,
    at: [i32; 3],
    run: usize,
    offset: usize,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.at == other.at && self.run == other.run
    }
}

impl Eq for HeapEntry {}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapEntry {
    /// Reversed so `BinaryHeap` pops the smallest key first.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .key
            .partial_cmp(&self.key)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.at[0].cmp(&self.at[0]))
            .then_with(|| other.at[1].cmp(&self.at[1]))
            .then_with(|| other.at[2].cmp(&self.at[2]))
            .then_with(|| other.run.cmp(&self.run))
    }
}

/// A bounded, resumable sort used for snapshots larger than the fast path. It sorts the
/// positions in chunks over several ticks, then merges the sorted runs with a small heap while
/// emitting a fixed maximum of indices per tick, preserving the exact full-sort order.
#[derive(Clone, Debug)]
pub struct OrderState {
    kind: u8,
    runs: Vec<Vec<usize>>,
    cursors: Vec<usize>,
    chunk_done: usize,
    sorted: bool,
    done: bool,
    pub output: Vec<usize>,
}

impl Default for OrderState {
    fn default() -> Self {
        Self {
            kind: 0xff,
            runs: Vec::new(),
            cursors: Vec::new(),
            chunk_done: 0,
            sorted: false,
            done: false,
            output: Vec::new(),
        }
    }
}

impl OrderState {
    pub fn reset(&mut self, kind: u8) {
        self.kind = kind;
        self.runs.clear();
        self.cursors.clear();
        self.chunk_done = 0;
        self.sorted = false;
        self.done = false;
        self.output.clear();
    }

    pub fn active_kind(&self) -> u8 {
        self.kind
    }

    /// Advance one bounded slice. Returns true when `output` holds the complete order.
    pub fn step(
        &mut self,
        positions: &[[i32; 3]],
        kind: u8,
        center: [f64; 3],
        builder_pos: [i32; 3],
    ) -> bool {
        if self.kind != kind {
            self.reset(kind);
        }
        if self.done {
            return true;
        }
        if positions.len() <= ORDER_CHUNK {
            let mut order: Vec<usize> = (0..positions.len()).collect();
            order.sort_by(|left, right| {
                order_compare(kind, positions[*left], positions[*right], center, builder_pos)
            });
            self.output = order;
            self.sorted = true;
            self.done = true;
            return true;
        }
        let chunks = positions.len().div_ceil(ORDER_CHUNK);
        if !self.sorted {
            let start = self.chunk_done * ORDER_CHUNK;
            let end = (start + ORDER_CHUNK).min(positions.len());
            let mut order: Vec<usize> = (start..end).collect();
            order.sort_by(|left, right| {
                order_compare(kind, positions[*left], positions[*right], center, builder_pos)
            });
            self.runs.push(order);
            self.chunk_done += 1;
            if self.chunk_done < chunks {
                return false;
            }
            self.cursors = vec![0; self.runs.len()];
            self.output.reserve(positions.len());
            self.sorted = true;
        }
        let mut heap = BinaryHeap::with_capacity(self.runs.len());
        for (run, items) in self.runs.iter().enumerate() {
            let offset = self.cursors[run];
            if let Some(&index) = items.get(offset) {
                let at = positions[index];
                heap.push(HeapEntry { key: order_key(kind, at, center, builder_pos), at, run, offset });
            }
        }
        for _ in 0..ORDER_MERGE_PER_TICK {
            let Some(entry) = heap.pop() else { break };
            let index = self.runs[entry.run][entry.offset];
            self.output.push(index);
            let next = entry.offset + 1;
            self.cursors[entry.run] = next;
            if let Some(&index) = self.runs[entry.run].get(next) {
                let at = positions[index];
                heap.push(HeapEntry { key: order_key(kind, at, center, builder_pos), at, run: entry.run, offset: next });
            }
        }
        if heap.is_empty() && self.cursors.iter().enumerate().all(|(run, cursor)| *cursor >= self.runs[run].len()) {
            self.done = true;
            self.runs.clear();
        }
        self.done
    }
}

/// `pendingSlice`: up to `TASK_SCAN_BUDGET` entries from `order`, starting at `cursor`, that
/// have `wanted` and are not already active. Returns the found indices and the next cursor.
pub fn pending_slice(
    order: &[usize],
    cursor: usize,
    check_results: &[u8],
    wanted: u8,
    active: &[usize],
) -> (Vec<usize>, usize) {
    if order.is_empty() {
        return (Vec::new(), 0);
    }
    let mut out = Vec::new();
    let steps = order.len().min(TASK_SCAN_BUDGET);
    for step in 0..steps {
        let index = order[(cursor + step) % order.len()];
        if check_results.get(index).copied() == Some(wanted) && !active.contains(&index) {
            out.push(index);
        }
    }
    (
        out,
        (cursor + TASK_SCAN_BUDGET).rem_euclid(order.len()),
    )
}

/// BCCE `PositionUtil.forAllOnPath` without the start, including the end. Returns no points
/// when the endpoints are equal.
pub fn path_between(from: [i32; 3], to: [i32; 3]) -> Vec<[i32; 3]> {
    let difference = [
        to[0] - from[0],
        to[1] - from[1],
        to[2] - from[2],
    ];
    let ax = difference[0].abs();
    let ay = difference[1].abs();
    let az = difference[2].abs();
    let count = ax + ay + az;
    if count == 0 {
        return Vec::new();
    }
    let step = [
        if difference[0] > 0 { 1 } else { -1 },
        if difference[1] > 0 { 1 } else { -1 },
        if difference[2] > 0 { 1 } else { -1 },
    ];
    let mut current = from;
    let mut dx = count / 2;
    let mut dy = count / 2;
    let mut dz = count / 2;
    let mut out = Vec::new();
    for _ in 0..count {
        dx += ax;
        dy += ay;
        dz += az;
        let mut changed = false;
        if dx >= count {
            dx -= count;
            current[0] += step[0];
            changed = true;
        }
        if dy >= count {
            dy -= count;
            current[1] += step[1];
            changed = true;
        }
        if dz >= count {
            dz -= count;
            current[2] += step[2];
            changed = true;
        }
        if changed {
            out.push(current);
        }
    }
    out
}

/// The full base list: the first point plus every interpolated point of each path segment.
pub fn expand_path(path: &[[i32; 3]]) -> Vec<[i32; 3]> {
    let Some((first, rest)) = path.split_first() else {
        return Vec::new();
    };
    let mut out = vec![*first];
    let mut previous = *first;
    for point in rest {
        out.extend(path_between(previous, *point));
        previous = *point;
    }
    out
}

/// A building box occupies `[low, high]` inclusive. `doesTouchWith` in BCCE is false only when
/// the two inclusive boxes are disjoint on at least one axis.
pub fn boxes_touch(a: ([i32; 3], [i32; 3]), b: ([i32; 3], [i32; 3])) -> bool {
    (0..3).all(|axis| a.0[axis] <= b.1[axis] && b.0[axis] <= a.1[axis])
}

/// `TileBuilder.findNextBasePosIndex`: from the current index onward, the first base whose box
/// does not touch the current box.
pub fn next_disjoint_base(
    boxes: &[([i32; 3], [i32; 3])],
    current: usize,
) -> Option<usize> {
    let here = *boxes.get(current)?;
    ((current + 1)..boxes.len()).find(|index| !boxes_touch(here, boxes[*index]))
}

/// Shifts an overlapping blueprint base along `direction` until it no longer contains the
/// builder, at most `max(size_x, size_z) + 1` times (`adjustBasePosIfOverlappingBuilder`).
pub fn shift_off_builder(
    low: [i32; 3],
    size: [i32; 3],
    builder: [i32; 3],
    direction: [i32; 3],
) -> [i32; 3] {
    let high = [
        low[0] + size[0] - 1,
        low[1] + size[1] - 1,
        low[2] + size[2] - 1,
    ];
    let contains = |box_low: [i32; 3]| {
        let box_high = [
            box_low[0] + size[0] - 1,
            box_low[1] + size[1] - 1,
            box_low[2] + size[2] - 1,
        ];
        (0..3).all(|axis| builder[axis] >= box_low[axis] && builder[axis] <= box_high[axis])
    };
    let _ = high;
    let mut base = low;
    if !contains(base) {
        return base;
    }
    let max_shift = size[0].max(size[2]) + 1;
    for _ in 0..max_shift {
        base = [
            base[0] + direction[0],
            base[1] + direction[1],
            base[2] + direction[2],
        ];
        if !contains(base) {
            break;
        }
    }
    base
}

/// The original local cell of a world offset after `split::rotate::turn_local`, or `None` when
/// the offset is outside the turned box. Used to answer `block_changed` without walking a
/// 64³ snapshot.
pub fn world_to_local(size: [i32; 3], turns: u8, turned_local: [i32; 3]) -> Option<[i32; 3]> {
    let turned_size = if turns % 2 == 1 { [size[2], size[1], size[0]] } else { size };
    if (0..3).any(|axis| turned_local[axis] < 0 || turned_local[axis] >= turned_size[axis]) {
        return None;
    }
    let [x, y, z] = turned_local;
    let local = match turns % 4 {
        0 => [x, y, z],
        1 => [z, y, size[2] - 1 - x],
        2 => [size[0] - 1 - x, y, size[2] - 1 - z],
        3 => [size[0] - 1 - z, y, x],
        _ => unreachable!(),
    };
    (0..3)
        .all(|axis| local[axis] >= 0 && local[axis] < size[axis])
        .then_some(local)
}

/// Preview LOD: a blueprint larger than `cap` cells is thinned by a three-dimensional stride,
/// never a one-dimensional index stride (which would leave stripes).
pub fn preview_stride(size: [i32; 3], cap: usize) -> i32 {
    let total = (size[0].max(0) as usize)
        .saturating_mul(size[1].max(0) as usize)
        .saturating_mul(size[2].max(0) as usize);
    if cap == 0 || total <= cap {
        1
    } else {
        ((total as f64 / cap as f64).cbrt().ceil() as i32).max(1)
    }
}

pub fn pending_mask(cells: usize) -> Vec<u8> {
    let mut mask = vec![u8::MAX; cells.div_ceil(8)];
    if cells % 8 != 0 {
        mask[cells / 8] = (1 << (cells % 8)) - 1;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_only_reserves_actual_draw_and_stops_at_target() {
        let mut work = Work::default();
        assert!(!work.advance(17, 7, |request| request.min(4)));
        assert_eq!((work.power, work.reserved), (8, 4));
        assert!(!work.advance(17, 0, |_| unreachable!()));
        assert!(work.advance(17, 7, |request| request));
        assert_eq!((work.power, work.reserved), (17, 9));
        assert!(work.advance(17, 7, |_| unreachable!()));
    }

    #[test]
    fn new_path_segment_starts_with_all_cells_pending() {
        assert!(pending_mask(0).is_empty());
        assert_eq!(pending_mask(8), [255]);
        assert_eq!(pending_mask(19), [255, 255, 7]);
    }

    #[test]
    fn classification_matches_bcce_including_empty_support_cases() {
        assert_eq!(classify(true, true, false, false), CHECK_CORRECT);
        assert_eq!(classify(true, false, false, false), CHECK_TO_BREAK);
        assert_eq!(classify(false, false, true, false), CHECK_CORRECT);
        assert_eq!(classify(false, false, false, true), CHECK_TO_PLACE);
        assert_eq!(classify(false, false, false, false), CHECK_TO_BREAK);
        assert_eq!(classify(false, true, false, false), CHECK_TO_PLACE);
    }

    #[test]
    fn energy_ramp_and_progress_are_conservative() {
        assert_eq!(max_work_power(0, BATTERY_CAPACITY), 3_276_800);
        assert_eq!(max_work_power(BATTERY_CAPACITY, BATTERY_CAPACITY), MAX_WORK_PER_TICK);
        assert_eq!(progress_from_extracted(5, 2), 4);
        assert_eq!(power_wanted(5), 3);
        assert_eq!(progress_from_extracted(0, 100), 0);
    }

    #[test]
    fn order_keys_break_distance_ties_deterministically() {
        let b = [0, 0, 0];
        let center = [1.0, 1.5, 1.0];
        let mut positions = vec![[2, 0, 2], [0, 0, 2], [2, 0, 0], [0, 0, 0]];
        let order = sort_break_order(&positions, center, b);
        positions = order.into_iter().map(|i| positions[i]).collect();
        assert_eq!(positions, vec![[0, 0, 0], [0, 0, 2], [2, 0, 0], [2, 0, 2]]);
    }

    #[test]
    fn path_expansion_includes_end_but_not_start() {
        let points = path_between([0, 0, 0], [3, 0, 1]);
        assert_eq!(points.last(), Some(&[3, 0, 1]));
        assert!(!points.contains(&[0, 0, 0]));
        assert!(!points.is_empty());
        let expanded = expand_path(&[[0, 0, 0], [2, 0, 0], [2, 0, 2]]);
        assert_eq!(expanded[0], [0, 0, 0]);
        assert_eq!(expanded.last(), Some(&[2, 0, 2]));
    }

    #[test]
    fn preview_stride_is_three_dimensional_and_monotone() {
        assert_eq!(preview_stride([8, 8, 8], 512), 1);
        assert_eq!(preview_stride([16, 16, 16], 512), 2);
        assert_eq!(preview_stride([64, 64, 64], 4096), 4);
    }

    #[test]
    fn world_to_local_inverts_every_turn() {
        let size = [3, 2, 5];
        assert_eq!(world_to_local(size, 0, [2, 1, 4]), Some([2, 1, 4]));
        assert_eq!(world_to_local(size, 1, [0, 1, 2]), Some([2, 1, 4]));
        assert_eq!(world_to_local(size, 2, [0, 1, 0]), Some([2, 1, 4]));
        assert_eq!(world_to_local(size, 3, [4, 1, 0]), Some([2, 1, 4]));
        assert_eq!(world_to_local(size, 1, [5, 0, 0]), None);
    }
}
