//! 以尝试次数而非墙钟时间分配扫描。一次分配只做一次，重复领取不扩大份额。
use std::collections::BTreeMap;
pub const LEVEL_CAP: usize = 2048;
pub const PANEL_CAP: usize = 384;
#[derive(Clone, Copy, Default)]
pub struct Demand {
    pub requested: usize,
    pub deficit: usize,
    pub waiting: usize,
    pub dirty: bool,
    pub focused: bool,
    pub categories: usize,
}
impl Demand {
    fn weight(self) -> usize {
        2 + (self
            .waiting
            .saturating_mul(2)
            .saturating_add(self.deficit / 2))
        .min(8)
            + 3 * usize::from(self.dirty)
            + usize::from(self.focused)
            + usize::from(self.categories > 1)
    }
}
#[derive(Default)]
pub struct Budget {
    tick: Option<i64>,
    participants: BTreeMap<u32, (Demand, i64)>,
    credits: BTreeMap<u32, usize>,
}
impl Budget {
    pub fn remove(&mut self, id: u32) {
        self.participants.remove(&id);
        self.credits.remove(&id);
    }
    pub fn publish(&mut self, now: i64, id: u32, demand: Demand) {
        if demand.requested == 0 {
            self.remove(id);
            return;
        }
        self.participants.insert(id, (demand, now));
    }
    pub fn acquire(&mut self, now: i64, id: u32, want: usize) -> usize {
        if self.tick != Some(now) {
            self.tick = Some(now);
            self.credits.clear();
            self.participants
                .retain(|_, (_, t)| *t >= now.saturating_sub(1) && *t <= now);
            let count = self.participants.len();
            if count == 0 {
                return 0;
            }
            let start = now.rem_euclid(count as i64) as usize;
            if count > LEVEL_CAP {
                let skip = (start * LEVEL_CAP) % count;
                for &id in self.participants.keys().cycle().skip(skip).take(LEVEL_CAP) {
                    self.credits.insert(id, 1);
                }
            } else {
                let mut left = LEVEL_CAP;
                let mut active = Vec::new();
                for (&id, (d, _)) in &self.participants {
                    let cap = d.requested.min(PANEL_CAP);
                    let grant = cap.min(32).min(LEVEL_CAP / count);
                    left -= grant;
                    self.credits.insert(id, grant);
                    if grant < cap {
                        active.push((id, cap, d.weight()))
                    }
                }
                while left > 0 && !active.is_empty() {
                    let weights: usize = active.iter().map(|t| t.2).sum();
                    let round = left;
                    active.retain(|&(id, cap, w)| {
                        let grant = self.credits.entry(id).or_default();
                        let n = (round * w / weights).min(cap - *grant);
                        *grant += n;
                        left -= n;
                        *grant < cap
                    });
                    if left == round {
                        active.sort_by_key(|&(id, _, w)| {
                            (std::cmp::Reverse(w), (id as usize + start) % count)
                        });
                        for &(id, _, _) in active.iter().take(left) {
                            *self.credits.entry(id).or_default() += 1;
                            left -= 1;
                        }
                    }
                }
            }
        }
        let Some(credit) = self.credits.get_mut(&id) else {
            return 0;
        };
        let n = want.min(*credit);
        *credit -= n;
        n
    }
}

/// 一个面板的执行队列。已领取工作的机器人保留名额到返站，空闲名额轮转扫描。
#[derive(Default)]
pub struct Queue {
    active: Vec<u32>,
    cursor: usize,
}
impl Queue {
    pub fn schedule(&mut self, loaded: &[(u32, bool)], limit: usize) -> &[u32] {
        let cap = limit.clamp(1, 8);
        self.active
            .retain(|id| loaded.iter().any(|&(other, busy)| other == *id && busy));
        self.active.truncate(cap);
        for &(id, busy) in loaded {
            if busy && self.active.len() < cap && !self.active.contains(&id) {
                self.active.push(id)
            }
        }
        for _ in 0..loaded.len() {
            if self.active.len() >= cap {
                break;
            }
            let id = loaded[self.cursor % loaded.len()].0;
            self.cursor = (self.cursor + 1) % loaded.len();
            if !self.active.contains(&id) {
                self.active.push(id)
            }
        }
        &self.active
    }
}

/// 维度内共享当前刻的可通行性。路线保留在各 Worker 中，每到一个航点复核下一格。
#[derive(Default)]
pub struct Navigation {
    tick: Option<i64>,
    cells: BTreeMap<super::Pos, bool>,
    remaining: usize,
}
impl Navigation {
    pub fn begin(&mut self, now: i64) {
        if self.tick != Some(now) {
            self.tick = Some(now);
            self.cells.clear();
            self.remaining = 64;
        }
    }
    pub fn grant(&mut self) -> usize {
        let n = self.remaining.min(8);
        self.remaining -= n;
        n
    }
    pub fn changed(&mut self, p: super::Pos) {
        self.cells.remove(&p);
    }
    pub fn open(&mut self, p: super::Pos, read: impl FnOnce() -> bool) -> bool {
        *self.cells.entry(p).or_insert_with(read)
    }
}
