//! The parts of a pipe holder in texels (16 to a block), and which of them a ray meets. Ported
//! from BCCE's `BlockPipeHolder` (the core and the arms, `getPickSubHit`), the pluggables'
//! bounding boxes, `EnumWirePart`, `EnumWireBetween` and `WireManager.updateBetweens`.
//! No Horizon type is involved, so the tests run it on the host.

/// `[min, max]` in texels.
pub type Box16 = [[u8; 3]; 2];

pub const SIDES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub const NORMALS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
/// The axis each face is perpendicular to.
pub const AXES: [usize; 6] = [1, 1, 2, 2, 0, 0];
/// `BlockPipeHolder.BOX_CENTER`: an 8 px core.
pub const CENTER: Box16 = [[4, 4, 4], [12, 12, 12]];

/// A wire corner: bit 2 is +x, bit 1 is +y, bit 0 is +z (`EnumWirePart`).
pub const fn positive(part: usize, axis: usize) -> bool {
    part >> (2 - axis) & 1 == 1
}

/// `low`..`high` across, `start`..`end` deep from face `side` (0 is the face plane): the form
/// every pluggable of BCCE gives its box in.
pub const fn side_box(side: usize, low: [u8; 3], high: [u8; 3], start: u8, end: u8) -> Box16 {
    let (mut lo, mut hi) = (low, high);
    let axis = AXES[side];
    (lo[axis], hi[axis]) = if side % 2 == 1 { (16 - end, 16 - start) } else { (start, end) };
    [lo, hi]
}

/// `BlockPipeHolder.BOX_FACES`: an arm reaching 4 px out of the core.
pub const fn arm(side: usize) -> Box16 {
    side_box(side, [4; 3], [12; 3], 0, 4)
}

/// `EnumWirePart.boundingBox`: the 1 px cube on a core edge.
pub fn wire_box(part: usize) -> Box16 {
    let [x, y, z] = std::array::from_fn::<[u8; 2], 3, _>(|axis| if positive(part, axis) { [12, 13] } else { [3, 4] });
    [[x[0], y[0], z[0]], [x[1], y[1], z[1]]]
}

/// `WireNode.offset`: the node one step from (`part`, `side`), in this or the next block.
pub fn wire_offset(part: usize, side: usize) -> ([i32; 3], usize) {
    let axis = AXES[side];
    let mut node: [i32; 3] = std::array::from_fn(|a| positive(part, a) as i32);
    node[axis] += NORMALS[side][axis];
    let next = (((node[0] & 1) << 2) | ((node[1] & 1) << 1) | (node[2] & 1)) as usize;
    let leaves = (0..3).any(|a| !(0..=1).contains(&node[a]));
    (if leaves { NORMALS[side] } else { [0; 3] }, next)
}

/// `EnumWireBetween`: a wire segment joining two corners, running along `main`. `to` is the face
/// it leaves the block by; `None` for one inside a single block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Between {
    pub main: usize,
    pub to: Option<usize>,
    pub xy: bool,
    pub yz: bool,
    pub parts: [usize; 2],
}

const fn between(main: usize, to: Option<usize>, xy: bool, yz: bool) -> Between {
    let mut parts = [0usize; 2];
    let mut i = 0;
    while i < 2 {
        let mut direction = [0i32; 3];
        let mut others = 0;
        let mut axis = 0;
        while axis < 3 {
            if axis == main {
                direction[axis] = match to {
                    Some(face) if i == 0 => NORMALS[face][axis],
                    Some(face) => -NORMALS[face][axis],
                    None if i == 0 => -1,
                    None => 1,
                };
            } else {
                let flag = if others == 0 { xy } else { yz };
                direction[axis] = if flag { 1 } else { -1 };
                others += 1;
            }
            axis += 1;
        }
        parts[i] = (((direction[0] > 0) as usize) << 2) | (((direction[1] > 0) as usize) << 1) | (direction[2] > 0) as usize;
        i += 1;
    }
    Between { main, to, xy, yz, parts }
}

/// All 36 segments. The first 12 lie inside one block, index `main * 4 + slot`; the next 24
/// leave by face `to`, index `12 + to * 4 + slot`. `slot` is 0 to 3 for (`xy`, `yz`) =
/// (true, true), (true, false), (false, true), (false, false).
pub const BETWEENS: [Between; 36] = {
    let mut all = [Between { main: 0, to: None, xy: false, yz: false, parts: [0; 2] }; 36];
    let mut index = 0;
    while index < 36 {
        let slot = index % 4;
        let (xy, yz) = (slot < 2, slot % 2 == 0);
        if index < 12 {
            all[index] = between(index / 4, None, xy, yz);
        } else {
            let to = (index - 12) / 4;
            all[index] = between(AXES[to], Some(to), xy, yz);
        }
        index += 1;
    }
    all
};

/// The box a segment is drawn and picked in (`PipeWireRenderer.getQuads`): a corner's far end
/// at 13 to the block's face, or between the two corners' near ends inside the block.
pub fn between_box(segment: &Between) -> Box16 {
    let mut others = 0;
    let [x, y, z] = std::array::from_fn::<[u8; 2], 3, _>(|axis| {
        if axis == segment.main {
            match segment.to {
                None => [4, 12],
                Some(face) if NORMALS[face][axis] > 0 => [13, 16],
                Some(_) => [0, 3],
            }
        } else {
            let flag = if others == 0 { segment.xy } else { segment.yz };
            others += 1;
            if flag { [12, 13] } else { [3, 4] }
        }
    });
    [[x[0], y[0], z[0]], [x[1], y[1], z[1]]]
}

/// By axis (x, y, z): the face towards the block's centre and the one away from it.
const INWARDS: [usize; 3] = [4, 0, 2];
const OUTWARDS: [usize; 3] = [5, 1, 3];

/// The faces (by `Direction`'s number) of the wire cube on the corner `part` that can be seen.
/// Its three faces towards the core lie on the core's own; of the three towards the block's
/// corner, each is left out that a segment runs on from (`bars`: the segments as their boxes,
/// with the axis each runs along). What is left out is not drawn: the host keeps a block
/// entity's draw as vertices it handles every frame.
pub fn corner_faces(part: usize, bars: &[(usize, Box16)]) -> [bool; 6] {
    let cube = wire_box(part);
    let mut seen = [false; 6];
    for axis in 0..3 {
        let positive = positive(part, axis);
        let (face, plane) = if positive { (OUTWARDS[axis], cube[1][axis]) } else { (INWARDS[axis], cube[0][axis]) };
        let runs_on = bars.iter().any(|&(main, bar)| {
            main == axis
                && (0..3).filter(|other| *other != axis).all(|other| bar[0][other] == cube[0][other] && bar[1][other] == cube[1][other])
                && if positive { bar[0][axis] == plane } else { bar[1][axis] == plane }
        });
        seen[face] = !runs_on;
    }
    seen
}

/// The faces of a segment (`between_box` of it, with the axis it runs along) that can be seen:
/// the two on the outside. The other two lie on the core's or the arm's; its ends on a corner's
/// cube or on the next block's segment.
pub fn segment_faces(bounds: &Box16, main: usize) -> [bool; 6] {
    let mut seen = [false; 6];
    for axis in 0..3 {
        if axis != main {
            seen[if bounds[0][axis] == 12 { OUTWARDS[axis] } else { INWARDS[axis] }] = true;
        }
    }
    seen
}

/// What one pipe holds, as geometry and wires see it.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Parts {
    /// Bit `side` when a pluggable stands on that face.
    pub plugs: u8,
    /// Bit `side` when the pluggable there blocks the pipe (`PipePluggable.isBlocking`).
    pub blocking: u8,
    /// Bit `side` when the pipe is joined on that side.
    pub joined: u8,
    /// The wire on each corner: 0 none, else a dye's number and one.
    pub wires: [u8; 8],
    /// Bit `part` when that wire is powered.
    pub powered: u8,
}

impl Parts {
    /// `WireManager.updateBetweens` for this block: `(index into BETWEENS, colour)`. `neighbour`
    /// answers the wires of the pipe a segment on face `to` reaches, where `wire::can_wire_connect`
    /// holds, else `None`.
    pub fn betweens(&self, mut neighbour: impl FnMut(usize) -> Option<[u8; 8]>) -> Vec<(usize, u8)> {
        BETWEENS
            .iter()
            .enumerate()
            .filter_map(|(index, segment)| {
                let [here, there] = segment.parts;
                let other = match segment.to {
                    None => self.wires,
                    Some(face) => neighbour(face)?,
                };
                (self.wires[here] != 0 && self.wires[here] == other[there]).then_some((index, self.wires[here]))
            })
            .collect()
    }
}

/// The part a player aims at. `Plug` is a pluggable's face (a facade included); `Core` and `Arm`
/// are both the pipe itself, and tell which face a pluggable held against it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Core,
    Arm(usize),
    Plug(usize),
    Wire(usize),
    Between(usize),
}

/// How far along the ray from `origin` along `direction` it enters `bounds`, if it does: in blocks,
/// 0 where the ray starts inside.
pub fn entry_distance(origin: [f64; 3], direction: [f64; 3], bounds: &Box16) -> Option<f64> {
    let (mut enter, mut exit) = (f64::NEG_INFINITY, f64::INFINITY);
    for axis in 0..3 {
        let (low, high) = (f64::from(bounds[0][axis]) / 16.0, f64::from(bounds[1][axis]) / 16.0);
        if direction[axis].abs() < 1e-9 {
            if origin[axis] < low || origin[axis] > high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - origin[axis]) / direction[axis], (high - origin[axis]) / direction[axis]);
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (exit >= enter.max(0.0)).then_some(enter.max(0.0))
}

/// The face of `bounds` the ray from the eye enters by (`BlockHitResult.getDirection` of a hit
/// on that box): its side, 0 to 5. `None` where the ray misses the box.
pub fn entry_face(origin: [f64; 3], direction: [f64; 3], bounds: &Box16) -> Option<usize> {
    let mut face = None;
    let mut latest = f64::NEG_INFINITY;
    for axis in 0..3 {
        let (low, high) = (f64::from(bounds[0][axis]) / 16.0, f64::from(bounds[1][axis]) / 16.0);
        if direction[axis].abs() < 1e-9 {
            if origin[axis] < low || origin[axis] > high {
                return None;
            }
            continue;
        }
        let (near, far) = ((low - origin[axis]) / direction[axis], (high - origin[axis]) / direction[axis]);
        // The negative face of each axis comes first among the sides: x is west and east.
        let (distance, side) = if near <= far { (near, [4, 0, 2][axis]) } else { (far, [4, 0, 2][axis] + 1) };
        // The box's face is on the axis the ray enters last; a ray from inside has no entry face.
        if distance > latest {
            (latest, face) = (distance, Some(side));
        }
    }
    face.filter(|_| latest > 1e-9)
}

/// The stretch of the ray that lies in the block's unit cell, from the eye.
fn cell(origin: [f64; 3], direction: [f64; 3]) -> (f64, f64) {
    let (mut enter, mut exit) = (0.0f64, f64::INFINITY);
    for axis in 0..3 {
        if direction[axis].abs() < 1e-9 {
            continue;
        }
        let (a, b) = (-origin[axis] / direction[axis], (1.0 - origin[axis]) / direction[axis]);
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (enter, exit.max(enter))
}

/// Which part of the pipe at `pos` the ray from the eye through the host's `hit` point meets
/// first. The host's outline holds envelopes rather than the parts themselves, so the ray goes on
/// from `hit` through the cell to the first real part; one that meets none is the core's.
/// `plug_box` gives the box of the pluggable on a face.
pub fn select(
    parts: &Parts,
    plug_box: impl Fn(usize) -> Box16,
    pos: [i32; 3],
    eye: [f64; 3],
    hit: [f64; 3],
    betweens: &[(usize, u8)],
) -> Target {
    let origin: [f64; 3] = std::array::from_fn(|axis| eye[axis] - f64::from(pos[axis]));
    let span: [f64; 3] = std::array::from_fn(|axis| hit[axis] - eye[axis]);
    let length = span.iter().map(|value| value * value).sum::<f64>().sqrt();
    if length <= f64::EPSILON {
        return Target::Core;
    }
    let direction: [f64; 3] = span.map(|value| value / length);
    let (from, to) = cell(origin, direction);
    let mut best: Option<(f64, u8, Target)> = None;
    let mut consider = |distance: Option<f64>, rank: u8, target: Target| {
        let Some(distance) = distance else { return };
        if distance < from - 1e-4 || distance > to + 1e-4 {
            return;
        }
        let better = match best {
            // On one surface an attachment wins over the pipe, as BCCE's pick does.
            None => true,
            Some((leading, leading_rank, _)) => {
                distance < leading - 1e-6 || ((distance - leading).abs() <= 1e-6 && rank > leading_rank)
            }
        };
        if better {
            best = Some((distance, rank, target));
        }
    };
    for side in 0..6 {
        if parts.plugs >> side & 1 != 0 {
            consider(entry_distance(origin, direction, &plug_box(side)), 1, Target::Plug(side));
        }
    }
    for part in 0..8 {
        if parts.wires[part] != 0 {
            consider(entry_distance(origin, direction, &wire_box(part)), 1, Target::Wire(part));
        }
    }
    for &(index, _) in betweens {
        consider(entry_distance(origin, direction, &between_box(&BETWEENS[index])), 1, Target::Between(index));
    }
    consider(entry_distance(origin, direction, &CENTER), 0, Target::Core);
    for side in 0..6 {
        if parts.joined >> side & 1 != 0 {
            consider(entry_distance(origin, direction, &arm(side)), 0, Target::Arm(side));
        }
    }
    best.map_or(Target::Core, |(_, _, target)| target)
}

/// The boxes to outline for `target`.
pub fn outline(parts: &Parts, plug_box: impl Fn(usize) -> Box16, target: Target) -> Vec<Box16> {
    match target {
        Target::Core | Target::Arm(_) => {
            let mut all = vec![CENTER];
            all.extend((0..6).filter(|side| parts.joined >> side & 1 != 0).map(arm));
            all
        }
        Target::Plug(side) => vec![plug_box(side)],
        Target::Wire(part) => vec![wire_box(part)],
        Target::Between(index) => vec![between_box(&BETWEENS[index])],
    }
}

/// The part of `target`'s kind at `side`: what a break or a pick names it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Core,
    Plug(usize),
    Wire(usize),
}

impl Piece {
    /// `BlockPipeHolder.getWirePartHit`: the corner a `Between` hit takes off (the one this pipe
    /// owns, `parts[0]`); `Between` is never kept, as it is drawn from that corner.
    pub const fn of(target: Target) -> Self {
        match target {
            Target::Core | Target::Arm(_) => Self::Core,
            Target::Plug(side) => Self::Plug(side),
            Target::Wire(part) => Self::Wire(part),
            // A segment is its corner's: taking the corner off takes the segment with it.
            Target::Between(index) => Self::Wire(BETWEENS[index].parts[0]),
        }
    }

    /// `BlockPipeHolder.getPartSideHit`: the face a pluggable held against the pipe goes on.
    /// The pipe's core takes it on the face the click hit, an arm on the arm's own side, a wire
    /// where the click hit (`face`, the host's), never where a pluggable already stands.
    pub const fn side_of(target: Target, face: usize) -> usize {
        match target {
            Target::Arm(side) | Target::Plug(side) => side,
            _ => face,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u8 = 1;
    const BLUE: u8 = 4;

    fn blocker(side: usize) -> Box16 {
        side_box(side, [4; 3], [12; 3], 2, 4)
    }

    fn corner(x: bool, y: bool, z: bool) -> usize {
        (x as usize) << 2 | (y as usize) << 1 | z as usize
    }

    #[test]
    fn boxes_match_buildcraft() {
        assert_eq!(CENTER, [[4, 4, 4], [12, 12, 12]]);
        assert_eq!(arm(2), [[4, 4, 0], [12, 12, 4]], "BOX_NORTH");
        assert_eq!(arm(1), [[4, 12, 4], [12, 16, 12]], "BOX_UP");
        assert_eq!(blocker(1), [[4, 12, 4], [12, 14, 12]], "PluggableBlocker up");
        assert_eq!(side_box(5, [3; 3], [13; 3], 0, 4), [[12, 3, 3], [16, 13, 13]], "power adaptor east");
        assert_eq!(side_box(2, [3; 3], [13; 3], 0, 2), [[3, 3, 0], [13, 13, 2]], "lens north");
        assert_eq!(side_box(4, [0; 3], [16; 3], 0, 2), [[0, 0, 0], [2, 16, 16]], "facade west");
        assert_eq!(side_box(1, [5; 3], [11; 3], 2, 4), [[5, 12, 5], [11, 14, 11]], "gate up");
    }

    #[test]
    fn wire_boxes_and_offsets_follow_enum_wire_part() {
        assert_eq!(wire_box(corner(true, true, true)), [[12, 12, 12], [13, 13, 13]]);
        assert_eq!(wire_box(corner(false, false, false)), [[3, 3, 3], [4, 4, 4]]);
        assert_eq!(wire_box(corner(true, false, true)), [[12, 3, 12], [13, 4, 13]]);
        assert_eq!(wire_offset(corner(true, false, true), 5), ([1, 0, 0], corner(false, false, true)), "east leaves the block");
        assert_eq!(wire_offset(corner(false, true, false), 4), ([-1, 0, 0], corner(true, true, false)));
        assert_eq!(wire_offset(corner(true, true, false), 4), ([0, 0, 0], corner(false, true, false)), "west of a west corner stays in the block");
        // Every corner has six neighbours: three in its own block, three in the blocks beyond.
        for part in 0..8 {
            let steps: Vec<_> = (0..6).map(|side| wire_offset(part, side)).collect();
            let inside: Vec<_> = steps.iter().filter(|(step, _)| *step == [0; 3]).map(|(_, next)| *next).collect();
            assert_eq!(inside.len(), 3, "corner {part}");
            assert_ne!(inside[0], inside[1]);
            assert_ne!(inside[1], inside[2]);
            assert_ne!(inside[0], inside[2]);
        }
    }

    #[test]
    fn segments_follow_enum_wire_between() {
        assert_eq!(BETWEENS.len(), 36);
        let edge = &BETWEENS[1];
        assert_eq!((edge.main, edge.to, edge.parts), (0, None, [corner(false, true, false), corner(true, true, false)]));
        assert_eq!(between_box(edge), [[4, 12, 3], [12, 13, 4]]);
        let leaving = &BETWEENS[12 + 5 * 4 + 2];
        assert_eq!((leaving.main, leaving.to, leaving.parts), (0, Some(5), [corner(true, false, true), corner(false, false, true)]));
        assert_eq!(between_box(leaving), [[13, 3, 12], [16, 4, 13]]);
        let up = &BETWEENS[12 + 1 * 4 + 0];
        assert_eq!(up.parts, [corner(true, true, true), corner(true, false, true)]);
        assert_eq!(between_box(up), [[12, 13, 12], [13, 16, 13]]);
    }

    #[test]
    fn segments_join_same_colour_parts_only() {
        let mut parts = Parts::default();
        parts.wires[corner(false, true, false)] = RED;
        parts.wires[corner(false, false, false)] = RED;
        assert_eq!(parts.betweens(|_| None), vec![(7, RED)], "one Y segment on the west north edge");
        parts.wires[corner(false, true, false)] = BLUE;
        assert!(parts.betweens(|_| None).is_empty(), "colours do not mix");

        parts.wires[corner(false, true, false)] = RED;
        let west = |face: usize| (face == 4).then(|| {
            let mut wires = [0u8; 8];
            wires[corner(true, false, false)] = RED;
            wires
        });
        assert_eq!(parts.betweens(west), vec![(7, RED), (12 + 4 * 4 + 3, RED)], "the west wire reaches the next block");
        let other_colour = |face: usize| (face == 4).then(|| {
            let mut wires = [0u8; 8];
            wires[corner(true, false, false)] = BLUE;
            wires
        });
        assert_eq!(parts.betweens(other_colour), vec![(7, RED)]);
    }

    #[test]
    fn a_ray_meets_the_nearest_part_and_attachments_outrank_the_core() {
        let pos = [10, 64, 10];
        let mut parts = Parts::default();
        parts.plugs = 1 << 2; // a blocker on the north face
        parts.joined = 1 << 5; // joined east
        parts.wires[corner(true, true, true)] = RED;
        let aim = |eye: [f64; 3], hit: [f64; 3]| select(&parts, blocker, pos, eye, hit, &[]);

        // The blocker's outer face is z = 10, a quarter to three quarters up and across.
        assert_eq!(aim([10.5, 64.5, 9.0], [10.5, 64.5, 10.0]), Target::Plug(2));
        // Above the blocker and below the core there is only the host's envelope.
        assert_eq!(aim([10.5, 64.0 + 3.5 / 16.0, 9.0], [10.5, 64.0 + 3.5 / 16.0, 10.0 + 3.0 / 16.0]), Target::Core);
        // The arm's end is the pipe itself.
        assert_eq!(aim([12.0, 64.5, 10.5], [11.0, 64.5, 10.5]), Target::Arm(5));
        // A wire is a 1 px cube on a core edge.
        let top = [10.0 + 12.5 / 16.0, 65.0, 10.0 + 12.5 / 16.0];
        assert_eq!(aim([top[0], 66.0, top[2]], top), Target::Wire(7));
        // Aiming at where no wire is gives the core.
        let bare = [10.0 + 10.5 / 16.0, 65.0, 10.0 + 10.5 / 16.0];
        assert_eq!(aim([bare[0], 66.0, bare[2]], bare), Target::Core);
    }

    #[test]
    fn a_wire_shows_the_faces_that_can_be_seen() {
        const SEEN: [bool; 6] = [false, true, false, true, false, true];
        // A corner alone: its three faces towards the block's corner (east, up, south for +++).
        assert_eq!(corner_faces(corner(true, true, true), &[]), SEEN);
        assert_eq!(corner_faces(corner(false, false, false), &[]), [true, false, true, false, true, false]);
        assert_eq!(corner_faces(corner(false, true, true), &[]), [false, true, false, true, true, false]);
        // The top east edge, from the +++ corner towards -z: it leaves by a face the core covers.
        let edge = (2, between_box(&BETWEENS[8]));
        assert_eq!(edge.1, [[12, 12, 4], [13, 13, 12]]);
        assert_eq!(corner_faces(corner(true, true, true), &[edge]), SEEN);
        // The segment that leaves by east from the +++ corner: the corner's east face goes.
        let leaving = (0, between_box(&BETWEENS[12 + 5 * 4]));
        assert_eq!(leaving.1, [[13, 12, 12], [16, 13, 13]]);
        assert_eq!(corner_faces(corner(true, true, true), &[leaving]), [false, true, false, true, false, false]);
        // The bottom north edge is no edge of this corner's.
        let other = (0, between_box(&BETWEENS[3]));
        assert_eq!(corner_faces(corner(true, true, true), &[other]), SEEN);
        // A segment shows its two outer faces.
        assert_eq!(segment_faces(&edge.1, 2), [false, true, false, false, false, true], "the top east edge: east and up");
        let low = between_box(&BETWEENS[12 + 4 * 4 + 3]);
        assert_eq!(low, [[0, 3, 3], [3, 4, 4]]);
        assert_eq!(segment_faces(&low, 0), [true, false, true, false, false, false], "the bottom north edge leaving west: down and north");
    }

    #[test]
    fn the_ray_goes_on_from_the_envelope_to_the_part_and_its_side_face_counts() {
        let pos = [0, 64, 0];
        let mut parts = Parts::default();
        parts.plugs = 1 << 1; // a blocker on the top face: y 12..14, x and z 4..12
        // The host's outline is a panel over the whole top face (y = 65): the hit is on the panel
        // where the blocker is not, and past it the ray meets the core's top.
        assert_eq!(select(&parts, blocker, pos, [2.0 / 16.0, 68.0, 0.5], [2.0 / 16.0, 65.0, 0.5], &[]), Target::Core);
        // On the blocker: the hit is its front face.
        assert_eq!(select(&parts, blocker, pos, [0.5, 68.0, 0.5], [0.5, 65.0, 0.5], &[]), Target::Plug(1));
        // From the side, onto the blocker's east face (x = 12/16) at a depth between 12 and 14.
        assert_eq!(
            select(&parts, blocker, pos, [4.0, 64.0 + 13.0 / 16.0, 0.5], [12.0 / 16.0, 64.0 + 13.0 / 16.0, 0.5], &[]),
            Target::Plug(1)
        );
        // A cross-block segment is picked as the corner it starts from.
        let segment = 12 + 1 * 4 + 0;
        assert_eq!(Piece::of(Target::Between(segment)), Piece::Wire(BETWEENS[segment].parts[0]));
        assert_eq!(Piece::of(Target::Plug(3)), Piece::Plug(3));
        assert_eq!(Piece::of(Target::Core), Piece::Core);
        assert_eq!(Piece::of(Target::Arm(1)), Piece::Core, "an arm is the pipe");
        assert_eq!(Piece::side_of(Target::Core, 2), 2, "the core takes on the face hit");
        assert_eq!(Piece::side_of(Target::Arm(5), 2), 5, "an arm on its own side");
        assert_eq!(Piece::side_of(Target::Plug(1), 2), 1);
        assert_eq!(Piece::side_of(Target::Wire(3), 4), 4);
        // The corner cube [12,13] on all three axes, entered from its top, then from its west side.
        let cube = wire_box(corner(true, true, true));
        let half = 12.5 / 16.0;
        assert_eq!(entry_face([half, 2.0, half], [0.0, -1.0, 0.0], &cube), Some(1), "from above: its top");
        assert_eq!(entry_face([-2.0, half, half], [1.0, 0.0, 0.0], &cube), Some(4), "from the west");
        assert_eq!(entry_face([half, half, 2.0], [0.0, 0.0, -1.0], &cube), Some(3), "from the south");
        assert_eq!(entry_face([9.0 / 16.0, 9.0 / 16.0, 0.5], [0.0, 0.0, 1.0], &cube), None, "a miss");
        assert_eq!(entry_face([half, half, half], [1.0, 0.0, 0.0], &cube), None, "from inside");
        assert_eq!(outline(&parts, blocker, Target::Core).len(), 1, "no arm: the core alone");
        parts.joined = 1 << 5;
        assert_eq!(outline(&parts, blocker, Target::Arm(5)), vec![CENTER, arm(5)], "the core and the arm");
        assert_eq!(outline(&parts, blocker, Target::Plug(1)), vec![blocker(1)]);
    }
}
