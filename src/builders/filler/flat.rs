//! The Java filler draws an outline in two axes, then optionally flood-fills
//! from the pattern's seed. A mask is shared by every cross-section of the box.
use super::Pattern;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

struct Mask {
    width: usize,
    pixels: Vec<u8>,
}
type Key = (Pattern, [i32; 2]);
type Cache = VecDeque<(Key, Rc<Mask>)>;
thread_local! {
    static MASKS: RefCell<Cache> = const { RefCell::new(VecDeque::new()) };
}

pub(super) struct Plane {
    a: usize,
    b: usize,
    mask: Rc<Mask>,
}
impl Plane {
    pub fn select(&self, pos: [i32; 3]) -> bool {
        self.mask.pixels[pos[self.b] as usize * self.mask.width + pos[self.a] as usize] & 1 != 0
    }
}

pub(super) fn prepare(pattern: Pattern, size: [i32; 3]) -> Plane {
    let (a, b) = [(0, 2), (1, 2), (0, 1)][pattern.a as usize];
    let size = [size[a], size[b]];
    let mut shape = pattern;
    shape.a = 0;
    shape.inverted = false;
    let key = (shape, size);
    let mask = MASKS.with_borrow_mut(|cache| {
        if let Some(i) = cache.iter().position(|(existing, _)| *existing == key) {
            let entry = cache.remove(i).unwrap();
            let mask = entry.1.clone();
            cache.push_back(entry);
            mask
        } else {
            let mask = Rc::new(generate(shape, size));
            if cache.len() >= 8 {
                cache.pop_front();
            }
            cache.push_back((key, mask.clone()));
            mask
        }
    });
    Plane { a, b, mask }
}

fn generate(pattern: Pattern, size: [i32; 2]) -> Mask {
    let [width, height] = size;
    let [max_a, max_b] = [width - 1, height - 1];
    let turns = pattern.c;
    let [a, b] = if turns % 2 == 1 {
        [max_b, max_a]
    } else {
        [max_a, max_b]
    };
    let mut mask = Mask {
        width: width as usize,
        pixels: vec![0; (width * height) as usize],
    };
    let mut draw = |mut x, mut y| {
        if turns >= 2 {
            (x, y) = (a - x, b - y);
        }
        if turns % 2 == 1 {
            (x, y) = (b - y, x);
        }
        mask.pixels[(y * width + x) as usize] = 1;
    };
    let mut seed = Some([a / 2, b / 2]);
    let (ha, hb) = (a / 2, b / 2);
    match pattern.kind {
        11 => {
            path(&[[a, b], [0, b], [ha, 0]], &mut draw);
            line([a, b], [a - ha, 0], &mut draw);
        }
        12 => path(&[[0, 0], [a, 0], [a, b], [0, b], [0, 0]], &mut draw),
        13 => {
            let indent_a = (a as f64 * 18f64.to_radians().sin()).round() as i32;
            let indent_b =
                (b as f64 * (54f64.to_radians().cos() / 18f64.to_radians().cos())).round() as i32;
            line([indent_a, 0], [a - indent_a, 0], &mut draw);
            path(&[[a, indent_b], [a - indent_a, 0]], &mut draw);
            line([a, indent_b], [a - ha, b], &mut draw);
            path(&[[0, indent_b], [ha, b]], &mut draw);
            line([0, indent_b], [indent_a, 0], &mut draw);
        }
        14 => {
            let inset = a / 4;
            seed = None; // PatternShape2dHexagon leaves the fill point unset.
            line([inset, 0], [a - inset, 0], &mut draw);
            line([a, hb], [a - inset, 0], &mut draw);
            line([a, b - hb], [a - inset, b], &mut draw);
            line([inset, b], [a - inset, b], &mut draw);
            line([0, b - hb], [inset, b], &mut draw);
            line([0, hb], [inset, 0], &mut draw);
        }
        // BCCE registers Octagon with an empty genShape. Chamfer the four
        // corners so choosing Octagon produces the indicated shape.
        15 => {
            let (x, y) = ((a + 1) / 4, (b + 1) / 4);
            path(
                &[
                    [x, 0],
                    [a - x, 0],
                    [a, y],
                    [a, b - y],
                    [a - x, b],
                    [x, b],
                    [0, b - y],
                    [0, y],
                    [x, 0],
                ],
                &mut draw,
            );
        }
        16..=18 if a == 0 || b == 0 => {
            line([0, 0], [a, b], &mut draw);
            seed = None;
        }
        16 => {
            seed = Some([a, b]);
            arc([a, b], [f64::from(a), f64::from(b)], [0, 0], 1, &mut draw);
        }
        17 => {
            seed = Some([ha, b]);
            arc(
                [ha, b],
                [f64::from(a) / 2., f64::from(b)],
                [a % 2, 0],
                2,
                &mut draw,
            );
        }
        18 => arc(
            [ha, hb],
            [f64::from(a) / 2., f64::from(b) / 2.],
            [a % 2, b % 2],
            4,
            &mut draw,
        ),
        _ => seed = None,
    }
    if pattern.b != 2
        && let Some([mut x, mut y]) = seed
    {
        // Match BCCE's seed transformation, which differs from its outline
        // at 270 degrees.
        if turns % 2 == 1 {
            (x, y) = (max_b - y, x);
        }
        if turns >= 2 {
            (x, y) = (max_a - x, max_b - y);
        }
        mask.fill([x, y], height as usize, pattern.b == 1);
    }
    mask
}

impl Mask {
    fn fill(&mut self, seed: [i32; 2], height: usize, outside: bool) {
        let [x, y] = seed;
        let width = self.width;
        let mut open = Vec::new();
        if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
            open.push(y as usize * width + x as usize);
        }
        while let Some(i) = open.pop() {
            if self.pixels[i] & 2 != 0 {
                continue;
            }
            let wall = self.pixels[i] & 1 != 0;
            self.pixels[i] |= if outside || wall { 2 } else { 3 };
            if wall {
                continue;
            }
            if i % width != 0 {
                open.push(i - 1);
            }
            if i % width + 1 < width {
                open.push(i + 1);
            }
            if i >= width {
                open.push(i - width);
            }
            if i + width < self.pixels.len() {
                open.push(i + width);
            }
        }
        if outside {
            for pixel in &mut self.pixels {
                if *pixel == 0 {
                    *pixel = 1;
                }
            }
        }
    }
}

fn path(points: &[[i32; 2]], draw: &mut impl FnMut(i32, i32)) {
    for pair in points.windows(2) {
        line(pair[0], pair[1], draw);
    }
}

// PositionUtil.forAllOnPath2d distributes the remainder at the start of the line.
fn line(start: [i32; 2], end: [i32; 2], draw: &mut impl FnMut(i32, i32)) {
    let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
    let [w, h] = [dx.abs() + 1, dy.abs() + 1];
    let (short, long) = (w.min(h), w.max(h));
    let mut j = 0;
    for i in 0..short {
        for _ in 0..long / short + i32::from(i < long % short) {
            let [x, y] = if w > h { [j, i] } else { [i, j] };
            draw(start[0] + dx.signum() * x, start[1] + dy.signum() * y);
            j += 1;
        }
    }
}

fn arc(
    center: [i32; 2],
    radii: [f64; 2],
    extra: [i32; 2],
    quarters: usize,
    draw: &mut impl FnMut(i32, i32),
) {
    let steps = (std::f64::consts::PI * radii[0].max(radii[1])).ceil() as i32;
    let mut previous = [0; 2];
    for quarter in 0..quarters {
        for step in 0..=steps {
            let angle = std::f64::consts::PI * f64::from(step) / (2. * f64::from(steps));
            let distance = [
                (radii[0].trunc() * angle.sin()).round() as i32,
                (radii[1].trunc() * angle.cos()).round() as i32,
            ];
            let next = std::array::from_fn(|i| {
                center[i]
                    + if quarter & (1 << i) == 0 {
                        -distance[i]
                    } else {
                        distance[i] + extra[i]
                    }
            });
            if step == 0 {
                draw(next[0], next[1]);
            } else {
                line(previous, next, draw);
            }
            previous = next;
        }
    }
}
