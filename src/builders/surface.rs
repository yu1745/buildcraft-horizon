use std::collections::BTreeMap;

use super::snapshot::rotate;
use super::snapshot::schematic::BlockKind;
use super::snapshot::snap::{self, Kind, Snapshot};

type Pos = [i32; 3];
const STEPS: [Pos; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

#[derive(Default)]
pub struct Surface {
    occupied: Vec<bool>,
    count: usize,
    faces: BTreeMap<Pos, u8>,
}

fn visible(snapshot: &Snapshot, pending: &[u8], index: usize) -> bool {
    if !pending
        .get(index / 8)
        .is_some_and(|byte| byte & (1 << (index % 8)) != 0)
    {
        return false;
    }
    match snapshot.kind {
        Kind::Blueprint => snapshot
            .data
            .get(index)
            .and_then(|entry| snapshot.palette.get(*entry as usize))
            .is_some_and(|entry| entry.kind != BlockKind::Air),
        Kind::Template => snapshot
            .bits
            .get(index / 64)
            .is_some_and(|word| word & (1 << (index % 64)) != 0),
    }
}

impl Surface {
    pub fn update(
        &mut self,
        snapshot: &Snapshot,
        base: Pos,
        turns: u8,
        previous: &[u8],
        pending: &[u8],
    ) {
        let sides = STEPS.map(|step| {
            let rotated = rotate::turn_pos(step, turns);
            STEPS.iter().position(|other| *other == rotated).unwrap()
        });
        if self.occupied.is_empty() {
            self.occupied = (0..snapshot.cells())
                .map(|index| visible(snapshot, pending, index))
                .collect();
            let [width, height, depth] = snapshot.size.map(|edge| edge as usize);
            let plane = width * height;
            for index in 0..self.occupied.len() {
                if !self.occupied[index] {
                    continue;
                }
                self.count += 1;
                let column = index % width;
                let row = index / width % height;
                let layer = index / plane;
                if column > 0
                    && column + 1 < width
                    && row > 0
                    && row + 1 < height
                    && layer > 0
                    && layer + 1 < depth
                    && self.occupied[index - 1]
                    && self.occupied[index + 1]
                    && self.occupied[index - width]
                    && self.occupied[index + width]
                    && self.occupied[index - plane]
                    && self.occupied[index + plane]
                {
                    continue;
                }
                self.refresh(snapshot, base, turns, sides, index);
            }
            return;
        }
        for offset in 0..previous.len().max(pending.len()) {
            let mut changed = previous.get(offset).copied().unwrap_or(0)
                ^ pending.get(offset).copied().unwrap_or(0);
            while changed != 0 {
                let index = offset * 8 + changed.trailing_zeros() as usize;
                changed &= changed - 1;
                let Some(local) = snap::local_of(snapshot.size, index) else {
                    continue;
                };
                let occupied = visible(snapshot, pending, index);
                if self.occupied[index] == occupied {
                    continue;
                }
                self.occupied[index] = occupied;
                if occupied {
                    self.count += 1;
                } else {
                    self.count -= 1;
                }
                self.refresh(snapshot, base, turns, sides, index);
                for step in STEPS {
                    let adjacent = std::array::from_fn(|axis| local[axis] + step[axis]);
                    if let Some(neighbour) = snap::index_of(snapshot.size, adjacent) {
                        self.refresh(snapshot, base, turns, sides, neighbour);
                    }
                }
            }
        }
    }

    fn refresh(
        &mut self,
        snapshot: &Snapshot,
        base: Pos,
        turns: u8,
        sides: [usize; 6],
        index: usize,
    ) {
        let Some(local) = snap::local_of(snapshot.size, index) else {
            return;
        };
        let mut mask = 0u8;
        if self.occupied[index] {
            for (side, step) in STEPS.iter().enumerate() {
                let adjacent = std::array::from_fn(|axis| local[axis] + step[axis]);
                if !snap::index_of(snapshot.size, adjacent)
                    .is_some_and(|other| self.occupied[other])
                {
                    mask |= 1 << sides[side];
                }
            }
        }
        if mask != 0 {
            self.faces
                .insert(snapshot.to_world(base, turns, local), mask);
        } else if !self.faces.is_empty() {
            self.faces.remove(&snapshot.to_world(base, turns, local));
        }
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn cells(&self, snapshot: &Snapshot, base: Pos, turns: u8) -> Vec<Pos> {
        self.occupied
            .iter()
            .enumerate()
            .filter_map(|(index, occupied)| {
                occupied.then(|| {
                    snapshot.to_world(base, turns, snap::local_of(snapshot.size, index).unwrap())
                })
            })
            .collect()
    }
}

pub fn nearest<'a>(
    surfaces: impl Iterator<Item = &'a Surface>,
    eye: [f64; 3],
    limit: usize,
) -> Vec<(Pos, usize)> {
    let mut ranked = Vec::new();
    for surface in surfaces {
        for (&cell, &mask) in &surface.faces {
            let mut remaining = mask;
            while remaining != 0 {
                let side = remaining.trailing_zeros() as usize;
                remaining &= remaining - 1;
                let mut distance = 0.0;
                for axis in 0..3 {
                    let delta =
                        cell[axis] as f64 + 0.5 * (1 + STEPS[side][axis]) as f64 - eye[axis];
                    distance += delta * delta;
                }
                ranked.push((distance.to_bits(), cell, side));
                if ranked.len() >= 8192 && ranked.len() >= limit.saturating_mul(2) {
                    ranked.select_nth_unstable(limit);
                    ranked.truncate(limit);
                }
            }
        }
    }
    if ranked.len() > limit {
        ranked.select_nth_unstable(limit);
        ranked.truncate(limit);
    }
    ranked
        .into_iter()
        .map(|(_, cell, side)| (cell, side))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_share_capacity_and_follow_camera_across_more_than_4096_faces() {
        let mut snapshot = Snapshot::template([32, 16, 33], 2);
        snapshot.bits.fill(u64::MAX);
        let pending = vec![255; snapshot.cells().div_ceil(8)];
        let mut first = Surface::default();
        let mut second = Surface::default();
        first.update(&snapshot, [0; 3], 0, &[], &pending);
        second.update(&snapshot, [200, 1, 2], 1, &[], &pending);
        for (eye, east) in [([-10.0, 4.0, 8.0], false), ([250.0, 9.0, 6.0], true)] {
            let selected = nearest([&first, &second].into_iter(), eye, 4096);
            assert_eq!(selected.len(), 4096);
            assert!(selected.iter().all(|(cell, _)| (cell[0] >= 200) == east));
            let mut all = nearest([&first, &second].into_iter(), eye, usize::MAX);
            let distance = |(cell, side): &(Pos, usize)| {
                (0..3)
                    .map(|axis| {
                        (cell[axis] as f64 + 0.5 + STEPS[*side][axis] as f64 / 2.0 - eye[axis])
                            .powi(2)
                    })
                    .sum::<f64>()
            };
            all.sort_by(|left, right| distance(left).total_cmp(&distance(right)));
            assert!(
                selected
                    .iter()
                    .all(|face| distance(face) <= distance(&all[4095]))
            );
        }
    }

    #[test]
    fn changed_cell_exposes_and_hides_its_rotated_neighbour() {
        let mut snapshot = Snapshot::template([2, 1, 1], 2);
        snapshot.bits[0] = 3;
        let mut surface = Surface::default();
        surface.update(&snapshot, [0; 3], 1, &[], &[3]);
        let both = nearest([&surface].into_iter(), [0.0; 3], 30);
        assert_eq!(both.len(), 10);
        surface.update(&snapshot, [0; 3], 1, &[3], &[1]);
        assert_eq!(surface.count(), 1);
        let cell = surface.cells(&snapshot, [0; 3], 1)[0];
        assert!(nearest([&surface].into_iter(), [0.0; 3], 30).contains(&(cell, 3)));
        surface.update(&snapshot, [0; 3], 1, &[1], &[3]);
        assert_eq!(nearest([&surface].into_iter(), [0.0; 3], 30), both);
    }
}
