//! Lasers: BCCE's `BuildCraftLaserManager` and the part of `lib/client/render/laser` a laser needs.
//!
//! A laser is a square beam between two points, textured with rows of a 16x16 sprite: a cap at
//! each end, a start row, an end row, and a run of middle rows that repeat along the beam. The
//! rows come from `Type` (BCCE's `LaserType`), and BCCE's `CompiledLaserType.bakeFor` says how
//! many middle rows fit: the beam is `length` rows long (the distance divided by the laser's
//! scale), the caps and the two ends take what they take, and the middle rows repeat to fill the
//! rest, each side of the beam taking only the rows that name it. This file keeps that arithmetic
//! and draws with `BlockEntityDrawContext::quad`, the way `spikes/spike-04-quarry-lasers` did.
//!
//! **What a package calls.** A package that draws lasers picks a `Type` (`POWERS`, `marker`,
//! `stripes`, or one of the statics) and hands `draw` a `Beam`; nothing else is needed. The
//! sprites are this package's: `tools/wp01_laser.py` copies BCCE's `lasers/` folder to
//! `assets/buildcraftcore/textures/block/lasers/` and adds the atlas source that reads it.
//!
//! **Brightness.** BCCE lights a laser from the block it is at (`LaserRenderer_BC8.computeLightmap`
//! with `minBlockLight`, 15 for a box's edges), so a beam in the dark is dark. `Beam::lit` takes
//! the lightmap a package wants; `FULL_BRIGHT` is BCCE's `minBlockLight = 15`.
//!
//! **What is not here.** BCCE caches compiled lasers in a 5-second Guava cache and draws them
//! through vertex formats of its own (`FORMAT_LESS`, `FORMAT_ALL`); Horizon draws a mod's quads
//! through the block entity's own pass and caches them with `draw.keep()`, so there is no cache to
//! port. The additive glow pipeline of `spike-04`'s box edges belongs to the package that draws
//! boxes (19); a beam is drawn from the block atlas with no pipeline of its own, as BCCE draws it.

use mod_api::*;

/// `LightCoords.FULL_BRIGHT`: the lightmap of a beam BCCE lights to 15.
pub const FULL_BRIGHT: u32 = 0xf0_00_f0;

/// BCCE's `LaserSide`: the four sides of a beam, each taking the rows that name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    /// BCCE's `LEFT`, `+Z`.
    Left,
    /// BCCE's `RIGHT`, `-Z`.
    Right,
}

const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

/// BCCE's `LaserRow`: a rectangle of a sprite, and the sides of a beam it may cover.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub u_min: f32,
    pub v_min: f32,
    pub u_max: f32,
    pub v_max: f32,
    /// The sides this row may cover; `None` is BCCE's `LaserSide.VALUES`, every side.
    pub sides: Option<[Side; 2]>,
}

impl Row {
    /// A row of a 16-texel sprite, on every side.
    pub const fn new(u_min: f32, v_min: f32, u_max: f32, v_max: f32) -> Self {
        Self { u_min, v_min, u_max, v_max, sides: None }
    }

    /// A row of a 16-texel sprite on two sides only (BCCE's `LaserRow(..., LaserSide, LaserSide)`).
    pub const fn on(u_min: f32, v_min: f32, u_max: f32, v_max: f32, a: Side, b: Side) -> Self {
        Self { u_min, v_min, u_max, v_max, sides: Some([a, b]) }
    }

    /// Its width and height in texels.
    pub fn size(&self) -> (f32, f32) {
        (self.u_max - self.u_min, self.v_max - self.v_min)
    }

    fn covers(&self, side: Side) -> bool {
        self.sides.is_none_or(|sides| sides.contains(&side))
    }

    /// The uv rectangle `quad` takes, `from` and `to` running along the row (0 to 1 of it). A
    /// `quad` reads its uv in texels of 16 per side, which is how BCCE writes a `LaserRow`.
    fn uv(&self, from: f32, to: f32) -> [f32; 4] {
        let u = |between: f32| self.u_min * (1.0 - between) + self.u_max * between;
        [u(from), self.v_min, u(to), self.v_max]
    }
}

/// BCCE's `LaserType`: the caps, the two ends and the rows a beam's middle cycles through.
#[derive(Clone, Copy, Debug)]
pub struct Type {
    pub cap_start: Row,
    pub start: Row,
    pub middle: &'static [Row],
    pub end: Row,
    pub cap_end: Row,
    /// The sprite every row above is a rectangle of.
    pub sprite: &'static str,
}

impl Type {
    /// The rows `side` may cover, in order (BCCE's `CompiledLaserType.rows`).
    fn rows(&self, side: Side) -> Vec<Row> {
        self.middle.iter().copied().filter(|row| row.covers(side)).collect()
    }

    /// The width and height of the middle rows, which is the beam's thickness.
    fn middle_size(&self) -> (f32, f32) {
        self.middle.first().map(Row::size).unwrap_or((0.0, 0.0))
    }
}

/// A beam to draw: BCCE's `LaserData_BC8`.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub kind: &'static Type,
    pub start: [f32; 3],
    pub end: [f32; 3],
    /// BCCE's `scale`: how long one texel row is, in blocks (1/16 is one row a block).
    pub scale: f32,
    /// The lightmap; `FULL_BRIGHT` for BCCE's `minBlockLight = 15`.
    pub light: u32,
    /// Whether both windings are drawn (BCCE's `doubleFace`).
    pub double_face: bool,
}

impl Beam {
    /// A beam between two points in blocks, one row a block, lit as BCCE lights a box's edges.
    pub fn new(kind: &'static Type, start: [f32; 3], end: [f32; 3]) -> Self {
        // BCCE's `LaserData_BC8` constructor: `doubleFace = false`. Its laser render state
        // disables cull, so one winding is visible from both sides and the duplicate that
        // `doubleFace` adds only z-fights.
        Self { kind, start, end, scale: 1.0 / 16.0, light: FULL_BRIGHT, double_face: false }
    }

    /// The same beam drawn at `light`.
    pub fn lit(mut self, light: u32) -> Self {
        self.light = light;
        self
    }

    /// The same beam at BCCE's `scale`.
    pub fn scaled(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Draw both windings (BCCE's `doubleFace`, used by a package that needs it).
    pub fn double_face(mut self, double: bool) -> Self {
        self.double_face = double;
        self
    }
}

/// One textured quad of a beam, in world space: `uv` is four texel coordinates of a 16-texel
/// sprite (BCCE's `LaserRow` form).
#[derive(Clone, Copy, Debug)]
pub struct Quad {
    pub corners: [[f32; 3]; 4],
    pub uv: [f32; 4],
}

/// Bakes `beam` as `LaserRenderer_BC8` does: the two caps, the two ends, then the middle rows of
/// each side, all in world space. The caller draws them with whichever context it has.
pub fn bake(beam: Beam) -> Vec<Quad> {
    // `LaserContext`: `Vec3 delta = data.start.subtract(data.end)` — from the end towards the
    // start, which is the direction the beam's own +x is turned away from.
    let delta: [f32; 3] = std::array::from_fn(|axis| beam.start[axis] - beam.end[axis]);
    let real_length = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    if real_length < 1e-4 {
        return Vec::new();
    }
    let (middle_width, middle_height) = beam.kind.middle_size();
    if middle_width <= 0.0 {
        return Vec::new();
    }
    // `LaserContext`: the beam runs along +x of its own frame, turned by two angles and scaled.
    let length = real_length / beam.scale;
    let angle_z = std::f32::consts::PI - delta[2].atan2(delta[0]);
    let horizontal = (real_length * real_length - delta[1] * delta[1]).max(0.0).sqrt();
    let angle_y = if delta[0] == 0.0 && delta[2] == 0.0 {
        if delta[1] < 0.0 { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 }
    } else {
        -delta[1].atan2(horizontal)
    };
    let frame = frame(angle_y, angle_z);
    let to_world = |local: [f32; 3]| -> [f32; 3] {
        let scaled: [f32; 3] = local.map(|value| value * beam.scale);
        std::array::from_fn(|axis| {
            beam.start[axis]
                + frame[axis][0] * scaled[0]
                + frame[axis][1] * scaled[1]
                + frame[axis][2] * scaled[2]
        })
    };
    let (start_width, _) = beam.kind.start.size();
    let (end_width, _) = beam.kind.end.size();
    // The caps: a square across the beam at each end.
    let mut drawn = Vec::new();
    for (row, at) in [(beam.kind.cap_start, 0.0f32), (beam.kind.cap_end, length)] {
        let height = row.size().1;
        let hh = height / 2.0;
        let corners = if at == 0.0 {
            [[at, hh, hh], [at, hh, -hh], [at, -hh, -hh], [at, -hh, hh]]
        } else {
            [[at, -hh, hh], [at, -hh, -hh], [at, hh, -hh], [at, hh, hh]]
        };
        drawn.push(Quad { corners: corners.map(&to_world), uv: row.uv(0.0, 1.0) });
    }
    // The ends, then the middle rows: as many as fill what the ends leave (`bakeFor`).
    let room = (length - start_width - end_width).max(0.0);
    let mut middle_count = (room / middle_width).floor();
    if room - middle_width * middle_count > 0.0 {
        middle_count += 1.0;
    }
    let middle_count = middle_count as usize;
    let ends = length - middle_width * middle_count as f32;
    let (start_length, end_length) = if start_width > 0.0 && end_width > 0.0 {
        let ratio = start_width / end_width;
        (ends / 2.0 * ratio, ends / 2.0 / ratio)
    } else if start_width <= 0.0 {
        (0.0, ends)
    } else {
        (ends, 0.0)
    };
    if start_length > 0.0 {
        let uv = beam.kind.start.uv(1.0 - start_length / start_width, 1.0);
        for side in SIDES {
            drawn.push(side_quad(to_world, side, 0.0, start_length, middle_height, uv));
        }
    }
    if end_length > 0.0 {
        let from = length - end_length;
        let uv = beam.kind.end.uv(0.0, end_length / end_width);
        for side in SIDES {
            drawn.push(side_quad(to_world, side, from, length, middle_height, uv));
        }
    }
    for side in SIDES {
        let rows = beam.kind.rows(side);
        if rows.is_empty() {
            continue;
        }
        for index in 0..middle_count {
            let row = rows[index % rows.len()];
            let from = start_length + middle_width * index as f32;
            drawn.push(side_quad(to_world, side, from, from + middle_width, middle_height, row.uv(0.0, 1.0)));
        }
    }
    drawn
}

/// One side of a beam from `from` to `to` along it, `height` texels tall, textured with `uv`.
fn side_quad(
    to_world: impl Fn([f32; 3]) -> [f32; 3],
    side: Side,
    from: f32,
    to: f32,
    height: f32,
    uv: [f32; 4],
) -> Quad {
    let h = height / 2.0;
    // The corners run round the beam as `CompiledLaserRow` writes them.
    let corners = match side {
        Side::Top => [[from, h, -h], [from, h, h], [to, h, h], [to, h, -h]],
        Side::Bottom => [[to, -h, -h], [to, -h, h], [from, -h, h], [from, -h, -h]],
        Side::Left => [[from, -h, -h], [from, h, -h], [to, h, -h], [to, -h, -h]],
        Side::Right => [[to, -h, h], [to, h, h], [from, h, h], [from, -h, h]],
    };
    Quad { corners: corners.map(&to_world), uv }
}

/// Draws a baked beam with a block entity's context; says how many quads it drew.
pub fn draw(draw: &mut dyn BlockEntityDrawContext, beam: Beam) -> usize {
    draw.set_light(beam.light);
    let mut drawn = 0;
    for quad in bake(beam) {
        drawn += usize::from(draw.quad(beam.kind.sprite, quad.corners, quad.uv, 0xFF_FF_FF));
        if beam.double_face {
            // The same side seen from inside the beam: wound the other way.
            let flipped = [quad.corners[3], quad.corners[2], quad.corners[1], quad.corners[0]];
            let uv = quad.uv;
            drawn += usize::from(draw.quad(beam.kind.sprite, flipped, [uv[2], uv[3], uv[0], uv[1]], 0xFF_FF_FF));
        }
    }
    drawn
}

/// `LaserContext`'s rotation, taking the beam's own axes to the world's.
///
/// BCCE builds `q = Ry(angleZ) * Rz(angleY)` — the quaternion of `angleZ` about Y, times the one
/// of `angleY` about Z, since `q.mul(other)` post-multiplies and `Matrix3f.rotate` composes after
/// the scale. A local point is therefore turned by `Rz(angleY)` first and `Ry(angleZ)` second,
/// then scaled and moved to `start`.
fn frame(angle_y: f32, angle_z: f32) -> [[f32; 3]; 3] {
    let (sy, cy) = (angle_y.sin(), angle_y.cos());
    let (sz, cz) = (angle_z.sin(), angle_z.cos());
    [
        [cz * cy, -cz * sy, sz],
        [sy, cy, 0.0],
        [-sz * cy, sz * sy, cz],
    ]
}

/// BCCE's `BuildCraftLaserManager.MARKER_VOLUME_CONNECTED`: a two-texel band, six middle rows.
pub static MARKER_VOLUME_CONNECTED: Type = Type {
    cap_start: Row::new(0.0, 0.0, 2.0, 2.0),
    start: Row::new(0.0, 0.0, 16.0, 2.0),
    middle: &[
        Row::new(0.0, 2.0, 16.0, 4.0),
        Row::new(0.0, 4.0, 16.0, 6.0),
        Row::new(0.0, 6.0, 16.0, 8.0),
        Row::new(0.0, 8.0, 16.0, 10.0),
        Row::new(0.0, 10.0, 16.0, 12.0),
        Row::new(0.0, 12.0, 16.0, 14.0),
    ],
    end: Row::new(0.0, 14.0, 16.0, 16.0),
    cap_end: Row::new(14.0, 14.0, 16.0, 16.0),
    sprite: "buildcraftcore:block/lasers/marker_volume_connected",
};

/// `MARKER_PATH_CONNECTED`: a three-texel band whose middle rows each cover two sides.
pub static MARKER_PATH_CONNECTED: Type = Type {
    cap_start: Row::new(0.0, 0.0, 3.0, 3.0),
    start: Row::new(0.0, 0.0, 16.0, 3.0),
    middle: &[
        Row::on(0.0, 4.0, 16.0, 7.0, Side::Top, Side::Bottom),
        Row::on(0.0, 8.0, 16.0, 11.0, Side::Left, Side::Right),
    ],
    end: Row::new(0.0, 12.0, 16.0, 15.0),
    cap_end: Row::new(13.0, 12.0, 16.0, 15.0),
    sprite: "buildcraftcore:block/lasers/marker_path_connected",
};

/// `MARKER_VOLUME_POSSIBLE`: a one-texel band, fourteen middle rows.
pub static MARKER_VOLUME_POSSIBLE: Type = Type {
    cap_start: Row::new(0.0, 0.0, 1.0, 1.0),
    start: Row::new(0.0, 0.0, 16.0, 1.0),
    middle: &[
        Row::new(0.0, 1.0, 16.0, 2.0),
        Row::new(0.0, 2.0, 16.0, 3.0),
        Row::new(0.0, 3.0, 16.0, 4.0),
        Row::new(0.0, 4.0, 16.0, 5.0),
        Row::new(0.0, 5.0, 16.0, 6.0),
        Row::new(0.0, 6.0, 16.0, 7.0),
        Row::new(0.0, 7.0, 16.0, 8.0),
        Row::new(0.0, 8.0, 16.0, 9.0),
        Row::new(0.0, 9.0, 16.0, 10.0),
        Row::new(0.0, 10.0, 16.0, 11.0),
        Row::new(0.0, 11.0, 16.0, 12.0),
        Row::new(0.0, 12.0, 16.0, 13.0),
        Row::new(0.0, 13.0, 16.0, 14.0),
        Row::new(0.0, 14.0, 16.0, 15.0),
    ],
    end: Row::new(0.0, 15.0, 16.0, 16.0),
    cap_end: Row::new(15.0, 15.0, 16.0, 16.0),
    sprite: "buildcraftcore:block/lasers/marker_volume_possible",
};

/// `MARKER_VOLUME_SIGNAL`: `MARKER_VOLUME_CONNECTED`'s rows over another sprite.
pub static MARKER_VOLUME_SIGNAL: Type = Type {
    sprite: "buildcraftcore:block/lasers/marker_volume_signal",
    ..MARKER_VOLUME_CONNECTED
};

/// `MARKER_PATH_POSSIBLE`: `MARKER_VOLUME_POSSIBLE`'s rows over the path-possible sprite.
pub static MARKER_PATH_POSSIBLE: Type = Type {
    sprite: "buildcraftcore:block/lasers/marker_path_possible",
    ..MARKER_VOLUME_POSSIBLE
};

/// `MARKER_DEFAULT_POSSIBLE`: the same rows over the default sprite.
pub static MARKER_DEFAULT_POSSIBLE: Type = Type {
    sprite: "buildcraftcore:block/lasers/marker_default_possible",
    ..MARKER_VOLUME_POSSIBLE
};

/// `STRIPES_READ`: `MARKER_VOLUME_CONNECTED`'s rows over the read stripes.
pub static STRIPES_READ: Type = Type {
    sprite: "buildcraftcore:block/lasers/stripes_read",
    ..MARKER_VOLUME_CONNECTED
};

/// `STRIPES_WRITE`.
pub static STRIPES_WRITE: Type = Type {
    sprite: "buildcraftcore:block/lasers/stripes_write",
    ..MARKER_VOLUME_CONNECTED
};

/// `STRIPES_WRITE_DIRECTION`: the path rows over the direction stripes.
pub static STRIPES_WRITE_DIRECTION: Type = Type {
    sprite: "buildcraftcore:block/lasers/stripes_write_direction",
    ..MARKER_PATH_CONNECTED
};

/// `POWER_LOW`: red.
pub static POWER_LOW: Type = Type {
    sprite: "buildcraftcore:block/lasers/power_low",
    ..MARKER_VOLUME_POSSIBLE
};

/// `POWER_MED`: yellow.
pub static POWER_MED: Type = Type {
    sprite: "buildcraftcore:block/lasers/power_med",
    ..MARKER_VOLUME_POSSIBLE
};

/// `POWER_HIGH`: green.
pub static POWER_HIGH: Type = Type {
    sprite: "buildcraftcore:block/lasers/power_high",
    ..MARKER_VOLUME_POSSIBLE
};

/// `POWER_FULL`: blue.
pub static POWER_FULL: Type = Type {
    sprite: "buildcraftcore:block/lasers/power_full",
    ..MARKER_VOLUME_POSSIBLE
};

/// BCCE's `BuildCraftLaserManager.POWERS`: red to blue by the power a laser carries.
pub static POWERS: [&'static Type; 4] = [&POWER_LOW, &POWER_MED, &POWER_HIGH, &POWER_FULL];

/// The beam a package draws for `power` (`0` to `1` of what a laser may carry): BCCE's
/// `POWERS[(int) (power * 3.99)]`, red under a third, blue above three quarters.
pub fn power(power: f32) -> &'static Type {
    let index = (power.clamp(0.0, 1.0) * 3.99) as usize;
    POWERS[index.min(3)]
}

/// A marker's type by BCCE's name, or `None` for a name it has no sprite for.
pub fn marker(kind: &str) -> Option<&'static Type> {
    Some(match kind {
        "volume_connected" => &MARKER_VOLUME_CONNECTED,
        "volume_possible" => &MARKER_VOLUME_POSSIBLE,
        "volume_signal" => &MARKER_VOLUME_SIGNAL,
        "path_connected" => &MARKER_PATH_CONNECTED,
        "path_possible" => &MARKER_PATH_POSSIBLE,
        "default_possible" => &MARKER_DEFAULT_POSSIBLE,
        _ => return None,
    })
}

/// A stripe laser's type by BCCE's name, or `None`.
pub fn stripes(kind: &str) -> Option<&'static Type> {
    Some(match kind {
        "read" => &STRIPES_READ,
        "write" => &STRIPES_WRITE,
        "write_direction" => &STRIPES_WRITE_DIRECTION,
        _ => return None,
    })
}
