//! 与宿主无关的板调度。只有 Job 进存档，搜索前沿在重新加载后重建。
pub mod request;
pub mod scheduler;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque},
};
pub type Pos = [i32; 3];
pub trait World {
    fn work_cell(&self, _pos: Pos) -> bool {
        true
    }
    fn candidates(&self, _lo: Pos, _hi: Pos) -> Option<Vec<Pos>> {
        None
    }
    fn repeated_action(&self) -> bool {
        false
    }
    fn path_budget(&self) -> usize {
        8
    }
    fn scan_limit(&self) -> usize {
        24
    }
    fn open(&self, p: Pos) -> bool;
    fn candidate(&self, p: Pos) -> Option<u16>;
}
pub fn distance(a: Pos, b: Pos) -> i64 {
    (0..3).map(|i| i64::from(a[i].abs_diff(b[i]))).sum()
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Job {
    pub work: Option<Pos>,
    pub returning: bool,
    pub progress: u16,
    pub area: Option<[Pos; 2]>,
}
impl Job {
    pub fn contains(&self, home: Pos, p: Pos) -> bool {
        self.area.map_or_else(
            || (0..3).all(|i| home[i].abs_diff(p[i]) <= 8),
            |[lo, hi]| (0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i])),
        )
    }
    pub fn abort(&mut self) {
        self.work = None;
        self.progress = 0;
        self.returning = true
    }
}
pub struct Path {
    start: Pos,
    goal: Pos,
    reach: i64,
    limit: i64,
    serial: u32,
    open: BinaryHeap<Reverse<(i64, u32, Pos)>>,
    parent: BTreeMap<Pos, (i64, Pos)>,
    closed: BTreeSet<Pos>,
}
pub enum Step {
    Pending,
    Found(VecDeque<Pos>),
    Failed,
}
impl Path {
    pub fn new(start: Pos, goal: Pos, adjacent: bool, radius: i64) -> Self {
        Self {
            start,
            goal,
            reach: i64::from(adjacent),
            limit: radius.clamp(1, 1024),
            serial: 0,
            open: BinaryHeap::from([Reverse((distance(start, goal), 0, start))]),
            parent: BTreeMap::from([(start, (0, start))]),
            closed: BTreeSet::new(),
        }
    }
    pub fn visited(&self) -> usize {
        self.closed.len()
    }
    pub fn advance(&mut self, w: &impl World, budget: usize) -> Step {
        for _ in 0..budget.min(1024) {
            if self.visited() >= (self.limit as usize * 8).clamp(512, 8192) {
                return Step::Failed;
            }
            let Some(Reverse((_, _, mut p))) = self.open.pop() else {
                return Step::Failed;
            };
            if !self.closed.insert(p) {
                continue;
            }
            if distance(p, self.goal) <= self.reach {
                let mut path = VecDeque::new();
                while p != self.start {
                    path.push_front(p);
                    p = self.parent[&p].1;
                }
                return Step::Found(path);
            }
            let cost = self.parent[&p].0 + 1;
            for i in 0..3 {
                for dir in [-1, 1] {
                    let mut n = p;
                    n[i] = n[i].saturating_add(dir);
                    if self.parent.get(&n).is_some_and(|(g, _)| *g <= cost)
                        || (0..3)
                            .map(|k| (i64::from(n[k]) - i64::from(self.start[k])).pow(2))
                            .sum::<i64>()
                            > self.limit * self.limit
                        || !w.open(n)
                    {
                        continue;
                    }
                    self.serial += 1;
                    self.parent.insert(n, (cost, p));
                    self.open
                        .push(Reverse((cost + distance(n, self.goal), self.serial, n)));
                }
            }
        }
        Step::Pending
    }
}
#[derive(Default)]
pub struct Worker {
    cursor: usize,
    // 仅记录扫描时实际遇到过的占用格。租约撤销后按原配额重新验证。
    blocked: Option<(Pos, usize)>,
    search: Option<Path>,
    path: VecDeque<Pos>,
    goal: Option<(Pos, bool)>,
    pub cooldown: u16,
    pub failures: u32,
    pub last_visited: usize,
    rejected: BTreeSet<Pos>,
}
#[derive(Default)]
pub struct Leases(BTreeMap<Pos, u32>);
impl Leases {
    pub fn owns(&self, id: u32, p: Pos) -> bool {
        self.0.get(&p) == Some(&id)
    }

    pub fn release(&mut self, id: u32) {
        self.0.retain(|_, owner| *owner != id)
    }
    pub fn acquire(&mut self, id: u32, p: Pos) -> bool {
        *self.0.entry(p).or_insert(id) == id
    }
}
#[derive(Debug, PartialEq)]
pub enum Action {
    Wait,
    Move(Pos),
    Harvest(Pos),
    Dock,
    Stop,
}
pub struct Input {
    pub id: u32,
    pub home: Pos,
    pub at: Pos,
    pub energy: i64,
    pub return_threshold: i64,
    pub flying: bool,
    pub docked: bool,
}
impl Worker {
    pub fn ready(&self, leases: &Leases) -> bool {
        self.cooldown == 0
            || self
                .blocked
                .is_some_and(|(p, _)| !leases.0.contains_key(&p))
    }
    pub fn reset_path(&mut self) {
        self.path.clear();
        self.search = None;
        self.goal = None
    }
    pub fn tick(
        &mut self,
        w: &impl World,
        leases: &mut Leases,
        j: &mut Job,
        input: Input,
    ) -> Action {
        let Input {
            id,
            home,
            at,
            energy,
            return_threshold,
            flying,
            docked,
        } = input;
        if let Some((p, index)) = self.blocked
            && !leases.0.contains_key(&p)
        {
            self.blocked = None;
            self.cursor = index;
            self.cooldown = 0;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return Action::Wait;
        }
        if !j.returning
            && (energy <= return_threshold
                || j.work
                    .is_some_and(|p| !j.contains(home, p) || !w.work_cell(p) || !leases.acquire(id, p)))
        {
            leases.release(id);
            self.reset_path();
            if docked {
                j.work = None;
                self.cooldown = 20;
                return Action::Wait;
            }
            j.abort();
            return Action::Stop;
        }
        if flying {
            return Action::Wait;
        }
        if j.work.is_none() && !j.returning {
            let [lo, hi] = j.area.unwrap_or([home.map(|x| x - 8), home.map(|x| x + 8)]);
            let size: [usize; 3] =
                std::array::from_fn(|i| (hi[i].abs_diff(lo[i]) as usize + 1).min(256));
            let count = size.iter().product::<usize>();
            if let Some(mut found) = w.candidates(lo, hi) {
                found.sort_unstable_by_key(|&p| (distance(at, p), p));
                if let Some(p) = found.into_iter().find(|&p| {
                    j.contains(home, p) && w.work_cell(p) && !self.rejected.contains(&p) && leases.acquire(id, p)
                }) {
                    j.work = Some(p);
                } else {
                    self.rejected.clear();
                    self.cooldown = 20;
                }
            } else {
                for _ in 0..w.scan_limit() {
                    // Start on the station plane, then visit the other layers cyclically.
                    let k = self.cursor % count;
                    let p = [
                        lo[0] + (k % size[0]) as i32,
                        lo[1]
                            + ((k / size[0] / size[2]
                                + home[1].clamp(lo[1], hi[1]).abs_diff(lo[1]) as usize)
                                % size[1]) as i32,
                        lo[2] + (k / size[0] % size[2]) as i32,
                    ];
                    self.cursor = k + 1;
                    if w.work_cell(p) && !self.rejected.contains(&p) && w.candidate(p).is_some() {
                        if leases.acquire(id, p) {
                            self.blocked = None;
                            j.work = Some(p);
                            break;
                        }
                        self.blocked = Some((p, k));
                    }
                    if self.cursor == count {
                        self.cursor = 0;
                        self.rejected.clear();
                        self.cooldown = 100;
                        break;
                    }
                }
            }
            if j.work.is_none() {
                return Action::Wait;
            }
        }
        let goal = j.work.unwrap_or(home);
        if distance(at, goal) <= i64::from(!j.returning) {
            self.reset_path();
            if j.returning {
                j.returning = false;
                return Action::Dock;
            }
            if let Some(duration) = w.candidate(goal) {
                j.progress = j.progress.saturating_add(1);
                if w.repeated_action() {
                    // AIRobotAttack 首次延迟从 10 开始，此后每 13 刻一次。
                    return if j.progress >= 3 && (j.progress - 3) % 13 == 0 {
                        Action::Harvest(goal)
                    } else {
                        Action::Wait
                    };
                }
                if j.progress < duration {
                    return Action::Wait;
                }
                j.abort();
                leases.release(id);
                return Action::Harvest(goal);
            }
            leases.release(id);
            j.abort();
            return Action::Wait;
        }
        if self.goal != Some((goal, j.returning)) {
            self.reset_path();
            self.goal = Some((goal, j.returning))
        }
        if self.path.is_empty() {
            let search = self
                .search
                .get_or_insert_with(|| Path::new(at, goal, !j.returning, 64));
            match search.advance(w, w.path_budget()) {
                Step::Pending => return Action::Wait,
                Step::Failed => {
                    self.last_visited = search.visited();
                    self.failures += 1;
                    self.reset_path();
                    leases.release(id);
                    if j.returning {
                        self.cooldown = 120
                    } else {
                        self.rejected.insert(goal);
                        j.work = None;
                        j.progress = 0;
                        if !docked {
                            j.returning = true
                        }
                    }
                    return Action::Wait;
                }
                Step::Found(path) => {
                    self.path = path;
                    self.search = None
                }
            }
        }
        if let Some(p) = self.path.pop_front() {
            if w.open(p) {
                return Action::Move(p);
            }
            self.reset_path();
        }
        Action::Wait
    }
}
