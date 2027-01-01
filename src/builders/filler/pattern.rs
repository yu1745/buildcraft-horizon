//! BCCE 的模板谓词。坐标均为盒内相对坐标，未选择图案和全空模板有别。
#[path = "flat.rs"]
mod flat;

pub const NAMES: [&str; 22] = [
    "none",
    "fill",
    "clear",
    "box",
    "frame",
    "flatten",
    "horizon",
    "cylinder",
    "sphere",
    "pyramid",
    "stairs",
    "2d_triangle",
    "2d_square",
    "2d_pentagon",
    "2d_hexagon",
    "2d_octagon",
    "2d_arc",
    "2d_semi_circle",
    "2d_circle",
    "sphere_half",
    "sphere_quarter",
    "sphere_eighth",
];
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Pattern {
    pub kind: u8,
    pub a: u8,
    pub b: u8,
    pub c: u8,
    pub inverted: bool,
}
impl Pattern {
    pub fn limits(self) -> [u8; 3] {
        match self.kind {
            7 | 8 => [3, 1, 1],
            9 => [2, 9, 1],
            10 => [2, 4, 1],
            12 | 15 => [3, 3, 1],
            11..=18 => [3, 3, 4],
            19 => [3, 6, 1],
            20 | 21 => [3, 6, 4],
            _ => [1, 1, 1],
        }
    }
    pub fn encode(self) -> [u8; 5] {
        [self.kind, self.a, self.b, self.inverted as u8, self.c]
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (kind, a, b, invert, c) = match *bytes {
            [kind, a, b, invert] => (kind, a, b, invert, 0),
            [kind, a, b, invert, c] => (kind, a, b, invert, c),
            _ => return None,
        };
        let p = Self {
            kind,
            a,
            b,
            c,
            inverted: invert == 1,
        };
        let [na, nb, nc] = p.limits();
        ((kind as usize) < NAMES.len() && a < na && b < nb && c < nc && invert <= 1).then_some(p)
    }
    pub fn prepare(self, size: [i32; 3]) -> impl Fn([i32; 3]) -> Option<bool> {
        let plane = (11..=18)
            .contains(&self.kind)
            .then(|| flat::prepare(self, size));
        move |pos| match &plane {
            Some(plane) => Some(plane.select(pos) ^ self.inverted),
            None => self.select(size, pos),
        }
    }
    pub fn select(self, s: [i32; 3], p: [i32; 3]) -> Option<bool> {
        let [x, y, z] = p;
        let [u, v, w] = s.map(|i| i - 1);
        let edges = || (0..3).filter(|&i| p[i] == 0 || p[i] == s[i] - 1).count();
        let h = if self.a == 0 { y } else { v - y };
        let filled = match self.kind {
            1 => true,
            2 => false,
            3 => edges() >= 1,
            4 => edges() >= 2,
            5 | 6 => y == 0,
            7 | 8 => {
                let sphere = self.kind == 8;
                let inside = |q: [i32; 3]| {
                    let [a, b, c] = std::array::from_fn(|i| {
                        let d = (2 * q[i] + 1 - s[i]) as f64 / s[i] as f64;
                        d * d
                    });
                    if sphere { a + b + c < 1. } else { a + c <= 1. }
                };
                if !inside(p) {
                    self.a == 1
                } else {
                    self.a == 0
                        || (0..3).any(|axis| {
                            if !sphere && axis == 1 {
                                return false;
                            }
                            let mut q = p;
                            q[axis] += if 2 * p[axis] < s[axis] { -1 } else { 1 };
                            !inside(q)
                        })
                }
            }
            9 => {
                let [dx, dz] = [
                    [0, 0],
                    [-1, -1],
                    [0, -1],
                    [1, -1],
                    [1, 0],
                    [1, 1],
                    [0, 1],
                    [-1, 1],
                    [-1, 0],
                ][self.b as usize];
                let within = |p: i32, m: i32, d: i32| (d < 0 || p >= h) && (d > 0 || p <= m - h);
                within(x, u, dx) && within(z, w, dz)
            }
            10 => {
                let step = v.min(u.max(w)) - h;
                let (d, max) = match self.b {
                    0 => (x, u),
                    1 => (z, w),
                    2 => (u - x, u),
                    _ => (w - z, w),
                };
                d <= step && step <= max
            }
            11..=18 => flat::prepare(self, s).select(p),
            19..=21 => self.sphere_part(s, p),
            _ => return None,
        };
        Some(filled ^ self.inverted)
    }

    fn sphere_part(self, size: [i32; 3], pos: [i32; 3]) -> bool {
        let mut open = [None; 3];
        let axis = [1, 1, 2, 2, 0, 0][self.b as usize];
        open[axis] = Some(self.b % 2 == 1);
        for i in 0..self.kind - 19 {
            let rotation = (self.c + i) % 4;
            open[(axis + if rotation % 2 == 1 { 1 } else { 2 }) % 3] = Some(rotation >= 2);
        }
        let inside = |p: [i32; 3]| {
            let [dx, dy, dz] = std::array::from_fn(|i| {
                let mut centre = (size[i] - 1) as f64 / 2.;
                let mut radius = size[i] as f64 / 2.;
                if let Some(positive) = open[i] {
                    centre += if positive { radius } else { -radius };
                    radius *= 2.;
                }
                let d = (p[i] as f64 - centre).abs() / radius;
                d * d
            });
            dx + dy + dz < 1.
        };
        let enclosed = inside(pos);
        if self.a == 0 || !enclosed {
            return if self.a == 1 { !enclosed } else { enclosed };
        }
        (0..3).any(|axis| {
            [-1, 1].into_iter().any(|sign| {
                if open[axis] == Some(sign > 0) {
                    return false;
                }
                let mut next = pos;
                next[axis] += sign;
                next[axis] < 0 || next[axis] >= size[axis] || !inside(next)
            })
        })
    }
}
