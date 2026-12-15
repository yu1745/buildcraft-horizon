//! Travelling items between pipes, with no Horizon types, so tests run it on the host. It follows BCCE's
//! `TravellingItem`, `PipeFlowItems` and the pipe behaviours: an item crosses half a pipe at a time, from a
//! side to the centre, then from the centre out to a side. The server owns every move; clients interpolate
//! the halves. A wooden pipe extracts with the power an engine pushes it (`PipeBehaviourWood`), never in a
//! tick of its own.
#![allow(dead_code)]

#[path = "route.rs"]
pub mod route;
#[path = "../silicon/plug/lens.rs"]
pub mod lens;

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
/// The side an obsidian pipe puts a sucked item in at (`INSERT_SPEED`).
pub const OBSIDIAN_SPEED: f32 = 0.04;
/// MicroMJ an obsidian pipe pays to suck one item, on top of a quarter MJ a block of distance
/// (`POWER_PER_ITEM`, `POWER_PER_METRE` in `PipeBehaviourObsidian`).
pub const OBSIDIAN_PER_ITEM: i64 = 500_000;
pub const OBSIDIAN_PER_METRE: i64 = 250_000;

/// What an obsidian pipe pays to suck one item `distance` blocks from it
/// (`PipeBehaviourObsidian.trySuckEntity`): half a MJ, and a quarter for every block, at least one.
pub fn obsidian_cost(distance: f64) -> i64 {
    (distance.max(1.0) * OBSIDIAN_PER_METRE as f64) as i64 + OBSIDIAN_PER_ITEM
}

/// One pipe material, as BCCE's pipe behaviours see them, in the order `MATERIALS` lists them.
pub struct Material {
    pub id: &'static str,
    /// What the pipe joins: `OPEN` joins every pipe, `WOOD` no other wooden pipe, `OBSIDIAN` no
    /// other obsidian pipe, `STONE`/`COBBLE`/`QUARTZ` only their own kind (`PipeBehaviourSeparate`),
    /// `STRUCTURE` only structure pipes, `NOT_ITEM` nothing (a fluid or power pipe).
    pub family: u8,
    /// The speed items are eased to at this pipe's centre, blocks a tick, and the most it changes by there.
    pub speed: Option<(f32, f32)>,
    /// Takes items out of the inventory it faces when powered (a wooden pipe).
    pub extracts: bool,
    /// What it does with an item at its centre.
    pub router: Router,
    /// Joins blocks that hold items (`PipeBehaviour.canConnect(face, BlockEntity)`).
    pub to_inventory: bool,
}

/// What an item's arrival at a pipe's centre asks of the pipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Router {
    /// Every allowed side, one picked at random (the fallback of every plain pipe).
    Plain,
    /// Only the side it faces; it bounces back where it came from when there is nothing else
    /// (`PipeBehaviourIron`).
    Iron,
    /// The facing side for items of its own colour, every other side for the rest
    /// (`PipeBehaviourDaizuli`).
    Daizuli,
    /// Routes by six sets of filter slots (`PipeBehaviourDiamondItem`).
    Diamond,
    Propolis,
    /// Wooden pipe with one filter list for what it pulls out (`PipeBehaviourWoodDiamond`).
    WoodDiamond,
    /// Wooden pipe with four coloured presets (`PipeBehaviourEmzuli`).
    Emzuli,
    /// Paints what comes through (`PipeBehaviourLapis`).
    Lapis,
    /// Destroys what comes through (`PipeBehaviourVoid`).
    Void,
    /// Prefers sides that join an inventory (`PipeBehaviourClay`).
    Clay,
    /// Sucks dropped items in front of its one open face (`PipeBehaviourObsidian`).
    Obsidian,
    /// A structure pipe: joins only structure pipes and carries no items.
    Structure,
}

/// Filter modes of a diamond wooden pipe (`PipeBehaviourWoodDiamond.FilterMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FilterMode {
    #[default]
    WhiteList,
    BlackList,
    RoundRobin,
    RoundRobinBlocking,
}

impl FilterMode {
    pub fn from_index(index: u8) -> Self {
        match index {
            1 => Self::BlackList,
            2 => Self::RoundRobin,
            3 => Self::RoundRobinBlocking,
            _ => Self::WhiteList,
        }
    }

    pub fn index(self) -> u8 {
        match self {
            Self::WhiteList => 0,
            Self::BlackList => 1,
            Self::RoundRobin => 2,
            Self::RoundRobinBlocking => 3,
        }
    }

    pub fn round_robin(self) -> bool {
        matches!(self, Self::RoundRobin | Self::RoundRobinBlocking)
    }
}

pub const WOOD_ITEM: u8 = 0;
pub const STONE_ITEM: u8 = 1;
pub const COBBLESTONE_ITEM: u8 = 2;
pub const GOLD_ITEM: u8 = 3;
pub const DIAMOND_ITEM: u8 = 4;
pub const QUARTZ_ITEM: u8 = 5;
pub const SANDSTONE_ITEM: u8 = 6;
pub const IRON_ITEM: u8 = 7;
pub const DIAMOND_WOOD_ITEM: u8 = 8;
pub const CLAY_ITEM: u8 = 9;
pub const VOID_ITEM: u8 = 10;
pub const OBSIDIAN_ITEM: u8 = 11;
pub const LAPIS_ITEM: u8 = 12;
pub const DAIZULI_ITEM: u8 = 13;
pub const EMZULI_ITEM: u8 = 14;
pub const STRUCTURE: u8 = 15;
/// Every kind with no item flow of its own (fluid, power, FE): joins nothing here.
pub const OTHER: u8 = 16;

pub const OPEN: u8 = 0;
pub const WOOD: u8 = 1;
pub const OBSIDIAN_FAMILY: u8 = 2;
pub const STONE: u8 = 3;
pub const COBBLE: u8 = 4;
pub const QUARTZ: u8 = 5;
pub const STRUCTURE_FAMILY: u8 = 6;
pub const NOT_ITEM: u8 = 7;

/// The item materials, then the fluid pipes' own (17 to 27). A fluid pipe is in this table so
/// its block entity state (a facing, a filter list, a mode) is read and written by the same code
/// the item pipes use; its `router` only feeds the filter menus and the wrench. No item ever
/// enters one (`connects_kinds` keeps the flows apart).
pub const STRIPES_ITEM: u8 = 28;
const STRIPES: u8 = 8;
#[path = "stripes/logic.rs"]
pub mod stripes;
pub const MATERIALS: [Material; 30] = [
    Material { id: "wood_item", family: WOOD, speed: None, extracts: true, router: Router::Plain, to_inventory: true },
    Material { id: "stone_item", family: STONE, speed: Some((0.01, 0.008)), extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "cobblestone_item", family: COBBLE, speed: Some((0.01, 0.02)), extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "gold_item", family: OPEN, speed: Some((0.25, 0.07)), extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "diamond_item", family: OPEN, speed: None, extracts: false, router: Router::Diamond, to_inventory: true },
    Material { id: "quartz_item", family: QUARTZ, speed: Some((0.01, 0.002)), extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "sandstone_item", family: OPEN, speed: Some((0.01, 0.008)), extracts: false, router: Router::Plain, to_inventory: false },
    Material { id: "iron_item", family: OPEN, speed: None, extracts: false, router: Router::Iron, to_inventory: true },
    Material { id: "diamond_wood_item", family: WOOD, speed: None, extracts: true, router: Router::WoodDiamond, to_inventory: true },
    Material { id: "clay_item", family: OPEN, speed: None, extracts: false, router: Router::Clay, to_inventory: true },
    Material { id: "void_item", family: OPEN, speed: None, extracts: false, router: Router::Void, to_inventory: true },
    Material { id: "obsidian_item", family: OBSIDIAN_FAMILY, speed: None, extracts: false, router: Router::Obsidian, to_inventory: true },
    Material { id: "lapis_item", family: OPEN, speed: None, extracts: false, router: Router::Lapis, to_inventory: true },
    Material { id: "daizuli_item", family: OPEN, speed: None, extracts: false, router: Router::Daizuli, to_inventory: true },
    Material { id: "emzuli_item", family: WOOD, speed: None, extracts: true, router: Router::Emzuli, to_inventory: true },
    Material { id: "structure", family: STRUCTURE_FAMILY, speed: None, extracts: false, router: Router::Structure, to_inventory: false },
    Material { id: "other", family: NOT_ITEM, speed: None, extracts: false, router: Router::Plain, to_inventory: false },
    // Fluid pipes, the numbers `transport::fluid::sim::PARAMS` gives them (wooden extractors,
    // diamond filters and a clay preference are read from there).
    Material { id: "wood_fluid", family: WOOD, speed: None, extracts: true, router: Router::Plain, to_inventory: true },
    Material { id: "stone_fluid", family: STONE, speed: None, extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "cobblestone_fluid", family: COBBLE, speed: None, extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "quartz_fluid", family: QUARTZ, speed: None, extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "gold_fluid", family: OPEN, speed: None, extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "sandstone_fluid", family: OPEN, speed: None, extracts: false, router: Router::Plain, to_inventory: false },
    Material { id: "iron_fluid", family: OPEN, speed: None, extracts: false, router: Router::Iron, to_inventory: true },
    Material { id: "diamond_fluid", family: OPEN, speed: None, extracts: false, router: Router::Diamond, to_inventory: true },
    Material { id: "clay_fluid", family: OPEN, speed: None, extracts: false, router: Router::Clay, to_inventory: true },
    Material { id: "void_fluid", family: OPEN, speed: None, extracts: false, router: Router::Void, to_inventory: true },
    Material { id: "diamond_wood_fluid", family: WOOD, speed: None, extracts: true, router: Router::WoodDiamond, to_inventory: true },
    Material { id: "stripes_item", family: STRIPES, speed: None, extracts: false, router: Router::Plain, to_inventory: true },
    Material { id: "forestry_propolis", family: OPEN, speed: None, extracts: false, router: Router::Propolis, to_inventory: true },
];
/// The material of an item pipe kind. A fluid, power or FE pipe has no item material; its
/// behaviour is [`behaviour`]'s, and [`flow`] keeps it out of item connections.
pub fn material(kind: &str) -> u8 {
    MATERIALS.iter().position(|material| material.id == kind).map_or(OTHER, |index| index as u8)
}

/// The transport a pipe carries. Two pipes of different flows never join, however alike their
/// behaviour: BCCE compares `PipeFlow` before `PipeBehaviour`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Item,
    Fluid,
    Power,
    Fe,
    Structure,
}

/// The flow a pipe kind carries.
pub fn flow(kind: &str) -> Flow {
    if kind == "structure" {
        Flow::Structure
    } else if kind.ends_with("_fluid") {
        Flow::Fluid
    } else if kind.ends_with("_power") {
        Flow::Power
    } else if kind.ends_with("_fe") {
        Flow::Fe
    } else {
        Flow::Item
    }
}

/// The behaviour family a kind has, whatever its flow: the wooden pipes do not join each other,
/// the separate pipes only their own kind, and the rest are open. This is the second layer,
/// after [`flow`], of BCCE's connection test.
pub fn behaviour(kind: &str) -> u8 {
    match kind {
        "structure" => STRUCTURE_FAMILY,
        "wood_item" | "wood_fluid" | "wood_power" | "wood_fe"
        | "diamond_wood_item" | "diamond_wood_fluid" | "diamond_wood_power" | "diamond_wood_fe"
        | "emzuli_item" => WOOD,
        "stone_item" | "stone_fluid" | "stone_power" | "stone_fe" => STONE,
        "cobblestone_item" | "cobblestone_fluid" | "cobblestone_power" | "cobblestone_fe" => COBBLE,
        "quartz_item" | "quartz_fluid" | "quartz_power" | "quartz_fe" => QUARTZ,
        "obsidian_item" => OBSIDIAN_FAMILY,
        "gold_item" | "gold_fluid" | "gold_power"
        | "sandstone_item" | "sandstone_fluid" | "sandstone_power"
        | "iron_item" | "iron_fluid" | "iron_power" | "iron_fe"
        | "diamond_item" | "diamond_fluid" | "diamond_power" | "diamond_fe"
        | "clay_item" | "clay_fluid"
        | "void_item" | "void_fluid"
        | "lapis_item" | "daizuli_item" | "forestry_propolis" => OPEN,
        "stripes_item" => STRIPES,
        _ => NOT_ITEM,
    }
}

/// Whether two pipe kinds join: the same flow first, then the behaviours' own rules.
pub fn connects_kinds(a: &str, b: &str) -> bool {
    if flow(a) != flow(b) {
        return false;
    }
    if flow(a) == Flow::Structure {
        return true;
    }
    connects_families(behaviour(a), behaviour(b))
}

/// Whether two behaviour families join: two wooden pipes never do, and each of the separate
/// pipes must meet its own kind.
pub fn connects(a: u8, b: u8) -> bool {
    connects_families(MATERIALS[a as usize].family, MATERIALS[b as usize].family)
}

pub fn connects_families(a: u8, b: u8) -> bool {
    if a == STRUCTURE_FAMILY || b == STRUCTURE_FAMILY {
        return a == STRUCTURE_FAMILY && b == STRUCTURE_FAMILY;
    }
    if a == NOT_ITEM || b == NOT_ITEM {
        return false;
    }
    match (a, b) {
        (STRIPES, STRIPES) | (WOOD, WOOD) | (OBSIDIAN_FAMILY, OBSIDIAN_FAMILY) => false,
        (STONE, STONE) | (COBBLE, COBBLE) | (QUARTZ, QUARTZ) => true,
        (STONE | COBBLE | QUARTZ, STONE | COBBLE | QUARTZ) => false,
        _ => true,
    }
}

/// Whether two pipes' paints let them join (`Pipe.canColoursConnect`): a pipe with no paint joins
/// any, and two painted ones must be the same dye.
pub fn colours_connect(a: Option<u8>, b: Option<u8>) -> bool {
    a.is_none() || b.is_none() || a == b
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
    /// The sides a refused hand-off closed (`TravellingItem.tried`). The side the item came
    /// from is not in it: BCCE adds that only when an exit refuses the item.
    pub tried: u8,
    /// The dye a lapis or an emzuli pipe gave it (`TravellingItem.colour`), 0 to 15; `None` for no
    /// colour. A daizuli pipe routes by it.
    pub colour: Option<u8>,
}

pub struct Pipe<S> {
    pub kind: u8,
    /// Bit `i` when side `i` is connected.
    pub mask: u8,
    pub items: Vec<Item<S>>,
    /// The side a directional pipe faces (`currentDir`), or -1 for the centre: a wooden pipe takes
    /// from it, an iron or daizuli pipe sends to it.
    pub dir: i8,
    /// The colour a lapis or daizuli pipe has (`PipeBehaviourLapis`/`Daizuli.colour`), a dye's id.
    pub colour: u8,
    /// The dye the pipe itself was painted (`Pipe.colour`), or `None`: a painted pipe joins only
    /// pipes of the same paint or unpainted ones (`Pipe.canColoursConnect`).
    pub paint: Option<u8>,
    /// A diamond pipe's six sets of nine slots; a diamond wooden pipe's first nine, an emzuli
    /// pipe's first four.
    pub filters: Box<Filters<S>>,
    /// A diamond wooden pipe's mode.
    pub mode: FilterMode,
    /// The filter slot a diamond wooden or emzuli pipe is on, or -1.
    pub current: i8,
    /// Whether the current filter slot holds something (`filterValid`).
    pub valid: bool,
    /// An emzuli pipe's four preset colours, `None` for a slot with no paint.
    pub slot_colours: [Option<u8>; 4],
    /// The emzuli presets active now, and how many ticks each lasts (`activatedTtl`), which is not
    /// saved (BCCE keeps it out of NBT too).
    pub active: u8,
    pub active_ttl: [u8; 4],
    /// A field of this pipe changed outside a menu or wrench (it turned, its filter cursor
    /// The propolis pipe's per-side rules (WP31).
    pub rules: [u8; 6],
    /// A field of this pipe changed outside a menu or wrench (it turned, its filter cursor
    /// advanced, a preset expired): the level writes it back to the block entity and syncs it.
    pub state_dirty: bool,
}

impl<S> Pipe<S> {
    pub fn new() -> Self {
        Self {
            kind: OTHER,
            mask: 0,
            items: Vec::new(),
            dir: -1,
            filters: Box::new(std::array::from_fn(|_| [const { None }; route::SLOTS])),
            colour: 0,
            paint: None,
            mode: FilterMode::WhiteList,
            current: -1,
            valid: false,
            slot_colours: [None; 4],
            active: 0,
            active_ttl: [0; 4],
            rules: [0; 6],
            state_dirty: false,
        }
    }
}

impl<S> Pipe<S> {
    /// A diamond wooden pipe's filter slots (`WoodDiamond.filters`, nine).
    pub fn filter9(&self) -> [Option<S>; 9]
    where
        S: Clone,
    {
        std::array::from_fn(|index| self.filters[0][index].clone())
    }

    /// The emzuli pipe's four filter slots.
    pub fn preset(&self, index: usize) -> Option<&S> {
        self.filters[0][index.min(3)].as_ref()
    }

    /// Whether any of its filter slots holds something (`filterValid`).
    pub fn any_filter(&self, count: usize) -> bool {
        (0..count).any(|index| self.filters[0][index].is_some())
    }

    /// `advanceFilter`: the next non-empty filter slot, from `current`; the slot does not move when
    /// none holds anything. Whether it moved.
    pub fn advance_filter(&mut self, count: usize) -> bool {
        let last = self.current.max(0) as usize % count;
        let mut at = last;
        loop {
            at = (at + 1) % count;
            if self.filters[0][at].is_some() {
                let moved = at != last || self.current != at as i8;
                self.valid = true;
                self.current = at as i8;
                self.state_dirty |= moved;
                return moved;
            }
            if at == last {
                let valid = self.filters[0][at].is_some();
                self.state_dirty |= self.valid != valid;
                self.valid = valid;
                return false;
            }
        }
    }

    /// An emzuli preset activated (`onActionActivate`): active for this tick and the next.
    pub fn activate_preset(&mut self, index: usize) {
        let index = index.min(3);
        self.state_dirty |= self.active & (1 << index) == 0;
        self.active |= 1 << index;
        self.active_ttl[index] = 2;
    }

    /// One tick of an emzuli pipe: the presets not activated again go away, and the cursor moves
    /// off one that did (`PipeBehaviourEmzuli.onTick`).
    fn tick_presets(&mut self) {
        for index in 0..4 {
            if self.active_ttl[index] > 0 {
                self.active_ttl[index] -= 1;
            }
            if self.active_ttl[index] == 0 {
                if self.active & (1 << index) != 0 {
                    self.active &= !(1 << index);
                    self.state_dirty = true;
                }
                if self.current == index as i8 {
                    self.current = self.next_preset().map_or(-1, |slot| slot as i8);
                    self.state_dirty = true;
                }
            }
        }
    }

    /// `getNextSlot`: the next active preset that holds a filter, from the current one round.
    fn next_preset(&self) -> Option<usize> {
        let from = if (0..4).contains(&self.current) { self.current as usize } else { 3 };
        for step in 1..=4 {
            let at = (from + step) % 4;
            if self.active & (1 << at) != 0 && self.filters[0][at].is_some() {
                return Some(at);
            }
        }
        None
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
    /// What a void pipe destroyed.
    pub voided: u64,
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
    pub work: Vec<(Pos, u8, S)>,
    pub heads: Vec<(Pos,u8)>,
    cursor: usize,
}

/// What the world does for an item that leaves or enters a pipe.
pub trait Sink {
    fn lens(&self, _pos: Pos, _side: u8) -> Option<lens::Lens> { None }
    fn individual(&self, _: &Self::Stack) -> Option<propolis::Individual> { None }
    type Stack: Stack;
    /// Offers `stack` to the inventory at `pos`, in through its `side` face. What it didn't take.
    fn insert(&mut self, pos: Pos, side: u8, stack: Self::Stack) -> Option<Self::Stack>;
    /// Drops `stack` out of the pipe at `pos`, moving toward `side`.
    fn drop(&mut self, pos: Pos, side: u8, stack: Self::Stack);
    /// Up to `max` of one kind of item out of the inventory the pipe at `pos` faces on `side`
    /// (`PipeFlowItems.tryExtractItems`): what was taken, or with `execute` false what a real call
    /// would take. None when there is nothing to take.
    fn extract(&mut self, pos: Pos, side: u8, max: u32, execute: bool) -> Option<Self::Stack>;
    /// As [`Sink::extract`], only of a stack `wanted` names (`PipeBehaviourWoodDiamond`'s filter,
    /// `PipeBehaviourEmzuli`'s preset).
    fn extract_matching(&mut self, pos: Pos, side: u8, max: u32, execute: bool, wanted: &dyn Fn(&Self::Stack) -> bool) -> Option<Self::Stack>;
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

/// BCCE's `ROTATION_ORDER`: `VanillaRotationHandlers.ROTATE_FACING` (east, south, down, west,
/// north, up).
const ROTATE_FACING: [u8; 6] = [5, 3, 0, 4, 2, 1];

/// `PipeBehaviourDirectional.advanceFacing`: the first joinable side after `dir` in
/// `ROTATE_FACING`'s order, starting after the centre as BCCE starts it (west first), or -1.
pub fn next_facing(dir: i8, valid: impl Fn(usize) -> bool) -> i8 {
    let start = if (0..6).contains(&dir) {
        ROTATE_FACING.iter().position(|side| *side == dir as u8).unwrap_or(0)
    } else {
        // `OrderedEnumMap.indexOf(null)` is DOWN's place, so the first side tried is WEST.
        ROTATE_FACING.iter().position(|side| *side == 0).unwrap_or(0)
    };
    for step in 1..=6 {
        let side = ROTATE_FACING[(start + step) % 6];
        if valid(side as usize) {
            return side as i8;
        }
    }
    -1
}

/// `advanceFilter`: the next filter slot holding something, from `current` round; the same slot
/// when none does.
fn next_filter<S>(filters: &[Option<S>; route::SLOTS], current: usize) -> usize {
    for offset in 1..=route::SLOTS {
        let index = (current + offset) % route::SLOTS;
        if filters[index].is_some() {
            return index;
        }
    }
    current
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
        Self { stack, uid, to_center: true, side, started: now, finishes: now + half_ticks(speed), speed, tried: 0, colour: None }
    }

    /// The same stack starting the other half toward or away from the centre.
    #[cfg(test)]
    fn crossing(&self, to_center: bool, side: u8, speed: f32, now: i64) -> Self {
        Self { to_center, side, speed, started: now, finishes: now + half_ticks(speed), ..self.clone() }
    }

    /// The saved form, little-endian: which half, side, tried sides, the speed, then the tick each half
    /// starts and ends at. (`started` and `finishes` are game ticks, which a save keeps.) The first
    /// byte's bits 1.. hold the colour's id + 1, so a save from before colours reads as none.
    pub fn encode(&self) -> [u8; 24] {
        let mut bytes = [0u8; 24];
        bytes[0] = u8::from(self.to_center) | self.colour.map_or(0, |colour| (colour.min(15) + 1) << 1);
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
            to_center: bytes[0] & 1 != 0,
            side: bytes[1] % 6,
            tried: bytes[2],
            colour: match bytes[0] >> 1 {
                0 => None,
                code => Some((code - 1).min(15)),
            },
            speed,
            started: i64::from_le_bytes(bytes[8..16].try_into().expect("eight bytes")),
            finishes: i64::from_le_bytes(bytes[16..].try_into().expect("eight bytes")),
        })
    }
}

impl<S: Stack> Default for Net<S> {
    fn default() -> Self {
        Self { pipes: BTreeMap::new(), random: 0x2545_F491_4F6C_DD1D, stats: Stats::default(), next_uid: 1, work: Vec::new(), heads: Vec::new(), cursor: 0 }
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
        let kind = pipe.kind;
        let router = MATERIALS[kind as usize].router;
        let Some(side) = usize::try_from(pipe.dir).ok().filter(|side| *side < 6) else { return micro };
        if !MATERIALS[kind as usize].extracts || micro <= 0 {
            return micro;
        }
        let cost = crate::config::get().extraction_item;
        let max = u32::try_from(micro / cost).unwrap_or(u32::MAX);
        if max == 0 {
            return micro;
        }
        let side = side as u8;
        let (stack, colour, moved) = match router {
            Router::WoodDiamond => self.pull_wood_diamond(pos, side, max, execute, sink),
            Router::Emzuli => self.pull_emzuli(pos, side, max, execute, sink),
            _ => (sink.extract(pos, side, max, execute), None, 0),
        };
        let Some(stack) = stack else { return micro };
        let taken = stack.count();
        if taken == 0 {
            return micro;
        }
        if execute {
            self.stats.extracted += u64::from(taken);
            let uid = self.next_uid;
            self.next_uid += 1;
            // `tryExtractItems` takes one stack of one kind; it becomes one travelling stack.
            let mut item = Item::enter(stack, side, EXTRACT_SPEED, now, uid);
            item.colour = sink.lens(pos, side).map_or(colour, |l| l.paint(colour));
            self.push(pos, item, started);
        }
        let _ = moved;
        micro - i64::from(taken).saturating_mul(cost)
    }

    /// `PipeBehaviourWoodDiamond.extractItems`: one item of the filter it is on, by its mode. What
    /// it took and the filter slot the cursor moved to, written back to the pipe.
    fn pull_wood_diamond(&mut self, pos: Pos, side: u8, _max: u32, execute: bool, sink: &mut impl Sink<Stack = S>) -> (Option<S>, Option<u8>, i32) {
        let Some(pipe) = self.pipes.get(&pos) else { return (None, None, 0) };
        let filters = pipe.filters[0].clone();
        let mode = pipe.mode;
        let mut current = usize::try_from(pipe.current).unwrap_or(0) % route::SLOTS;
        let present = filters.iter().any(Option::is_some);
        let mut valid = pipe.valid;
        let same = |filter: &S, stack: &S| filter.same_item(stack);
        let taken = match mode {
            FilterMode::WhiteList | FilterMode::BlackList => {
                if filters[current].is_none() {
                    current = next_filter(&filters, current);
                    valid = filters[current].is_some();
                }
                if mode == FilterMode::WhiteList {
                    if !present {
                        sink.extract(pos, side, 1, execute)
                    } else {
                        // `getStackFilter`'s WHITE_LIST is a `DelegatingItemHandlerFilter`
                        // over all nine slots: any one matching filter lets the item out.
                        let wanted: Vec<S> = filters.iter().flatten().cloned().collect();
                        sink.extract_matching(pos, side, 1, execute, &|stack| {
                            wanted.iter().any(|filter| same(filter, stack))
                        })
                    }
                } else if !present {
                    sink.extract(pos, side, 1, execute)
                } else {
                    sink.extract_matching(pos, side, 1, execute, &|stack| {
                        !filters.iter().flatten().any(|filter| same(filter, stack))
                    })
                }
            }
            FilterMode::RoundRobin | FilterMode::RoundRobinBlocking => {
                if filters[current].is_none() {
                    current = next_filter(&filters, current);
                    valid = filters[current].is_some();
                }
                if !valid {
                    None
                } else if mode == FilterMode::RoundRobinBlocking {
                    let wanted = filters[current].clone();
                    let taken = wanted.clone().and_then(|filter| {
                        sink.extract_matching(pos, side, 1, execute, &|stack| same(&filter, stack))
                    });
                    if execute && taken.is_some() {
                        current = next_filter(&filters, current);
                        valid = filters[current].is_some();
                    }
                    taken
                } else {
                    let mut found = None;
                    for offset in 0..route::SLOTS {
                        let index = (current + offset) % route::SLOTS;
                        let Some(filter) = filters[index].clone() else { continue };
                        if let Some(stack) = sink.extract_matching(pos, side, 1, execute, &|stack| same(&filter, stack)) {
                            if execute {
                                current = index;
                                current = next_filter(&filters, current);
                                valid = filters[current].is_some();
                            }
                            found = Some(stack);
                            break;
                        }
                    }
                    found
                }
            }
        };
        if let Some(pipe) = self.pipes.get_mut(&pos) {
            pipe.state_dirty |= pipe.current != current as i8 || pipe.valid != valid;
            pipe.current = current as i8;
            pipe.valid = valid;
        }
        (taken, None, current as i32)
    }

    /// `PipeBehaviourEmzuli.extractItems`: one item of the current active preset, in its colour.
    fn pull_emzuli(&mut self, pos: Pos, side: u8, max: u32, execute: bool, sink: &mut impl Sink<Stack = S>) -> (Option<S>, Option<u8>, i32) {
        let Some(pipe) = self.pipes.get(&pos) else { return (None, None, 0) };
        let filters = pipe.filters[0].clone();
        let colours = pipe.slot_colours;
        let mut current = pipe.current;
        if !(0..4).contains(&current) && pipe.active != 0 {
            current = self.pipes.get(&pos).and_then(|pipe| pipe.next_preset()).map_or(-1, |slot| slot as i8);
        }
        if !(0..4).contains(&current) {
            if let Some(pipe) = self.pipes.get_mut(&pos) {
                pipe.state_dirty |= pipe.current != -1;
                pipe.current = -1;
            }
            return (None, None, -1);
        }
        let index = current as usize;
        let Some(filter) = filters[index].clone() else { return (None, None, current as i32) };
        let taken = sink.extract_matching(pos, side, max, execute, &|stack| filter.same_item(stack));
        if execute && taken.is_some() {
            let next = self.pipes.get(&pos).and_then(|pipe| pipe.next_preset()).map_or(-1, |slot| slot as i8);
            if let Some(pipe) = self.pipes.get_mut(&pos) {
                pipe.state_dirty |= pipe.current != next;
                pipe.current = next;
            }
            return (taken, colours[index], next as i32);
        }
        (taken, colours[index], current as i32)
    }

    /// An item that got to the end of its half: the centre of `pos`, or the pipe's side.
    /// Advances every pipe in the world to `now`, for one level tick instead of a ticker a pipe.
    pub fn tick(&mut self, now: i64, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        let positions: Vec<Pos> = self.pipes.iter()
            .filter(|(_, pipe)| pipe.kind != OTHER || !pipe.items.is_empty())
            .map(|(&pos, _)| pos)
            .collect();
        let n = positions.len();
        self.heads.clear();
        for i in 0..n {
            let pos = positions[(i+self.cursor)%n];
            self.tick_pipe(pos, now, sink, started);
        }
        if self.heads.len() == 32 { self.cursor = (self.cursor+32)%n;
        }
    }

    /// The pipe at `pos` turns to a side it can face when the one it faces is gone
    /// (`PipeBehaviourDirectional.onTick`): a wooden pipe faces inventories only, an iron or
    /// daizuli pipe any joined side.
    fn face_somewhere(&mut self, pos: Pos) {
        let Some(pipe) = self.pipes.get(&pos) else { return };
        let kind = pipe.kind;
        let material = &MATERIALS[kind as usize];
        if kind == STRIPES_ITEM {
            let dir = stripes::facing(pipe.dir, pipe.mask);
            let pipe = self.pipes.get_mut(&pos).unwrap();
            pipe.state_dirty |= pipe.dir != dir;
            pipe.dir = dir;
            if dir >= 0 && self.heads.len() < 32 { self.heads.push((pos,dir as u8)); }
            return;
        }
        if !matches!(material.router, Router::Plain | Router::Iron | Router::Daizuli | Router::WoodDiamond | Router::Emzuli) || !material.extracts && !matches!(material.router, Router::Iron | Router::Daizuli) {
            return;
        }
        let tile_only = material.extracts;
        let faces = if tile_only {
            pipe.mask & !self.pipe_sides(pos, pipe.mask)
        } else {
            pipe.mask
        };
        let valid = |side: usize| side < 6 && faces & (1 << side) != 0;
        let Some(pipe) = self.pipes.get_mut(&pos) else { return };
        if !usize::try_from(pipe.dir).is_ok_and(valid) {
            let next = next_facing(pipe.dir, valid);
            pipe.state_dirty |= pipe.dir != next;
            pipe.dir = next;
        }
    }

    /// Advances the pipe at `pos` to game tick `now`.
    fn tick_pipe(&mut self, pos: Pos, now: i64, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        self.face_somewhere(pos);
        if let Some(pipe) = self.pipes.get_mut(&pos)
            && MATERIALS[pipe.kind as usize].router == Router::Emzuli
        {
            pipe.tick_presets();
        }
        let due = match self.pipes.get_mut(&pos) {
            Some(pipe) => {
                // 未到段末时沿用原向量，不搬动堆叠及其组件。
                if !pipe.items.iter().any(|item| item.finishes <= now) {
                    return;
                }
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
        let Item { stack, uid, side: from, speed, tried, mut colour, .. } = item;
        let material = &MATERIALS[kind as usize];
        // `ReachCenter`: a lapis pipe paints the item, a void pipe destroys it.
        if material.router == Router::Lapis {
            colour = Some(self.pipes[&pos].colour);
        }
        if material.router == Router::Void {
            let count = u64::from(stack.count());
            self.stats.voided += count;
            let _ = count;
            return;
        }
        // At the centre: never back the way it came, nor out a side that refused it.
        let mut candidates = mask & !(1 << from) & !tried;
        match material.router {
            Router::Iron => {
                candidates = usize::try_from(self.pipes[&pos].dir)
                    .ok()
                    .filter(|dir| *dir < 6)
                    .map_or(0, |dir| candidates & (1 << dir));
            }
            Router::Daizuli => {
                let dir = usize::try_from(self.pipes[&pos].dir).ok().filter(|dir| *dir < 6).map_or(0, |dir| 1 << dir);
                if colour == Some(self.pipes[&pos].colour) {
                    candidates &= dir;
                } else {
                    candidates &= !dir;
                }
            }
            Router::Propolis => {
                let pipe = &self.pipes[&pos];
                candidates = propolis::route(candidates, &pipe.rules, &pipe.filters, |filter| filter.same_item(&stack),
                    || sink.individual(&stack), |sample| sink.individual(sample));
            }
            Router::Diamond => {
                let filters = &self.pipes[&pos].filters;
                let same = |filter: &S| filter.same_item(&stack);
                candidates &= route::side_check(filters, candidates, same);
            }
            Router::Clay => {
                // `orderSides` raises every side that joins an inventory above the pipes.
                let pipes = self.pipe_sides(pos, mask);
                let to_inventory = candidates & !pipes;
                if to_inventory != 0 {
                    candidates = to_inventory;
                }
            }
            _ => {}
        }
        candidates = lens::exits(candidates, colour, |side| {
            (sink.lens(pos, side), sink.lens(offset(pos, side), opposite(side)))
        });
        let (sides, shares): (Vec<u8>, Vec<u32>) = if material.router == Router::Diamond && candidates.count_ones() > 1 {
            let filters = &self.pipes[&pos].filters;
            let same = |filter: &S| filter.same_item(&stack);
            let weights = route::weights(filters, same, S::count);
            let sides: Vec<u8> = (0..6u8).filter(|side| candidates & (1 << side) != 0).collect();
            let weights: Vec<u32> = sides.iter().map(|side| weights[*side as usize]).collect();
            let shares = route::split(stack.count(), &weights, |total| (self.next_random() % u64::from(total)) as u32);
            (sides, shares)
        } else if candidates == 0 {
            (Vec::new(), Vec::new())
        } else if material.router == Router::Iron || material.router == Router::Daizuli || material.router == Router::Diamond {
            (vec![self.pick(candidates)], vec![stack.count()])
        } else {
            (vec![self.pick(candidates)], vec![stack.count()])
        };
        if sides.is_empty() {
            // `TryBounce`: only an iron pipe lets an item go back where it came from; every other
            // pipe drops it out of the side it entered by. BCCE checks only that the side is still
            // connected, not the `tried` set (the side it came from is never in that set).
            let bounce = material.router == Router::Iron && mask & (1 << from) != 0;
            if kind == STRIPES_ITEM && self.pipes[&pos].dir >= 0 {
                let dir = self.pipes[&pos].dir as u8;
                if self.work.len() < 32 {
                    self.work.push((pos,dir,stack));
                } else {
                    self.push(pos, Item { stack, uid, to_center: true, side: from, started: now, finishes: now+1, speed, tried, colour }, started);
                }
                return;
            }
            if !bounce {
                self.spill(sink, pos, opposite(from), stack);
                return;
            }
            let speed = ease(speed, DEFAULT_EASE.0, DEFAULT_EASE.1);
            let finishes = now + half_ticks(speed);
            self.push(pos, Item { stack, uid, to_center: false, side: from, started: now, finishes, speed, tried, colour }, started);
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
                let outbound = Item { stack: part, uid, to_center: false, side, started: now, finishes, speed, tried, colour };
                self.push(pos, outbound, started);
            }
        }
        if left > 0 {
            self.spill(sink, pos, opposite(from), stack.with_count(left).unwrap_or(stack));
        }
    }

    /// Out of the centre toward the item's side: into the next pipe, an inventory, or back when refused.
    fn leave(&mut self, pos: Pos, item: Item<S>, now: i64, mask: u8, sink: &mut impl Sink<Stack = S>, started: &mut impl Observer<S>) {
        let Item { stack, uid, side, speed, tried, colour, .. } = item;
        if mask & (1 << side) == 0 {
            // The end opened while the item travelled: out of that side.
            self.spill(sink, pos, side, stack);
            return;
        }
        let finishes = now + half_ticks(speed);
        let next = offset(pos, side);
        let Some((colour, _)) = lens::crossing(colour, sink.lens(pos, side), sink.lens(next, opposite(side))) else {
            // 在途时更换了滤镜，退回中心，保留原色并排除被拒面。
            self.push(pos, Item { stack, uid, to_center: true, side, started: now, finishes, speed, tried: tried | (1 << side), colour }, started);
            return;
        };
        if self.has(next) {
            // A fresh start in the next pipe: only the side it comes in by is closed there.
            self.push(next, Item { stack, uid, to_center: true, side: opposite(side), started: now, finishes, speed, tried: 1 << opposite(side), colour }, started);
        } else {
            let tried = tried | (1 << side);
            let count = stack.count();
            match sink.insert(next, opposite(side), stack) {
                None => self.stats.delivered += u64::from(count),
                Some(rest) => {
                    let back = Item { stack: rest, uid, to_center: true, side, started: now, finishes, speed, tried, colour };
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

        fn extract_matching(&mut self, pos: Pos, side: u8, max: u32, execute: bool, wanted: &dyn Fn(&TestStack) -> bool) -> Option<TestStack> {
            let slot = self.slots.get_mut(&offset(pos, side))?;
            let index = slot.iter().position(|stack| stack.count() > 0 && wanted(stack))?;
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

    #[test]
    fn stripes_budget_carries_over_without_losing_items() {
        let mut net = Net::default();
        let mut chests = Chests::default();
        assert!(!connects_kinds("stripes_item", "stripes_item"));
        assert!(connects_kinds("stripes_item", "stone_item"));
        for x in 0..65 {
            let at = [x, 20, x*3];
            net.set_pipe(at, STRIPES_ITEM, 1 << WEST);
            net.pipes.get_mut(&at).unwrap().items.push(Item::enter(TestStack(x as u16,1), WEST,0.5,0,x as i64));
        }
        let mut seen=BTreeSet::new();
        for (now, count) in [(1,32),(2,32),(3,1)] {
            net.tick(now, &mut chests, &mut Silent);
            assert_eq!(net.work.len(), count);
            assert_eq!(net.heads.len(),32);
            for (p,s,item) in net.work.drain(..) {
                assert_eq!(s,EAST);
                assert_eq!(p[0],item.0 as i32);
                assert!(seen.insert(p));
            }
            assert_eq!(net.items()+seen.len() as u64,65);
        }
        assert!(chests.dropped.is_empty());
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
        // With nothing to guide it the pipe faces the first inventory in BCCE's `ROTATE_FACING`
        // order from the centre, which starts at west.
        let asked = net.powered([1, 0, 0], 201, 512 * MJ_PER_ITEM, false, &mut chests, &mut Silent);
        assert_eq!(asked, (512 - 5) * MJ_PER_ITEM);
        assert_eq!(total(&chests, south), 5);
        // Paid: five MJ take the five items of the west chest and leave nothing over.
        assert_eq!(net.powered([1, 0, 0], 202, 5 * MJ_PER_ITEM, true, &mut chests, &mut Silent), 0);
        assert_eq!(total(&chests, west), 0);
        assert_eq!(total(&chests, south), 5);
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
            run(&mut net, &mut chests, 0, 120);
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
        assert_eq!(chests.dropped, [([0, 0, 0], EAST, TestStack(3, 2))]);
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

    #[test]
    fn an_iron_pipe_sends_only_the_way_it_faces() {
        let (west, east) = ([0, 0, 0], [2, 0, 0]);
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![]);
        chests.slots.insert(east, vec![]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], IRON_ITEM, &[WEST, EAST])]);
        net.pipes.get_mut(&[1, 0, 0]).expect("the iron pipe").dir = EAST as i8;
        // In from the north, which it is not joined to: a straight line west to east.
        net.pipes.get_mut(&[1, 0, 0]).expect("the iron pipe").mask |= 1 << NORTH;
        inject(&mut net, [1, 0, 0], TestStack(1, 3), NORTH, 0.05);
        run(&mut net, &mut chests, 0, 40);
        assert_eq!(total(&chests, east), 3, "the facing side takes it");
        assert_eq!(total(&chests, west), 0, "the other side never does");
        assert_eq!(net.stats.dropped, 0);
    }

    #[test]
    fn an_iron_pipe_bounces_back_where_it_came_from_once() {
        // The iron pipe's only side is the way the item came. It turns to face it, the side check
        // has nothing left, and `TryBounce` sends the item back into the stone pipe it came from,
        // which takes it on to the chest behind. It bounces; it is not dropped.
        let home = [-1, 0, 0];
        let mut chests = Chests {
            slots: BTreeMap::from([(home, vec![])]),
            ..Default::default()
        };
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], STONE_ITEM, &[WEST, EAST]), ([1, 0, 0], IRON_ITEM, &[WEST])]);
        inject(&mut net, [1, 0, 0], TestStack(1, 2), WEST, 0.05);
        run(&mut net, &mut chests, 0, 80);
        assert_eq!(total(&chests, home), 2, "it went back into the pipe it came from");
        assert_eq!(chests.dropped, [], "a bounce is not a drop");
        assert_eq!((net.items(), net.stats.delivered), (0, 2));
    }

    #[test]
    fn an_iron_pipe_keeps_retrying_a_full_exit_and_enters_when_it_opens() {
        let (home, full) = ([-1, 0, 0], [2, 0, 0]);
        let mut chests = Chests {
            slots: BTreeMap::from([(home, vec![]), (full, vec![])]),
            full: BTreeSet::from([full]),
            ..Default::default()
        };
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], STONE_ITEM, &[WEST, EAST]), ([1, 0, 0], IRON_ITEM, &[WEST, EAST])]);
        net.pipes.get_mut(&[1, 0, 0]).expect("the iron pipe").dir = EAST as i8;
        inject(&mut net, [1, 0, 0], TestStack(1, 2), WEST, 0.05);
        run(&mut net, &mut chests, 0, 80);
        assert_eq!(net.items(), 2, "the refused stack stays in the iron pipe");
        assert_eq!(chests.dropped, [], "a full exit does not drop it");
        assert_eq!(total(&chests, home), 0, "it does not go back through the entry pipe");
        chests.full.clear();
        run(&mut net, &mut chests, 80, 80);
        assert_eq!(total(&chests, full), 2, "it enters as soon as there is room");
        assert_eq!((net.items(), net.stats.dropped), (0, 0));
    }

    #[test]
    fn a_diamond_wooden_pipe_whitelists_any_filter_slot() {
        let west = [0, 0, 0];
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![TestStack(2, 3)]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], DIAMOND_WOOD_ITEM, &[WEST, EAST])]);
        {
            let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the diamond wooden pipe");
            pipe.dir = WEST as i8;
            pipe.filters[0][0] = Some(TestStack(1, 1));
            pipe.filters[0][1] = Some(TestStack(2, 1));
            pipe.current = 0;
            pipe.valid = true;
        }
        assert_eq!(net.powered([1, 0, 0], 0, MJ_PER_ITEM, true, &mut chests, &mut Silent), 0);
        assert_eq!(net.pipes[&[1, 0, 0]].items[0].stack, TestStack(2, 1), "the second slot's filter matches");
        assert_eq!(total(&chests, west), 2);
    }

    #[test]
    fn an_automatic_facing_or_filter_step_marks_the_pipe_dirty() {
        let west = [0, 0, 0];
        let mut chests = Chests { slots: BTreeMap::from([(west, vec![TestStack(1, 1)])]), ..Default::default() };
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], DIAMOND_WOOD_ITEM, &[WEST, EAST])]);
        net.tick(0, &mut chests, &mut Silent);
        let pipe = net.pipes.get(&[1, 0, 0]).expect("the pipe");
        assert_eq!(pipe.dir, WEST as i8, "it turned to the chest on its own");
        assert!(pipe.state_dirty, "the turn is written back and synced");
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").state_dirty = false;
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").filters[0][0] = Some(TestStack(1, 1));
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").filters[0][1] = Some(TestStack(2, 1));
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").current = 0;
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").valid = true;
        net.powered([1, 0, 0], 1, MJ_PER_ITEM, true, &mut chests, &mut Silent);
        let pipe = net.pipes.get(&[1, 0, 0]).expect("the pipe");
        assert_eq!(pipe.current, 0, "the whitelist keeps the cursor still; only round robin moves it");
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").mode = FilterMode::RoundRobin;
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").state_dirty = false;
        chests.slots.insert(west, vec![TestStack(1, 3)]);
        net.powered([1, 0, 0], 2, MJ_PER_ITEM, true, &mut chests, &mut Silent);
        let pipe = net.pipes.get(&[1, 0, 0]).expect("the pipe");
        assert_eq!(pipe.current, 1, "round robin advances from the cursor");
        assert!(pipe.state_dirty, "the cursor step is written back and synced");
    }

    #[test]
    fn a_daizuli_pipe_sends_its_own_colour_one_way_and_the_rest_the_other() {
        let (west, east) = ([0, 0, 0], [2, 0, 0]);
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![]);
        chests.slots.insert(east, vec![]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], DAIZULI_ITEM, &[WEST, EAST, NORTH])]);
        {
            let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the daizuli pipe");
            pipe.dir = EAST as i8;
            pipe.colour = 11; // blue
        }
        inject(&mut net, [1, 0, 0], TestStack(1, 1), NORTH, 0.05);
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").items[0].colour = Some(11);
        run(&mut net, &mut chests, 0, 40);
        assert_eq!(total(&chests, east), 1, "its colour goes the way it faces");
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").items.clear();
        inject(&mut net, [1, 0, 0], TestStack(2, 1), NORTH, 0.05);
        run(&mut net, &mut chests, 40, 40);
        assert_eq!(total(&chests, west), 1, "anything else goes elsewhere");
    }

    #[test]
    fn a_lapis_pipe_paints_what_crosses_it() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], LAPIS_ITEM, &[WEST, EAST]), ([1, 0, 0], STONE_ITEM, &[WEST, EAST])]);
        net.pipes.get_mut(&[0, 0, 0]).expect("the lapis pipe").colour = 11;
        inject(&mut net, [0, 0, 0], TestStack(1, 1), WEST, 0.05);
        // The centre is tick 10 at 0.05; the outbound half keeps the paint.
        run(&mut net, &mut chests, 0, 11);
        let pipe = net.pipes.get(&[0, 0, 0]).expect("the lapis pipe");
        let outbound = pipe.items.first().expect("the outbound half");
        assert_eq!(outbound.colour, Some(11));
        assert!(!outbound.to_center);
    }

    #[test]
    fn a_void_pipe_destroys_what_reaches_its_centre() {
        let mut chests = Chests::default();
        let mut net = Net::default();
        line(&mut net, &[([0, 0, 0], VOID_ITEM, &[WEST, EAST])]);
        inject(&mut net, [0, 0, 0], TestStack(1, 4), WEST, 0.05);
        run(&mut net, &mut chests, 0, 30);
        assert_eq!((net.items(), net.stats.dropped, net.stats.delivered), (0, 0, 0));
        assert_eq!(net.stats.voided, 4);
        assert!(chests.dropped.is_empty());
    }

    #[test]
    fn an_emzuli_pipe_pulls_by_its_active_preset_in_that_colour() {
        let west = [0, 0, 0];
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![TestStack(1, 3), TestStack(2, 3)]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], EMZULI_ITEM, &[WEST, EAST])]);
        {
            let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the emzuli pipe");
            pipe.dir = WEST as i8;
            pipe.filters[0][0] = Some(TestStack(2, 1));
            pipe.slot_colours[0] = Some(14); // red
        }
        // A preset does nothing until a gate action activates it.
        assert_eq!(net.powered([1, 0, 0], 0, 3 * MJ_PER_ITEM, true, &mut chests, &mut Silent), 3 * MJ_PER_ITEM);
        assert_eq!(net.stats.extracted, 0);
        net.pipes.get_mut(&[1, 0, 0]).expect("the pipe").activate_preset(0);
        net.tick(1, &mut chests, &mut Silent);
        assert_eq!(net.powered([1, 0, 0], 1, MJ_PER_ITEM, true, &mut chests, &mut Silent), 0);
        let pipe = net.pipes.get(&[1, 0, 0]).expect("the emzuli pipe");
        let item = pipe.items.first().expect("the pulled item");
        assert_eq!(item.stack, TestStack(2, 1), "only the preset's item");
        assert_eq!(item.colour, Some(14));
        assert_eq!(total(&chests, west), 5, "three of one, two of the other");
    }

    #[test]
    fn a_diamond_wooden_pipe_pulls_one_item_through_its_filter() {
        let west = [0, 0, 0];
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![TestStack(1, 5), TestStack(2, 5)]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], DIAMOND_WOOD_ITEM, &[WEST, EAST])]);
        {
            let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the diamond wooden pipe");
            pipe.dir = WEST as i8;
            pipe.filters[0][0] = Some(TestStack(2, 1));
            pipe.current = 0;
            pipe.valid = true;
        }
        assert_eq!(net.powered([1, 0, 0], 0, 5 * MJ_PER_ITEM, true, &mut chests, &mut Silent), 4 * MJ_PER_ITEM);
        assert_eq!(net.stats.extracted, 1, "one item a push, whatever the power");
        assert_eq!(net.pipes[&[1, 0, 0]].items[0].stack, TestStack(2, 1));
        assert_eq!(total(&chests, west), 9);
    }

    #[test]
    fn a_diamond_wooden_pipe_blacklists_the_items_of_its_filters() {
        let west = [0, 0, 0];
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![TestStack(1, 2), TestStack(2, 2)]);
        let mut net = Net::default();
        line(&mut net, &[([1, 0, 0], DIAMOND_WOOD_ITEM, &[WEST, EAST])]);
        {
            let pipe = net.pipes.get_mut(&[1, 0, 0]).expect("the diamond wooden pipe");
            pipe.dir = WEST as i8;
            pipe.mode = FilterMode::BlackList;
            pipe.filters[0][0] = Some(TestStack(2, 1));
            pipe.current = 0;
            pipe.valid = true;
        }
        assert_eq!(net.powered([1, 0, 0], 0, MJ_PER_ITEM, true, &mut chests, &mut Silent), 0);
        assert_eq!(net.pipes[&[1, 0, 0]].items[0].stack, TestStack(1, 1), "the one not blacklisted");
    }

    #[test]
    fn only_sandstone_and_structure_pipes_keep_inventories_out() {
        assert!(!MATERIALS[SANDSTONE_ITEM as usize].to_inventory);
        assert!(!MATERIALS[STRUCTURE as usize].to_inventory);
        assert!(connects(SANDSTONE_ITEM, SANDSTONE_ITEM));
        assert!(connects(SANDSTONE_ITEM, WOOD_ITEM));
        assert!(!connects(STRUCTURE, WOOD_ITEM));
        assert!(!connects(WOOD_ITEM, STRUCTURE));
        assert!(connects(STRUCTURE, STRUCTURE));
        assert!(!connects(WOOD_ITEM, OTHER), "a fluid or power pipe carries no items");
    }

    #[test]
    fn a_clay_pipe_prefers_a_side_that_joins_an_inventory() {
        let (west, east) = ([0, 0, 0], [3, 0, 0]);
        let mut chests = Chests::default();
        chests.slots.insert(west, vec![]);
        chests.slots.insert(east, vec![]);
        let mut net = Net::default();
        line(&mut net, &[
            ([1, 0, 0], CLAY_ITEM, &[WEST, EAST, NORTH]),
            ([2, 0, 0], STONE_ITEM, &[WEST, EAST]),
        ]);
        for now in 0..40 {
            if net.pipes.get(&[1, 0, 0]).is_some_and(|pipe| pipe.items.is_empty()) {
                inject(&mut net, [1, 0, 0], TestStack(1, 1), NORTH, 0.05);
            }
            net.tick(now, &mut chests, &mut Silent);
        }
        assert!(total(&chests, west) > 0);
        assert_eq!(total(&chests, east), 0, "the pipe toward the east chest never takes one");
    }

    #[test]
    fn an_obsidian_pipe_pays_half_a_megajoule_a_block() {
        assert_eq!(obsidian_cost(0.5), OBSIDIAN_PER_ITEM + OBSIDIAN_PER_METRE);
        assert_eq!(obsidian_cost(2.0), OBSIDIAN_PER_ITEM + 2 * OBSIDIAN_PER_METRE);
        assert_eq!(obsidian_cost(1.0), OBSIDIAN_PER_ITEM + OBSIDIAN_PER_METRE);
    }

    #[test]
    fn flows_never_join_and_behaviour_still_separates_within_one() {
        assert!(!connects_kinds("stone_item", "stone_fluid"), "items and fluids do not join");
        assert!(connects_kinds("wood_power", "gold_power"), "a wooden power pipe joins a gold one");
        assert!(!connects_kinds("iron_fe", "gold_power"), "FE and MJ power do not join");
        assert!(connects_kinds("stone_fluid", "stone_fluid"));
        assert!(!connects_kinds("stone_fluid", "cobblestone_fluid"), "separate fluid pipes still separate");
        assert!(connects_kinds("wood_fluid", "gold_fluid"), "a wooden fluid pipe joins a gold one");
        assert!(!connects_kinds("wood_fluid", "wood_fluid"), "two wooden fluid pipes never join");
        assert!(connects_kinds("structure", "structure"));
        assert!(!connects_kinds("structure", "stone_item"));
    }

    #[test]
    fn every_speed_pipe_eases_to_its_own_target_at_its_centre() {
        for (kind, target, delta) in [
            (STONE_ITEM, 0.01, 0.008),
            (COBBLESTONE_ITEM, 0.01, 0.02),
            (QUARTZ_ITEM, 0.01, 0.002),
            (GOLD_ITEM, 0.25, 0.07),
            (SANDSTONE_ITEM, 0.01, 0.008),
        ] {
            let mut chests = Chests::default();
            let mut net = Net::default();
            line(&mut net, &[([0, 0, 0], kind, &[WEST, EAST])]);
            inject(&mut net, [0, 0, 0], TestStack(1, 1), WEST, 0.5);
            net.tick(0, &mut chests, &mut Silent);
            net.tick(1, &mut chests, &mut Silent);
            let item = net.pipes[&[0, 0, 0]].items.first().expect("the outbound half");
            let expected = ease(0.5, target, delta);
            assert!((item.speed - expected).abs() < 1e-6, "{}: {} vs {expected}", MATERIALS[kind as usize].id, item.speed);
            assert_eq!(item.finishes - item.started, half_ticks(expected), "{} takes its speed's ticks", MATERIALS[kind as usize].id);
        }
    }
}

#[path = "../compat/propolis.rs"]
pub mod propolis;
