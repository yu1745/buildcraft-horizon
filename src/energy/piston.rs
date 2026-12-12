//! The client side of an engine: `ClientPistonAnimation`, the piston's travel and the turn
//! that points a model drawn facing up another way. Host independent.

/// `ClientPistonAnimation`: the client's guess at the server's piston between its updates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PistonAnimation {
    pub has_snapshot: bool,
    pub bottom_pause: bool,
    pub phase_error: f32,
}

impl PistonAnimation {
    const MAX_CORRECTION_FRACTION: f32 = 0.125;

    /// `synchronize`: takes the server's phase, and remembers how far the client was off.
    pub fn synchronize(&mut self, phase: f32, server_phase: f32, pumping: bool) -> f32 {
        if !server_phase.is_finite() {
            return phase;
        }
        let server_phase = server_phase.clamp(0.0, 1.0);
        let server_phase = if server_phase == 1.0 { 0.0 } else { server_phase };
        if !self.has_snapshot {
            self.has_snapshot = true;
            self.bottom_pause = false;
            self.phase_error = 0.0;
            return server_phase;
        }
        if pumping {
            self.phase_error = server_phase - phase;
            if self.phase_error > 0.5 {
                self.phase_error -= 1.0;
            } else if self.phase_error < -0.5 {
                self.phase_error += 1.0;
            }
        } else {
            self.phase_error = 0.0;
            self.bottom_pause = false;
        }
        phase
    }

    /// `tick`: one client tick at `speed` of a stroke.
    pub fn tick(&mut self, phase: f32, pumping: bool, speed: f64) -> f32 {
        let phase = if !phase.is_finite() || !(0.0..1.0).contains(&phase) {
            0.0
        } else {
            phase
        };
        let speed = if !speed.is_finite() || speed <= 0.0 {
            0.01
        } else {
            speed.min(0.25)
        };
        if !pumping {
            self.bottom_pause = false;
            self.phase_error = 0.0;
            // Return to the nearer bottom without crossing the top.
            if phase > 0.5 {
                let next = phase + speed as f32;
                return if next >= 1.0 { 0.0 } else { next };
            }
            return (phase - speed as f32).max(0.0);
        }
        if self.bottom_pause {
            self.bottom_pause = false;
            return 0.0;
        }
        // A one tick dead band absorbs packet jitter; a larger error is worked off slowly so
        // the piston never turns back.
        let correction = (self.phase_error.abs() - speed as f32)
            .max(0.0)
            .min(speed as f32 * Self::MAX_CORRECTION_FRACTION)
            .copysign(self.phase_error);
        self.phase_error -= correction;
        let next = phase + speed as f32 + correction;
        if next >= 1.0 {
            self.bottom_pause = true;
            return 0.0;
        }
        next
    }
}

/// `computeRenderProgress`: 0 at the bottom, near 1 at the top, back to 0 at the end.
pub fn render_progress(progress: f32) -> f32 {
    if progress > 0.5 {
        (1.0 - progress) * (8.0 * 2.0 - 0.01) * 0.125
    } else {
        progress * (8.0 * 2.0 - 0.01) * 0.125
    }
}

/// The travel of the piston head in blocks: `offset` is `render_progress * 0.5`.
pub fn head_offset(progress: f32) -> f32 {
    render_progress(progress) * 0.5
}

pub type Matrix = [[f32; 3]; 3];

/// `RenderEngine_BC8.rotateToFacing`: where a model drawn facing up points at `facing`. It
/// turns about the block's centre, and `facing` is a `Direction` number.
pub fn facing_matrix(facing: usize) -> Matrix {
    let quarter = |x: i32, z: i32| -> Matrix {
        let rx = quarter_x(x);
        let rz = quarter_z(z);
        std::array::from_fn(|row| std::array::from_fn(|column| {
            (0..3).map(|k| rx[row][k] * rz[k][column]).sum()
        }))
    };
    match facing {
        0 => quarter_x(2),
        1 => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        2 => quarter_x(-1),
        3 => quarter_x(1),
        4 => quarter(1, 1),
        _ => quarter(1, -1),
    }
}

/// A quarter turn of `turns` about +X, right handed: +Y goes to +Z for one.
fn quarter_x(turns: i32) -> Matrix {
    match turns.rem_euclid(4) {
        1 => [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
        2 => [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
        3 => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// A quarter turn of `turns` about +Z, right handed: +X goes to +Y for one.
fn quarter_z(turns: i32) -> Matrix {
    match turns.rem_euclid(4) {
        1 => [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        2 => [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
        3 => [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

pub fn apply(matrix: &Matrix, vector: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| {
        (0..3).map(|k| matrix[row][k] * vector[k]).sum()
    })
}

/// The piston's travel in texels for a stroke at `progress`, interpolated between `last` and
/// `progress` by `partial`.
pub fn interpolated_progress(last: f32, progress: f32, partial: f32) -> f32 {
    let mut now = progress;
    if last > 0.5 && now < 0.5 {
        now += 1.0;
    }
    (last * (1.0 - partial) + now * partial).rem_euclid(1.0)
}
