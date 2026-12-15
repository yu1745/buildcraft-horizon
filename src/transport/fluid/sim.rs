//! A fluid pipe's seven sections, with no Horizon type, so the numbers are checked on the host
//! against BCCE's `PipeFlowFluids`. Each pipe has a centre and one section a connected face;
//! fluid a pipe takes in waits `delay` ticks in the section's `incoming` ring before it can
//! leave, at most `transfer` millibuckets a tick leave or enter, and a section holds `capacity`.
//!
//! The tick is BCCE's, in its order: `moveFromPipe` (a face's section into the neighbouring
//! container or pipe), `moveFromCenter` (the centre into the face sections, split by
//! `EqualFlowMath.share`), then `moveToCenter` (face sections into the centre, split the same
//! way). A section's direction (`ticksInDirection`) is BCCE's: positive after it sent fluid,
//! negative after it received, and it walks to 0 within 60 ticks. A section that received may
//! still send (`canOutput` is `ticksInDirection >= 0`), which is what lets a pipe pass fluid on.
#![allow(dead_code)]

use std::fmt::Debug;

/// The six faces, by `Direction`'s number, then the centre (`EnumPipePart`).
pub const CENTER: usize = 6;
/// A `Direction`'s step, by its number (down, up, north, south, west, east).
pub const NORMAL: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
/// BCCE's `DIRECTION_COOLDOWN`.
pub const DIRECTION_COOLDOWN: i32 = 60;
pub const COOLDOWN_INPUT: i32 = -DIRECTION_COOLDOWN;
pub const COOLDOWN_OUTPUT: i32 = DIRECTION_COOLDOWN;

/// `PipeFlowFluids.FLOW_MULTIPLIER`: blocks a client tick the texture walks.
pub const FLOW_MULTIPLIER: f64 = 0.016;

/// Java's `Math.signum`: zero has no direction. Rust's `f64::signum` answers 1 for zero, which
/// made a still pipe's centre texture walk.
pub fn signed(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// The texture offset of one face's section after a client tick (`getOffsetsForRender`).
pub fn face_offset(last: [f64; 3], ticks: i32, normal: [i32; 3]) -> [f64; 3] {
    let mult = signed(f64::from(ticks));
    std::array::from_fn(|axis| last[axis] + f64::from(normal[axis]) * (-FLOW_MULTIPLIER * mult))
}

/// The centre's offset: the sum of the six faces' directions, zero when they cancel.
pub fn centre_offset(last: [f64; 3], ticks: [i32; 6]) -> [f64; 3] {
    let mut direction = [0.0f64; 3];
    for (face, value) in ticks.iter().enumerate() {
        let normal = NORMAL[face];
        for axis in 0..3 {
            direction[axis] += f64::from(normal[axis]) * signed(f64::from(*value));
        }
    }
    std::array::from_fn(|axis| last[axis] + signed(direction[axis]) * -FLOW_MULTIPLIER)
}

/// A fluid as a pipe holds it: comparable, cloneable, and able to say it is empty. The runtime
/// type carries the game's id and components; the host tests use a bare name.
pub trait Fluid: Clone + PartialEq + Debug {
    fn empty() -> Self;
    fn is_empty(&self) -> bool;
}

/// The two layers of BCCE's connection test that matter to a fluid pipe's behaviour (the flow
/// layer itself is `transport::sim::flow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Open,
    Wood,
    Stone,
    Cobble,
    Quartz,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Router {
    Plain,
    Iron,
    Diamond,
    WoodDiamond,
    Clay,
    Void,
}

/// A fluid pipe material, by the `kind` value R0 fixed (the material number, 17 to 27; the
/// block's `kind` property still names it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub kind: u8,
    pub name: &'static str,
    pub family: Family,
    pub router: Router,
    /// Millibuckets a tick through one section and out of the centre.
    pub transfer: u32,
    /// Ticks an amount waits before it may leave its section.
    pub delay: u32,
    /// What one section holds: `max(1000, transfer * delay)` (`FluidTransferInfo`).
    pub capacity: u32,
    /// Wooden pipes take fluid out of the block they face, with MJ.
    pub extracts: bool,
    /// It faces a neighbour for its extraction, and an iron pipe sends only there.
    pub directional: bool,
    /// `canConnect(BlockEntity)`: a sandstone fluid pipe refuses containers.
    pub to_container: bool,
}

pub const WOOD_FLUID: u8 = 17;
pub const STONE_FLUID: u8 = 18;
pub const COBBLESTONE_FLUID: u8 = 19;
pub const QUARTZ_FLUID: u8 = 20;
pub const GOLD_FLUID: u8 = 21;
pub const SANDSTONE_FLUID: u8 = 22;
pub const IRON_FLUID: u8 = 23;
pub const DIAMOND_FLUID: u8 = 24;
pub const CLAY_FLUID: u8 = 25;
pub const VOID_FLUID: u8 = 26;
pub const DIAMOND_WOOD_FLUID: u8 = 27;

const fn params(
    kind: u8,
    name: &'static str,
    family: Family,
    router: Router,
    transfer: u32,
    delay: u32,
) -> Params {
    Params {
        kind,
        name,
        family,
        router,
        transfer,
        delay,
        capacity: if transfer * delay > 1000 { transfer * delay } else { 1000 },
        extracts: matches!(router, Router::WoodDiamond) || kind == WOOD_FLUID,
        directional: matches!(router, Router::Iron) || matches!(router, Router::WoodDiamond) || kind == WOOD_FLUID,
        to_container: kind != SANDSTONE_FLUID,
    }
}

/// The eleven fluid pipes, in BCCE's configuration (`BCTransportConfig.reloadConfig`, base rate
/// 10 mB/t): cobble and wood 10 mB/t at a 10 tick delay, stone and sandstone twice that, clay /
/// iron / quartz four times, diamond / diamond wood / void eight times, and gold eight times at
/// a two tick delay.
pub const PARAMS: [Params; 11] = [
    params(COBBLESTONE_FLUID, "cobblestone_fluid", Family::Cobble, Router::Plain, 10, 10),
    params(WOOD_FLUID, "wood_fluid", Family::Wood, Router::Plain, 10, 10),
    params(STONE_FLUID, "stone_fluid", Family::Stone, Router::Plain, 20, 10),
    params(SANDSTONE_FLUID, "sandstone_fluid", Family::Open, Router::Plain, 20, 10),
    params(CLAY_FLUID, "clay_fluid", Family::Open, Router::Clay, 40, 10),
    params(IRON_FLUID, "iron_fluid", Family::Open, Router::Iron, 40, 10),
    params(QUARTZ_FLUID, "quartz_fluid", Family::Quartz, Router::Plain, 40, 10),
    params(DIAMOND_FLUID, "diamond_fluid", Family::Open, Router::Diamond, 80, 10),
    params(DIAMOND_WOOD_FLUID, "diamond_wood_fluid", Family::Wood, Router::WoodDiamond, 80, 10),
    params(GOLD_FLUID, "gold_fluid", Family::Open, Router::Plain, 80, 2),
    params(VOID_FLUID, "void_fluid", Family::Open, Router::Void, 80, 10),
];

/// The material of a fluid pipe kind, by its material number (17 to 27).
pub fn params_of(kind: u8) -> Option<Params> {
    PARAMS.iter().copied().find(|params| params.kind == kind)
}

pub fn params_named(name: &str) -> Option<Params> {
    PARAMS.iter().copied().find(|params| params.name == name)
}

/// The `FilterMode` of a diamond wooden pipe, as work package 09's item table has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    WhiteList,
    BlackList,
    RoundRobin,
    RoundRobinBlocking,
}

impl Mode {
    pub fn from_index(index: u8) -> Self {
        match index {
            1 => Self::BlackList,
            2 => Self::RoundRobin,
            3 => Self::RoundRobinBlocking,
            _ => Self::WhiteList,
        }
    }

    pub fn uses_round_robin_cursor(self) -> bool {
        matches!(self, Self::RoundRobin | Self::RoundRobinBlocking)
    }
}

/// `EqualFlowMath.share`: what one path of `path_count` gets, with `per_path_limit` a path and
/// `total_available` in all; a path with anything at all gets at least one unit while there is
/// fluid to give.
pub fn share(path_available: u32, per_path_limit: u32, path_count: u32, total_available: u32) -> u32 {
    if path_available == 0 || per_path_limit == 0 || path_count == 0 || total_available == 0 {
        return 0;
    }
    let aggregate = u64::from(per_path_limit) * u64::from(path_count);
    let fraction = u64::from(aggregate.min(u64::from(total_available))) as f64 / aggregate as f64;
    let amount = ((f64::from(path_available) * fraction) as u32).min(path_available);
    amount.min(path_available).max(1)
}

/// One section of a pipe (`PipeFlowFluids.Section`): what it holds, the delayed amounts waiting
/// in its ring, and the direction it last moved in.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub amount: u32,
    /// `incoming[current_time]` is the amount that arrived this tick and is not yet matured.
    pub incoming: Vec<u32>,
    pub incoming_total: u32,
    pub current_time: usize,
    /// `ticksInDirection`: 0 free, positive it sent (`COOLDOWN_OUTPUT`), negative it received.
    pub ticks: i32,
    pub last_sent: u32,
    pub last_dir: i8,
}

impl Section {
    fn new(delay: u32) -> Self {
        Self {
            amount: 0,
            incoming: vec![0; delay.max(1) as usize],
            incoming_total: 0,
            current_time: 0,
            ticks: 0,
            last_sent: 0,
            last_dir: 0,
        }
    }

    fn reset(&mut self, delay: u32) {
        let length = delay.max(1) as usize;
        if self.incoming.len() == length {
            self.incoming.fill(0);
        } else {
            self.incoming = vec![0; length];
        }
        self.incoming_total = 0;
        self.current_time = 0;
        self.ticks = 0;
    }

    /// 1 when it sent (`OUT`), -1 when it received (`IN`), 0 free.
    pub fn dir(&self) -> i8 {
        self.ticks.signum() as i8
    }

    pub fn can_input(&self) -> bool {
        self.ticks <= 0
    }

    pub fn can_output(&self) -> bool {
        self.ticks >= 0
    }

    /// `getMaxFilled`: the room, and no more than this tick's share of the transfer.
    pub fn max_filled(&self, capacity: u32, transfer: u32) -> u32 {
        let room = capacity.saturating_sub(self.amount);
        let this_tick = transfer.saturating_sub(self.incoming[self.current_time.min(self.incoming.len().saturating_sub(1))]);
        room.min(this_tick)
    }

    /// `getMaxDrained`: what has matured, and no more than this tick's transfer.
    pub fn max_drained(&self, transfer: u32) -> u32 {
        transfer.min(self.amount.saturating_sub(self.incoming_total))
    }

    /// `fill`: the per-tick limit applies, as a foreign handler filling the pipe does.
    pub fn fill(&mut self, max: u32, capacity: u32, transfer: u32, execute: bool) -> u32 {
        let to_fill = max.min(self.max_filled(capacity, transfer));
        if to_fill == 0 {
            return 0;
        }
        if execute {
            self.incoming[self.current_time] += to_fill;
            self.incoming_total += to_fill;
            self.amount += to_fill;
        }
        to_fill
    }

    /// `fillInternal`: room only, as a wooden pipe pulling fluid in does (it may take the whole
    /// section in one call).
    pub fn fill_internal(&mut self, max: u32, capacity: u32, execute: bool) -> u32 {
        let to_fill = max.min(capacity.saturating_sub(self.amount));
        if to_fill == 0 {
            return 0;
        }
        if execute {
            self.incoming[self.current_time] += to_fill;
            self.incoming_total += to_fill;
            self.amount += to_fill;
        }
        to_fill
    }

    /// `drainInternal`: matured fluid only, and no more than this tick's transfer.
    pub fn drain_internal(&mut self, max: u32, transfer: u32, execute: bool) -> u32 {
        let drained = max.min(self.max_drained(transfer));
        if drained == 0 {
            return 0;
        }
        if execute {
            self.amount -= drained;
        }
        drained
    }

    /// `advanceForMovement`: the amount that arrived `delay` ticks ago matures.
    fn advance(&mut self) {
        let at = self.current_time;
        self.incoming_total = self.incoming_total.saturating_sub(self.incoming[at]);
        self.incoming[at] = 0;
    }

    fn advance_time(&mut self) {
        self.current_time = (self.current_time + 1) % self.incoming.len().max(1);
    }

    /// `forceDrain`: take from the matured fluid first, then from the newest delayed amounts.
    pub fn force_drain(&mut self, max: u32) {
        let drained = max.min(self.amount);
        if drained == 0 {
            return;
        }
        let matured = self.amount.saturating_sub(self.incoming_total);
        let delayed = drained.saturating_sub(matured);
        self.amount -= drained;
        self.remove_delayed(delayed);
        self.trim_delayed();
    }

    fn trim_delayed(&mut self) {
        if self.incoming_total > self.amount {
            self.remove_delayed(self.incoming_total - self.amount);
        }
    }

    fn remove_delayed(&mut self, to_remove: u32) {
        let mut remaining = to_remove.min(self.incoming_total);
        let length = self.incoming.len().max(1);
        for age in 0..length {
            if remaining == 0 {
                break;
            }
            let index = (self.current_time + length - (age % length)) % length;
            let removed = self.incoming[index].min(remaining);
            self.incoming[index] -= removed;
            self.incoming_total -= removed;
            remaining -= removed;
        }
    }
}

/// What a pipe's move did, and whether anything of it changed: the caller sends a message when
/// an amount or a direction differs from what was last sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub from_pipe: u32,
    pub from_center: u32,
    pub to_center: u32,
    pub changed: bool,
}

/// What a pipe's six neighbours are, cached until a block or connection changes: an unloaded or
/// unjoined face, another fluid pipe (with its parameters), a fluid container, or anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Neighbour {
    #[default]
    Unknown,
    None,
    Pipe(Params),
    Container,
    Other,
}

/// What a save must record: the fluid, each section's amount, cooldown and delay ring. The ring's
/// `current_time` is a phase, not state; a static pipe must not be written every tick because its
/// pointer moved. Anything that changes an amount, a cooldown or a delayed amount does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionSnapshot {
    pub amount: u32,
    pub ticks: i32,
    pub incoming: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot<F: Fluid> {
    pub fluid: Option<F>,
    pub sections: [SectionSnapshot; 7],
}

/// The world a pipe pushes into: whether a face can take fluid at all (a fluid pipe, or a block
/// with a fluid capability) and how much it took.
pub trait Push<F: Fluid> {
    fn accepts(&mut self, side: u8, fluid: &F) -> bool;
    /// Offers up to `amount`; how much the neighbour took.
    fn push(&mut self, side: u8, fluid: &F, amount: u32) -> u32;
}

/// A pipe with no neighbour that takes anything.
pub struct Nowhere;

impl<F: Fluid> Push<F> for Nowhere {
    fn accepts(&mut self, _: u8, _: &F) -> bool {
        false
    }

    fn push(&mut self, _: u8, _: &F, _: u32) -> u32 {
        0
    }
}

/// One fluid pipe's runtime state.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipe<F: Fluid> {
    pub params: Params,
    pub fluid: Option<F>,
    pub sections: [Section; 7],
    pub connected: u8,
    /// The connected sides whose neighbour is not a pipe (a container, BCCE's `ConnectedType.TILE`),
    /// for a clay pipe's preference.
    pub containers: u8,
    /// `currentDir`, -1 for the centre.
    pub dir: i8,
    pub mode: Mode,
    pub current: i8,
    /// Six sets of nine for a diamond pipe, nine for a diamond wooden one; a slot with fluid the
    /// item stack in it holds (an empty bucket or a non-fluid item is no filter).
    pub filters: Vec<Option<F>>,
    /// For the random order of the centre's outputs, a plain xorshift.
    pub rng: u64,
    /// Ticks until this pipe may send its amounts to the clients again (`SafeTimeTracker(10, 4)`).
    pub send_in: i32,
    /// The six faces' kinds, read when the world changed rather than every tick.
    pub neighbours: [Neighbour; 6],
    pub neighbours_valid: bool,
    /// Whether the next tick has anything to do; an empty or settled pipe sleeps.
    pub active: bool,
    /// A connection, neighbour or block changed: the facing and the neighbour cache are remade.
    pub dirty: bool,
    /// A neighbour wrote this pipe this tick; its one attachment write is still owed.
    pub dirty_save: bool,
    /// A newly placed pipe must tell its clients even when it is empty: they may remember an
    /// older pipe at the position.
    pub force_send: bool,
    /// A change is waiting out the network tracker's delay; the pipe must stay awake to send it.
    pub send_pending: bool,
    /// Whether the block state's light is already on, so only a change writes it.
    pub lit: bool,
    /// 仅用于提示，按游戏刻取模，睡眠期间的旧样本自动失效。
    pub moved: [(i64, u32); 10],
}

impl<F: Fluid> Pipe<F> {
    pub fn new(params: Params) -> Self {
        let params = {
            let transfer = params.transfer / 10 * crate::config::get().fluid_rate;
            Params { transfer, capacity: (transfer * params.delay).max(1000), ..params }
        };
        let filters = match params.router {
            Router::Diamond => 6 * 9,
            Router::WoodDiamond => 9,
            _ => 0,
        };
        Self {
            params,
            fluid: None,
            sections: std::array::from_fn(|_| Section::new(params.delay)),
            connected: 0,
            containers: 0,
            dir: -1,
            mode: Mode::WhiteList,
            current: if params.router == Router::WoodDiamond { 0 } else { -1 },
            filters: vec![None; filters],
            rng: 0x9E37_79B9_7F4A_7C15 ^ u64::from(params.kind),
            send_in: 0,
            neighbours: [Neighbour::Unknown; 6],
            neighbours_valid: false,
            active: false,
            dirty: true,
            dirty_save: false,
            force_send: true,
            send_pending: false,
            lit: false,
            moved: [(0, 0); 10],
        }
    }

    pub fn capacity(&self) -> u32 {
        self.params.capacity
    }

    pub fn transfer(&self) -> u32 {
        self.params.transfer
    }

    pub fn has_fluid(&self) -> bool {
        self.sections.iter().any(|section| section.amount > 0)
    }

    pub fn total(&self) -> u32 {
        self.sections.iter().map(|section| section.amount).sum()
    }

    /// The state a save has to keep, ignoring only the ring's phase.
    pub fn snapshot(&self) -> Snapshot<F> {
        Snapshot {
            fluid: self.fluid.clone(),
            sections: std::array::from_fn(|index| {
                let section = &self.sections[index];
                SectionSnapshot {
                    amount: section.amount,
                    ticks: section.ticks,
                    incoming: section.incoming.clone(),
                }
            }),
        }
    }

    /// A cheap, allocation-free fingerprint of the state a save keeps (the ring's phase is not
    /// part of it). Only a difference builds the attachment.
    pub fn save_hash(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        fn mix(hash: &mut u64, value: u64) {
            *hash ^= value;
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        for section in &self.sections {
            mix(&mut hash, u64::from(section.amount));
            mix(&mut hash, section.ticks as u32 as u64);
            mix(&mut hash, section.incoming.len() as u64);
            for amount in &section.incoming {
                mix(&mut hash, u64::from(*amount));
            }
        }
        hash
    }

    /// `setFluid`: the delay ring starts over, and every direction with it.
    pub fn set_fluid(&mut self, fluid: Option<F>) {
        let empty = fluid.as_ref().is_none_or(Fluid::is_empty);
        self.fluid = if empty { None } else { fluid };
        for section in &mut self.sections {
            section.reset(self.params.delay);
        }
    }

    fn next_random(&mut self) -> u64 {
        let mut value = self.rng | 1;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.rng = value;
        value
    }

    /// `WeightedOrder.uniformOrder` with unit weights: a shuffle whose input order is the
    /// candidates' (`EnumSet`'s) order.
    fn shuffle(&mut self, mut order: Vec<u8>) -> Vec<u8> {
        let mut at = 0;
        while at < order.len() {
            let span = (order.len() - at) as u64;
            let selected = at + (self.next_random() % span) as usize;
            let value = order[selected];
            for index in (at + 1..=selected).rev() {
                order[index] = order[index - 1];
            }
            order[at] = value;
            at += 1;
        }
        order
    }

    /// Whether fluid of this pipe may leave by `side` (`PipeEventFluid.SideCheck`): an iron pipe
    /// only its facing side, a wooden one every side but the one it draws from, a diamond pipe's
    /// sides as its filters say, and a clay pipe preferring containers (handled in the order).
    /// A side the pipe does not join has no capability at all (`getCapabilityFromPipe`).
    pub fn output_allowed(&self, side: u8) -> bool {
        if self.connected & (1 << side) == 0 {
            return false;
        }
        match self.params.router {
            Router::Iron => usize::from(side) == usize::try_from(self.dir).unwrap_or(usize::MAX),
            Router::WoodDiamond => self.dir < 0 || side as i8 != self.dir,
            Router::Plain if self.params.extracts => self.dir < 0 || side as i8 != self.dir,
            Router::Diamond => {
                let SideFilters { found, matches } = self.side_filters(side);
                !found || matches
            }
            Router::Plain | Router::Clay | Router::Void => true,
        }
    }

    /// A diamond pipe's six sets of nine (`PipeBehaviourDiamondFluid.sideCheck`).
    fn side_filters(&self, side: u8) -> SideFilters {
        let mut found = false;
        let mut matches = false;
        if self.params.router != Router::Diamond {
            return SideFilters { found, matches };
        }
        let fluid = match &self.fluid {
            Some(fluid) => fluid,
            None => return SideFilters { found, matches },
        };
        let base = 9 * side as usize;
        for slot in base..(base + 9).min(self.filters.len()) {
            if let Some(filter) = &self.filters[slot] {
                found = true;
                if filter == fluid {
                    matches = true;
                }
            }
        }
        SideFilters { found, matches }
    }

    /// The sides the centre may send into, in `EnumSet` order, after the behaviour's own rules
    /// (`SideCheck`): the highest priority group only (a diamond pipe's matching sides, a clay
    /// pipe's containers).
    fn centre_order(&mut self, candidates: u8) -> Vec<u8> {
        let mut sides: Vec<u8> = (0..6).filter(|side| candidates & (1 << side) != 0 && self.output_allowed(*side)).collect();
        match self.params.router {
            Router::Clay => {
                let containers = self.containers & candidates;
                if containers != 0 {
                    sides.retain(|side| containers & (1 << side) != 0);
                }
            }
            Router::Diamond => {
                if sides.iter().any(|side| self.side_filters(*side).matches) {
                    sides.retain(|side| self.side_filters(*side).matches);
                }
            }
            _ => {}
        }
        self.shuffle(sides)
    }

    /// Move fluid out of the face sections into their neighbours (`moveFromPipe`).
    fn move_from_pipe(&mut self, push: &mut dyn Push<F>) -> u32 {
        let Some(fluid) = self.fluid.clone() else { return 0 };
        let mut moved = 0;
        for side in 0..6u8 {
            let transfer = self.params.transfer;
            let section = &mut self.sections[side as usize];
            if !section.can_output() {
                continue;
            }
            let max = section.drain_internal(transfer, transfer, false);
            if max == 0 || !self.output_allowed(side) {
                continue;
            }
            if !push.accepts(side, &fluid) {
                continue;
            }
            let filled = push.push(side, &fluid, max).min(max);
            if filled > 0 {
                let section = &mut self.sections[side as usize];
                section.drain_internal(filled, transfer, true);
                section.ticks = COOLDOWN_OUTPUT;
                moved += filled;
            }
        }
        moved
    }

    /// Move fluid from the centre into the face sections (`moveFromCenter`).
    fn move_from_center(&mut self, push: &mut dyn Push<F>) -> u32 {
        let Some(fluid) = self.fluid.clone() else { return 0 };
        let transfer = self.params.transfer;
        let capacity = self.params.capacity;
        let total_available = self.sections[CENTER].max_drained(transfer);
        if total_available == 0 {
            return 0;
        }
        let mut candidates = 0u8;
        for side in 0..6usize {
            let section = &self.sections[side];
            if section.can_output()
                && section.max_filled(capacity, transfer) > 0
                && push.accepts(side as u8, &fluid)
            {
                candidates |= 1 << side;
            }
        }
        if candidates == 0 {
            return 0;
        }
        let order = self.centre_order(candidates);
        if order.is_empty() {
            return 0;
        }
        let count = order.len() as u32;
        let mut moved = 0u32;
        for side in order {
            let section = &mut self.sections[side as usize];
            let available = section.fill(transfer, capacity, transfer, false);
            let mut amount = share(available, transfer, count, total_available);
            amount = self.sections[CENTER].drain_internal(amount, transfer, false);
            if amount == 0 {
                continue;
            }
            let filled = self.sections[side as usize].fill(amount, capacity, transfer, true);
            if filled > 0 {
                self.sections[CENTER].drain_internal(filled, transfer, true);
                moved += filled;
                self.sections[side as usize].ticks = COOLDOWN_OUTPUT;
            }
        }
        moved.min(transfer)
    }

    /// Move fluid from the face sections into the centre (`moveToCenter`), a void pipe destroying
    /// what it takes in.
    fn move_to_center(&mut self) -> u32 {
        if self.fluid.is_none() {
            return 0;
        }
        let transfer = self.params.transfer;
        let capacity = self.params.capacity;
        let space = capacity.saturating_sub(self.sections[CENTER].amount);
        if space == 0 || self.sections[CENTER].max_filled(capacity, transfer) == 0 {
            return 0;
        }
        let mut offered = [0u32; 6];
        let mut count = 0u32;
        for side in 0..6usize {
            let section = &mut self.sections[side];
            if !section.can_input() {
                continue;
            }
            let amount = section.drain_internal(transfer, transfer, false);
            if amount > 0 {
                offered[side] = amount;
                count += 1;
            }
        }
        if count == 0 {
            return 0;
        }
        let mut left = transfer.min(space);
        let mut leaving = [0u32; 6];
        for side in 0..6usize {
            if offered[side] == 0 {
                continue;
            }
            let mut amount = share(offered[side], transfer, count, space);
            if amount > left {
                amount = left;
            }
            let taken = self.sections[side].drain_internal(amount, transfer, false);
            if taken > 0 {
                leaving[side] = taken;
                left -= taken;
            }
        }
        let mut entering = leaving;
        if self.params.router == Router::Void {
            // `PipeBehaviourVoid.moveFluidToCentre`: what entering is cleared to is destroyed, not
            // returned: the face sections are drained and the fluid never reaches the centre.
            entering = [0; 6];
        }
        let mut moved = 0u32;
        for side in 0..6usize {
            if leaving[side] == 0 {
                continue;
            }
            let actually = self.sections[side].drain_internal(leaving[side], transfer, true);
            if actually > 0 {
                self.sections[side].ticks = COOLDOWN_INPUT;
            }
            if entering[side] > 0 {
                let moving = entering[side].min(actually);
                let filled = self.sections[CENTER].fill(moving, capacity, transfer, true);
                if filled < moving {
                    self.sections[side].fill_internal(moving - filled, capacity, true);
                }
                moved += filled;
            }
        }
        moved.min(transfer)
    }

    /// One server tick (`PipeFlowFluids.onTick`): the movement, the cooldowns, and whether the
    /// clients are owed the amounts. `false` when the pipe had nothing and stayed idle.
    pub fn tick(&mut self, push: &mut dyn Push<F>) -> Step {
        let mut step = Step::default();
        if self.fluid.is_none() {
            return step;
        }
        let mut total = 0u32;
        let mut can_output = false;
        for side in 0..7usize {
            self.sections[side].advance_time();
            self.sections[side].advance();
            total += self.sections[side].amount;
            if side != CENTER {
                let section = &self.sections[side];
                if section.can_output() && section.max_drained(self.params.transfer) > 0 {
                    can_output = true;
                }
            }
        }
        if total == 0 {
            self.set_fluid(None);
            step.changed = true;
            return step;
        }
        if can_output {
            step.from_pipe = self.move_from_pipe(push);
        }
        step.from_center = self.move_from_center(push);
        step.to_center = self.move_to_center();
        for section in &mut self.sections {
            if section.ticks > 0 {
                section.ticks -= 1;
            } else if section.ticks < 0 {
                section.ticks += 1;
            }
        }
        for side in 0..7usize {
            let section = &self.sections[side];
            if section.amount != section.last_sent || section.dir() != section.last_dir {
                step.changed = true;
                break;
            }
        }
        step
    }

    /// Whether the pipe needs another tick. An empty pipe does not; a full pipe whose delay ring
    /// has matured, whose directions are back to zero and which moved nothing this tick sleeps
    /// until a neighbour moves or it is written again. A face into a container is retried each
    /// tick, because a container freeing space tells nobody.
    pub fn next_active(&self, moved: bool) -> bool {
        if self.send_pending || self.force_send {
            return true;
        }
        if !self.has_fluid() {
            return false;
        }
        moved
            || self.sections.iter().any(|section| section.incoming_total > 0)
            || self.send_pending
            || (self.containers != 0
                && (0..6u8).any(|side| {
                    self.containers & (1 << side) != 0 && self.sections[side as usize].amount > 0
                }))
    }

    /// Marks the amounts as told to the clients (`writePayload`).
    pub fn mark_sent(&mut self) {
        for section in &mut self.sections {
            section.last_sent = section.amount;
            section.last_dir = section.dir();
        }
    }

    /// A face's section may take `resource` (`Section.isFluidValid`): it is connected, it is not
    /// sending right now (`canInput`), and the pipe holds nothing or the same fluid.
    pub fn face_accepts(&self, side: u8, fluid: &F) -> bool {
        if side >= 6 || self.connected & (1 << side) == 0 {
            return false;
        }
        if !self.sections[side as usize].can_input() {
            return false;
        }
        // A fluid name with no liquid left is not a held fluid.
        (self.total() == 0 || self.fluid.as_ref().is_none_or(|held| held == fluid))
    }

    /// `Section.fill` from a foreign handler: 0 when the face refuses it.
    pub fn fill_face(&mut self, side: u8, fluid: &F, amount: u32, execute: bool) -> u32 {
        if !self.face_accepts(side, fluid) {
            return 0;
        }
        if execute && self.total() == 0 && self.fluid.as_ref().is_some_and(|held| held != fluid) {
            self.set_fluid(Some(fluid.clone()));
        }
        if self.fluid.is_none() && execute {
            self.set_fluid(Some(fluid.clone()));
        }
        let capacity = self.params.capacity;
        let transfer = self.params.transfer;
        let filled = self.sections[side as usize].fill(amount, capacity, transfer, execute);
        if filled > 0 && execute {
            self.sections[side as usize].ticks = COOLDOWN_INPUT;
        }
        filled
    }

    /// The centre as a machine fills it (`insertFluidsForce`): a different fluid is refused.
    pub fn insert_force(&mut self, fluid: &F, from: Option<u8>, amount: u32, execute: bool) -> u32 {
        if self.total() > 0
            && let Some(held) = &self.fluid
            && held != fluid
        {
            return 0;
        }
        if execute && self.total() == 0 && self.fluid.as_ref().is_some_and(|held| held != fluid) {
            self.set_fluid(Some(fluid.clone()));
        }
        if self.fluid.is_none() && execute {
            self.set_fluid(Some(fluid.clone()));
        }
        let capacity = self.params.capacity;
        let transfer = self.params.transfer;
        let filled = self.sections[CENTER].fill(amount, capacity, transfer, execute);
        if filled > 0 && execute {
            if let Some(side) = from.filter(|side| *side < 6) {
                self.sections[side as usize].ticks = COOLDOWN_INPUT;
            }
        }
        filled
    }

    /// `extractFluidsForce`: from one section (`None` is the centre), at least `min`.
    pub fn extract_force(&mut self, min: u32, max: u32, side: Option<u8>, execute: bool) -> Option<(F, u32)> {
        let fluid = self.fluid.clone()?;
        let at = side.map_or(CENTER, |side| side as usize);
        let section = &self.sections[at];
        if section.amount < min {
            return None;
        }
        let amount = section.amount.clamp(min, max);
        if execute {
            self.sections[at].force_drain(amount);
            if self.sections.iter().all(|section| section.amount == 0) {
                self.set_fluid(None);
                // `setFluid` does not clear what was just drained; the sections are empty already.
            }
        }
        Some((fluid, amount))
    }

    /// The face sections into the pipe (`tryExtractFluid`): a wooden pipe's pull, up to both
    /// sections' room in total.
    pub fn fill_from_source(&mut self, side: u8, fluid: &F, amount: u32, execute: bool) -> u32 {
        if side >= 6 {
            return 0;
        }
        let capacity = self.params.capacity;
        let room = (capacity * 2)
            .saturating_sub(self.sections[side as usize].amount)
            .saturating_sub(self.sections[CENTER].amount);
        let amount = amount.min(room);
        if amount == 0 {
            return 0;
        }
        if self.fluid.is_none() && execute {
            self.set_fluid(Some(fluid.clone()));
        } else if self.total() > 0
            && let Some(held) = &self.fluid
            && held != fluid
        {
            return 0;
        }
        if execute && self.total() == 0 && self.fluid.as_ref().is_some_and(|held| held != fluid) {
            self.set_fluid(Some(fluid.clone()));
        }
        let first = self.sections[side as usize].fill_internal(amount, capacity, execute);
        let rest = self.sections[CENTER].fill_internal(amount - first, capacity, execute);
        if execute && first + rest > 0 {
            self.sections[side as usize].ticks = COOLDOWN_INPUT;
        }
        first + rest
    }

    /// The room a wooden pipe has for `capacity * 2` in one pull.
    pub fn pull_room(&self, side: u8) -> u32 {
        if side >= 6 {
            return 0;
        }
        let capacity = self.params.capacity;
        (capacity * 2)
            .saturating_sub(self.sections[side as usize].amount)
            .saturating_sub(self.sections[CENTER].amount)
    }

    /// Whether the face it faces can still be faced (`PipeBehaviourDirectional.canFaceDirection`),
    /// given which sides join a container or another pipe.
    pub fn can_face(&self, side: u8, joinable: impl Fn(u8) -> bool) -> bool {
        if self.params.router == Router::Iron {
            self.connected & (1 << side) != 0
        } else {
            joinable(side)
        }
    }

    /// `advanceFacing`: the next joinable side after `dir` in BCCE's `ROTATE_FACING` order.
    pub fn advance_dir(&mut self, joinable: impl Fn(u8) -> bool) -> bool {
        const ROTATION: [u8; 6] = [5, 3, 0, 4, 2, 1];
        let start = if (0..6).contains(&self.dir) {
            ROTATION.iter().position(|side| *side == self.dir as u8).unwrap_or(0)
        } else {
            ROTATION.iter().position(|side| *side == 0).unwrap_or(0)
        };
        for step in 1..=6 {
            let side = ROTATION[(start + step) % 6];
            if joinable(side) {
                self.dir = side as i8;
                return true;
            }
        }
        false
    }

    /// A wooden pipe's fluid extraction (`PipeBehaviourWoodDiamond.extractFluid` and
    /// `PipeFlowFluids.tryExtractFluidAdv`). `drain` takes `(exact, blacklist, max)`: with
    /// `exact` it may only take that fluid, without it anything not in `blacklist`. The pipe's
    /// current fluid constrains every branch exactly as BCCE's extractor does: when it is set,
    /// a filter that does not name it takes nothing, and the tank is asked for that fluid only.
    /// The slot cursor moves to the next fluid-bearing slot after a round-robin pull.
    pub fn extract_filter(
        &mut self,
        max: u32,
        filtered: bool,
        drain: &mut dyn FnMut(Option<&F>, Option<&[F]>, u32) -> Option<(F, u32)>,
        execute: bool,
    ) -> Option<(F, u32)> {
        let current = self.fluid.clone();
        if !filtered {
            return drain(current.as_ref(), None, max);
        }
        if !self.mode.uses_round_robin_cursor() && self.filters.get(self.current.max(0) as usize).is_none_or(Option::is_none) {
            self.advance_filter();
        }
        match self.mode {
            Mode::WhiteList | Mode::RoundRobinBlocking => {
                // `ROUND_ROBIN_BLOCKING` is BCCE's `default` branch in `extractFluid`: a whitelist.
                let filters: Vec<F> = self.filters.iter().flatten().cloned().collect();
                if filters.is_empty() {
                    return drain(current.as_ref(), None, max);
                }
                if let Some(current) = &current {
                    return filters.contains(current).then(|| drain(Some(current), None, max)).flatten();
                }
                for filter in filters {
                    if let Some(found) = drain(Some(&filter), None, max) {
                        return Some(found);
                    }
                }
                None
            }
            Mode::BlackList => {
                let filters: Vec<F> = self.filters.iter().flatten().cloned().collect();
                if filters.is_empty() {
                    return drain(current.as_ref(), None, max);
                }
                match &current {
                    Some(current) if filters.contains(current) => None,
                    Some(current) => drain(Some(current), None, max),
                    None => drain(None, Some(&filters), max).filter(|(found, _)| !filters.contains(found)),
                }
            }
            Mode::RoundRobin => {
                let slots = self.filters.len();
                for offset in 0..slots {
                    let index = (self.current.max(0) as usize + offset) % slots;
                    let Some(filter) = self.filters[index].clone() else { continue };
                    if current.as_ref().is_some_and(|current| current != &filter) {
                        continue;
                    }
                    if let Some(found) = drain(Some(&filter), None, max) {
                        if execute {
                            self.current = index as i8;
                            self.advance_filter();
                        }
                        return Some(found);
                    }
                }
                None
            }
        }
    }

    fn advance_filter(&mut self) {
        let slots = self.filters.len();
        if slots == 0 {
            return;
        }
        let last = self.current.max(0) as usize % slots;
        let mut at = last;
        for _ in 0..slots {
            at = (at + 1) % slots;
            if self.filters[at].is_some() {
                self.current = at as i8;
                return;
            }
        }
        self.current = -1;
    }

    /// The fluid a broken pipe drops, in millibuckets.
    pub fn drop_total(&self) -> u32 {
        self.total()
    }

    /// The contiguous range of a side's filter slots (a test aid).
    pub fn side_filter_range(side: u8) -> std::ops::Range<usize> {
        9 * side as usize..9 * (side as usize + 1)
    }
}

struct SideFilters {
    found: bool,
    matches: bool,
}

/// The sides of a pipe that join a container (not a pipe), for a clay pipe's preference and a
/// wooden pipe's facing.
pub fn container_sides(connected: u8, pipe_sides: u8) -> u8 {
    connected & !pipe_sides
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct TestFluid(&'static str);

    impl Fluid for TestFluid {
        fn empty() -> Self {
            Self("")
        }

        fn is_empty(&self) -> bool {
            self.0.is_empty()
        }
    }

    const WATER: TestFluid = TestFluid("water");
    const LAVA: TestFluid = TestFluid("lava");

    /// A sink that takes everything, and counts what it took by side.
    #[derive(Default)]
    struct Barrel {
        open: u8,
        taken: [u32; 6],
        fluid: Option<TestFluid>,
        capacity: u32,
    }

    impl Barrel {
        fn new(open: u8) -> Self {
            Self { open, taken: [0; 6], fluid: None, capacity: u32::MAX }
        }
    }

    impl Push<TestFluid> for Barrel {
        fn accepts(&mut self, side: u8, fluid: &TestFluid) -> bool {
            self.open & (1 << side) != 0 && (self.fluid.is_none() || self.fluid.as_ref() == Some(fluid))
        }

        fn push(&mut self, side: u8, fluid: &TestFluid, amount: u32) -> u32 {
            if !self.accepts(side, fluid) {
                return 0;
            }
            let went = amount.min(self.capacity);
            self.capacity -= went;
            self.taken[side as usize] += went;
            self.fluid = Some(fluid.clone());
            went
        }
    }

    fn pipe(name: &str) -> Pipe<TestFluid> {
        Pipe::new(params_named(name).unwrap())
    }

    /// Runs `count` ticks, returning each tick's step.
    fn run(pipe: &mut Pipe<TestFluid>, sink: &mut dyn Push<TestFluid>, count: usize) -> Vec<Step> {
        (0..count).map(|_| pipe.tick(sink)).collect()
    }

    #[test]
    fn the_transfer_table_is_bcce_s_configuration() {
        let expected = [
            ("cobblestone_fluid", 10, 10),
            ("wood_fluid", 10, 10),
            ("stone_fluid", 20, 10),
            ("sandstone_fluid", 20, 10),
            ("clay_fluid", 40, 10),
            ("iron_fluid", 40, 10),
            ("quartz_fluid", 40, 10),
            ("diamond_fluid", 80, 10),
            ("diamond_wood_fluid", 80, 10),
            ("gold_fluid", 80, 2),
            ("void_fluid", 80, 10),
        ];
        for (name, transfer, delay) in expected {
            let params = params_named(name).unwrap();
            assert_eq!((params.transfer, params.delay), (transfer, delay), "{name}");
            assert_eq!(params.capacity, (transfer * delay).max(1000), "{name}");
        }
    }

    #[test]
    fn equal_flow_math_shares_as_bcce_does() {
        // `EqualFlowMath.share` to the number.
        assert_eq!(share(10, 10, 2, 10), 5);
        assert_eq!(share(10, 10, 2, 3), 1);
        assert_eq!(share(3, 10, 2, 3), 1);
        assert_eq!(share(1, 10, 6, 1), 1);
        assert_eq!(share(80, 80, 1, 80), 80);
        assert_eq!(share(0, 10, 2, 10), 0);
        assert_eq!(share(10, 10, 0, 10), 0);
        assert_eq!(share(10, 10, 2, 0), 0);
        assert_eq!(share(5, 10, 2, 100), 5, "a path never gets more than it has");
    }

    #[test]
    fn a_wooden_pipe_takes_a_section_and_the_centre_in_one_pull() {
        let mut pipe = pipe("wood_fluid");
        assert_eq!(pipe.fill_from_source(4, &WATER, 2500, false), 2000);
        assert_eq!(pipe.total(), 0, "a simulate pull changed the pipe");
        assert_eq!(pipe.fill_from_source(4, &WATER, 2500, true), 2000);
        assert_eq!(pipe.sections[4].amount, 1000);
        assert_eq!(pipe.sections[CENTER].amount, 1000);
        assert_eq!(pipe.sections[4].ticks, COOLDOWN_INPUT);
        assert_eq!(pipe.fluid, Some(WATER));
        assert_eq!(pipe.fill_from_source(4, &LAVA, 10, true), 0, "a pipe takes one fluid");
    }

    #[test]
    fn a_sections_room_is_its_capacity_and_this_ticks_share() {
        let mut pipe = pipe("gold_fluid");
        assert_eq!(pipe.sections[0].max_filled(1000, 80), 80);
        assert_eq!(pipe.sections[0].fill(100, 1000, 80, true), 80);
        assert_eq!(pipe.sections[0].amount, 80);
        assert_eq!(pipe.sections[0].max_filled(1000, 80), 0, "the tick's transfer is spent");
        pipe.sections[0].advance_time();
        assert_eq!(pipe.sections[0].max_filled(1000, 80), 80);
    }

    #[test]
    fn fluid_waits_its_delay_before_it_may_leave_a_section() {
        // Gold: 80 mB/t, 2 ticks. A section filled at currentTime 0 may drain after two advances.
        let mut pipe = pipe("gold_fluid");
        pipe.connected = 1 << 5;
        assert_eq!(pipe.fill_face(5, &WATER, 80, true), 80);
        assert_eq!(pipe.sections[5].amount, 80);
        assert_eq!(pipe.sections[5].max_drained(80), 0, "not matured yet");
        pipe.sections[5].advance_time();
        pipe.sections[5].advance();
        assert_eq!(pipe.sections[5].max_drained(80), 0);
        pipe.sections[5].advance_time();
        pipe.sections[5].advance();
        assert_eq!(pipe.sections[5].max_drained(80), 80, "two ticks later it is ready");
    }

    #[test]
    fn the_centre_splits_evenly_and_a_remainder_stays() {
        let mut pipe = pipe("cobblestone_fluid");
        pipe.connected = (1 << 0) | (1 << 1);
        assert_eq!(pipe.insert_force(&WATER, None, 10, true), 10);
        // Mature it without moving it out: the centre has 10 matured, each side gets 5.
        let mut sink = Barrel::new((1 << 0) | (1 << 1));
        run(&mut pipe, &mut sink, 10);
        assert_eq!(pipe.sections[0].amount + pipe.sections[1].amount, 10);
        assert_eq!(pipe.sections[CENTER].amount, 0);
        assert!(pipe.sections[0].amount == 5 && pipe.sections[1].amount == 5);
        assert_eq!(sink.taken, [0; 6], "moveFromCenter fills sections, not containers");
    }

    #[test]
    fn three_millibuckets_over_two_paths_leave_one_where_it_is() {
        let mut pipe = pipe("cobblestone_fluid");
        pipe.connected = (1 << 0) | (1 << 1);
        assert_eq!(pipe.insert_force(&WATER, None, 3, true), 3);
        let mut sink = Barrel::new((1 << 0) | (1 << 1));
        run(&mut pipe, &mut sink, 10);
        // `share(10, 10, 2, 3)` gives one to each path, and the centre keeps the last one until
        // the next tick.
        assert_eq!(pipe.sections[0].amount, 1);
        assert_eq!(pipe.sections[1].amount, 1);
        assert_eq!(pipe.sections[CENTER].amount, 1);
    }

    #[test]
    fn a_face_sends_out_once_it_has_matured() {
        let mut pipe = pipe("cobblestone_fluid");
        pipe.connected = 1 << 5;
        let mut sink = Barrel::new(1 << 5);
        assert_eq!(pipe.insert_force(&WATER, None, 10, true), 10);
        let mut first = None;
        for tick in 1..=25 {
            pipe.tick(&mut sink);
            if sink.taken[5] > 0 {
                first = Some(tick);
                break;
            }
        }
        // Ten ticks for the centre's ring, ten more for the face section's: the section fills at
        // tick 10 and may leave at tick 20.
        assert_eq!(first, Some(20));
        assert_eq!(sink.taken[5], 10);
        assert_eq!(pipe.sections[5].amount, 0);
        assert_eq!(pipe.sections[5].ticks, COOLDOWN_OUTPUT - 1);
    }

    #[test]
    fn the_centre_takes_from_faces_with_the_same_share() {
        let mut pipe = pipe("cobblestone_fluid");
        pipe.connected = (1 << 0) | (1 << 1);
        assert_eq!(pipe.fill_face(0, &WATER, 40, true), 10);
        assert_eq!(pipe.fill_face(1, &WATER, 40, true), 10);
        let mut sink = Barrel::new(0);
        run(&mut pipe, &mut sink, 9);
        assert_eq!(pipe.sections[0].amount, 10);
        assert_eq!(pipe.sections[1].amount, 10);
        // `share(10, 10, 2, 1000)` offers 10 a face, but only 10 mB a tick may enter the centre:
        // the first face in `FACES` order empties, the second keeps its 10 for the next tick.
        pipe.tick(&mut sink);
        assert_eq!(pipe.sections[0].amount, 0);
        assert_eq!(pipe.sections[1].amount, 10);
        assert_eq!(pipe.sections[CENTER].amount, 10);
        // Set by this tick's move, then walked one step toward 0 by the cooldown loop.
        assert_eq!(pipe.sections[0].ticks, COOLDOWN_INPUT + 1);
        // Side 1 was never drained: its cooldown from the fill ten ticks ago walked 10 steps.
        assert_eq!(pipe.sections[1].ticks, COOLDOWN_INPUT + 10);
    }

    #[test]
    fn a_void_pipe_destroys_what_enters_its_centre() {
        let mut pipe = pipe("void_fluid");
        pipe.connected = 1 << 2;
        assert_eq!(pipe.fill_face(2, &WATER, 80, true), 80);
        let mut sink = Barrel::new(0);
        let mut when = None;
        for tick in 1..=12 {
            pipe.tick(&mut sink);
            if pipe.total() == 0 {
                when = Some(tick);
                break;
            }
        }
        // Ten ticks to mature; then the face section drains into an event that zeroes what enters.
        assert_eq!(when, Some(10));
        assert_eq!(pipe.sections[2].amount, 0);
        assert_eq!(pipe.sections[CENTER].amount, 0);
    }

    #[test]
    fn an_iron_pipe_sends_only_where_it_faces() {
        let mut pipe = pipe("iron_fluid");
        pipe.connected = (1 << 0) | (1 << 1) | (1 << 5);
        pipe.dir = 1;
        assert!(pipe.output_allowed(1));
        assert!(!pipe.output_allowed(0));
        assert!(!pipe.output_allowed(5));
        pipe.dir = -1;
        assert!(!pipe.output_allowed(1), "an iron pipe facing the centre sends nowhere");
        // The centre only fills the face it faces.
        assert_eq!(pipe.insert_force(&WATER, None, 40, true), 40);
        let mut sink = Barrel::new((1 << 0) | (1 << 1) | (1 << 5));
        run(&mut pipe, &mut sink, 10);
        pipe.dir = 1;
        run(&mut pipe, &mut sink, 30);
        assert_eq!(pipe.sections[0].amount, 0);
        assert_eq!(pipe.sections[1].amount + sink.taken[1], 40);
        assert_eq!(pipe.sections[5].amount, 0);
    }

    #[test]
    fn an_unconnected_face_sends_nothing() {
        // BCCE asks `getCapabilityFromPipe(side)`, which is null for a side the pipe does not
        // join (a missing neighbour or a blocking pluggable). A sink that would take the fluid
        // must not be reached through an unconnected face.
        let mut pipe = pipe("gold_fluid");
        pipe.connected = 0;
        pipe.fluid = Some(WATER);
        pipe.sections[5].fill_internal(80, 1000, true);
        let mut sink = Barrel::new(1 << 5);
        for _ in 0..10 {
            pipe.tick(&mut sink);
        }
        assert_eq!(sink.taken[5], 0, "fluid crossed an unconnected face");
        assert_eq!(pipe.total(), 80, "the fluid stayed inside the pipe");
    }

    #[test]
    fn a_steady_pipe_changes_its_ring_without_changing_an_amount_or_direction() {
        // The old save condition was the client's `step.changed`: every amount and direction
        // against the last send. A pipe whose sections sit still while its delay ring matures
        // changes what a save must keep, yet `step.changed` stays false.
        let mut pipe = pipe("gold_fluid");
        pipe.fluid = Some(WATER);
        pipe.connected = 0;
        pipe.sections[CENTER].amount = pipe.params.capacity;
        pipe.sections[5].amount = 10;
        pipe.sections[5].incoming = vec![5, 5];
        pipe.sections[5].incoming_total = 10;
        pipe.mark_sent();
        let mut saved = pipe.snapshot();
        let mut stale = 0;
        for _ in 0..4 {
            let step = pipe.tick(&mut Barrel::new(0));
            let now = pipe.snapshot();
            if now != saved {
                if !step.changed {
                    stale += 1;
                }
                saved = now;
            }
            assert_eq!(saved, pipe.snapshot(), "the flush never lagged the pipe");
        }
        assert!(stale > 0, "no tick changed the ring while `step.changed` stayed false");
        assert_eq!(pipe.sections[5].amount, 10, "no amount moved in this test");
        assert_eq!(pipe.sections[5].ticks, 0, "no direction moved in this test");
    }

    #[test]
    fn the_save_snapshot_ignores_the_ring_phase_but_sees_a_swinging_amount() {
        // A static pipe's `current_time` moves every tick; that alone must not cause a write.
        // An amount that goes 50 → 60 → 50 changes what is saved every time.
        let mut pipe = pipe("gold_fluid");
        pipe.sections[0].amount = 50;
        let base = pipe.snapshot();
        pipe.sections[0].current_time = 1;
        assert_eq!(pipe.snapshot(), base, "the phase alone is not saved state");
        pipe.sections[0].amount = 60;
        assert_ne!(pipe.snapshot(), base, "60 mB is not 50 mB");
        pipe.sections[0].amount = 50;
        assert_eq!(pipe.snapshot(), base, "back at 50 mB the saved state is the same again");
    }

    #[test]
    fn a_still_pipe_does_not_scroll_its_texture() {
        // Java's `Math.signum(0)` is 0; a face with no direction adds no offset, and a still
        // centre composes to zero. This is the bug Rust's `f64::signum` hid.
        assert_eq!(signed(0.0), 0.0);
        assert_eq!(signed(1.0), 1.0);
        assert_eq!(signed(-1.0), -1.0);
        assert_eq!(face_offset([0.0; 3], 0, [1, 0, 0]), [0.0; 3]);
        assert_eq!(centre_offset([0.0; 3], [0; 6]), [0.0; 3]);
        // Equal and opposite flows cancel.
        let mut ticks = [0; 6];
        ticks[4] = 60; // west
        ticks[5] = 60; // east
        assert_eq!(centre_offset([0.0; 3], ticks), [0.0; 3]);
    }

    #[test]
    fn an_east_flow_scrolls_only_x() {
        let offset = face_offset([0.0; 3], 60, NORMAL[5]);
        assert!(offset[0] < 0.0, "east walks -X: {offset:?}");
        assert_eq!((offset[1], offset[2]), (0.0, 0.0), "no Y or Z scroll: {offset:?}");
        let mut ticks = [0; 6];
        ticks[5] = 60;
        let centre = centre_offset([0.0; 3], ticks);
        assert!(centre[0] < 0.0);
        assert_eq!((centre[1], centre[2]), (0.0, 0.0));
    }

    #[test]
    fn a_wooden_pipe_never_sends_back_into_the_block_it_draws_from() {
        let mut pipe = pipe("wood_fluid");
        pipe.connected = (1 << 4) | (1 << 5);
        pipe.dir = 4;
        assert!(!pipe.output_allowed(4));
        assert!(pipe.output_allowed(5));
        pipe.dir = -1;
        assert!(pipe.output_allowed(4), "with no facing it may send anywhere");
    }

    #[test]
    fn a_diamond_pipe_sends_where_its_filters_match() {
        let mut pipe = pipe("diamond_fluid");
        pipe.connected = (1 << 0) | (1 << 1) | (1 << 2);
        pipe.filters[9] = Some(LAVA); // up
        pipe.filters[18] = Some(WATER); // north
        pipe.fluid = Some(WATER);
        assert!(!pipe.output_allowed(1), "up only takes lava");
        assert!(pipe.output_allowed(2), "north filters for water");
        assert!(pipe.output_allowed(0), "down has no fluid filter");
        // Matching north has priority 12: the centre's order is north alone.
        assert_eq!(pipe.centre_order((1 << 0) | (1 << 1) | (1 << 2)), vec![2]);
    }

    #[test]
    fn a_clay_pipe_prefers_a_container_over_another_pipe() {
        let mut pipe = pipe("clay_fluid");
        pipe.connected = (1 << 0) | (1 << 1);
        pipe.containers = 1 << 1;
        assert_eq!(pipe.centre_order((1 << 0) | (1 << 1)), vec![1]);
        pipe.containers = 0;
        let order = pipe.centre_order((1 << 0) | (1 << 1));
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn a_diamond_wooden_pipe_whitelists_any_slot_and_round_robins() {
        let mut pipe = pipe("diamond_wood_fluid");
        pipe.filters[1] = Some(LAVA);
        pipe.filters[4] = Some(WATER);
        // Whitelist: the lava filter first, then water; `tryExtractFluid` gets each in turn.
        let mut offered = Vec::new();
        let found = pipe.extract_filter(80, true, &mut |filter, _blacklist, _max| {
            let Some(filter) = filter else {
                return None;
            };
            offered.push(filter.clone());
            (filter == &WATER).then(|| (WATER.clone(), 5))
        }, true);
        assert_eq!(found, Some((WATER.clone(), 5)));
        assert_eq!(offered, vec![LAVA, WATER]);
        // Round robin: from slot 4, wraps to slot 1 (lava), pulls it, and the cursor moves to 4.
        pipe.mode = Mode::RoundRobin;
        pipe.current = 4;
        let found = pipe.extract_filter(80, true, &mut |filter, _blacklist, _max| {
            (filter == Some(&LAVA)).then(|| (LAVA.clone(), 3))
        }, true);
        assert_eq!(found, Some((LAVA.clone(), 3)));
        assert_eq!(pipe.current, 4);
    }

    #[test]
    fn a_black_list_lets_anything_but_its_fluids_through() {
        let mut pipe = pipe("diamond_wood_fluid");
        pipe.filters[0] = Some(LAVA);
        pipe.mode = Mode::BlackList;
        let mut called = 0;
        pipe.extract_filter(80, true, &mut |filter, blacklist, _max| {
            called += 1;
            assert!(filter.is_none());
            assert!(blacklist.is_some_and(|blacklist| blacklist.contains(&LAVA)));
            Some((WATER.clone(), 1))
        }, true);
        assert_eq!(called, 1);
        // The pipe asked unfiltered, and water is not blacklisted.
        let mut called = 0;
        let found = pipe.extract_filter(80, true, &mut |filter, _blacklist, _max| {
            called += 1;
            assert!(filter.is_none());
            Some((LAVA.clone(), 1))
        }, true);
        assert_eq!(found, None, "lava is blacklisted");
        assert_eq!(called, 1);
    }

    #[test]
    fn a_pipe_holding_water_never_asks_for_a_filtered_oil() {
        // BCCE's `tryExtractFluidAdv` passes the pipe's current fluid to the extractor: it is
        // refused unless the filter matches that fluid, and only that fluid is drained. A source
        // tank of oil must therefore never be touched by a pipe already holding water.
        let mut pipe = pipe("diamond_wood_fluid");
        pipe.filters[0] = Some(LAVA);
        pipe.filters[1] = Some(WATER);
        pipe.fluid = Some(WATER);
        let mut asked = Vec::new();
        let found = pipe.extract_filter(80, true, &mut |filter, blacklist, _max| {
            assert!(blacklist.is_none());
            asked.push(filter.cloned());
            if filter.is_none() || filter == Some(&LAVA) {
                Some((LAVA.clone(), 10))
            } else {
                None
            }
        }, true);
        assert_eq!(found, None, "the pipe asked its tank for {asked:?}");
        assert_eq!(asked, vec![Some(WATER)], "only the current fluid may be asked for");
    }

    #[test]
    fn a_pipe_holding_water_asks_only_its_tank_for_water() {
        // Both fluids are in the tank; the filter array names both. BCCE checks the array
        // against the current fluid and then drains exactly that fluid, never the other one.
        let mut pipe = pipe("diamond_wood_fluid");
        pipe.filters[0] = Some(LAVA);
        pipe.filters[1] = Some(WATER);
        pipe.fluid = Some(WATER);
        let mut asked = Vec::new();
        let found = pipe.extract_filter(80, true, &mut |filter, blacklist, _max| {
            assert!(blacklist.is_none());
            asked.push(filter.cloned());
            if filter.is_none() || filter == Some(&LAVA) {
                Some((LAVA.clone(), 10))
            } else if filter == Some(&WATER) {
                Some((WATER.clone(), 10))
            } else {
                None
            }
        }, true);
        assert_eq!(found, Some((WATER.clone(), 10)), "the pipe asked its tank for {asked:?}");
        assert_eq!(asked, vec![Some(WATER)], "only the current fluid may be drained");
    }

    #[test]
    fn a_full_pipe_refuses_another_fluid_and_keeps_its_own() {
        let mut pipe = pipe("stone_fluid");
        assert_eq!(pipe.insert_force(&WATER, None, 20, true), 20);
        assert_eq!(pipe.insert_force(&LAVA, None, 20, true), 0);
        assert_eq!(pipe.total(), 20);
        assert_eq!(pipe.fluid, Some(WATER));
    }

    #[test]
    fn the_saved_ring_keeps_its_delay_phase() {
        let mut pipe = pipe("cobblestone_fluid");
        pipe.insert_force(&WATER, None, 10, true);
        let mut sink = Barrel::new(0);
        run(&mut pipe, &mut sink, 3);
        assert_eq!(pipe.sections[CENTER].current_time, 3);
        assert_eq!(pipe.sections[CENTER].incoming_total, 10);
    }

    /// Pushes pipe A's east face into pipe B's west face, as a pair of joined gold pipes.
    struct Joined<'a> {
        other: &'a mut Pipe<TestFluid>,
        side: u8,
        other_side: u8,
    }

    impl Push<TestFluid> for Joined<'_> {
        fn accepts(&mut self, side: u8, fluid: &TestFluid) -> bool {
            side == self.side && self.other.face_accepts(self.other_side, fluid)
        }

        fn push(&mut self, side: u8, fluid: &TestFluid, amount: u32) -> u32 {
            if side != self.side {
                return 0;
            }
            self.other.fill_face(self.other_side, fluid, amount, true)
        }
    }

    #[test]
    fn two_gold_pipes_carry_80_mb_tick_by_tick_as_bcce_does() {
        // Gold: 80 mB/t, a two tick delay, a 1000 mB section. `bc` style injection into A's centre
        // at tick 0; the table below is BCCE's `onTick` traced by hand.
        let mut a = pipe("gold_fluid");
        let mut b = pipe("gold_fluid");
        a.connected = 1 << 5;
        b.connected = 1 << 4;
        assert_eq!(a.insert_force(&WATER, None, 80, true), 80);
        let mut trace = Vec::new();
        for tick in 1..=8 {
            {
                let mut push = Joined { other: &mut b, side: 5, other_side: 4 };
                a.tick(&mut push);
            }
            {
                let mut push = Joined { other: &mut a, side: 4, other_side: 5 };
                b.tick(&mut push);
            }
            trace.push((a.sections[CENTER].amount, a.sections[5].amount, b.sections[4].amount, b.sections[CENTER].amount));
            let _ = tick;
        }
        // Centre matures at tick 2 and fills A's east section; it matures there at tick 4 and
        // enters B's west section; B's west section matures at tick 5 and the centre holds it.
        assert_eq!(
            trace,
            vec![
                (80, 0, 0, 0),
                (0, 80, 0, 0),
                (0, 80, 0, 0),
                (0, 0, 80, 0),
                (0, 0, 0, 80),
                (0, 0, 0, 80),
                (0, 0, 0, 80),
                (0, 0, 0, 80),
            ]
        );
    }

    #[test]
    fn a_wooden_pull_to_a_tank_conserves_every_millibucket() {
        // A wooden pipe pulls 2000 mB at once (both its face and its centre); a gold pipe carries
        // it on to a barrel. Every tick the parts and the barrel add up to 2000.
        let mut wood = pipe("wood_fluid");
        let mut gold = pipe("gold_fluid");
        wood.connected = 1 << 5;
        gold.connected = (1 << 4) | (1 << 5);
        assert_eq!(wood.fill_from_source(4, &WATER, 2000, true), 2000);
        let mut barrel = Barrel::new(1 << 5);
        for tick in 0..400 {
            {
                let mut push = Joined { other: &mut gold, side: 5, other_side: 4 };
                wood.tick(&mut push);
            }
            gold.tick(&mut barrel);
            let total = wood.total() + gold.total() + barrel.taken.iter().sum::<u32>();
            assert_eq!(total, 2000, "tick {tick}");
        }
        assert_eq!(barrel.taken[5], 2000);
        assert_eq!(wood.total() + gold.total(), 0);
    }
}
