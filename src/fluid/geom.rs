//! Where a fluid's faces are and which part of its sprite each shows, with nothing of Horizon in
//! it, so it is checked on the host: the six faces of a box as BCCE's `FluidRenderer.renderFluid`
//! lays them out, the height a tank's fluid stands at (`RenderTank.render`), and the strip a GUI
//! tank fills (`GuiUtil.drawFluid`).
//!
//! `FluidRenderer` emits each face as four vertices, each with its place in the still sprite:
//! `TexMap.apply` turns the vertex's position into texture coordinates (`XZ`, `ZY` or `XY`),
//! `invertU` and `invertV` mirror them, and the sprite maps 0 to 1 onto itself. A quad of the
//! game's (`BlockEntityDrawContext::quad`) takes its corners with a rectangle of the sprite,
//! the first corner at the rectangle's top left and the rest round it clockwise, so each face
//! here is the same four vertices, starting where that rectangle begins. Five faces read the
//! sprite as it is. BCCE's west face mirrors it horizontally (`invertU` on `ZY`), which no
//! rectangle of the same sprite and winding gives, so it reads a mirror copy: `mirror` says so.

/// A face's outward normal by `Direction`'s number (down, up, north, south, west, east).
pub const NORMAL: [[f64; 3]; 6] = [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];

pub const DOWN: usize = 0;
pub const UP: usize = 1;
pub const NORTH: usize = 2;
pub const SOUTH: usize = 3;
pub const WEST: usize = 4;
pub const EAST: usize = 5;

/// One face of a fluid box, as `FluidRenderer` lays it out and a quad of the game's takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// The four vertices, in BCCE's order round the face, starting at the sprite rectangle's
    /// top left corner.
    pub corners: [[f64; 3]; 4],
    /// The rectangle of the sprite the face reads: `u0, v0, u1, v1`, in texels of 16 per block.
    pub uv: [f64; 4],
    /// The face reads the sprite mirrored horizontally (a `<sprite>_mirror` sprite).
    pub mirror: bool,
}

/// The face `face` of the box from `min` to `max`, or `None` when it has no area (`renderFluid`
/// of a fluid standing at the box's floor: its top face is not worth drawing). The box must
/// stand in one block, 0 to 1 on each axis, as `FluidRenderer`'s must.
pub fn face(face: usize, min: [f64; 3], max: [f64; 3]) -> Option<Face> {
    let [xs, ys, zs] = min;
    let [xb, yb, zb] = max;
    let [x0, x1, z0, z1] = [xs.min(xb), xs.max(xb), zs.min(zb), zs.max(zb)];
    let [yl, yh] = [ys.min(yb), ys.max(yb)];
    // Corner order and UV rectangle per face; see the module doc.
    let quad: ([[f64; 3]; 4], [f64; 4], bool) = match face {
        DOWN => ([[x0, ys, z1], [x0, ys, z0], [x1, ys, z0], [x1, ys, z1]], [x0, 1.0 - z1, x1, 1.0 - z0], false),
        UP => ([[x0, yb, z0], [x0, yb, z1], [x1, yb, z1], [x1, yb, z0]], [x0, z0, x1, z1], false),
        NORTH => ([[x1, yb, z0], [x1, ys, z0], [x0, ys, z0], [x0, yb, z0]], [1.0 - x1, 1.0 - yb, 1.0 - x0, 1.0 - ys], false),
        SOUTH => ([[x0, yb, z1], [x0, ys, z1], [x1, ys, z1], [x1, yb, z1]], [x0, 1.0 - yb, x1, 1.0 - ys], false),
        WEST => ([[x0, yb, z0], [x0, ys, z0], [x0, ys, z1], [x0, yb, z1]], [z0, 1.0 - yb, z1, 1.0 - ys], true),
        EAST => ([[x1, yb, z1], [x1, ys, z1], [x1, ys, z0], [x1, yb, z0]], [1.0 - z1, 1.0 - yb, 1.0 - z0, 1.0 - ys], false),
        _ => return None,
    };
    let (corners, [u0, v0, u1, v1], mirror) = quad;
    let uv = [u0 * 16.0, v0 * 16.0, u1 * 16.0, v1 * 16.0];
    let horizontal = matches!(face, UP | DOWN);
    let wide = if horizontal { x1 - x0 > 1e-9 && z1 - z0 > 1e-9 } else { yh - yl > 1e-9 && if matches!(face, NORTH | SOUTH) { x1 - x0 > 1e-9 } else { z1 - z0 > 1e-9 } };
    (wide && uv[2] > uv[0] && uv[3] > uv[1]).then_some(Face { corners, uv, mirror })
}

/// The height a tank's fluid stands at (`FluidRenderer.renderFluid`): the box it fills between
/// the floor `y0` and the ceiling `y1` of the tank's box, as the share `fill` of the tank's
/// capacity. A liquid stands on the floor, a gas hangs from the ceiling.
pub fn tank_level(gas: bool, fill: f64, y0: f64, y1: f64) -> (f64, f64) {
    let fill = if fill.is_finite() { fill.clamp(0.0, 1.0) } else { 0.0 };
    let height = y1 - y0;
    if gas { (y0 + (1.0 - fill) * height, y1) } else { (y0, y0 + fill * height) }
}

/// `MathUtil.interp`: `a + (b - a) * t` without rounding, as `lerp` has it.
pub fn interp(t: f64, a: f64, b: f64) -> f64 {
    a + (b - a) * t
}

/// The frame of an animated sprite at `time` ticks: `(time / frametime)` modulo `frames`, as the
/// game's own animated-texture clock has it. A strip that is not animated is frame 0. Never
/// negative and never past the strip, so an out-of-range clock or a bad `mcmeta` reads a frame
/// that exists.
pub fn frame(time: f64, frames: i64, frametime: f64) -> i64 {
    if frames <= 1 || !(frametime > 0.0) || !time.is_finite() {
        return 0;
    }
    let index = (time.max(0.0) / frametime).floor() as i64;
    index.rem_euclid(frames)
}

/// The rectangle a GUI tank fills (`GuiUtil.drawFluid`): `height = amount * rect.height /
/// capacity` of the area `x, y, w, h`, on its floor for a liquid and under its ceiling for a gas.
/// `None` for no fluid, no capacity or a negative amount.
pub fn gui_level(gas: bool, amount: u64, capacity: u64, rect: [f64; 4]) -> Option<[f64; 4]> {
    let [x, y, w, h] = rect;
    if amount == 0 || capacity == 0 {
        return None;
    }
    let height = amount as f64 * h / capacity as f64;
    Some(if gas { [x, y + height, w, -height] } else { [x, y + h, w, -height] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_faces_are_fluidrenderer_s() {
        // BCCE's vertices for a box from (0.13, 0.01, 0.13) to (0.86, 0.99, 0.86), by face.
        let min = [0.13, 0.01, 0.13];
        let max = [0.86, 0.99, 0.86];
        let up = face(UP, min, max).unwrap();
        assert_eq!(up.corners, [[0.13, 0.99, 0.13], [0.13, 0.99, 0.86], [0.86, 0.99, 0.86], [0.86, 0.99, 0.13]]);
        // `vertex(xs, yb, zb); vertex(xb, yb, zb); vertex(xb, yb, zs); vertex(xs, yb, zs)`: the
        // same four, round once.
        assert_eq!(up.uv, [0.13 * 16.0, 0.13 * 16.0, 0.86 * 16.0, 0.86 * 16.0]);
        assert!(!up.mirror);
        let down = face(DOWN, min, max).unwrap();
        assert_eq!(down.corners, [[0.13, 0.01, 0.86], [0.13, 0.01, 0.13], [0.86, 0.01, 0.13], [0.86, 0.01, 0.86]]);
        assert_eq!(down.uv, [0.13 * 16.0, (1.0 - 0.86) * 16.0, 0.86 * 16.0, (1.0 - 0.13) * 16.0]);
        let west = face(WEST, min, max).unwrap();
        assert_eq!(west.corners, [[0.13, 0.99, 0.13], [0.13, 0.01, 0.13], [0.13, 0.01, 0.86], [0.13, 0.99, 0.86]]);
        assert!(west.mirror, "invertU on ZY mirrors the sprite");
        assert_eq!(west.uv, [0.13 * 16.0, (1.0 - 0.99) * 16.0, 0.86 * 16.0, (1.0 - 0.01) * 16.0]);
        let east = face(EAST, min, max).unwrap();
        assert_eq!(east.corners, [[0.86, 0.99, 0.86], [0.86, 0.01, 0.86], [0.86, 0.01, 0.13], [0.86, 0.99, 0.13]]);
        assert_eq!(east.uv, [(1.0 - 0.86) * 16.0, (1.0 - 0.99) * 16.0, (1.0 - 0.13) * 16.0, (1.0 - 0.01) * 16.0]);
        let north = face(NORTH, min, max).unwrap();
        assert_eq!(north.corners, [[0.86, 0.99, 0.13], [0.86, 0.01, 0.13], [0.13, 0.01, 0.13], [0.13, 0.99, 0.13]]);
        let south = face(SOUTH, min, max).unwrap();
        assert_eq!(south.corners, [[0.13, 0.99, 0.86], [0.13, 0.01, 0.86], [0.86, 0.01, 0.86], [0.86, 0.99, 0.86]]);
    }

    #[test]
    fn every_face_is_wound_as_bcce_winds_it_and_reads_its_rectangle_in_order() {
        // For every face and a few boxes: the four vertices are FluidRenderer's four in their
        // cyclic order, and each vertex's texture coordinates, computed as `TexMap.apply` does,
        // are the rectangle's top left, bottom left, bottom right and top right (of the mirror
        // sprite where the face mirrors).
        let texel = |face: usize, [x, y, z]: [f64; 3]| -> [f64; 2] {
            match face {
                UP | DOWN => [x, if face == DOWN { 1.0 - z } else { z }],
                WEST | EAST => [1.0 - z, 1.0 - y],
                SOUTH => [x, 1.0 - y],
                _ => [1.0 - x, 1.0 - y],
            }
        };
        for min in [[0.0; 3], [0.125, 0.0625, 0.125], [0.13, 0.01, 0.13]] {
            for max in [[1.0; 3], [0.875, 1.0, 0.875], [0.86, 0.6, 0.86]] {
                for kind in 0..6 {
                    let Some(face) = face(kind, min, max) else { continue };
                    let corners = face.corners.map(|corner| texel(kind, corner).map(|value| value * 16.0));
                    let [u0, v0, u1, v1] = face.uv;
                    for (index, place) in corners.iter().enumerate() {
                        let want = match index {
                            0 => [u0, v0],
                            1 => [u0, v1],
                            2 => [u1, v1],
                            _ => [u1, v0],
                        };
                        for axis in 0..2 {
                            let got = if face.mirror && axis == 0 { 16.0 - place[0] } else { place[axis] };
                            assert!((got - want[axis]).abs() < 1e-9, "face {kind} corner {index} axis {axis}: {got} vs {}", want[axis]);
                        }
                    }
                    // BCCE's cyclic order: its vertices A, B, C, D are these four, rotated.
                    let bcce = bcce_vertices(kind, min, max);
                    assert_eq!(face.corners.len(), bcce.len());
                    let rotated = (0..4).map(|start| std::array::from_fn::<[f64; 3], 4, _>(|index| bcce[(start + index) % 4])).collect::<Vec<_>>();
                    assert!(rotated.contains(&face.corners), "face {kind}: not FluidRenderer's order");
                }
            }
        }
    }

    /// `renderFluidInteral`'s four vertices of a face, in the order it emits them.
    fn bcce_vertices(kind: usize, [xs, ys, zs]: [f64; 3], [xb, yb, zb]: [f64; 3]) -> Vec<[f64; 3]> {
        match kind {
            UP => vec![[xs, yb, zb], [xb, yb, zb], [xb, yb, zs], [xs, yb, zs]],
            DOWN => vec![[xs, ys, zs], [xb, ys, zs], [xb, ys, zb], [xs, ys, zb]],
            WEST => vec![[xs, ys, zs], [xs, ys, zb], [xs, yb, zb], [xs, yb, zs]],
            EAST => vec![[xb, yb, zs], [xb, yb, zb], [xb, ys, zb], [xb, ys, zs]],
            NORTH => vec![[xs, yb, zs], [xb, yb, zs], [xb, ys, zs], [xs, ys, zs]],
            _ => vec![[xs, ys, zb], [xb, ys, zb], [xb, yb, zb], [xs, yb, zb]],
        }
    }

    #[test]
    fn a_liquid_stands_on_the_floor_and_a_gas_hangs_from_the_ceiling() {
        let (low, high) = tank_level(false, 0.5, 0.01, 0.99);
        assert_eq!((low, high), (0.01, 0.5));
        let (low, high) = tank_level(true, 0.5, 0.01, 0.99);
        assert_eq!((low, high), (0.5, 0.99));
        assert_eq!(tank_level(true, 2.0, 0.0, 1.0), (0.0, 1.0), "beyond full is full");
        assert_eq!(tank_level(false, -1.0, 0.0, 1.0), (0.0, 0.0));
        assert!(face(UP, [0.1, 0.0, 0.1], [0.9, 0.0, 0.9]).is_some(), "a flat top still has area; RenderTank draws nothing at all for 0 mB");
        assert!(face(UP, [0.1, 0.0, 0.1], [0.9, 0.5, 0.9]).is_some());
    }

    #[test]
    fn a_sprite_shows_frame_by_frame_and_wraps() {
        assert_eq!(frame(0.0, 32, 3.0), 0);
        assert_eq!(frame(2.9, 32, 3.0), 0);
        assert_eq!(frame(3.0, 32, 3.0), 1);
        assert_eq!(frame(95.0, 32, 3.0), 31);
        assert_eq!(frame(96.0, 32, 3.0), 0, "wraps after the last frame");
        assert_eq!(frame(95.5, 32, 3.0), 31, "a partial tick stays on the frame");
        assert_eq!(frame(-5.0, 32, 3.0), 0, "a clock before zero");
        assert_eq!(frame(10.0, 1, 3.0), 0, "a still sprite");
        assert_eq!(frame(10.0, 32, 0.0), 0, "a frametime of zero");
        assert_eq!(frame(f64::NAN, 32, 3.0), 0);
    }

    #[test]
    fn a_gui_tank_fills_a_share_of_its_height() {
        assert_eq!(gui_level(false, 500, 1000, [10.0, 20.0, 12.0, 48.0]), Some([10.0, 68.0, 12.0, -24.0]));
        assert_eq!(gui_level(true, 500, 1000, [10.0, 20.0, 12.0, 48.0]), Some([10.0, 44.0, 12.0, -24.0]));
        assert_eq!(gui_level(false, 0, 1000, [10.0, 20.0, 12.0, 48.0]), None);
        assert_eq!(gui_level(false, 5, 0, [10.0, 20.0, 12.0, 48.0]), None);
    }
}
