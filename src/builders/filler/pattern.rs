//! BCCE 的模板谓词。坐标均为盒内相对坐标，未选择图案和全空模板有别。
pub const NAMES: [&str; 11] = [
    "none", "fill", "clear", "box", "frame", "flatten", "horizon", "cylinder", "sphere", "pyramid",
    "stairs",
];
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Pattern {
    pub kind: u8,
    pub a: u8,
    pub b: u8,
    pub inverted: bool,
}
impl Pattern {
    pub fn limits(self) -> [u8; 2] {
        match self.kind {
            7 | 8 => [3, 1],
            9 => [2, 9],
            10 => [2, 4],
            _ => [1, 1],
        }
    }
    pub fn encode(self) -> [u8; 4] {
        [self.kind, self.a, self.b, self.inverted as u8]
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let &[kind, a, b, invert] = bytes else {
            return None;
        };
        let p = Self {
            kind,
            a,
            b,
            inverted: invert == 1,
        };
        let [na, nb] = p.limits();
        ((kind as usize) < NAMES.len() && a < na && b < nb && invert <= 1).then_some(p)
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
            _ => return None,
        };
        Some(filled ^ self.inverted)
    }
}
