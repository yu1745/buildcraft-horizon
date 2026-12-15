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

/// 16 种染色相位与一个无色相位。相位表按物品中的顺序排列。
pub fn phase_index(phases: &[Option<u8>], selected: Option<u8>) -> Result<Option<usize>, ()> {
    if phases.is_empty() || phases.len() > 17 {
        return Err(());
    }
    let mut seen = 0_u32;
    for &phase in phases {
        if phase.is_some_and(|x| x >= 16) {
            return Err(());
        }
        let bit = 1 << phase.unwrap_or(16);
        if seen & bit != 0 {
            return Err(());
        }
        seen |= bit;
    }
    Ok(phases.iter().position(|&x| x == selected))
}
pub fn swap_hollow(slots: usize, hollow: bool) -> Option<bool> {
    (slots == 1).then_some(!hollow)
}
pub fn material_path(path: &str) -> bool {
    if path.starts_with("waxed_") {
        let base = path.strip_prefix("waxed_").unwrap();
        let stripped = ["exposed_", "weathered_", "oxidized_"]
            .iter()
            .find_map(|x| base.strip_prefix(x))
            .unwrap_or(base);
        return matches!(stripped, "cut_copper" | "chiseled_copper" | "copper_bulb")
            || base == "copper_block"
            || (stripped != base && stripped == "copper");
    }
    !path.ends_with("_slab")
        && !matches!(
            path,
            "cobweb"
                | "wheat"
                | "kelp"
                | "kelp_plant"
                | "short_grass"
                | "tall_grass"
                | "fern"
                | "large_fern"
                | "water"
                | "lava"
        )
        && ![
            "chute",
            "vine",
            "sculk_vein",
            "glow_lichen",
            "chorus_flower",
            "sunflower",
            "rose_bush",
            "lilac",
            "peony",
            "berry",
        ]
        .iter()
        .any(|k| path.contains(k))
}
#[cfg(test)]
mod panels {
    use super::*;
    #[test]
    fn phases() {
        let v = [Some(5), None, Some(0)];
        assert_eq!(phase_index(&v, None), Ok(Some(1)));
        assert_eq!(phase_index(&v, Some(0)), Ok(Some(2)));
        assert_eq!(phase_index(&v, Some(3)), Ok(None));
        assert!(phase_index(&[None, None], None).is_err());
        assert!(phase_index(&[Some(2); 2], Some(2)).is_err())
    }
    #[test]
    fn recipe() {
        assert_eq!(swap_hollow(0, true), None);
        assert_eq!(swap_hollow(2, false), None);
        for b in [true, false] {
            assert_eq!(swap_hollow(1, b), Some(!b));
            assert_eq!(swap_hollow(1, !b), Some(b))
        }
    }
    #[test]
    fn materials() {
        for path in [
            "glass",
            "waxed_weathered_cut_copper",
            "waxed_copper_block",
            "oak_leaves",
        ] {
            assert!(material_path(path))
        }
        for path in [
            "waxed_copper_grate",
            "waxed_weathered_copper_stairs",
            "cobweb",
            "oak_slab",
            "lava",
        ] {
            assert!(!material_path(path))
        }
    }
}

impl Pulse {
    /// 与原存盘四字段同序，损坏的倒计时和相位不参与运算。
    pub fn decode([manual, ticks, singles, stage]: [i32; 4]) -> Self {
        Self {
            manual: manual != 0,
            ticks: ticks.clamp(0, 10),
            singles: singles.max(0),
            stage: stage.clamp(0, 19),
        }
    }
    pub fn encode(self) -> [i32; 4] {
        [i32::from(self.manual), self.ticks, self.singles, self.stage]
    }
}
pub fn phase_at(stage: i32, epoch: i64, now: i64) -> i32 {
    let stage = stage.clamp(0, 19);
    if epoch == 0 {
        stage
    } else {
        ((now.saturating_sub(epoch).rem_euclid(20) + stage as i64) % 20) as i32
    }
}
#[cfg(test)]
mod persistence {
    use super::*;
    #[test]
    fn pulse_roundtrip() {
        for m in [0, 1] {
            for t in 0..=10 {
                for s in [0, 1, 7, i32::MAX] {
                    for phase in 0..20 {
                        let fields = [m, t, s, phase];
                        assert_eq!(Pulse::decode(fields).encode(), fields);
                    }
                }
            }
        }
        assert_eq!(Pulse::decode([-1, 11, -89, 40]).encode(), [1, 10, 0, 19]);
    }
    #[test]
    fn anchored_phase() {
        for t in 0..=99 {
            assert_eq!(phase_at(18, 30, 30 + t), ((18 + t) % 20) as i32);
        }
        assert_eq!(phase_at(17, 0, 89), 17)
    }
}

pub fn pulse_slot(stage: i32, epoch: i64) -> usize {
    (epoch.rem_euclid(20) - i64::from(stage.clamp(0, 19))).rem_euclid(20) as usize
}

#[test]
fn manual_schedule_matches_phase() {
    for epoch in [1, 21, 107, 100000] {
        for stage in 0..20 {
            let slot = pulse_slot(stage, epoch);
            for now in epoch..epoch + 60 {
                assert_eq!(phase_at(stage, epoch, now) == 0, now.rem_euclid(20) as usize == slot);
            }
        }
    }
}

pub fn stroke(phase: i32, partial: f32) -> f32 {
    let t = (phase as f32 + partial) / 20.;
    (2. * (1. - 2. * t.min(1. - t)) - 0.001) / 16.
}
