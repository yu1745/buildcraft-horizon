use super::*;
#[derive(Default, Clone, Copy)]
struct Tube {
    last: f32,
    now: f32,
    want: f32,
}
static TUBES: LazyLock<Mutex<BTreeMap<Pos, Tube>>> = LazyLock::new(Default::default);
pub fn forget(chunk: Option<[i32; 2]>) {
    TUBES
        .lock()
        .unwrap()
        .retain(|p, _| chunk.is_some_and(|c| [p[0] >> 4, p[2] >> 4] != c));
}
pub fn tick() {
    TUBES.lock().unwrap().retain(|_, t| {
        t.last = t.now;
        t.now = logic::ease(t.now, t.want);
        t.want != 0. || t.last != 0.
    });
}
fn tube(draw: &mut dyn BlockEntityDrawContext, length: f32, tex: &str) {
    let mut y = 0.49;
    let end = y - length;
    while y > end {
        let next = (y - 1.).max(end);
        for i in [0, 2, 3, 4, 5] {
            if i == 0 && next > end {
                continue;
            }
            if let Some(face) =
                crate::fluid::geom::face(i, [0.25, next as f64, 0.25], [0.75, y as f64, 0.75])
            {
                let uv = if i == 0 {
                    [0., 8., 8., 16.]
                } else {
                    [0., 0., 16., 8. * (y - next)]
                };
                let _ = draw.quad(tex, face.corners.map(|v| v.map(|n| n as f32)), uv, 0xffffff);
            }
        }
        y = next;
    }
}
pub(super) fn submit(h: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
    let n = &e.entity.nbt;
    let want = crate::util::int(n, "Len").clamp(0, 4096) as f32;
    let well = e.state.block() == KEYS.get().unwrap()[3];
    let facing = well.then(|| {
        e.state
            .property(&h.block_states(), "facing")
            .ok()
            .flatten()
            .and_then(crate::util::direction)
            .unwrap_or(2)
    });
    lamps(e, facing, want > 0.);
    let t = {
        let mut tubes = TUBES.lock().unwrap();
        let t = tubes.entry(e.pos).or_default();
        t.want = want;
        *t
    };
    let length = t.last + (t.now - t.last) * e.draw.partial();
    tube(
        e.draw,
        length,
        if well {
            "buildcraftfactory:blocks/mining_well/tube"
        } else {
            "buildcraftfactory:blocks/pump/tube"
        },
    );
    if t.last == want && t.now == want {
        e.draw.keep();
    }
}
fn lamps(e: &mut BlockEntitySubmitEvent<'_>, well: Option<usize>, working: bool) {
    let level = crate::util::int(&e.entity.nbt, "Power").clamp(0, 15) as u32;
    let red = ((level * 224 / 16 + 31) << 16) | ((level * 4) << 8) | (level * 4);
    let light = e.draw.light();
    for i in 2..6 {
        if well.is_some_and(|d| d != i) {
            continue;
        }
        let [x, _, z] = crate::util::NORMAL[i].map(|v| v as f32);
        let (y, r, shift) = if well.is_some() {
            (5.5, 7.8, 2.5)
        } else {
            (13.5, 7.6, 1.5)
        };
        for (delta, tint, on) in [
            (shift, red, level > 0),
            (
                shift + 2.,
                if working { 0x77dd77 } else { 0x1f101b },
                working,
            ),
        ] {
            let c = [8. + x * r - z * delta, y, 8. + z * r + x * delta];
            e.draw.set_light(if on { 0xf000f0 } else { light });
            let mut faces = std::array::from_fn(|_| None);
            faces[i] = Some(CubeFace::new("buildcrafttransport:pipes/colour_item_box"));
            let _ = e
                .draw
                .cube(c.map(|v| v - 0.52), c.map(|v| v + 0.52), faces, tint);
        }
    }
    e.draw.set_light(light);
}
