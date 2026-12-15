//! 按蓝图的首次出现顺序分配材料槽。每种先给一格，再补可做批数最少的一种。
use crate::inventory::stack::Stack;
pub const COST: i64 = 40_000_000;
pub fn filters<S: Stack>(needs: &[S], limit: impl Fn(&S) -> u32) -> Vec<S> {
    let mut slots = vec![1; needs.len()];
    for _ in needs.len()..9 {
        let Some(i) =
            (0..needs.len()).min_by_key(|&i| limit(&needs[i]) * slots[i] / needs[i].count())
        else {
            break;
        };
        slots[i] += 1;
    }
    needs
        .iter()
        .zip(slots)
        .flat_map(|(s, n)| std::iter::repeat_n(s.with_count(1), n as usize))
        .flatten()
        .collect()
}
/// 只在调用者的临时槽表里试算。外部操作必须和最后的变化一起提交。
pub fn consume<S: Stack>(
    buffer: &mut [Option<S>],
    needs: &[S],
    mut take: impl FnMut(usize, &S, u32) -> u32,
) -> bool {
    for s in needs {
        let mut left = s.count();
        for slot in buffer.iter_mut() {
            if let Some(old) = slot
                && old.same_item(s)
            {
                let n = old.count().min(left);
                *slot = old.with_count(old.count() - n);
                left -= n;
                if left == 0 {
                    break;
                }
            }
        }
        for side in 0..5 {
            if left == 0 {
                break;
            }
            left -= take(side, s, left).min(left);
        }
        if left > 0 {
            return false;
        }
    }
    true
}
pub fn put<S: Stack>(slots: &mut [Option<S>], s: &S, limit: u32) -> bool {
    let mut left = s.count();
    for empty in [false, true] {
        for slot in slots.iter_mut() {
            if slot.is_none() != empty || slot.as_ref().is_some_and(|held| !held.same_item(s)) {
                continue;
            }
            let count = slot.as_ref().map_or(0, Stack::count);
            let n = left.min(limit.saturating_sub(count));
            if n > 0 {
                *slot = s.with_count(n + count);
                left -= n
            }
            if left == 0 {
                return true;
            }
        }
    }
    false
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Charge {
    pub power: i64,
    pub progress: i32,
    pub off: bool,
}
impl Charge {
    pub fn restore(power: i64, progress: i32, off: bool) -> Self {
        Self {
            power: power.clamp(0, COST),
            progress: progress.clamp(0, 99_999),
            off,
        }
    }
    pub fn step(&mut self, ready: bool) -> bool {
        if self.off {
            return false;
        }
        if !ready {
            self.power = (self.power - 2_000_000).max(0)
        } else if self.power >= COST {
            return true;
        } else {
            self.power = (self.power + 200_000).min(COST)
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::stack::fixture::TestStack as S;
    #[test]
    fn balanced() {
        let f = filters(&[S::new(1, 2), S::new(2, 1)], |s| s.max);
        assert_eq!(f, [vec![S::new(1, 1); 6], vec![S::new(2, 1); 3]].concat());
        assert!(filters::<S>(&[], |_| 64).is_empty());
    }
    #[test]
    fn split() {
        let mut buf = [Some(S::new(2, 1)), Some(S::with_data(2, 2, 4))];
        let mut path = vec![];
        assert!(consume(&mut buf, &[S::new(2, 4)], |side, _, n| {
            path.push((side, n));
            [0, 1, 0, 2, 9][side]
        }));
        assert_eq!(path, [(0, 3), (1, 3), (2, 2), (3, 2)]);
        assert_eq!(buf, [None, Some(S::with_data(2, 2, 4))]);
    }
    #[test]
    fn reject() {
        let mut b = [Some(S::new(1, 1))];
        let old = b.clone();
        let mut staged = b.clone();
        if consume(&mut staged, &[S::new(1, 1), S::new(3, 1)], |_, _, _| 0) {
            b = staged
        };
        assert_eq!(b, old);
    }
    #[test]
    fn buckets() {
        let mut b = [None, Some(S::new(2, 15))];
        assert!(put(&mut b, &S::new(2, 3), 16));
        assert_eq!(b, [Some(S::new(2, 2)), Some(S::new(2, 16))]);
        assert!(!put(&mut b, &S::new(3, 1), 1));
    }
    #[test]
    fn passive() {
        let mut c = Charge::default();
        for _ in 0..200 {
            assert!(!c.step(true))
        }
        assert!(c.step(true));
        assert!(!c.step(false));
        assert_eq!(c.power, 38_000_000);
        assert_eq!(
            Charge::restore(-1, 200000, true),
            Charge {
                power: 0,
                progress: 99999,
                off: true
            }
        );
    }
}
