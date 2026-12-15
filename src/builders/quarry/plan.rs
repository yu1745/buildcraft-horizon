//! 闭区间框架与 BCCE 的蛇形 BoxIterator。宿主测试直接编译本文件。
use std::collections::{BTreeSet, VecDeque};
pub type P = [i32; 3];
pub const MJ: i64 = 1_000_000;
pub const CAP: i64 = 24000 * MJ;
pub const MAX: i64 = 512 * MJ;
pub const CLEAN: i32 = 0;
pub const FRAME: i32 = 1;
pub const MINE: i32 = 2;
pub const DONE: i32 = 3;
pub const BREAK: i32 = 1;
pub const ADD: i32 = 2;
pub const MOVE: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub lo: P,
    pub hi: P,
    pub floor: i32,
}
impl Site {
    pub fn default_at(at: P, dir: P) -> Self {
        let center = [at[0] + 6 * dir[0], at[1], at[2] + 6 * dir[2]];
        Self {
            lo: [center[0] - 5, at[1], center[2] - 5],
            hi: [center[0] + 5, at[1] + 4, center[2] + 5],
            floor: -64,
        }
    }
    pub fn edge(self, p: P) -> bool {
        (0..3).all(|i| (self.lo[i]..=self.hi[i]).contains(&p[i]))
            && (0..3)
                .filter(|&i| p[i] == self.lo[i] || p[i] == self.hi[i])
                .count()
                >= 2
    }
    pub fn frames(self, at: P) -> Vec<P> {
        let mut queue = VecDeque::from([at]);
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        let mut rng = seed(at);
        while let Some(p) = queue.pop_front() {
            let mut dirs = [0, 1, 2, 3, 4, 5];
            for j in (1..6).rev() {
                dirs.swap(j, (next(&mut rng) as usize) % (j + 1));
            }
            for d in dirs {
                let mut n = p;
                n[d / 2] += if d % 2 == 0 { -1 } else { 1 };
                if self.edge(n) && seen.insert(n) {
                    result.push(n);
                    queue.push_back(n);
                }
            }
        }
        result
    }
    pub fn scan(self, n: i32) -> Option<P> {
        let w = self.hi[0] - self.lo[0] + 1;
        let d = self.hi[2] - self.lo[2] + 1;
        let y = self.lo[1] + n / (w * d);
        (y <= self.hi[1]).then_some([self.lo[0] + n % w, y, self.lo[2] + n / w % d])
    }
    pub fn cell(self, at: P, n: i32) -> Option<P> {
        let mut rng = seed(at);
        let a = if next(&mut rng) >> 47 != 0 { 0 } else { 2 };
        let b = 2 - a;
        let w = self.hi[a] - self.lo[a] - 1;
        let d = self.hi[b] - self.lo[b] - 1;
        let row = n / w;
        let layer = row / d;
        let mut p = [0, self.hi[1] - 1 - layer, 0];
        if p[1] < self.floor {
            return None;
        }
        for (axis, offset, flip) in [(a, n % w, row % 2), (b, row % d, layer % 2)] {
            p[axis] = if ((next(&mut rng) >> 47) as i32) ^ flip != 0 {
                self.lo[axis] + 1 + offset
            } else {
                self.hi[axis] - 1 - offset
            };
        }
        Some(p)
    }
    pub fn initial(self, at: P) -> P {
        [
            at[0].clamp(self.lo[0] + 1, self.hi[0] - 1),
            at[1].clamp(self.floor, self.hi[1] - 1),
            at[2].clamp(self.lo[2] + 1, self.hi[2] - 1),
        ]
    }
}
fn seed([x, y, z]: P) -> u64 {
    (((x as u64) << 38) | (((z as u64) & 0x3ffffff) << 12) | (y as u64 & 4095)) ^ 0x5deece66d
}
fn next(s: &mut u64) -> u64 {
    *s = s.wrapping_mul(0x5deece66d).wrapping_add(11) & ((1 << 48) - 1);
    *s
}
pub fn distance(a: P, b: P) -> f64 {
    (0..3)
        .map(|i| f64::from(a[i] - b[i]).powi(2))
        .sum::<f64>()
        .sqrt()
}
pub fn interpolate(a: P, b: P, t: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] as f64 + (b[i] - a[i]) as f64 * t.clamp(0., 1.))
}
pub fn break_cost(h: f32, eff: i32) -> i64 {
    let base = (32_000_000f32 * (h + 1.)) as i64;
    (base as f64 / (1. + 0.12 * eff.clamp(0, 5).pow(2) as f64)).ceil() as i64
}
pub fn budget(mj: i64) -> i64 {
    MAX * (mj.clamp(0, CAP / 2) + MJ / 2).min(CAP / 2) / (CAP / 2)
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Work {
    pub phase: i32,
    pub cursor: i32,
    pub drill: P,
    pub kind: i32,
    pub dest: P,
    pub power: i64,
    pub reserved: i64,
    pub refund: i64,
    pub target: i64,
    pub spent: i64,
    pub mined: i64,
}
impl Work {
    pub fn start(&mut self, kind: i32, p: P, cost: i64) {
        self.kind = kind;
        self.dest = p;
        self.target = cost;
    }
    pub fn charge(&mut self, battery: &mut i64, left: &mut i64, i: i64) -> bool {
        let n = (self.target - self.power).max(0) * (2 + i);
        let paid = (*battery).min(*left).min(n / 2);
        *battery -= paid;
        *left -= paid;
        self.reserved += paid;
        self.power += paid * 2 / (2 + i) + i64::from(n % 2 > 0 && paid > 0);
        self.power >= self.target
    }
    pub fn finish(&mut self, ok: bool) {
        if ok {
            self.spent += self.reserved
        } else {
            self.refund += self.reserved
        }
        self.kind = 0;
        self.power = 0;
        self.target = 0;
        self.reserved = 0;
    }
    pub fn encode(&self) -> Vec<i64> {
        let mut a = vec![
            self.phase as i64,
            self.cursor as i64,
            self.kind as i64,
            self.power,
            self.reserved,
            self.refund,
            self.target,
            self.spent,
            self.mined,
        ];
        a.extend(self.drill.map(i64::from));
        a.extend(self.dest.map(i64::from));
        a
    }
    pub fn decode(v: &[i64]) -> Option<Self> {
        if v.len() != 15
            || !(0..=3).contains(&v[0])
            || !(0..=2_000_000).contains(&v[1])
            || !(0..=3).contains(&v[2])
            || v[3..9].iter().any(|&a| !(0..=i64::MAX / 10).contains(&a))
        {
            return None;
        }
        Some(Self {
            phase: v[0] as i32,
            cursor: v[1] as i32,
            kind: v[2] as i32,
            power: v[3],
            reserved: v[4],
            refund: v[5],
            target: v[6],
            spent: v[7],
            mined: v[8],
            drill: [v[9] as i32, v[10] as i32, v[11] as i32],
            dest: [v[12] as i32, v[13] as i32, v[14] as i32],
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const BOX: Site = Site {
        lo: [0, 80, 0],
        hi: [7, 84, 5],
        floor: 77,
    };
    #[test]
    fn bfs() {
        let frames = BOX.frames([0, 80, -1]);
        assert_eq!(frames.len(), 4 * (7 + 4 + 5) - 4);
        assert_eq!(frames[0], BOX.lo);
        for (i, p) in frames.iter().enumerate().skip(1) {
            assert!(frames[..i].iter().any(|q| distance(*p, *q) == 1.))
        }
    }
    #[test]
    fn snake() {
        for at in [[0, 80, -1], [-25, 192, 42], [10, 230, 8]] {
            let v: Vec<_> = (0..).map_while(|i| BOX.cell(at, i)).collect();
            assert_eq!(v.len(), 168);
            assert_eq!(v.iter().collect::<BTreeSet<_>>().len(), 168);
            assert!(v.windows(2).all(|pair| distance(pair[0], pair[1]) == 1.));
        }
    }
    #[test]
    fn ledger() {
        let mut w = Work::default();
        let mut b = CAP;
        let mut left = budget(b);
        w.start(BREAK, [1, 2, 3], break_cost(1.5, 5));
        assert!(w.charge(&mut b, &mut left, 1));
        assert_eq!(CAP - b, 30 * MJ);
        assert_eq!(Work::decode(&w.encode()), Some(w.clone()));
        w.finish(false);
        assert_eq!(w.refund, 30 * MJ);
        assert_eq!(interpolate([0; 3], [1, 2, 4], 0.5), [0.5, 1., 2.]);
    }
}

/// 逐层向下时，先遇到的障碍遮住整列，无需为每个候选格再扫描到顶。
#[derive(Debug, Default, PartialEq)]
pub struct Barriers(pub Vec<i64>);
impl Barriers {
    fn index(site: Site, p: P) -> (usize, i64) {
        let x = (p[0] - site.lo[0] - 1) as usize;
        let z = (p[2] - site.lo[2] - 1) as usize;
        (x, 1i64 << (z % 64))
    }
    pub fn blocked(&self, site: Site, p: P) -> bool {
        let (x, z) = Self::index(site, p);
        self.0.get(x).is_some_and(|v| v & z != 0)
    }
    pub fn mark(&mut self, site: Site, p: P) {
        let (x, z) = Self::index(site, p);
        if x >= 64 {
            return;
        }
        if self.0.len() <= x {
            self.0.resize(x + 1, 0)
        }
        self.0[x] |= z;
    }
}
#[test]
fn barrier_columns() {
    let s = Site {
        lo: [-40, 56, -8],
        hi: [24, 60, 56],
        floor: -64,
    };
    let mut b = Barriers::default();
    b.mark(s, [-11, 23, 55]);
    assert!(b.blocked(s, [-11, -20, 55]));
    assert!(!b.blocked(s, [-11, 5, 54]));
    assert!(!b.blocked(s, [-12, 0, 55]));
}

impl Site {
    pub fn chunks(self) -> Vec<[i32; 2]> {
        let mut v = Vec::new();
        for x in (self.lo[0] >> 4)..=(self.hi[0] >> 4) {
            for z in (self.lo[2] >> 4)..=(self.hi[2] >> 4) {
                v.push([x, z]);
            }
        }
        v
    }
}
#[test]
fn negative_chunks() {
    let s = Site {
        lo: [-17, 60, -2],
        hi: [-14, 64, 5],
        floor: -64,
    };
    assert_eq!(s.chunks(), vec![[-2, -1], [-2, 0], [-1, -1], [-1, 0]])
}
impl Work {
    pub fn fraction(&self) -> f64 {
        if self.target <= 0 {
            0.
        } else {
            (self.power as f64 / self.target as f64).clamp(0., 1.)
        }
    }
    pub fn head(&self) -> [f64; 3] {
        if self.kind == MOVE {
            interpolate(self.drill, self.dest, self.fraction())
        } else {
            self.drill.map(f64::from)
        }
    }
}

/// 逻辑碰撞截面，横梁相交处叠加，竖杆按钻头所在整数格定位。
pub fn mask(s: Site, head: P, p: P) -> u8 {
    let [x, y, z] = p;
    let mut m = 0;
    if y == s.hi[1] {
        if z == head[2] && (s.lo[0]..=s.hi[0]).contains(&x) {
            m |= 1
        }
        if x == head[0] && (s.lo[2]..=s.hi[2]).contains(&z) {
            m |= 2
        }
    }
    if x == head[0] && z == head[2] && (head[1]..=s.hi[1]).contains(&y) {
        m |= 4
    }
    m
}
#[test]
fn crosshead() {
    let s = Site::default_at([-5, 90, 4], [1, 0, 0]);
    let head = [0, 5, 7];
    assert_eq!(mask(s, head, [0, 94, 7]), 7);
    assert_eq!(mask(s, head, [0, 94, 2]), 2);
    assert_eq!(mask(s, head, [3, 94, 7]), 1);
    assert_eq!(mask(s, head, [0, 42, 7]), 4);
    assert_eq!(mask(s, head, [0, 4, 7]), 0);
}

impl Site {
    /// 与 cell 互逆，供已挖区域的方块变化直接定位，不必从顶层轮询。
    pub fn index(self, at: P, p: P) -> Option<i32> {
        if p[1] < self.floor
            || p[1] >= self.hi[1]
            || [0, 2]
                .into_iter()
                .any(|i| p[i] <= self.lo[i] || p[i] >= self.hi[i])
        {
            return None;
        }
        let mut rng = seed(at);
        let a = if next(&mut rng) >> 47 != 0 { 0 } else { 2 };
        let b = 2 - a;
        let forward = next(&mut rng) >> 47 != 0;
        let across = next(&mut rng) >> 47 != 0;
        let layer = self.hi[1] - 1 - p[1];
        let offset = |i: usize, positive: bool| {
            if positive {
                p[i] - self.lo[i] - 1
            } else {
                self.hi[i] - 1 - p[i]
            }
        };
        let row = layer * (self.hi[b] - self.lo[b] - 1) + offset(b, across ^ (layer % 2 != 0));
        Some(row * (self.hi[a] - self.lo[a] - 1) + offset(a, forward ^ (row % 2 != 0)))
    }
}
#[test]
fn reverse_scan() {
    let site = Site {
        lo: [-4, 9, -12],
        hi: [6, 13, -5],
        floor: -4,
    };
    for at in [[-5, 9, -6], [2, 9, -13], [7, 9, -9], [-1, 9, -4]] {
        for i in 0..(9 * 6 * 17) {
            assert_eq!(site.index(at, site.cell(at, i).unwrap()), Some(i));
        }
        assert_eq!(site.index(at, site.lo), None);
    }
}

impl Work {
    /// 当前任务、棱位或矿格只有加载后才能消费。未加载和遍历结束不能混为一谈。
    pub fn next_loaded(
        &mut self,
        site: Site,
        at: P,
        frames: &[P],
        loaded: impl FnOnce(P) -> bool,
    ) -> Option<P> {
        let p = if self.kind != 0 {
            self.dest
        } else {
            if self.phase == FRAME && self.cursor as usize >= frames.len() {
                self.phase = MINE;
                self.cursor = 0;
                self.drill = site.initial(at);
            }
            match self.phase {
                FRAME => frames[self.cursor as usize],
                MINE => match site.cell(at, self.cursor) {
                    Some(p) => p,
                    None => {
                        self.phase = DONE;
                        return None;
                    }
                },
                _ => return None,
            }
        };
        loaded(p).then_some(p)
    }
}
#[test]
fn unloaded_target_keeps_cursor_and_charge() {
    let at = [0, 146, -1];
    let site = Site {
        lo: [0, 146, 0],
        hi: [63, 150, 4],
        floor: -64,
    };
    let frames = site.frames(at);
    for phase in [FRAME, MINE] {
        let cursor = if phase == FRAME {
            frames.iter().position(|p| p[0] >= 48).unwrap() as i32
        } else {
            site.index(at, [61, 145, 2]).unwrap()
        };
        let mut w = Work {
            phase,
            cursor,
            ..Default::default()
        };
        let before = w.clone();
        assert_eq!(w.next_loaded(site, at, &frames, |p| p[0] < 48), None);
        assert_eq!(w, before);
        let target = w.next_loaded(site, at, &frames, |_| true).unwrap();
        assert!(target[0] >= 48);
        w.start(if phase == FRAME { ADD } else { BREAK }, target, 24 * MJ);
        let mut b = 5 * MJ;
        assert!(!w.charge(&mut b, &mut (10 * MJ), 0));
        let partial = w.encode();
        assert_eq!(w.next_loaded(site, at, &frames, |_| false), None);
        assert_eq!(w.encode(), partial);
        assert_eq!(w.next_loaded(site, at, &frames, |_| true), Some(target));
        assert_eq!((w.cursor, w.reserved, w.power), (cursor, 5 * MJ, 5 * MJ));
    }
}

impl Site {
    /// 所有覆盖区块都就绪后才允许推进。用每块与区域交集的一个点查询，避免分配。
    pub fn first_missing(self, mut loaded: impl FnMut(P) -> bool) -> Option<[i32; 2]> {
        for x in (self.lo[0] >> 4)..=(self.hi[0] >> 4) {
            for z in (self.lo[2] >> 4)..=(self.hi[2] >> 4) {
                let p = [
                    (x << 4).max(self.lo[0]),
                    self.lo[1],
                    (z << 4).max(self.lo[2]),
                ];
                if !loaded(p) {
                    return Some([x, z]);
                }
            }
        }
        None
    }
}
#[test]
fn distant_chunk_blocks_near_work() {
    let site = Site {
        lo: [-1, 70, -20],
        hi: [62, 74, 7],
        floor: -64,
    };
    for missing in site.chunks() {
        assert_eq!(
            site.first_missing(|[x, _, z]| [x >> 4, z >> 4] != missing),
            Some(missing)
        );
    }
    assert_eq!(site.first_missing(|_| true), None);
}

#[test]
fn resume_once_after_distant_unload() {
    let site = Site {
        lo: [0, 146, 0],
        hi: [63, 150, 4],
        floor: -64,
    };
    let at = [0, 146, -1];
    let mut ore = Some([2, 145, 3]);
    let cursor = site.index(at, ore.unwrap()).unwrap();
    let mut w = Work {
        phase: MINE,
        cursor,
        drill: ore.unwrap(),
        ..Default::default()
    };
    w.start(BREAK, ore.unwrap(), 128 * MJ);
    let mut b = 17 * MJ;
    assert!(!w.charge(&mut b, &mut MAX.clone(), 0));
    let frozen = w.encode();
    b = CAP;
    let mut drops = 0;
    for tick in 0..22 {
        if site.first_missing(|p| tick >= 20 || p[0] < 48).is_none() {
            if let Some(p) = w.next_loaded(site, at, &[], |_| true)
                && w.kind == BREAK
                && w.charge(&mut b, &mut MAX.clone(), 0)
            {
                assert_eq!(ore.take(), Some(p));
                drops += 1;
                w.cursor += 1;
                w.finish(true);
            }
        }
        if tick < 20 {
            assert_eq!(w.encode(), frozen);
            assert_eq!(
                (b, w.reserved, ore, drops),
                (CAP, 17 * MJ, Some([2, 145, 3]), 0)
            );
            w = Work::decode(&w.encode()).unwrap();
        }
    }
    assert_eq!(
        (ore, drops, w.cursor, w.spent, w.reserved, w.refund),
        (None, 1, cursor + 1, 128 * MJ, 0, 0)
    );
    assert_eq!(b + w.spent, CAP + 17 * MJ);
    assert_eq!(
        w.next_loaded(site, at, &[], |_| true),
        site.cell(at, cursor + 1)
    );
}
