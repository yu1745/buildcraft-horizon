//! 与宿主无关的门条件和脉冲时序。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pulse {
    pub manual: bool,
    pub ticks: i32,
    pub singles: i32,
    pub stage: i32,
}
impl Pulse {
    pub fn active(self) -> bool {
        self.manual || self.ticks > 0 || self.singles > 0
    }
    pub fn signal(&mut self, single: bool) {
        if single {
            self.singles = self.singles.saturating_add(1)
        } else {
            self.ticks = 10
        }
    }
    pub fn step(&mut self, mut supply: impl FnMut(bool) -> bool) {
        self.stage = if self.active() { self.stage + 1 } else { 0 };
        self.ticks = (self.ticks - 1).max(0);
        if self.stage >= 20 {
            self.stage = 0;
            if supply(self.singles > 0) && self.singles > 0 {
                self.singles -= 1
            }
        }
    }
}
pub fn timer(now: i64, period: i64) -> bool {
    period > 0 && now % period == 0
}
pub fn bright(block: i32, sky: i32, darken: i32) -> bool {
    block.max(sky - darken) >= 8
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn constant_tail() {
        let mut p = Pulse::default();
        for t in 1..=53 {
            if t <= 32 {
                p.signal(false)
            }
            let mut fired = false;
            p.step(|single| {
                assert!(!single);
                fired = true;
                true
            });
            assert_eq!(fired, t == 20 || t == 40);
            assert_eq!(p.stage, if t <= 41 { t % 20 } else { 0 });
            assert_eq!(p.ticks, (41 - t).clamp(0, 9));
        }
    }
    #[test]
    fn single_retry() {
        let mut p = Pulse::default();
        p.signal(true);
        for t in 1..=60 {
            p.step(|single| {
                assert!(single);
                assert!(t == 20 || t == 40);
                t == 40
            });
            assert_eq!(p.singles, i32::from(t < 40));
        }
    }
    #[test]
    fn thresholds() {
        for n in [100, 200, 300] {
            for t in 0..=600 {
                assert_eq!(timer(t, n), t % n == 0)
            }
        }
        assert!(!bright(7, 15, 8));
        assert!(bright(0, 15, 7));
        assert!(bright(8, 0, 9));
    }
}
