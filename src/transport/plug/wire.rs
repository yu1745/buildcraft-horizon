//! Pipe wires: BCCE's `WireSystem` walk and `WireManager`'s rules as host-independent logic.
//! BCCE walks a wire's whole system again in the call that edits it and keeps the systems in a
//! level's saved data. Here every job (walking, the power of the systems, telling the pipes) is
//! resumed a fixed number of elements at a time, so no callback grows with a network's size.

use std::collections::{HashMap, HashSet};

use super::geom::{self, Parts};

pub type Pos = [i32; 3];
/// A wire on a pipe: its block and its corner (`geom`'s wire part).
pub type Node = (Pos, usize);
/// Wire elements one [`Wires::step`] looks at, where the caller names none.
pub const STEP: usize = 512;

/// What the walk and the power read of a level.
pub trait WireWorld {
    /// The parts of the pipe at `pos`, or `None` where there is none.
    fn parts(&self, pos: Pos) -> Option<Parts>;
    /// The pipe is a structure pipe (`PipeDefinition.flowType == flowStructure`).
    fn structure(&self, _pos: Pos) -> bool {
        false
    }
    /// The dye a structure pipe is painted with (`Pipe.getColour`): 1 to 16, none for none.
    fn colour(&self, _pos: Pos) -> Option<u8> {
        None
    }
    /// Something feeds the wire of `colour` from `side` of the pipe at `pos`: a gate's action
    /// (`WireManager.signalOutputs`), or a signal port outside.
    fn emits(&self, pos: Pos, side: usize, colour: u8) -> bool;
}

pub fn offset(pos: Pos, face: usize) -> Pos {
    std::array::from_fn(|axis| pos[axis] + geom::NORMALS[face][axis])
}

/// `WireSystem.canWireConnect`: the pipe at `pos` is joined on `side`, or else neither pipe
/// carries a blocking pluggable on that face and both are structure pipes of one colour.
pub fn can_wire_connect(world: &dyn WireWorld, pos: Pos, side: usize) -> bool {
    let Some(here) = world.parts(pos) else { return false };
    let there = offset(pos, side);
    let Some(other) = world.parts(there) else { return false };
    // A blocking pluggable never leaves a side joined in BCCE, which looks at the join first;
    // a side being blocked or unjoined right now is honoured here all the same.
    if here.blocking >> side & 1 != 0 || other.blocking >> (side ^ 1) & 1 != 0 {
        return false;
    }
    if here.joined >> side & 1 != 0 {
        return true;
    }
    if world.structure(pos) || world.structure(there) {
        return match (world.colour(pos), world.colour(there)) {
            (Some(mine), Some(theirs)) => mine == theirs,
            _ => true,
        };
    }
    false
}

/// One system: every wire of one colour joined to a wire, with the pipes it runs through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct System {
    pub colour: u8,
    /// Its wires, sorted.
    pub parts: Vec<Node>,
    /// The pipes with a wire of the colour on them, sorted: each can feed it from six sides.
    pub pipes: Vec<Pos>,
    pub powered: bool,
}

/// Phase 1, after a topology change: collects the systems out of the pipes that held a wire
/// when it began (`new WireSystem(...)` from every wire no system has taken yet).
struct Walk {
    seeds: Vec<Pos>,
    /// The seed pipe being tried and, on it, the corner to try next.
    seed: usize,
    part: usize,
    /// Wires already in a finished system.
    taken: HashSet<Node>,
    /// Everything the system being collected has queued.
    seen: HashSet<Node>,
    queue: Vec<Node>,
    /// The system being collected, with its pipes as a set while it grows.
    current: Option<(System, HashSet<Pos>)>,
    built: Vec<System>,
}

impl Walk {
    fn new(seeds: &[Pos]) -> Self {
        Self {
            seeds: seeds.to_vec(),
            seed: 0,
            part: 0,
            taken: HashSet::new(),
            seen: HashSet::new(),
            queue: Vec::new(),
            current: None,
            built: Vec::new(),
        }
    }

    /// Starts the system of the next wire no system has taken; false when there is none.
    fn seed_next(&mut self, world: &dyn WireWorld) -> bool {
        while let Some(&seed) = self.seeds.get(self.seed) {
            let next = world.parts(seed).and_then(|parts| {
                (self.part..8).find(|part| parts.wires[*part] != 0 && !self.taken.contains(&(seed, *part)))
            });
            let Some(part) = next else {
                self.seed += 1;
                self.part = 0;
                continue;
            };
            self.part = part + 1;
            self.taken.insert((seed, part));
            self.seen = [(seed, part)].into();
            self.queue = vec![(seed, part)];
            self.current = Some((
                System {
                    colour: world.parts(seed).map_or(0, |parts| parts.wires[part]),
                    parts: Vec::new(),
                    pipes: Vec::new(),
                    powered: false,
                },
                [seed].into(),
            ));
            return true;
        }
        false
    }

    /// Looks at up to `budget` seeds and wires; the systems once every seed is seen.
    fn step(&mut self, world: &dyn WireWorld, budget: usize) -> Option<Vec<System>> {
        let mut units = 0;
        loop {
            if units >= budget {
                return None;
            }
            let Some(node) = self.queue.pop() else {
                if let Some((mut system, pipes)) = self.current.take() {
                    system.parts.sort_unstable();
                    system.pipes = pipes.into_iter().collect();
                    system.pipes.sort_unstable();
                    self.built.push(system);
                    continue;
                }
                units += 1;
                if !self.seed_next(world) {
                    return Some(std::mem::take(&mut self.built));
                }
                continue;
            };
            units += 1;
            let Some((system, pipes)) = self.current.as_mut() else { continue };
            // A wire of another colour is walked past, not joined.
            let Some(parts) = world.parts(node.0) else { continue };
            let colour = parts.wires[node.1];
            if colour == 0 || colour != system.colour {
                continue;
            }
            system.parts.push(node);
            pipes.insert(node.0);
            self.taken.insert(node);
            // `getConnectedElementsOfElement`: the six nodes one step away, in this block or
            // across a side a wire may cross.
            for side in 0..6 {
                let (step, part) = geom::wire_offset(node.1, side);
                if step != [0; 3] && !can_wire_connect(world, node.0, side) {
                    continue;
                }
                let next = (std::array::from_fn(|axis| node.0[axis] + step[axis]), part);
                if self.seen.insert(next) {
                    self.queue.push(next);
                }
            }
        }
    }
}

/// Phase 2: the power of the systems (`WorldSavedDataWireSystems.updateDirtySystems`). `fresh`
/// ones are about to take the place of the old after a walk; none asks the systems in place.
struct Power {
    fresh: Option<Vec<System>>,
    /// The systems to ask: every fresh one, or those whose emitters changed.
    list: Vec<usize>,
    /// The system, its pipe and the side of it being asked.
    at: usize,
    pipe: usize,
    side: usize,
    /// Whether an emitter asked so far feeds the system: BCCE asks them all.
    fed: bool,
    /// Systems in place whose power came out other than it was.
    flips: Vec<(usize, bool)>,
}

impl Power {
    fn new(fresh: Option<Vec<System>>) -> Self {
        let count = fresh.as_ref().map_or(0, Vec::len);
        Self { fresh, list: (0..count).collect(), at: 0, pipe: 0, side: 0, fed: false, flips: Vec::new() }
    }

    fn step(&mut self, old: &mut Vec<System>, world: &dyn WireWorld, budget: usize) -> bool {
        let mut units = 0;
        while let Some(&index) = self.list.get(self.at) {
            if units >= budget {
                return false;
            }
            let systems: &mut Vec<System> = match self.fresh.as_mut() {
                Some(fresh) => fresh,
                None => old,
            };
            // No emitter left to ask: nothing feeds it.
            let Some(&pos) = systems[index].pipes.get(self.pipe) else {
                units += 1;
                self.at += 1;
                self.pipe = 0;
                self.fed = false;
                let was = std::mem::replace(&mut systems[index].powered, false);
                if was && self.fresh.is_none() {
                    self.flips.push((index, false));
                }
                continue;
            };
            units += 1;
            let colour = systems[index].colour;
            self.fed |= world.emits(pos, self.side, colour);
            self.side += 1;
            if self.side < 6 {
                continue;
            }
            self.side = 0;
            self.pipe += 1;
            if !self.fed {
                continue;
            }
            // Some emitter of the system feeds it: asked no further.
            self.fed = false;
            self.at += 1;
            self.pipe = 0;
            let was = std::mem::replace(&mut systems[index].powered, true);
            if !was && self.fresh.is_none() {
                self.flips.push((index, true));
            }
        }
        true
    }
}

/// Phase 3a: the indexes and the pipes' masks of the systems a walk found.
struct Index {
    systems: Vec<System>,
    by_node: HashMap<Node, usize>,
    /// The systems a pipe side can feed: all six sides of each of its pipes.
    by_side: HashMap<(Pos, usize), Vec<usize>>,
    /// Bit `part` when that wire on the pipe is powered, and `keys`, its pipes.
    masks: HashMap<Pos, u8>,
    keys: Vec<Pos>,
    /// The system, and its wire or its pipe, the phase is at.
    at: usize,
    part: usize,
    pipes: bool,
}

impl Index {
    fn new(systems: Vec<System>) -> Self {
        Self {
            systems,
            by_node: HashMap::new(),
            by_side: HashMap::new(),
            masks: HashMap::new(),
            keys: Vec::new(),
            at: 0,
            part: 0,
            pipes: false,
        }
    }

    /// Indexes up to `budget` wires and pipes; true when every one is.
    fn step(&mut self, budget: usize) -> bool {
        let mut units = 0;
        while let Some(system) = self.systems.get(self.at) {
            if units >= budget {
                return false;
            }
            if !self.pipes {
                let Some(&(pos, corner)) = system.parts.get(self.part) else {
                    self.pipes = true;
                    self.part = 0;
                    continue;
                };
                units += 1;
                self.by_node.insert((pos, corner), self.at);
                if system.powered {
                    let mask = self.masks.entry(pos).or_insert(0);
                    *mask |= 1 << corner;
                    if *mask == 1 << corner {
                        self.keys.push(pos);
                    }
                }
                self.part += 1;
                continue;
            }
            let Some(&pos) = system.pipes.get(self.part) else {
                self.at += 1;
                self.part = 0;
                self.pipes = false;
                continue;
            };
            units += 1;
            for side in 0..6 {
                self.by_side.entry((pos, side)).or_default().push(self.at);
            }
            self.part += 1;
        }
        true
    }
}

/// Every wire system of one level.
#[derive(Default)]
pub struct Wires {
    systems: Vec<System>,
    by_node: HashMap<Node, usize>,
    by_side: HashMap<(Pos, usize), Vec<usize>>,
    /// Bit `part` when that wire on the pipe is powered; `keys` are its pipes.
    masks: HashMap<Pos, u8>,
    keys: Vec<Pos>,
    job: Option<Job>,
    /// A topology change waits for a job: every system is walked again.
    topology: bool,
    /// Systems whose emitters changed and that are to be asked again.
    flagged: Vec<usize>,
    /// Pipes whose mask changed since [`Wires::take_changed`] last ran, each once.
    changed: Vec<Pos>,
}

enum Job {
    Walk(Walk),
    Power(Power),
    Index(Index),
    /// After a walk: the new masks against the old, the new pipes (`fresh`) then the old ones
    /// (`Wires::keys`) one pipe at a time.
    Compare { index: Index, fresh: Vec<Pos>, at: usize, old: bool },
    /// After a power change: the flipped systems' corners set or cleared in place.
    Flips { flips: Vec<(usize, bool)>, at: usize, part: usize },
}

impl Wires {
    pub fn new() -> Self {
        Self::default()
    }

    /// A wire was laid or taken off, a pipe's part or join changed, a pipe came or went, or an
    /// emitter was asked for where no system holds the side: every system is walked again.
    pub fn topology_changed(&mut self) {
        self.topology = true;
    }

    /// What feeds the wire of `colour` from `side` of the pipe at `pos` changed
    /// (`WorldSavedDataWireSystems.markEmitterChanged`).
    pub fn power_changed(&mut self, pos: Pos, side: usize, colour: u8) {
        let held = self.by_side.get(&(pos, side)).is_some_and(|systems| systems.iter().any(|&index| self.systems[index].colour == colour));
        // An emitter no topology knows of: as BCCE, walk again.
        self.topology |= !held;
        for &index in self.by_side.get(&(pos, side)).into_iter().flatten() {
            if !self.flagged.contains(&index) {
                self.flagged.push(index);
            }
        }
    }

    /// Does up to `budget` elements of the job in hand, starting one there is. `seeds` are the
    /// pipes that hold a wire.
    pub fn step(&mut self, world: &dyn WireWorld, seeds: &[Pos], budget: usize) {
        if self.job.is_none() {
            if self.topology {
                self.topology = false;
                self.flagged.clear();
                self.job = Some(Job::Walk(Walk::new(seeds)));
            } else if !self.flagged.is_empty() {
                let mut list = std::mem::take(&mut self.flagged);
                list.sort_unstable();
                list.dedup();
                self.job = Some(Job::Power(Power { fresh: None, list, at: 0, pipe: 0, side: 0, fed: false, flips: Vec::new() }));
            } else {
                return;
            }
        }
        let budget = budget.max(1);
        let job = self.job.take().expect("a job is in hand");
        match job {
            Job::Walk(mut walk) => {
                self.job = Some(match walk.step(world, budget) {
                    Some(built) => Job::Power(Power::new(Some(built))),
                    None => Job::Walk(walk),
                });
            }
            Job::Power(mut power) => {
                if power.step(&mut self.systems, world, budget) {
                    self.job = Some(match power.fresh.take() {
                        Some(fresh) => Job::Index(Index::new(fresh)),
                        None => Job::Flips { flips: power.flips, at: 0, part: 0 },
                    });
                } else {
                    self.job = Some(Job::Power(power));
                }
            }
            Job::Index(mut index) => {
                if index.step(budget) {
                    let fresh = std::mem::take(&mut index.keys);
                    self.job = Some(Job::Compare { index, fresh, at: 0, old: false });
                } else {
                    self.job = Some(Job::Index(index));
                }
            }
            Job::Compare { index, fresh, mut at, mut old } => {
                let mut units = 0;
                if !old {
                    while let Some(&pos) = fresh.get(at) {
                        if units >= budget {
                            break;
                        }
                        units += 1;
                        at += 1;
                        let now = index.masks.get(&pos).copied().unwrap_or(0);
                        if self.masks.get(&pos).copied().unwrap_or(0) != now && !self.changed.contains(&pos) {
                            self.changed.push(pos);
                        }
                    }
                    if units < budget {
                        (old, at) = (true, 0);
                    }
                }
                if old {
                    while let Some(&pos) = self.keys.get(at) {
                        if units >= budget {
                            break;
                        }
                        units += 1;
                        at += 1;
                        // A pipe whose wire is gone: its mask is nothing now.
                        if !index.masks.contains_key(&pos) && !self.changed.contains(&pos) {
                            self.changed.push(pos);
                        }
                    }
                    if units < budget {
                        // The walk is whole: its systems take the old ones' place.
                        self.systems = index.systems;
                        self.by_node = index.by_node;
                        self.by_side = index.by_side;
                        self.masks = index.masks;
                        self.keys = fresh;
                        return;
                    }
                }
                self.job = Some(Job::Compare { index, fresh, at, old });
            }
            Job::Flips { flips, mut at, mut part } => {
                let mut units = 0;
                while let Some(&(index, on)) = flips.get(at) {
                    if units >= budget {
                        break;
                    }
                    let Some(&node) = self.systems[index].parts.get(part) else {
                        at += 1;
                        part = 0;
                        continue;
                    };
                    units += 1;
                    part += 1;
                    let mask = self.masks.entry(node.0).or_insert(0);
                    *mask = if on { *mask | 1 << node.1 } else { *mask & !(1 << node.1) };
                    if !self.changed.contains(&node.0) {
                        self.changed.push(node.0);
                    }
                }
                if units < budget {
                    self.job = None;
                } else {
                    self.job = Some(Job::Flips { flips, at, part });
                }
            }
        }
    }

    /// Nothing is in hand: every change has been walked and the pipes told.
    pub fn idle(&self) -> bool {
        self.job.is_none() && !self.topology && self.flagged.is_empty()
    }

    /// Whether a change is still to be walked.
    pub fn pending(&self) -> bool {
        self.topology || self.job.is_some() || !self.flagged.is_empty()
    }

    /// Whether the next [`Wires::step`] begins a job: the seeds are wanted then, and only then.
    pub fn starting(&self) -> bool {
        self.job.is_none() && (self.topology || !self.flagged.is_empty())
    }

    /// `WireManager.isPowered`: some wire of this one's system is fed.
    pub fn powered(&self, node: Node) -> bool {
        self.by_node.get(&node).is_some_and(|&index| self.systems[index].powered)
    }

    /// `WireManager.isAnyPowered`: a wire of `colour` on the pipe holding `parts` is powered.
    pub fn powered_any(&self, pos: Pos, colour: u8, parts: &Parts) -> bool {
        (0..8).any(|part| parts.wires[part] == colour && self.powered((pos, part)))
    }

    /// The system a wire belongs to.
    pub fn system(&self, node: Node) -> Option<&System> {
        self.by_node.get(&node).map(|&index| &self.systems[index])
    }

    /// The pipes whose powered mask changed since the last call, each once.
    pub fn take_changed(&mut self) -> Vec<Pos> {
        std::mem::take(&mut self.changed)
    }

    /// The systems, for a test to read.
    pub fn systems(&self) -> &[System] {
        &self.systems
    }

    /// The powered mask of the pipe at `pos`.
    pub fn mask(&self, pos: Pos) -> u8 {
        self.masks.get(&pos).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;

    use super::*;

    const RED: u8 = 14;
    const BLUE: u8 = 19;
    const A: Pos = [0, 0, 0];
    const B: Pos = [1, 0, 0];
    const C: Pos = [2, 0, 0];

    fn corner(x: bool, y: bool, z: bool) -> usize {
        (x as usize) << 2 | (y as usize) << 1 | z as usize
    }

    #[derive(Default)]
    struct Grid {
        pipes: HashMap<Pos, Parts>,
        emitters: Vec<(Pos, usize, u8)>,
    }

    impl Grid {
        fn at(&mut self, pos: Pos) -> &mut Parts {
            self.pipes.entry(pos).or_default()
        }

        fn link(&mut self, pos: Pos, side: usize) {
            self.at(pos).joined |= 1 << side;
            self.at(offset(pos, side)).joined |= 1 << (side ^ 1);
        }

        /// A red wire along the upper north edge of three pipes in a row, from `west` eastwards.
        fn red_row(&mut self) {
            for pos in [A, B, C] {
                self.at(pos).wires[corner(false, true, false)] = RED;
                self.at(pos).wires[corner(true, true, false)] = RED;
            }
            self.link(A, 5);
            self.link(B, 5);
        }

        fn run(&self, wires: &mut Wires) {
            let seeds: Vec<Pos> = self.pipes.iter().map(|(pos, parts)| (*pos, parts)).filter(|(_, parts)| parts.wires != [0; 8]).map(|(pos, _)| pos).collect();
            let mut steps = 0;
            while !wires.idle() {
                wires.step(self, &seeds, STEP);
                steps += 1;
                assert!(steps < 1000, "the job never ends");
            }
        }
    }

    impl WireWorld for Grid {
        fn parts(&self, pos: Pos) -> Option<Parts> {
            self.pipes.get(&pos).copied()
        }

        fn emits(&self, pos: Pos, side: usize, colour: u8) -> bool {
            self.emitters.contains(&(pos, side, colour))
        }
    }

    #[test]
    fn a_wire_runs_along_every_edge_of_its_pipe_and_power_reaches_it_all() {
        let mut grid = Grid::default();
        for part in 0..8 {
            grid.at(A).wires[part] = RED;
        }
        grid.emitters.push((A, 0, RED));
        let mut wires = Wires::new();
        wires.topology_changed();
        grid.run(&mut wires);
        assert_eq!(wires.systems().len(), 1, "each corner joins its three neighbours");
        assert!(wires.systems()[0].powered);
        assert_eq!(wires.mask(A), 0xff);
        assert_eq!(wires.take_changed(), vec![A]);
        assert!(wires.take_changed().is_empty(), "told once");
    }

    #[test]
    fn colours_stay_apart_and_corners_touching_at_a_corner_are_not_joined() {
        let mut grid = Grid::default();
        grid.at(A).wires[corner(false, false, false)] = RED;
        grid.at(A).wires[corner(true, false, false)] = BLUE;
        grid.at(A).wires[corner(true, true, false)] = RED;
        grid.emitters.push((A, 2, RED));
        let mut wires = Wires::new();
        wires.topology_changed();
        grid.run(&mut wires);
        assert_eq!(wires.systems().len(), 3);
        assert!(wires.powered((A, corner(false, false, false))));
        // c6 is no neighbour of c0 (two axes apart), but its system runs through the same pipe,
        // and an emitter feeds every system its pipe has a wire of its colour in.
        assert!(wires.powered((A, corner(true, true, false))), "fed through the shared pipe");
        assert!(!wires.powered((A, corner(true, false, false))));
        assert!(wires.powered_any(A, RED, &grid.parts(A).unwrap()));
        assert!(!wires.powered_any(A, BLUE, &grid.parts(A).unwrap()));
    }

    #[test]
    fn wires_cross_only_a_joined_unblocked_side() {
        let mut bare = Grid::default();
        bare.red_row();
        for pos in [A, B, C] {
            bare.at(pos).joined = 0;
        }
        let mut wires = Wires::new();
        wires.topology_changed();
        bare.run(&mut wires);
        assert_eq!(wires.systems().len(), 3, "three pipes of two corners each");

        let mut joined = Grid::default();
        joined.red_row();
        let mut wires = Wires::new();
        wires.topology_changed();
        joined.run(&mut wires);
        assert_eq!(wires.systems().len(), 1, "three pipes in a row");
        assert_eq!(wires.systems()[0].parts.len(), 6);

        let mut blocked = Grid::default();
        blocked.red_row();
        blocked.at(B).plugs |= 1 << 4;
        blocked.at(B).blocking |= 1 << 4; // a power adaptor blocks B's west face
        let mut wires = Wires::new();
        wires.topology_changed();
        blocked.run(&mut wires);
        assert_eq!(wires.systems().len(), 2);
        assert!(wires.systems().iter().any(|system| system.pipes == vec![A]));
        assert!(wires.systems().iter().any(|system| system.pipes == vec![B, C]));

        let mut lensed = Grid::default();
        lensed.red_row();
        lensed.at(B).plugs |= 1 << 4; // a lens does not block
        let mut wires = Wires::new();
        wires.topology_changed();
        lensed.run(&mut wires);
        assert_eq!(wires.systems().len(), 1);
    }

    struct Structure<'a> {
        grid: &'a Grid,
        colour: fn(Pos) -> Option<u8>,
    }

    impl WireWorld for Structure<'_> {
        fn parts(&self, pos: Pos) -> Option<Parts> {
            self.grid.parts(pos)
        }

        fn structure(&self, _: Pos) -> bool {
            true
        }

        fn colour(&self, pos: Pos) -> Option<u8> {
            (self.colour)(pos)
        }

        fn emits(&self, pos: Pos, side: usize, colour: u8) -> bool {
            self.grid.emits(pos, side, colour)
        }
    }

    #[test]
    fn structure_pipes_of_one_colour_cross_an_unjoined_side() {
        let mut grid = Grid::default();
        for pos in [A, B, C] {
            grid.at(pos).wires = [RED; 8];
        }
        let seeds = vec![A, B, C];
        let systems_of = |colour: fn(Pos) -> Option<u8>| {
            let world = Structure { grid: &grid, colour };
            let mut wires = Wires::new();
            wires.topology_changed();
            while !wires.idle() {
                wires.step(&world, &seeds, STEP);
            }
            wires.systems().len()
        };
        assert_eq!(systems_of(|_| None), 1, "no pipe is painted: all cross");
        assert_eq!(systems_of(|pos| (pos == B).then_some(1)), 1, "a pipe painted beside unpainted ones crosses: BCCE's rule");
        assert_eq!(systems_of(|pos| Some(pos[0] as u8 + 1)), 3, "three pipes of three colours");
        assert_eq!(systems_of(|pos| (pos != A).then_some(2)), 1, "A unpainted beside painted ones crosses: BCCE's rule");
        assert_eq!(systems_of(|pos| Some(if pos == A { 1 } else { 2 })), 2, "B and C of one colour, A of another");
    }

    #[test]
    fn an_emitter_turning_on_and_off_flips_only_its_system_without_a_new_walk() {
        let mut grid = Grid::default();
        grid.red_row();
        // Blue takes the lower south edge: the east corner of a pipe meets the west corner of
        // the next, so the pipe between has both.
        grid.at(A).wires[corner(true, false, true)] = BLUE;
        grid.at(B).wires[corner(false, false, true)] = BLUE;
        grid.at(B).wires[corner(true, false, true)] = BLUE;
        grid.at(C).wires[corner(false, false, true)] = BLUE;
        let mut wires = Wires::new();
        wires.topology_changed();
        grid.run(&mut wires);
        assert_eq!(wires.systems().len(), 2);

        grid.emitters.push((A, 1, RED));
        wires.power_changed(A, 1, RED);
        grid.run(&mut wires);
        assert!(wires.powered((C, corner(true, true, false))), "red is lit end to end");
        assert!(!wires.powered((C, corner(false, false, true))), "blue is another system");
        let mut changed = wires.take_changed();
        changed.sort_unstable();
        assert_eq!(changed, vec![A, B, C]);
        assert_eq!(wires.systems().len(), 2, "no wire was touched: nothing was walked again");

        grid.emitters.clear();
        wires.power_changed(A, 1, RED);
        grid.run(&mut wires);
        assert!(!wires.powered((A, corner(true, true, false))));
        assert_eq!(wires.mask(C), 0);
    }

    #[test]
    fn removing_a_wire_splits_the_system() {
        let mut grid = Grid::default();
        grid.red_row();
        grid.emitters.push((A, 2, RED));
        let mut wires = Wires::new();
        wires.topology_changed();
        grid.run(&mut wires);
        assert!(wires.powered((C, corner(true, true, false))));

        grid.at(B).wires = [0; 8];
        wires.topology_changed();
        grid.run(&mut wires);
        assert!(!wires.powered((C, corner(false, true, false))), "C lost its source");
        assert!(wires.powered((A, corner(true, true, false))), "A keeps it");
        assert_eq!(wires.systems().len(), 2);
        assert_eq!(wires.mask(B), 0);
    }

    #[test]
    fn every_step_is_bounded_however_long_the_wire_is() {
        let length = 3000usize;
        let mut grid = Grid::default();
        let mut seeds = Vec::new();
        for index in 0..length {
            let pos = [index as i32, 0, 0];
            seeds.push(pos);
            // A corner meets the one mirrored in the face beyond, so a wire along the row
            // has both corners on every pipe.
            grid.at(pos).wires[corner(false, true, true)] = RED;
            grid.at(pos).wires[corner(true, true, true)] = RED;
            if index > 0 {
                grid.link([index as i32 - 1, 0, 0], 5);
            }
        }
        grid.emitters.push(([0, 0, 0], 0, RED));
        let mut wires = Wires::new();
        wires.topology_changed();
        // Every phase reads the wire and writes a mask: count what reaches a pipe.
        let (budget, mut steps, touched) = (64, 0, Cell::new(0));
        while !wires.idle() {
            wires.step(&Counting { grid: &grid, touched: &touched }, &seeds, budget);
            steps += 1;
            assert!(steps < 10_000, "the job never ends");
        }
        assert_eq!(wires.systems().len(), 1);
        assert_eq!(wires.systems()[0].parts.len(), 2 * length);
        assert_eq!(wires.mask([length as i32 - 1, 0, 0]), 1 << corner(false, true, true) | 1 << corner(true, true, true), "powered end to end");
        // Each of the length pipes is a seed, a wire, a pipe to index, a new and an old... the
        // job cannot take fewer steps than its smallest phase has elements.
        assert!(steps >= length.div_ceil(budget), "{steps} steps for {length} wires at {budget} a step");
        assert!(touched.get() >= length);
    }

    struct Counting<'a> {
        grid: &'a Grid,
        touched: &'a Cell<usize>,
    }

    impl WireWorld for Counting<'_> {
        fn parts(&self, pos: Pos) -> Option<Parts> {
            self.touched.set(self.touched.get() + 1);
            self.grid.parts(pos)
        }

        fn emits(&self, pos: Pos, side: usize, colour: u8) -> bool {
            self.touched.set(self.touched.get() + 1);
            self.grid.emits(pos, side, colour)
        }
    }
}
