//! 闸门广搜使用正序消费，已经填好的同种液体才能作为后续填充路径。
use super::logic::{Cell, Fluid, P, inside, near};
use std::collections::{BTreeMap, VecDeque};
pub const OPEN: u8 = 0b111101;
pub fn toggle(closed: u8, i: usize) -> u8 {
    if i < 6 && i != 1 {
        closed ^ (1 << i)
    } else {
        closed
    }
}
#[derive(Default)]
pub struct Fill {
    front: VecDeque<P>,
    parent: BTreeMap<P, P>,
    queue: VecDeque<P>,
    searched: usize,
    fluid: Fluid,
    delay: usize,
    tick: u32,
    closed: u8,
}
impl Fill {
    pub fn build(&mut self, at: P, f: Fluid, closed: u8) {
        self.front.clear();
        self.queue.clear();
        self.parent.clear();
        self.searched = 0;
        self.fluid = f;
        self.closed = closed;
        if f.is_empty() {
            return;
        }
        self.parent.insert(at, at);
        for i in [0, 2, 3, 4, 5] {
            if closed & (1 << i) == 0 {
                let q = near(at, i);
                self.front.push_back(q);
                self.parent.insert(q, at);
            }
        }
    }
    fn scan(&mut self, at: P, gas: bool, read: &impl Fn(P) -> Cell) {
        if self.front.is_empty() {
            return;
        }
        for _ in 0..1024 {
            if self.searched >= 65536 || self.queue.len() >= 4096 {
                self.front.clear();
                break;
            }
            let Some(p) = self.front.pop_front() else {
                break;
            };
            self.searched += 1;
            let c = read(p);
            if c != Cell::Air && c.fluid() != Some(self.fluid) {
                continue;
            }
            if c != Cell::Source(self.fluid) {
                self.queue.push_back(p)
            }
            for i in [usize::from(gas), 2, 3, 4, 5] {
                let q = near(p, i);
                if !inside(at, q) || self.parent.contains_key(&q) {
                    continue;
                }
                self.parent.insert(q, p);
                self.front.push_back(q);
            }
        }
        if self.front.is_empty() && self.queue.is_empty() {
            self.tick = 0;
        }
    }
    fn route(&self, at: P, mut p: P, read: &impl Fn(P) -> Cell) -> bool {
        while let Some(&v) = self.parent.get(&p) {
            if v == at {
                return true;
            }
            if read(v).fluid() != Some(self.fluid) {
                return false;
            }
            p = v;
        }
        false
    }
    pub fn next(
        &mut self,
        at: P,
        f: Fluid,
        closed: u8,
        gas: bool,
        read: &impl Fn(P) -> Cell,
    ) -> Option<P> {
        if self.closed != closed {
            self.reset();
            self.build(at, f, closed);
        }
        if !self.fluid.is_empty() && f != self.fluid {
            self.build(at, f, closed);
        }
        self.tick += 1;
        self.scan(at, gas, read);
        if self.tick % 16 == 0
            && let Some(p) = self.queue.pop_front()
        {
            let c = read(p);
            if self.route(at, p, read) && (c == Cell::Air || c == Cell::Flow(f)) {
                return Some(p);
            }
            self.build(at, f, closed);
        }
        if self.queue.is_empty()
            && self.front.is_empty()
            && self.tick >= [16, 32, 64, 128, 256][self.delay]
        {
            self.tick = 0;
            self.delay = (self.delay + 1).min(4);
            self.build(at, f, closed);
        }
        None
    }
    pub fn reset(&mut self) {
        self.tick = 0;
        self.delay = 0;
    }
}
