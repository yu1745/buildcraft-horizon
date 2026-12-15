//! 移动横梁用预平铺的 64 格长纹理，每帧只提交两根梁、一根杆和钻头。
use super::*;
use crate::core::laser;
const BEAM: &str = "buildcraftbuilders:block/quarry/gantry";
const HEAD: &str = "buildcraftbuilders:blocks/quarry/drill";
const STRIPE: &str = "buildcraftbuilders:block/quarry/stripes";
type V = [f32; 3];
static HEADS: LazyLock<Mutex<BTreeMap<P, ([f64; 4], [f64; 4])>>> = LazyLock::new(Default::default);
pub fn reset() {
    if let Ok(mut a) = HEADS.lock() {
        a.clear()
    }
}
pub fn forget(chunk: [i32; 2]) {
    if let Ok(mut a) = HEADS.lock() {
        a.retain(|p, _| [p[0] >> 4, p[2] >> 4] != chunk)
    }
}
fn view(n: &Compound) -> Option<&[i64]> {
    match n.get(&"View".into())? {
        Tag::LongArray(a) if a.len() == 8 => Some(a),
        _ => None,
    }
}
pub fn snapshot(w: &Work) -> Vec<i64> {
    let mut v = vec![0; 8];
    if w.phase >= MINE {
        let [x, y, z] = w.head();
        let t = if w.kind == BREAK { w.fraction() } else { 0. };
        let lift = if t < 0.9 {
            1. - t / 0.9
        } else {
            (t - 0.9) / 0.1
        };
        v[0] = 1;
        for (i, f) in [x, y, z, 0.5 + 0.75 * lift].into_iter().enumerate() {
            v[1 + i] = f.to_bits() as i64
        }
    } else if w.kind == BREAK && w.power > 0 {
        v[0] = 2;
        v[5..8].copy_from_slice(&w.dest.map(i64::from));
    }
    v
}
fn point(v: &[i64]) -> [f64; 4] {
    std::array::from_fn(|i| f64::from_bits(v[i + 1] as u64))
}
pub fn tick(e: &mut BlockEntityClientTickEvent<'_>) {
    let Some(v) = view(&e.entity.nbt) else { return };
    if let Ok(mut a) = HEADS.lock() {
        if v[0] != 1 {
            a.remove(&e.pos);
            return;
        }
        let p = point(v);
        let pair = a.entry(e.pos).or_insert((p, p));
        *pair = (pair.1, p);
    }
}
fn beam(
    d: &mut dyn BlockEntityDrawContext,
    axis: usize,
    mut from: V,
    end: f32,
    r: f32,
    sprite: &str,
    uv: [f32; 2],
) {
    let a = (axis + 1) % 3;
    let b = (axis + 2) % 3;
    let ring = |v: V| {
        [(r, r), (-r, r), (-r, -r), (r, -r)].map(|(x, y)| {
            let mut p = v;
            p[a] += x;
            p[b] += y;
            p
        })
    };
    let span = if sprite == HEAD { 1. } else { 64. };
    while from[axis] + 0.0001 < end {
        let mut to = from;
        to[axis] = end.min(from[axis] + span);
        let near = ring(from);
        let far = ring(to);
        let u = 16. * (to[axis] - from[axis]) / span;
        for i in 0..4 {
            let j = (i + 1) % 4;
            d.quad(
                sprite,
                [near[i], near[j], far[j], far[i]],
                [0., uv[0], u, uv[1]],
                0xffffff,
            );
        }
        from = to;
    }
}
pub fn outline(d: &mut dyn BlockEntityDrawContext, at: P, lo: P, hi: P) {
    let rel = |p: P| std::array::from_fn(|i| p[i] - at[i]);
    for b in super::super::ghost::construction_edges(rel(lo), rel(hi)) {
        if let Some(axis) = (0..3).find(|&i| b.start[i] < b.end[i]) {
            beam(d, axis, b.start, b.end[axis], 0.0625, STRIPE, [0., 16.]);
        }
    }
}
pub fn submit(e: &mut BlockEntitySubmitEvent<'_>) {
    let Some(s) = site(&e.entity.nbt) else { return };
    let Some(v) = view(&e.entity.nbt) else { return };
    let at = e.pos;
    let d = &mut *e.draw;
    let light = d.light();
    d.set_light(laser::FULL_BRIGHT);
    if v[0] != 1 {
        outline(d, at, s.lo, s.hi);
        if v[0] == 2 {
            laser::draw(
                d,
                laser::Beam::new(
                    &laser::POWER_LOW,
                    [0.5; 3],
                    std::array::from_fn(|i| (v[i + 5] as i32 - at[i]) as f32 + 0.5),
                ),
            );
        }
        d.set_light(light);
        d.keep();
        return;
    }
    let p = point(v);
    let (prev, now) = HEADS
        .lock()
        .ok()
        .and_then(|a| a.get(&at).copied())
        .filter(|(_, b)| *b == p)
        .unwrap_or((p, p));
    let t = d.partial() as f64;
    let [x, y, z, lift] = std::array::from_fn(|i| {
        (prev[i] + (now[i] - prev[i]) * t - if i < 3 { at[i] as f64 } else { 0. }) as f32
    });
    let (x, z) = (x + 0.5, z + 0.5);
    let top = (s.hi[1] - at[1]) as f32 + 0.5;
    beam(
        d,
        0,
        [(s.lo[0] - at[0]) as f32 + 0.25, top, z],
        (s.hi[0] - at[0]) as f32 + 0.75,
        0.25,
        BEAM,
        [4., 12.],
    );
    beam(
        d,
        2,
        [x, top, (s.lo[2] - at[2]) as f32 + 0.25],
        (s.hi[2] - at[2]) as f32 + 0.75,
        0.25,
        BEAM,
        [4., 12.],
    );
    beam(d, 1, [x, y + 1.25, z], top, 0.25, BEAM, [4., 12.]);
    beam(d, 1, [x, y + lift, z], y + lift + 1., 0.125, HEAD, [0., 4.]);
    d.set_light(light);
}
pub fn bounds(e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
    if let Some(s) = site(&e.entity.nbt) {
        let mut lo = s.lo;
        lo[1] = s.floor;
        *e.bounds = std::array::from_fn(|i| {
            if i < 3 {
                (lo[i] - e.pos[i]).min(0) as f32
            } else {
                (s.hi[i - 3] - e.pos[i - 3]).max(0) as f32 + 1.
            }
        });
    }
}
