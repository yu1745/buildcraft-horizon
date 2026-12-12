//! Travelling items between pipes, with no Horizon types, so tests run it on the host. It follows BCCE's
//! `TravellingItem`, `PipeFlowItems` and the pipe behaviours: an item crosses half a pipe at a time, from a
//! side to the centre, then from the centre out to a side. The server owns every move; clients interpolate
//! the halves. A wooden pipe extracts with the power an engine pushes it (`PipeBehaviourWood`), never in a
//! tick of its own.
#![allow(dead_code)]

#[path = "route.rs"]
pub mod route;

use std::collections::BTreeMap;
use route::Filters;

pub type Pos = [i32; 3];
/// The block-state property of each `Direction`, in its order (down, up, north, south, west, east).
pub const SIDES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub const NORMAL: [Pos; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
/// Blocks a tick an item enters a pipe at from a wooden pipe (BCCE's `EXTRACT_SPEED`).
pub const EXTRACT_SPEED: f32 = 0.08;
/// MicroMJ a wooden pipe is paid for one item (BCCE's `mjPerItem`).
pub const MJ_PER_ITEM: i64 = 1_000_000;
/// Where no behaviour sets one, BCCE's `PipeFlowItems` eases the speed toward 0.03 by 0.008.
const DEFAULT_EASE: (f32, f32) = (0.03, 0.008);

/// One pipe material, as BCCE's pipe behaviours see them, in the order `MATERIALS` lists them.
pub struct Material {
    pub id: &'static str,
    /// 0 for a pipe that joins every pipe, another number for a kind that joins only itself and 0
    /// (`PipeBehaviourSeparate`: cobblestone and stone never meet).
    pub family: u8,
    /// The speed items are eased to at this pipe's centre, blocks a tick, and the most it changes by there.
    pub speed: Option<(f32, f32)>,
    /// Takes items out of the inventory it faces when powered (a wooden pipe).
    pub extracts: bool,
    /// Routes by its filters (a diamond pipe).
    pub filters: bool,
}

pub const WOOD_ITEM: u8 = 0;
pub const STONE_ITEM: u8 = 1;
pub const COBBLESTONE_ITEM: u8 = 2;
pub const GOLD_ITEM: u8 = 3;
pub const DIAMOND_ITEM: u8 = 4;
/// Every other kind: joined to all, no filter, the default speed, until its package ports it.
pub const OTHER: u8 = 5;
pub const MATERIALS: [Material; 6] = [
    Material { id: "wood_item", family: 0, speed: None, extracts: true, filters: false },
    Material { id: "stone_item", family: 1, speed: Some((0.01, 0.008)), extracts: false, filters: false },
    Material { id: "cobblestone_item", family: 2, speed: Some((0.01, 0.02)), extracts: false, filters: false },
    Material { id: "gold_item", family: 0, speed: Some((0.25, 0.07)), extracts: false, filters: false },
    Material { id: "diamond_item", family: 0, speed: None, extracts: false, filters: true },
    Material { id: "other", family: 0, speed: None, extracts: false, filters: false },
];
/// The kinds a wooden pipe is: `PipeBehaviourWood` extracts items, fluids or power alike.
pub const WOODEN: [&str; 3] = ["wood_item", "wood_fluid", "wood_power"];

/// The material of the pipe kind BCCE registers under `kind`.
pub fn material(kind: &str) -> u8 {
    if WOODEN.contains(&kind) {
        WOOD_ITEM
    } else {
        MATERIALS.iter().position(|material| material.id == kind).map_or(OTHER, |index| index as u8)
    }
}

/// Whether two pipe kinds join: two wooden pipes never do, and each of the others must accept the other.
pub fn connects(a: u8, b: u8) -> bool {
    let (a, b) = (&MATERIALS[a as usize], &MATERIALS[b as usize]);
    !(a.extracts && b.extracts) && (a.family == 0 || b.family == 0 || a.family == b.family)
}

/// What a pipe holds: a stack with its count, and what makes two of them the same item. The
/// trait itself lives with the inventories (`crate::inventory::stack`), which added
/// `identity_hash` to the three methods it had here.
pub use crate::inventory::stack::Stack;

/// One item in one pipe, in one of its two halves.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<S> {
    pub stack: S,
    /// Which item it is, the same from the pipe that takes it out of an inventory to the one that
    /// gives it to one: what a client follows a stack by.
    pub uid: i64,
    /// True from `side` to the centre, false from the centre to `side`.
    pub to_center: bool,
    pub side: u8,
    /// Game ticks the half starts and ends at.
    pub started: i64,
    pub finishes: i64,
    /// Blocks a tick.
    pub speed: f32,
    /// The sides a refusal closed, and the one the item came from (`TravellingItem.tried`).
    pub tried: u8,
}

pub struct Pipe<S> {
    pub kind: u8,
    /// Bit `i` when side `i` is connected.
    pub mask: u8,
    pub items: Vec<Item<S>>,
    pub filters: Box<Filters<S>>,
    /// The side a wooden pipe takes from (`currentDir`), or -1 for none.
    pub dir: i8,
}

impl<S> Pipe<S> {
    pub fn new() -> Self {
        Self {
            kind: OTHER,
            mask: 0,
            items: Vec::new(),
            filters: Box::new(std::array::from_fn(|_| [const { None }; route::SLOTS])),
            dir: -1,
        }
    }
}

impl<S> Default for Pipe<S> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub struct Stats {
    pub extracted: u64,
    pub delivered: u64,
    pub dropped: u64,
    /// Half-pipe crossings begun: each one a line to every client that sees the pipe.
    pub starts: u64,
}

/// Every loaded pipe of one level.
pub struct Net<S> {
    pub pipes: BTreeMap<Pos, Pipe<S>>,
    pub random: u64,
    pub stats: Stats,
    /// The next item's `uid`.
    pub next_uid: i64,
}

/// What the world does for an item that leaves or enters a pipe.
pub trait Sink {
    type Stack: Stack;
    /// Offers `stack` to the inventory at `pos`, in through its `side` face. What it didn't take.
    fn insert(&mut self, pos: Pos, side: u8, stack: Self::Stack) -> Option<Self::Stack>;
    /// Drops `stack` out of the pipe at `pos`, moving toward `side`.
    fn drop(&mut self, pos: Pos, side: u8, stack: Self::Stack);
    /// Up to `max` of one kind of item out of the inventory the pipe at `pos` faces on `side`
    /// (`PipeFlowItems.tryExtractItems`): what was taken, or with `execute` false what a real call
    /// would take. None when there is nothing to take.
    fn extract(&mut self, pos: Pos, side: u8, max: u32, execute: bool) -> Option<Self::Stack>;
}

/// Told of every half-pipe crossing as it begins: the server sends each on to its clients.
pub trait Observer<S> {
    fn started(&mut self, pos: Pos, item: &Item<S>);
}

/// An observer that keeps nothing.
pub struct Silent;

impl<S> Observer<S> for Silent {
    fn started(&mut self, _: Pos, _: &Item<S>) {}
}

pub fn offset(pos: Pos, side: u8) -> Pos {
    let normal = NORMAL[side as usize];
    std::array::from_fn(|axis| pos[axis] + normal[axis])
}

pub fn opposite(side: u8) -> u8 {
    side ^ 1
}

/// Ticks one half of a pipe takes at `speed` (`TravellingItem.genTimings` over half a block).
pub fn half_ticks(speed: f32) -> i64 {
    (0.5 / speed.clamp(0.001, 1.0)).ceil().max(1.0) as i64
}

fn ease(speed: f32, target: f32, delta: f32) -> f32 {
    if speed < target {
        (speed + delta).min(target)
    } else if speed > target {
        (speed - delta).max(target)
    } else {
        speed
    }
}

/// Where an item is in its pipe, in blocks from the block's lower corner, `through` of its half crossed.
pub fn position(item: &Item<impl Stack>, through: f32) -> [f32; 3] {
    let normal = NORMAL[item.side as usize];
    let edge = std::array::from_fn::<f32, 3, _>(|axis| 0.5 + 0.5 * normal[axis] as f32);
    let (from, to) = if item.to_center { (edge, [0.5; 3]) } else { ([0.5; 3], edge) };
    std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * through)
}

impl<S: Stack> Item<S> {
    /// An item entering the pipe from `side` (`PipeFlowItems.addTravellingItem`).
    pub fn enter(stack: S, side: u8, speed: f32, now: i64, uid: i64) -> Self {
        Self { stack, uid, to_center: true, side, started: now, finishes: now + half_ticks(speed), speed, tried: 1 << side }
    }

    /// The same stack starting the other half toward or away from the centre.
    #[cfg(test)]
    fn crossing(&self, to_center: bool, side: u8, speed: f32, now: i64) -> Self {
        Self { to_center, side, speed, started: now, finishes: now + half_ticks(speed), ..self.clone() }
    }

    /// The saved form, little-endian: which half, side, tried sides, the speed, then the tick each half
    /// starts and ends at. (`started` and `finishes` are game ticks, which a save keeps.)
    pub fn encode(&self) -> [u8; 24] {
        let mut bytes = [0u8; 24];
        bytes[0] = u8::from(self.to_center);
        bytes[1] = self.side;
        bytes[2] = self.tried;
        bytes[3..7].copy_from_slice(&self.speed.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.started.to_le_bytes());
        bytes[16..].copy_from_slice(&self.finishes.to_le_bytes());
        bytes
    }

    /// What `encode` wrote, around `stack`. None for a speed a pipe can't have.
    pub fn decode(stack: S, bytes: [u8; 24]) -> Option<Self> {
        let speed = f32::from_le_bytes(bytes[3..7].try_into().expect("four bytes"));
        (0.001..=1.0).contains(&speed).then(|| Self {
            stack,
            uid: 0,
            to_center: bytes[0] != 0,
            side: bytes[1] % 6,
            tried: bytes[2],
            speed,
            started: i64::from_le_bytes(bytes[8..16].try_into().expect("eight bytes")),
            finishes: i64::from_le_bytes(bytes[16..].try_into().expect("eight bytes")),
        })
    }
}

impl<S: Stack> Default for Net<S> {
    fn default() -> Self {
        Self { pipes: BTreeMap::new(), random: 0x2545_F491_4F6C_DD1D, stats: Stats::default(), next_uid: 1 }
    }
}

impl<S: Stack> Net<S> {
    /// The pipe at `pos` is in the world again, or still: of `kind` with its connected sides, keeping what
    /// it already held.
    pub fn set_pipe(&mut self, pos: Pos, kind: u8, mask: u8) {
        let pipe = self.pipes.entry(pos).or_default();
        pipe.kind = kind;
        pipe.mask = mask;
    }

    /// Whether the pipe at `pos` is in the world (its block entity loaded).
    pub fn has(&self, pos: Pos) -> bool {
        self.pipes.contains_key(&pos)
    }

    pub fn pipe(&self, pos: Pos) -> Option<&Pipe<S>> {
        self.pipes.get(&pos)
    }

    /// A pipe gone from the world, its items with it. They come back for the caller to drop; the caller
    /// says with `spilled` whether they are lost, as one whose removal never told is.
    pub fn take_pipe(&mut self, pos: Pos, spilled: bool) -> Vec<S> {
        let items = self.pipes.remove(&pos).map_or_else(Vec::new, |pipe| pipe.items);
        if spilled {
            self.stats.dropped += items.iter().map(|item| u64::from(item.stack.count())).sum::<u64>();
        }
        items.into_iter().map(|item| item.stack).collect()
    }

    /// A pipe whose chunk went away: out of the world, its items kept for when it comes back.
    pub fn forget(&mut self, pos: Pos) {
        if let Some(pipe) = self.pipes.get_mut(&pos) {
            pipe.dir = -1;
            if pipe.items.is_empty() {
                self.pipes.remove(&pos);
            }
        }
    }

    pub fn items(&self) -> u64 {
        self.pipes.values().flat_map(|pipe| pipe.items.iter()).map(|item| u64::from(item.stack.count())).sum()
    }

    fn next_random(&mut self) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random
    }

    fn pick(&mut self, sides: u8) -> u8 {
        let wanted = (self.next_random() % u64::from(sides.count_ones())) as usize;
        (0..6u8).filter(|side| sides & (1 << side) != 0).nth(wanted).unwrap_or(0)
    }

    fn push(&mut self, pos: Pos, item: Item<S>, started: &mut impl Observer<S>) {
        if let Some(pipe) = self.pipes.get_mut(&pos) {
            self.stats.starts += 1;
            started.started(pos, &item);
            pipe.items.push(item);
        }
    }

    fn spill(&mut self, sink: &mut impl Sink<Stack = S>, pos: Pos, side: u8, stack: S) {
        self.stats.dropped += u64::from(stack.count());
        sink.drop(pos, side, stack);
    }

    /// Sides joined to other pipes rather than inventories.
    fn pipe_sides(&self, pos: Pos, mask: u8) -> u8 {
        (0..6u8).filter(|side| mask & (1 << side) != 0 && self.pipes.contains_key(&offset(pos, *side))).fold(0, |joined, side| joined | (1 << side))
    }

    /// The power an engine pushed into the pipe at `pos`, after it was spent
    /// (`PipeBehaviourWood.receivePower`): what is left over.
    pub fn powered(
        &mut self,
        pos: Pos,
        now: i64,
        micro: i64,
        execute: bool,
        sink: &mut impl Sink<Stack = S>,
        started: &mut impl Observer<S>,
    ) -> i64 {
        let Some(pipe) = self.pipes.get(&pos) else { return micro };
        let Some(side) = usize::try_from(pipe.dir).ok().filter(|side| *side < 6) else { return micro };
        if !MATERIALS[pipe.kind as usize].extracts || micro <= 0 {
            return micro;
        }
        let max = u32::try_from(micro / MJ_PER_ITEM).unwrap_or(u32::MAX);
        if max == 0 {
            return micro;
        }
        let Some(stack) = sink.extract(pos, side as u8, max, execute) else { return micro };
        let taken = stack.count();
        if taken == 0 {
            return micro;
        }
        if execute {
            self.stats.extracted += u64::from(taken);
            let uid = self.next_uid;
            self.next_uid += 1;
            // `tryExtractItems` takes one stack of one kind; it becomes one travelling stack.
            self.push(pos, Item::enter(stack, side as u8, EXTRACT_SPEED, now, uid), started);
        }
        micro - i64::from(taken).saturating_mul(MJ_PER_ITEM)
    }

    /// An item that got to the end of its half: the centre of `pos`, or the pipe's side.
    /// Advances every pipe in the world to `now`, for one level tick instead of a ticker a pipe.
    pub fn tick(&mut self, now: i64, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        let positions: Vec<Pos> = self.pipes.keys().copied().collect();
        for pos in positions {
            self.tick_pipe(pos, now, sink, started);
        }
    }

    /// The pipe at `pos` turns to a side it can take from when the one it faces is gone
    /// (`PipeBehaviourDirectional.onTick`).
    fn face_somewhere(&mut self, pos: Pos) {
        let (kind, faces) = {
            let Some(pipe) = self.pipes.get(&pos) else { return };
            (pipe.kind, pipe.mask & !self.pipe_sides(pos, pipe.mask))
        };
        if !MATERIALS[kind as usize].extracts {
            return;
        }
        let valid = |side: usize| side < 6 && faces & (1 << side) != 0;
        let Some(pipe) = self.pipes.get_mut(&pos) else { return };
        if !usize::try_from(pipe.dir).is_ok_and(valid) {
            let from = pipe.dir.max(0) as usize;
            pipe.dir = (1..=6).map(|step| (from + step) % 6).find(|side| valid(*side)).map_or(-1, |side| side as i8);
        }
    }

    /// Advances the pipe at `pos` to game tick `now`.
    fn tick_pipe(&mut self, pos: Pos, now: i64, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        self.face_somewhere(pos);
        let due = match self.pipes.get_mut(&pos) {
            Some(pipe) => {
                let (due, kept): (Vec<Item<S>>, Vec<Item<S>>) =
                    std::mem::take(&mut pipe.items).into_iter().partition(|item| item.finishes <= now);
                pipe.items = kept;
                due
            }
            None => Vec::new(),
        };
        for item in due {
            self.arrive(pos, item, now, sink, started);
        }
    }

    /// An item that got to the end of its half: the centre of `pos`, or the pipe's side.
    fn arrive(&mut self, pos: Pos, item: Item<S>, now: i64, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        let Some(pipe) = self.pipes.get(&pos) else {
            self.spill(sink, pos, item.side, item.stack);
            return;
        };
        let (kind, mask) = (pipe.kind, pipe.mask);
        if !item.to_center {
            self.leave(pos, item, now, mask, sink, started);
            return;
        }
        let Item { stack, uid, side: from, speed, tried, .. } = item;
        // At the centre: never back the way it came, nor out a side that refused it.
        let candidates = mask & !(1 << from) & !tried;
        let material = &MATERIALS[kind as usize];
        let (sides, shares): (Vec<u8>, Vec<u32>) = if material.filters {
            let (allowed, weights) = {
                let filters = &self.pipes[&pos].filters;
                let same = |filter: &S| filter.same_item(&stack);
                (route::side_check(filters, candidates, same), route::weights(filters, same, S::count))
            };
            let sides: Vec<u8> = (0..6u8).filter(|side| allowed & (1 << side) != 0).collect();
            if sides.len() < 2 {
                (sides, vec![stack.count()])
            } else {
                let weights: Vec<u32> = sides.iter().map(|side| weights[*side as usize]).collect();
                let shares = route::split(stack.count(), &weights, |total| (self.next_random() % u64::from(total)) as u32);
                (sides, shares)
            }
        } else if candidates == 0 {
            (Vec::new(), Vec::new())
        } else {
            (vec![self.pick(candidates)], vec![stack.count()])
        };
        if sides.is_empty() {
            // Nowhere to go and, without an iron pipe, nowhere to bounce to either: back out where it came from.
            self.spill(sink, pos, opposite(from), stack);
            return;
        }
        let speed = match material.speed {
            Some((target, delta)) => ease(speed, target, delta),
            None => ease(speed, DEFAULT_EASE.0, DEFAULT_EASE.1),
        };
        let finishes = now + half_ticks(speed);
        let mut left = stack.count();
        for (side, share) in sides.into_iter().zip(shares) {
            let share = share.min(left);
            if let Some(part) = stack.with_count(share).filter(|_| share > 0) {
                left -= share;
                let outbound = Item { stack: part, uid, to_center: false, side, started: now, finishes, speed, tried };
                self.push(pos, outbound, started);
            }
        }
        if left > 0 {
            self.spill(sink, pos, opposite(from), stack.with_count(left).unwrap_or(stack));
        }
    }

    /// Out of the centre toward the item's side: into the next pipe, an inventory, or back when refused.
    fn leave(&mut self, pos: Pos, item: Item<S>, now: i64, mask: u8, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        let Item { stack, uid, side, speed, tried, .. } = item;
        if mask & (1 << side) == 0 {
            // The end opened while the item travelled: out of that side.
            self.spill(sink, pos, side, stack);
            return;
        }
        let finishes = now + half_ticks(speed);
        let next = offset(pos, side);
        if self.has(next) {
            // A fresh start in the next pipe: only the side it comes in by is closed there.
            self.push(next, Item { stack, uid, to_center: true, side: opposite(side), started: now, finishes, speed, tried: 1 << opposite(side) }, started);
        } else {
            let tried = tried | (1 << side);
            let count = stack.count();
            match sink.insert(next, opposite(side), stack) {
                None => self.stats.delivered += u64::from(count),
                Some(rest) => {
                    let back = Item { stack: rest, uid, to_center: true, side, started: now, finishes, speed, tried };
                    self.push(pos, back, started);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// An item by its kind and count.
    #[derive(Clone, Debug, PartialEq)]
    struct TestStack(u16, u32);

    impl Stack for TestStack {
        fn count(&self) -> u32 {
            self.1
        }
        fn with_count(&self, count: u32) -> Option<Self> {
            (count > 0).then(|| Self(self.0, count))
        }
        fn same_item(&self, other: &Self) -> bool {
            self.0 == other.0
        }
        fn same_kind(&self, other: &Self) -> bool {
            self.0 == other.0
        }
        fn identity_hash(&self) -> u64 {
            u64::from(self.0)
        }
    }

    /// Chests by position and which of them take nothing.
    #[derive(Default)]
    struct Chests {
        slots: BTreeMap<Pos, Vec<TestStack>>,
        full: BTreeSet<Pos>,
        dropped: Vec<(Pos, u8, TestStack)>,
        entered: Vec<(Pos, u8)>,
    }

    impl Sink for Chests {
        type Stack = TestStack;
        fn insert(&mut self, pos: Pos, side: u8, stack: TestStack) -> Option<TestStack> {
            self.entered.push((pos, side));
            if self.full.contains(&pos) {
                return Some(stack);
            }
            // A position without a chest takes nothing, as a block with no item handler does.
            let Some(slot) = self.slots.get_mut(&pos) else {
                return Some(stack);
            };
            slot.push(stack);
            None
        }
        fn drop(&mut self, pos: Pos, side: u8, stack: TestStack) {
            self.dropped.push((pos, side, stack));
        }
        fn extract(&mut self, pos: Pos, side: u8, max: u32, execute: bool) -> Option<TestStack> {
            let slot = self.slots.get_mut(&offset(pos, side))?;
            let index = slot.iter().position(|stack| stack.count() > 0)?;
            let taken = slot[index].with_count(slot[index].count().min(max))?;
            if execute {
                match slot[index].with_count(slot[index].count() - taken.count()) {
                    Some(rest) => slot[index] = rest,
                    None => {
                        slot.remove(index);
                    }
                }
            }
            Some(taken)
        }
    }

    const DOWN: u8 = 0;
    const UP: u8 = 1;
    const NORTH: u8 = 2;
    const SOUTH: u8 = 3;
    const WEST: u8 = 4;
    const EAST: u8 = 5;

    fn side_bits(sides: &[u8]) -> u8 {
        sides.iter().fold(0, |mask, side| mask | (1 << side))
    }

    fn line(net: &mut Net<TestStack>, kinds: &[(Pos, u8, &[u8])]) {
        for &(pos, kind, sides) in kinds {
            net.set_pipe(pos, kind, side_bits(sides));
        }
    }

    fn inject(net: &mut Net<TestStack>, pos: Pos, stack: TestStack, side: u8, speed: f32) {
        net.pipes.get_mut(&pos).expect("the pipe").items.push(Item::enter(stack, side, speed, 0, 0));
    }

    fn total(chests: &Chests, pos: Pos) -> u32 {
        chests.slots.get(&pos).map_or(0, |slot| slot.iter().map(|stack| stack.count()).sum::<u32>())
    }

    fn run(net: &mut Net<TestStack>, chests: &mut Chests, from: i64, ticks: i64) {
        for now in from..from + ticks {
            net.tick(now, chests, &mut Silent);
        }
    }


    #[test]
    fn pipe_kinds_join_as_bcce_has_them() {
        for a in 0..5u8 {
            for b in 0..5u8 {
                assert_eq!(connects(a, b), connects(b, a), "{a} {b}");
            }
        }
        assert!(connects(WOOD_ITEM, COBBLESTONE_ITEM) && connects(COBBLESTONE_ITEM, WOOD_ITEM));
        assert!(connects(STONE_ITEM, GOLD_ITEM) && connects(DIAMOND_ITEM, COBBLESTONE_ITEM) && connects(WOOD_ITEM, DIAMOND_ITEM));
        assert!(!connects(WOOD_ITEM, WOOD_ITEM), "two wooden pipes never join");
        assert!(!connects(COBBLESTONE_ITEM, STONE_ITEM), "cobblestone and stone pass each other by");
        assert!(connects(COBBLESTONE_ITEM, COBBLESTONE_ITEM) && connects(STONE_ITEM, STONE_ITEM));
    }

    #[test]
    fn a_half_pipe_takes_its_speed_in_ticks() {
        assert_eq!(half_ticks(0.5), 1);
        assert_eq!(half_ticks(EXTRACT_SPEED), 7);
        assert_eq!(half_ticks(0.072), 7);
        assert_eq!(half_ticks(0.25), 2);
        assert_eq!(half_ticks(0.01), 50);
        assert_eq!(half_ticks(0.0), 500);
    }

    #[test]
    fn a_position_runs_from_the_side_to_the_centre_and_out_again() {
        let item = Item::enter(TestStack(1, 1), WEST, 0.08, 0, 0);
        assert_eq!(position(&item, 0.0), [0.0, 0.5, 0.5]);
        assert_eq!(position(&item, 0.5), [0.25, 0.5, 0.5]);
        assert_eq!(position(&item, 1.0), [0.5, 0.5, 0.5]);
        let out = item.crossing(false, NORTH, 0.08, 7);
        assert_eq!(position(&out, 0.0), [0.5, 0.5, 0.5]);
        assert_eq!(position(&out, 1.0), [0.5, 0.5, 0.0]);
        let up = item.crossing(false, UP, 0.08, 7);
        assert_eq!(position(&up, 1.0), [0.5, 1.0, 0.5]);
    }

    #[test]
    fn a_saved_item_reads_back_as_it_was_saved() {
        let item = Item::enter(TestStack(7, 3), UP, 0.08, 100, 0).crossing(false, EAST, 0.064, 107);
        let bytes = item.encode();
        assert_eq!(Item::decode(item.stack.clone(), bytes), Some(item.clone()));
        let mut broken = bytes;
        broken[3..7].copy_from_slice(&0.0f32.to_le_bytes());
        assert_eq!(Item::decode(item.stack.clone(), broken), None);
    }

    #[test]
    fn a_paid_wooden_pipe_pulls_a_stack_through_stone_into_a_chest() {
        let (west, east) = ([0, 64, 0], [3, 64, 0]);
        let mut chests = Chests {
            slots: BTreeMap::from([(west, vec![TestStack(1, 5)]), (east, vec![])]),
            ..Default::default()
        };
        let mut net = Net::default();
        line(&mut net, &[([1, 64, 0], WOOD_ITEM, &[WEST, EAST]), ([2, 64, 0], STONE_ITEM, &[WEST, EAST])]);
        // One tick turns the pipe to the chest on its west; two MJ then buy up to two items.
        net.tick(0, &mut chests, &mut Silent);
        let left = net.powered([1, 64, 0], 0, 2 * MJ_PER_ITEM, true, &mut chests, &mut Silent);
        assert_eq!(left, 0, "both items are paid for");
        assert_eq!(chests.slots[&west], [TestStack(1, 3)]);
        // Tick 7: the centre of the wooden pipe; 14: into the stone pipe; 21: its centre; 29: the chest.
        let mut delivered_at = None;
        for now in 1..30 {
            net.tick(now, &mut chests, &mut Silent);
            if delivered_at.is_none() && net.stats.delivered > 0 {
                delivered_at = Some(now);
            }
        }
        assert_eq!(delivered_at, Some(29), "seven, seven, seven, then eight ticks");
        assert_eq!(chests.slots[&east], [TestStack(1, 2)]);
        // The chest is entered through the face opposite the pipe's east side.
        assert_eq!(chests.entered, [(east, WEST)]);
        assert_eq!((net.stats.extracted, net.stats.delivered, net.stats.dropped, net.items()), (2, 2, 0, 0));
    }

    #[test]
    fn a_wooden_pipe_pulls_only_what_its_power_pays_for() {
        let (west, south) = ([0, 0, 0], [1, 0, 1]);
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![TestStack(1, 5)]);
        chests.slots.insert(south, vec![TestStack(2, 5)]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], WOOD_ITEM, &[WEST, SOUTH])]);
        run(&mut net, &mut chests, 0, 200);
        assert_eq!((net.stats.extracted, net.items()), (0, 0), "no engine, nothing moves");
        // Half an MJ buys nothing at all: the power comes back whole.
        let half = MJ_PER_ITEM / 2;
        assert_eq!(net.powered([1, 0, 0], 200, half, true, &mut chests, &mut Silent), half);
        // Asked, not paid: the answer is what a real push would leave, and the chest keeps its items.
        // With nothing to guide it the pipe faces the first inventory round from up: south.
        let asked = net.powered([1, 0, 0], 201, 512 * MJ_PER_ITEM, false, &mut chests, &mut Silent);
        assert_eq!(asked, (512 - 5) * MJ_PER_ITEM);
        assert_eq!(total(&chests, south), 5);
        // Paid: five MJ take the five items of the chest it faces and leave nothing over.
        assert_eq!(net.powered([1, 0, 0], 202, 5 * MJ_PER_ITEM, true, &mut chests, &mut Silent), 0);
        assert_eq!(total(&chests, south), 0);
        assert_eq!(total(&chests, west), 5);
        assert_eq!((net.stats.extracted, net.items()), (5, 5));
    }

    #[test]
    fn a_refused_item_comes_back_to_the_centre_and_takes_another_side() {
        let (full, open) = ([1, 0, 0], [0, 0, 1]);
        let mut bounced = 0;
        for seed in 0..400u64 {
            let mut chests = Chests { slots: BTreeMap::from([(open, vec![])]), full: BTreeSet::from([full]), ..Default::default() };
            let mut net = Net::default();
            net.random = seed.wrapping_mul(2_654_435_761) | 1;
            line(&mut net, &[([0, 0, 0], STONE_ITEM, &[WEST, EAST, SOUTH])]);
            inject(&mut net, [0, 0, 0], TestStack(3, 2), WEST, 0.05);
            run(&mut net, &mut chests, 0, 80);
            assert_eq!(chests.slots.get(&open), Some(&vec![TestStack(3, 2)]), "seed {seed}: {:?}", chests.dropped);
            assert!(chests.slots.get(&full).is_none(), "seed {seed}");
            assert_eq!(net.stats.dropped, 0, "seed {seed}");
            if net.stats.starts >= 3 {
                bounced += 1;
            }
        }
        assert!(bounced > 0 && bounced < 400, "both the direct and the refused way happen: {bounced}");
    }

    #[test]
    fn a_side_with_no_inventory_at_all_refuses_too() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], STONE_ITEM, &[WEST, EAST])]);
        inject(&mut net, [0, 0, 0], TestStack(3, 2), WEST, 0.05);
        run(&mut net, &mut chests, 0, 80);
        // Refused by the empty east side, it goes back to the centre, where nothing is left: out the way it came.
        assert_eq!(chests.dropped, [([0, 0, 0], WEST, TestStack(3, 2))]);
        assert_eq!((net.stats.delivered, net.items()), (0, 0));
    }

    #[test]
    fn an_item_with_nowhere_to_goes_back_out_where_it_came_from() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], STONE_ITEM, &[WEST])]);
        inject(&mut net, [0, 0, 0], TestStack(3, 4), WEST, 0.05);
        run(&mut net, &mut chests, 0, 20);
        assert_eq!(chests.dropped, [([0, 0, 0], EAST, TestStack(3, 4))]);
        assert_eq!((net.stats.dropped, net.stats.delivered, net.items()), (4, 0, 0));
    }

    #[test]
    fn an_end_that_opens_while_the_item_travels_drops_it_there() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], STONE_ITEM, &[WEST, EAST])]);
        inject(&mut net, [0, 0, 0], TestStack(3, 4), WEST, 0.05);
        run(&mut net, &mut chests, 0, 10);
        net.set_pipe([0, 0, 0], STONE_ITEM, side_bits(&[WEST]));
        run(&mut net, &mut chests, 10, 20);
        assert_eq!(chests.dropped, [([0, 0, 0], EAST, TestStack(3, 4))]);
    }

    #[test]
    fn speeds_change_only_at_a_centre_and_only_so_far() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[
            ([0, 0, 0], WOOD_ITEM, &[WEST, EAST]),
            ([1, 0, 0], GOLD_ITEM, &[WEST, EAST]),
            ([2, 0, 0], STONE_ITEM, &[WEST, EAST]),
            ([3, 0, 0], COBBLESTONE_ITEM, &[WEST, EAST]),
        ]);
        inject(&mut net, [0, 0, 0], TestStack(1, 1), WEST, EXTRACT_SPEED);
        // (tick the half starts, pipe, speed): each centre eases the speed once, toward its pipe's target.
        let expected = [
            (0, 0, 0.08),
            (7, 0, 0.072),
            (14, 1, 0.072),
            (21, 1, 0.142),
            (25, 2, 0.142),
            (29, 2, 0.134),
            (33, 3, 0.134),
            (37, 3, 0.114),
        ];
        let mut seen: Vec<(i64, i32, f32)> = Vec::new();
        for now in 0..40 {
            net.tick(now, &mut chests, &mut Silent);
            for (&pos, pipe) in &net.pipes {
                if let Some(item) = pipe.items.first() {
                    let state = (item.started, pos[0], item.speed);
                    if seen.last() != Some(&state) {
                        seen.push(state);
                    }
                }
            }
        }
        assert_eq!(seen.iter().map(|state| (state.0, state.1)).collect::<Vec<_>>(), expected.iter().map(|state| (state.0, state.1)).collect::<Vec<_>>());
        for (seen, expected) in seen.iter().zip(expected) {
            assert!((seen.2 - expected.2).abs() < 1e-5, "{seen:?} vs {expected:?}");
        }
    }

    #[test]
    fn a_closed_ring_keeps_its_items_moving_forever() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[
            ([0, 0, 0], GOLD_ITEM, &[SOUTH, EAST]),
            ([1, 0, 0], GOLD_ITEM, &[WEST, SOUTH]),
            ([1, 0, 1], GOLD_ITEM, &[NORTH, WEST]),
            ([0, 0, 1], GOLD_ITEM, &[EAST, NORTH]),
        ]);
        for _ in 0..3 {
            inject(&mut net, [0, 0, 0], TestStack(1, 1), WEST, 0.25);
        }
        for now in 0..4000 {
            net.tick(now, &mut chests, &mut Silent);
            assert_eq!(net.items(), 3, "tick {now}");
        }
        assert_eq!((net.stats.dropped, net.stats.delivered, chests.entered.len()), (0, 0, 0));
        // A half takes two ticks at 0.25, so each item starts 1999 halves in 4000 ticks.
        assert_eq!(net.stats.starts, 3 * 1999);
    }

    #[test]
    fn a_diamond_pipe_shares_a_stack_by_its_filters() {
        let (heavy, light) = ([0, 0, 0], [2, 0, 0]);
        let (mut heavy_total, mut light_total) = (0u32, 0u32);
        for seed in 0..300u64 {
            let mut chests = Chests { slots: BTreeMap::from([(heavy, vec![]), (light, vec![])]), ..Default::default() };
            let mut net = Net::default();
            net.random = seed.wrapping_mul(7919) | 1;
            line(&mut net, &[([1, 0, 0], DIAMOND_ITEM, &[WEST, EAST, NORTH])]);
            {
                let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the diamond pipe");
                pipe.filters[WEST as usize][0] = Some(TestStack(1, 3));
                pipe.filters[EAST as usize][0] = Some(TestStack(1, 1));
                pipe.items.push(Item::enter(TestStack(1, 10), NORTH, 0.05, 0, 0));
            }
            run(&mut net, &mut chests, 0, 40);
            let (west, east) = (total(&chests, heavy), total(&chests, light));
            assert_eq!(west + east, 10, "seed {seed}");
            assert!((6..=8).contains(&west) && (2..=4).contains(&east), "seed {seed}: {west} {east}");
            heavy_total += west;
            light_total += east;
        }
        let ratio = heavy_total as f64 / light_total as f64;
        assert!((2.8..3.2).contains(&ratio), "{heavy_total} vs {light_total}");
    }

    #[test]
    fn a_diamond_pipe_drops_what_no_filter_names() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], DIAMOND_ITEM, &[WEST, EAST, NORTH])]);
        {
            let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the diamond pipe");
            pipe.filters[WEST as usize][0] = Some(TestStack(1, 1));
            pipe.filters[EAST as usize][0] = Some(TestStack(1, 1));
            pipe.items.push(Item::enter(TestStack(2, 3), NORTH, 0.05, 0, 0));
        }
        run(&mut net, &mut chests, 0, 40);
        assert_eq!(chests.dropped, [([1, 0, 0], SOUTH, TestStack(2, 3))]);
        assert_eq!(chests.entered.len(), 0);
    }

    #[test]
    fn items_are_never_made_nor_lost() {
        let mut chests = Chests { full: BTreeSet::from([[3, 0, 1]]), ..Default::default() };
        chests.slots.insert([-1, 0, 0], vec![TestStack(1, 40)]);
        chests.slots.insert([2, 0, 0], vec![]);
        chests.slots.insert([1, 0, 2], vec![]);
        let mut net = Net::default();
        line(&mut net, &[
            ([0, 0, 0], WOOD_ITEM, &[WEST, EAST]),
            ([1, 0, 0], STONE_ITEM, &[WEST, EAST, SOUTH]),
            ([2, 0, 0], DIAMOND_ITEM, &[WEST, EAST]),
            ([3, 0, 0], GOLD_ITEM, &[WEST]),
            ([1, 0, 1], COBBLESTONE_ITEM, &[NORTH, SOUTH]),
        ]);
        {
            let pipe = net.pipes.get_mut(&[2, 0, 0]).expect("the diamond pipe");
            pipe.filters[EAST as usize][0] = Some(TestStack(1, 1));
        }
        for now in 0..3000 {
            net.powered([0, 0, 0], now, 10 * MJ_PER_ITEM, true, &mut chests, &mut Silent);
            net.tick(now, &mut chests, &mut Silent);
            let stored: u32 = chests.slots.values().flat_map(|slot| slot.iter().map(|stack| stack.count())).sum::<u32>()
                + chests.dropped.iter().map(|(_, _, stack)| stack.count()).sum::<u32>();
            assert_eq!(stored + u32::try_from(net.items()).unwrap(), 40, "tick {now}");
        }
        assert_eq!(net.stats.extracted, u64::from(net.stats.delivered) + net.stats.dropped + net.items());
        assert_eq!(total(&chests, [3, 0, 1]), 0, "a full chest keeps an item out");
    }
}
