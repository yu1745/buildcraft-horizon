//! Where a fluid's faces are and which part of its sprite each shows, with nothing of Horizon in
//! it, so the numbers can be checked on the host: the six faces of a box as BCCE's
//! `FluidRenderer` lays their texture out, the tiles a face is cut into, the frame of an animated
//! still sprite, and the height a tank's fluid stands at (`RenderTank`).
#![allow(dead_code)]

/// A face's outward normal by `Direction`'s number (down, up, north, south, west, east).
pub const NORMAL: [[f64; 3]; 6] = [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];

/// Per face, seen from outside: the way the texture's u runs, and the way v runs (down the screen).
pub const AXES: [([f64; 3], [f64; 3]); 6] = [
    ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
    ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
    ([0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
];

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| a[axis] * b[axis]).sum()
}

/// A point of `face` of a box at texture coordinates `u` and `v`.
pub fn point(face: usize, min: [f64; 3], max: [f64; 3], u: f64, v: f64) -> [f64; 3] {
    let (right, down) = AXES[face];
    let plane_axis = (0..3).find(|axis| NORMAL[face][*axis] != 0.0).unwrap_or(1);
    let plane = if NORMAL[face][plane_axis] > 0.0 { max[plane_axis] } else { min[plane_axis] };
    let mut at = std::array::from_fn(|axis| right[axis] * u + down[axis] * v);
    at[plane_axis] = plane;
    at
}

/// Where the face reads `u` and `v` over the box: the sorted ends of the box along each.
pub fn span(axis: [f64; 3], min: [f64; 3], max: [f64; 3]) -> [f64; 2] {
    let mut ends = [dot(axis, min), dot(axis, max)];
    ends.sort_by(|a, b| a.total_cmp(b));
    ends
}

/// The whole of `face` of the box, top-left, bottom-left, bottom-right, top-right from outside.
pub fn corners(face: usize, min: [f64; 3], max: [f64; 3]) -> [[f64; 3]; 4] {
    let [u0, u1] = span(AXES[face].0, min, max);
    let [v0, v1] = span(AXES[face].1, min, max);
    [point(face, min, max, u0, v0), point(face, min, max, u0, v1), point(face, min, max, u1, v1), point(face, min, max, u1, v0)]
}

/// One tile of a face: its `from` and `to` in the face's texture coordinates, each between 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub from: [f64; 2],
    pub to: [f64; 2],
}

/// The tiles `face` of the box is drawn as (`renderTiledFace`): the texture repeats every block,
/// cut at whole-block lines, each part keeping its place in its tile.
pub fn tiles(face: usize, min: [f64; 3], max: [f64; 3]) -> Vec<Tile> {
    let [u0, u1] = span(AXES[face].0, min, max);
    let [v0, v1] = span(AXES[face].1, min, max);
    let mut out = Vec::new();
    for u in u0.floor() as i64..u1.ceil() as i64 {
        for v in v0.floor() as i64..v1.ceil() as i64 {
            let from = [(u0 - u as f64).max(0.0), (v0 - v as f64).max(0.0)];
            let to = [(u1 - u as f64).min(1.0), (v1 - v as f64).min(1.0)];
            if to[0] - from[0] > 1e-9 && to[1] - from[1] > 1e-9 {
                out.push(Tile { from, to });
            }
        }
    }
    out
}

/// The frame of a strip of `frames` frames, each shown for `frametime` ticks, at `time` ticks
/// (BCCE's and vanilla's `mcmeta`: `frametime: 3`).
pub fn frame(time: f64, frames: i64, frametime: f64) -> i64 {
    if frames <= 0 || frametime <= 0.0 {
        return 0;
    }
    (time / frametime).floor() as i64 % frames
}

/// The height a tank's fluid stands at (`RenderTank.render` with `FluidRenderer.renderFluid`): from
/// `low` to `high` between `y0` (the floor of the tank's box) and `y1` (its ceiling), as the share
/// `fill` of the tank's capacity. A liquid stands on the floor, a gas hangs from the ceiling.
pub fn tank_level(gas: bool, fill: f64, y0: f64, y1: f64) -> (f64, f64) {
    let fill = fill.clamp(0.0, 1.0);
    let height = y1 - y0;
    if gas { (y1 - height * fill, y1) } else { (y0, y0 + height * fill) }
}
