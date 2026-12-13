//! Volume boxes (BCCE's `core.marker.volume`): the box item creates one, the marker connector
//! resizes, confirms, cancels and removes it, add-ons mount on its eight corners, and locks stop
//! an operation caused by a block that has gone away.
//!
//! The saved form is this package's; the rules are BCCE's `VolumeBox`, `VolumeBoxToolActions`,
//! `EnumAddonSlot`, `Lock` and `WorldSavedDataVolumeBoxes`. Everything here is host-free so the
//! arithmetic, selection and persistence can be tested without the game.

pub mod addon;

pub use addon::Addon;

use super::graph::{Area, Pos};
use std::collections::BTreeMap;

/// One of the eight corner slots, in BCCE's `EnumAddonSlot` order.
///
/// Bit 2 is the west (negative X) end, bit 1 the down (negative Y) end, bit 0 the north
/// (negative Z) end.
pub const SLOTS: u8 = 8;

pub fn slot_corner(slot: u8, area: Area) -> Pos {
    [
        if slot & 4 != 0 { area.min[0] } else { area.max[0] },
        if slot & 2 != 0 { area.min[1] } else { area.max[1] },
        if slot & 1 != 0 { area.min[2] } else { area.max[2] },
    ]
}

/// `EnumAddonSlot.getBoundingBox`: a 1/16 cube around the corner, `inflate` more for the ray.
pub fn slot_box(slot: u8, area: Area, inflate: f64) -> [f64; 6] {
    // `EnumAddonSlot.getBoundingBox` reads `Box.getBoundingBox()`: a `POSITIVE` direction takes
    // `max + 1`, not the block's `max` coordinate.
    let corner: [f64; 3] = std::array::from_fn(|axis| {
        let low = slot & (4 >> axis) != 0;
        if low { f64::from(area.min[axis]) } else { f64::from(area.max[axis] + 1) }
    });
    let mut out = [0.0; 6];
    for axis in 0..3 {
        out[axis] = corner[axis] - inflate;
        out[axis + 3] = corner[axis] + inflate;
    }
    out
}

/// One lock target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockTarget {
    Remove,
    Resize,
    Addon(u8),
    /// A machine uses the box: 0 stripes write, 1 stripes read (BCCE's `TargetUsedByMachine`).
    UsedByMachine(u8),
}

/// `Lock`: a cause block that must still be there, and what it stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    pub cause: Pos,
    pub block: String,
    pub targets: Vec<LockTarget>,
}

/// One volume box.
#[derive(Clone)]
pub struct VolumeBox {
    pub id: u128,
    pub min: Pos,
    pub max: Pos,
    /// The editor's player UUID, `None` when nobody edits it.
    pub editing: Option<u128>,
    /// The UUID of a player who disconnected while editing; it resumes on rejoin.
    pub paused: Option<u128>,
    pub held: Option<Pos>,
    pub dist: f64,
    pub old_min: Option<Pos>,
    pub old_max: Option<Pos>,
    pub addons: BTreeMap<u8, Box<dyn Addon>>,
    pub locks: Vec<Lock>,
}

impl VolumeBox {
    pub fn new(id: u128, at: Pos) -> Self {
        Self {
            id,
            min: at,
            max: at,
            editing: None,
            paused: None,
            held: None,
            dist: 0.0,
            old_min: None,
            old_max: None,
            addons: BTreeMap::new(),
            locks: Vec::new(),
        }
    }

    pub fn area(&self) -> Area {
        Area { min: self.min, max: self.max }
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn is_editing_by(&self, player: u128) -> bool {
        self.editing == Some(player)
    }

    pub fn is_paused_for(&self, player: u128) -> bool {
        self.paused == Some(player)
    }

    pub fn set_editing(&mut self, player: u128) {
        self.editing = Some(player);
        self.paused = None;
    }

    pub fn pause_editing(&mut self) {
        self.paused = self.editing.take();
    }

    pub fn resume_editing(&mut self) {
        self.editing = self.paused.take();
    }

    /// `cancelEditing`: back to the corners it started from.
    pub fn cancel_editing(&mut self) {
        if let (Some(min), Some(max)) = (self.old_min, self.old_max) {
            for axis in 0..3 {
                self.min[axis] = min[axis].min(max[axis]);
                self.max[axis] = min[axis].max(max[axis]);
            }
        }
        self.editing = None;
        self.paused = None;
        self.held = None;
        self.dist = 0.0;
        self.old_min = None;
        self.old_max = None;
    }

    pub fn confirm_editing(&mut self) {
        self.editing = None;
        self.paused = None;
        self.held = None;
        self.dist = 0.0;
        self.old_min = None;
        self.old_max = None;
        for addon in self.addons.values_mut() {
            addon.on_resized();
        }
    }

    /// `setHeldDistOldMinOldMax`.
    pub fn start_edit(&mut self, player: u128, held: Pos, dist: f64) {
        self.set_editing(player);
        self.held = Some(held);
        self.dist = dist.max(1.5);
        self.old_min = Some(self.min);
        self.old_max = Some(self.max);
    }

    /// `WorldSavedDataVolumeBoxes.tick` for an editing box: the held corner and the cell the
    /// editor looks at, both inclusive.
    pub fn update_edit(&mut self, looking_at: Pos) -> bool {
        let Some(held) = self.held else { return false };
        let before = (self.min, self.max);
        for axis in 0..3 {
            self.min[axis] = held[axis].min(looking_at[axis]);
            self.max[axis] = held[axis].max(looking_at[axis]);
        }
        before != (self.min, self.max)
    }

    /// The corner opposite `corner`, which the editor holds (`VolumeBoxToolActions.use`).
    pub fn held_for_corner(&self, corner: Pos) -> Pos {
        let mut held = self.min;
        if corner[0] == self.min[0] {
            held[0] = self.max[0];
        }
        if corner[1] == self.min[1] {
            held[1] = self.max[1];
        }
        if corner[2] == self.min[2] {
            held[2] = self.max[2];
        }
        held
    }

    pub fn has_resize_lock(&self) -> bool {
        self.locks.iter().any(|lock| lock.targets.contains(&LockTarget::Resize))
    }

    pub fn has_remove_lock(&self) -> bool {
        self.locks.iter().any(|lock| lock.targets.contains(&LockTarget::Remove))
    }

    pub fn has_addon_lock(&self, slot: u8) -> bool {
        self.locks.iter().any(|lock| lock.targets.contains(&LockTarget::Addon(slot)))
    }

    /// The first `UsedByMachine` target, which chooses the render stripes.
    pub fn machine_use(&self) -> Option<u8> {
        self.locks.iter().flat_map(|lock| &lock.targets).find_map(|target| match target {
            LockTarget::UsedByMachine(kind) => Some(*kind),
            _ => None,
        })
    }

    /// `Addon.canBePlaceInto`: only one of a `single` type.
    pub fn can_place_addon(&self, addon: &dyn Addon) -> bool {
        !addon.single() || !self.addons.values().any(|held| held.kind() == addon.kind())
    }

    /// `VolumeBoxToolActions.use`: the nearest corner handle under a 5-block ray.
    pub fn selects_slot(&self, eye: [f64; 3], look: [f64; 3]) -> Option<(u8, f64)> {
        let end: [f64; 3] = std::array::from_fn(|axis| eye[axis] + look[axis] * 5.0);
        let mut best: Option<(u8, f64)> = None;
        for slot in 0..SLOTS {
            let bounds = slot_box(slot, self.area(), 3.0 / 16.0);
            if let Some(hit) = clip(eye, end, bounds) {
                let distance = distance_sq(eye, hit);
                if best.is_none_or(|(_, found)| distance < found) {
                    best = Some((slot, distance));
                }
            }
        }
        best
    }

    /// `VolumeBoxToolActions.use`'s start of a resize: the nearest full-block corner within 4.
    pub fn selects_corner(&self, eye: [f64; 3], look: [f64; 3]) -> Option<(Pos, f64)> {
        let end: [f64; 3] = std::array::from_fn(|axis| eye[axis] + look[axis] * 4.0);
        let mut best: Option<(Pos, f64)> = None;
        for corner in self.area().corners() {
            let bounds = [
                f64::from(corner[0]),
                f64::from(corner[1]),
                f64::from(corner[2]),
                f64::from(corner[0] + 1),
                f64::from(corner[1] + 1),
                f64::from(corner[2] + 1),
            ];
            if let Some(hit) = clip(eye, end, bounds) {
                let distance = distance_sq(eye, hit);
                if best.is_none_or(|(_, found)| distance < found) {
                    best = Some((corner, distance));
                }
            }
        }
        best
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_u128(&mut out, self.id);
        for value in self.min.into_iter().chain(self.max) {
            put_i32(&mut out, value);
        }
        put_optional_u128(&mut out, self.editing);
        put_optional_u128(&mut out, self.paused);
        match self.held {
            Some(pos) => {
                out.push(1);
                put_pos(&mut out, pos);
            }
            None => out.push(0),
        }
        out.extend_from_slice(&self.dist.to_bits().to_le_bytes());
        put_optional_pos(&mut out, self.old_min);
        put_optional_pos(&mut out, self.old_max);
        put_u32(&mut out, self.addons.len() as u32);
        for (slot, addon) in &self.addons {
            out.push(*slot);
            put_str(&mut out, addon.kind());
            let bytes = addon.save();
            put_u32(&mut out, bytes.len() as u32);
            out.extend_from_slice(&bytes);
        }
        put_u32(&mut out, self.locks.len() as u32);
        for lock in &self.locks {
            put_pos(&mut out, lock.cause);
            put_str(&mut out, &lock.block);
            put_u32(&mut out, lock.targets.len() as u32);
            for target in &lock.targets {
                match target {
                    LockTarget::Remove => out.push(0),
                    LockTarget::Resize => out.push(1),
                    LockTarget::Addon(slot) => {
                        out.push(2);
                        out.push(*slot);
                    }
                    LockTarget::UsedByMachine(kind) => {
                        out.push(3);
                        out.push(*kind);
                    }
                }
            }
        }
        out
    }

    pub fn decode(cursor: &mut Cursor<'_>) -> Option<Self> {
        let id = cursor.u128()?;
        let mut min = [0; 3];
        let mut max = [0; 3];
        for value in &mut min {
            *value = cursor.i32()?;
        }
        for value in &mut max {
            *value = cursor.i32()?;
        }
        let editing = cursor.optional_u128()?;
        let paused = cursor.optional_u128()?;
        let held = match cursor.u8()? {
            0 => None,
            1 => Some(cursor.pos()?),
            _ => return None,
        };
        let dist = f64::from_bits(cursor.u64()?);
        let old_min = cursor.optional_pos()?;
        let old_max = cursor.optional_pos()?;
        let addon_count = cursor.u32()? as usize;
        if addon_count > SLOTS as usize {
            return None;
        }
        let mut addons = BTreeMap::new();
        for _ in 0..addon_count {
            let slot = cursor.u8()?;
            if slot >= SLOTS {
                return None;
            }
            let kind = cursor.string()?;
            let length = cursor.u32()? as usize;
            if length > 1_000_000 {
                return None;
            }
            let bytes = cursor.take(length)?;
            let Some(mut addon) = addon::create(&kind) else { continue };
            if !addon.load(bytes) {
                continue;
            }
            addons.insert(slot, addon);
        }
        let lock_count = cursor.u32()? as usize;
        if lock_count > 1_000_000 {
            return None;
        }
        let mut locks = Vec::with_capacity(lock_count);
        for _ in 0..lock_count {
            let cause = cursor.pos()?;
            let block = cursor.string()?;
            let target_count = cursor.u32()? as usize;
            if target_count > 1_000_000 {
                return None;
            }
            let mut targets = Vec::with_capacity(target_count);
            for _ in 0..target_count {
                targets.push(match cursor.u8()? {
                    0 => LockTarget::Remove,
                    1 => LockTarget::Resize,
                    2 => LockTarget::Addon(cursor.u8()?),
                    3 => LockTarget::UsedByMachine(cursor.u8()?),
                    _ => return None,
                });
            }
            locks.push(Lock { cause, block, targets });
        }
        Some(Self {
            id,
            min,
            max,
            editing,
            paused,
            held,
            dist,
            old_min,
            old_max,
            addons,
            locks,
        })
    }
}

/// Every box of one dimension.
#[derive(Clone, Default)]
pub struct VolumeData {
    pub boxes: Vec<VolumeBox>,
}

impl VolumeData {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BVB1");
        put_u32(&mut out, self.boxes.len() as u32);
        for volume_box in &self.boxes {
            let bytes = volume_box.encode();
            put_u32(&mut out, bytes.len() as u32);
            out.extend_from_slice(&bytes);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut cursor = Cursor::new(bytes);
        if cursor.take(4)? != b"BVB1" {
            return None;
        }
        let count = cursor.u32()? as usize;
        if count > 100_000 {
            return None;
        }
        let mut boxes = Vec::with_capacity(count);
        for _ in 0..count {
            let length = cursor.u32()? as usize;
            if length > 4_000_000 {
                return None;
            }
            let mut inner = Cursor::new(cursor.take(length)?);
            boxes.push(VolumeBox::decode(&mut inner)?);
        }
        Some(Self { boxes })
    }

    pub fn at(&self, pos: Pos) -> Option<&VolumeBox> {
        self.boxes.iter().find(|volume_box| volume_box.area().contains(pos))
    }

    pub fn at_mut(&mut self, pos: Pos) -> Option<&mut VolumeBox> {
        let area = self.boxes.iter().position(|volume_box| volume_box.area().contains(pos))?;
        self.boxes.get_mut(area)
    }

    pub fn by_id(&self, id: u128) -> Option<&VolumeBox> {
        self.boxes.iter().find(|volume_box| volume_box.id == id)
    }

    pub fn by_id_mut(&mut self, id: u128) -> Option<&mut VolumeBox> {
        self.boxes.iter_mut().find(|volume_box| volume_box.id == id)
    }

    pub fn editing_by(&self, player: u128) -> Option<&VolumeBox> {
        self.boxes.iter().find(|volume_box| volume_box.is_editing_by(player))
    }

    /// The nearest box whose full area the ray meets, for sneak-remove.
    pub fn nearest(&self, eye: [f64; 3], look: [f64; 3]) -> Option<(u128, f64)> {
        let end: [f64; 3] = std::array::from_fn(|axis| eye[axis] + look[axis] * 4.0);
        let mut best: Option<(u128, f64)> = None;
        for volume_box in &self.boxes {
            if volume_box.is_editing() {
                continue;
            }
            let area = volume_box.area();
            let bounds = [
                f64::from(area.min[0]),
                f64::from(area.min[1]),
                f64::from(area.min[2]),
                f64::from(area.max[0] + 1),
                f64::from(area.max[1] + 1),
                f64::from(area.max[2] + 1),
            ];
            if let Some(hit) = clip(eye, end, bounds) {
                let distance = distance_sq(eye, hit);
                if best.is_none_or(|(_, found)| distance < found) {
                    best = Some((volume_box.id, distance));
                }
            }
        }
        best
    }
}

fn distance_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// `AABB.clip`: the first point `from -> to` enters `bounds`, when at least one of both is out.
pub fn clip(from: [f64; 3], to: [f64; 3], bounds: [f64; 6]) -> Option<[f64; 3]> {
    let mut enter = 0.0f64;
    let mut leave = 1.0f64;
    for axis in 0..3 {
        let direction = to[axis] - from[axis];
        let (near, far) = (bounds[axis], bounds[axis + 3]);
        if direction.abs() < 1e-12 {
            if from[axis] < near || from[axis] > far {
                return None;
            }
            continue;
        }
        let mut t1 = (near - from[axis]) / direction;
        let mut t2 = (far - from[axis]) / direction;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        enter = enter.max(t1);
        leave = leave.min(t2);
        if enter > leave {
            return None;
        }
    }
    if enter > 1.0 || leave < 0.0 {
        return None;
    }
    Some(std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * enter.max(0.0)))
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u128(out: &mut Vec<u8>, value: u128) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_optional_u128(out: &mut Vec<u8>, value: Option<u128>) {
    match value {
        Some(value) => {
            out.push(1);
            put_u128(out, value);
        }
        None => out.push(0),
    }
}

fn put_optional_pos(out: &mut Vec<u8>, value: Option<Pos>) {
    match value {
        Some(pos) => {
            out.push(1);
            put_pos(out, pos);
        }
        None => out.push(0),
    }
}

fn put_pos(out: &mut Vec<u8>, pos: Pos) {
    for value in pos {
        put_i32(out, value);
    }
}

fn put_str(out: &mut Vec<u8>, value: &str) {
    put_u32(out, value.len() as u32);
    out.extend_from_slice(value.as_bytes());
}

pub struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(*self.take(1)?.first()?)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn u128(&mut self) -> Option<u128> {
        Some(u128::from_le_bytes(self.take(16)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn pos(&mut self) -> Option<Pos> {
        let mut pos = [0; 3];
        for value in &mut pos {
            *value = self.i32()?;
        }
        Some(pos)
    }

    fn optional_u128(&mut self) -> Option<Option<u128>> {
        match self.u8()? {
            0 => Some(None),
            1 => Some(Some(self.u128()?)),
            _ => None,
        }
    }

    fn optional_pos(&mut self) -> Option<Option<Pos>> {
        match self.u8()? {
            0 => Some(None),
            1 => Some(Some(self.pos()?)),
            _ => None,
        }
    }

    fn string(&mut self) -> Option<String> {
        let length = self.u32()? as usize;
        if length > 1024 {
            return None;
        }
        Some(std::str::from_utf8(self.take(length)?).ok()?.to_owned())
    }
}
