//! 只记录可重建的搜索图。父链用于实际抽取前逐点复查。
use std::collections::{BTreeMap, BTreeSet, VecDeque};
pub type P = [i32; 3];
pub const WATER: &str = "minecraft:water";
pub type Fluid = &'static str;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Solid,
    Air,
    Soft,
    Tube,
    Flow(Fluid),
    Source(Fluid),
    Missing,
}
impl Cell {
    pub fn fluid(self) -> Option<Fluid> {
        match self {
            Self::Flow(f) | Self::Source(f) => Some(f),
            _ => None,
        }
    }
    pub fn pass(self) -> bool {
        !matches!(self, Self::Solid | Self::Missing)
    }
}
const DIR: [P; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
pub fn near(p: P, i: usize) -> P {
    std::array::from_fn(|a| p[a] + DIR[i][a])
}
pub fn inside(a: P, b: P) -> bool {
    (0..3).map(|i| (a[i] - b[i]).pow(2)).sum::<i32>() <= 64 * 64
}
pub fn renewable(p: P, read: &impl Fn(P) -> Cell) -> bool {
    (2..6)
        .filter(|&i| read(near(p, i)) == Cell::Source(WATER))
        .take(2)
        .count()
        == 2
        && matches!(
            read(near(p, 0)),
            Cell::Solid | Cell::Flow(WATER) | Cell::Source(WATER)
        )
}
#[derive(Clone, Copy)]
struct Seed {
    shaft: P,
    pos: P,
    f: Fluid,
    source: bool,
}
#[derive(Default)]
pub struct Graph {
    seeds: VecDeque<Seed>,
    front: VecDeque<P>,
    seen: BTreeSet<P>,
    parents: BTreeMap<P, P>,
    pub sources: Vec<P>,
    pub shaft: P,
    pub fluid: Fluid,
    pub infinite: bool,
    probe: Option<P>,
    pub ready: bool,
}
impl Graph {
    pub fn begin(&mut self, at: P, previous: Fluid) {
        *self = Self {
            probe: Some(near(at, 0)),
            fluid: previous,
            ..Self::default()
        };
    }
    fn collect(&mut self, shaft: P, pos: P, c: Cell) {
        let Some(f) = c.fluid() else { return };
        let seed = Seed {
            shaft,
            pos,
            f,
            source: c == Cell::Source(f),
        };
        if let Some(old) = self.seeds.iter_mut().find(|s| s.f == f) {
            if !old.source && seed.source {
                *old = seed
            }
        } else {
            self.seeds.push_back(seed)
        }
    }
    pub fn advance(&mut self, bottom: i32, read: &impl Fn(P) -> Cell, gas: impl Fn(Fluid) -> bool) {
        for _ in 0..32 {
            let Some(p) = self.probe else { break };
            if p[1] < bottom || !read(p).pass() {
                self.probe = None;
                self.seeds.make_contiguous().sort_by_key(|s| {
                    (
                        if s.f == WATER {
                            2
                        } else if self.fluid == s.f {
                            0
                        } else {
                            1
                        },
                        !s.source,
                        -s.shaft[1],
                    )
                });
                break;
            }
            self.collect(p, p, read(p));
            for i in 2..6 {
                let q = near(p, i);
                self.collect(p, q, read(q));
            }
            self.probe = Some(near(p, 0));
        }
        if self.probe.is_some() {
            return;
        }
        if self.front.is_empty() {
            loop {
                let Some(s) = self.seeds.pop_front() else {
                    self.ready = true;
                    self.fluid = "";
                    return;
                };
                let c = read(s.pos);
                if c.fluid() != Some(s.f) {
                    continue;
                }
                self.fluid = s.f;
                self.shaft = s.shaft;
                self.seen.insert(s.pos);
                self.front.push_back(s.pos);
                if c == Cell::Source(s.f) {
                    self.sources.push(s.pos)
                }
                break;
            }
        }
        let up = usize::from(!gas(self.fluid));
        for _ in 0..512 {
            let Some(p) = self.front.pop_front() else {
                break;
            };
            if self.fluid == WATER && renewable(p, read) {
                self.infinite = true;
                break;
            }
            for i in [up, 2, 3, 4, 5] {
                let q = near(p, i);
                if !inside(self.shaft, q) || !self.seen.insert(q) {
                    continue;
                }
                let c = read(q);
                if c.fluid() != Some(self.fluid) {
                    continue;
                }
                self.parents.insert(q, p);
                if c == Cell::Source(self.fluid) {
                    self.sources.push(q)
                }
                self.front.push_back(q);
            }
        }
        if self.front.is_empty() || self.infinite {
            self.seen.clear();
            self.front.clear();
            if !self.infinite && self.sources.is_empty() {
                self.parents.clear();
                return;
            }
            self.ready = true;
            self.seeds.clear();
        }
    }
    pub fn connected(&self, mut p: P, read: &impl Fn(P) -> Cell) -> bool {
        loop {
            if read(p).fluid() != Some(self.fluid) {
                return false;
            }
            let Some(&parent) = self.parents.get(&p) else {
                return true;
            };
            p = parent
        }
    }
}
#[derive(Clone, Default, PartialEq, Debug)]
pub struct State {
    pub closed: u8,
    pub energy: i64,
    pub progress: i64,
    pub len: i32,
    pub paid: i64,
    pub received: i64,
    pub operations: i64,
    pub target: Option<P>,
}
impl State {
    pub fn receive(&mut self, capacity: i64, n: i64) -> i64 {
        let got = n.clamp(0, (capacity - self.energy).max(0));
        self.energy += got;
        self.received = self.received.saturating_add(got);
        got
    }
    pub fn work(&mut self, n: i64) -> bool {
        let spend = (n - self.progress).clamp(0, self.energy);
        self.energy -= spend;
        self.progress += spend;
        self.progress >= n
    }
    pub fn finish(&mut self) {
        self.paid = self.paid.saturating_add(self.progress);
        self.progress = 0;
        self.operations = self.operations.saturating_add(1)
    }
    pub fn pack(&self) -> Vec<i64> {
        let mut v = vec![
            self.energy,
            self.progress,
            self.len as i64,
            self.paid,
            self.received,
            self.operations,
            self.closed as i64,
        ];
        if let Some(p) = self.target {
            v.extend(p.map(i64::from))
        }
        v
    }
    pub fn unpack(v: &[i64]) -> Self {
        let &[e, p, l, paid, received, operations, closed, ref tail @ ..] = v else {
            return Self::default();
        };
        Self {
            closed: closed as u8 & 61,
            energy: e.clamp(0, 500_000_000),
            progress: p.max(0),
            len: l.clamp(0, 4096) as i32,
            paid,
            received,
            operations,
            target: match tail {
                [x, y, z] => Some([*x as i32, *y as i32, *z as i32]),
                _ => None,
            },
        }
    }
}
pub fn ease(now: f32, wanted: f32) -> f32 {
    if (now - wanted).abs() <= 0.01 {
        wanted
    } else {
        now + (wanted - now) / 7.
    }
}

/// 井管不进入目标格。换长度只增减两个区间的差集，不重复破坏已有管段。
pub fn tubes(old: i32, len: i32) -> (std::ops::Range<i32>, std::ops::Range<i32>) {
    (len.max(1)..old, old.max(1)..len)
}
/// 本次只处理独立源，实际世界写入成功后才能记一桶。
pub fn replacement(c: Cell, found_renewable: bool, still_renewable: bool) -> Option<Cell> {
    match c {
        Cell::Source(WATER) if found_renewable && still_renewable => Some(c),
        Cell::Source(_) => Some(Cell::Air),
        _ => None,
    }
}
