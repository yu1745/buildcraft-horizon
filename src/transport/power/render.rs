//! `PipeFlowRendererPower` / `PipeFlowRendererFE`: the column of power a pipe holds, drawn as a
//! box per connected face plus a centre cube. The size comes from each face's `displayPower`
//! (`sqrt(average / maxPower)`), so 25% load is a column of half the pipe's width. The sprite is
//! `power_flow` or `fe_flow`, full bright and cutout, walking along the flow direction.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use crate::fluid::geom;
use crate::transport::power::sim;
use crate::transport::power::client;
use crate::transport::mask_of;
use crate::transport::reach::Reach;

const POWER_FLOW: &str = "buildcrafttransport:pipes/power_flow";
const FE_FLOW: &str = "buildcrafttransport:pipes/fe_flow";

/// A straight pipe: its first side, its medium's first model, and how far its two ends go on.
type Lines = BTreeMap<[i32; 3], (usize, usize, [f32; 2])>;
static STRAIGHT: LazyLock<Mutex<Arc<Lines>>> = LazyLock::new(|| Mutex::new(Arc::new(Lines::new())));
static MODELS: Mutex<[Option<ModelRef>; 64]> = Mutex::new([None; 64]);
static VISIBLE: AtomicU32 = AtomicU32::new(0);
static REJECTED: AtomicU32 = AtomicU32::new(0);

pub fn stats() -> String {
    format!("visible={} rejected={}", VISIBLE.load(Ordering::Relaxed), REJECTED.load(Ordering::Relaxed))
}

pub fn standalone_models(forms: &mut Vec<StandaloneModelForm>) {
    for medium in ["mj", "fe"] {
        for phase in 0..32 {
            let name = format!("flow_{medium}_{phase}");
            forms.push(StandaloneModelForm::Combined {
                id: format!("buildcrafttransport:{name}"),
                parts: vec![format!("buildcrafttransport:block/pipe/{name}")],
            });
        }
    }
}

pub fn baked(host: &mut dyn ClientHost) {
    let mut forms = Vec::new();
    standalone_models(&mut forms);
    let mut models = MODELS.lock().unwrap();
    for (model, form) in models.iter_mut().zip(forms) {
        *model = Identifier::parse(form.id()).ok().and_then(|id| host.render_assets().model(&id).ok());
    }
}

pub fn forget(pos: [i32; 3]) {
    Arc::make_mut(&mut STRAIGHT.lock().unwrap()).remove(&pos);
    CACHE.lock().unwrap().remove(&pos);
}

pub fn draw_straight(event: &mut SubmitCustomGeometryEvent<'_>) {
    let lines = STRAIGHT.lock().unwrap().clone();
    if lines.is_empty() {
        VISIBLE.store(0, Ordering::Relaxed);
        return;
    }
    let mut batches: [Vec<ModelInstance>; 64] = std::array::from_fn(|_| Vec::new());
    for (&pos, &(face, base, [near, far])) in lines.iter() {
        let Some(render) = client::for_render(pos, event.view.partial_tick) else { continue };
        let peak = render.display.iter().copied().max().unwrap_or(0);
        if peak == 0 {
            continue;
        }
        let offset = render.offsets[face];
        let phase = (offset * 2.0).round() as usize % 32;
        let centre = 0.248 * peak as f32 / sim::MICRO as f32;
        let mut add = |start: f32, end: f32, radius: f32| {
            if radius <= 0.0 {
                return;
            }
            let width = radius * 2.0;
            let low = 0.5 - radius;
            let high = 0.5 + radius;
            let length = end - start;
            let transform = match face {
                0 => [0., -width, 0., high, length, 0., 0., start, 0., 0., width, low],
                2 => [0., 0., -width, high, 0., width, 0., low, length, 0., 0., start],
                _ => [length, 0., 0., start, 0., width, 0., low, 0., 0., width, low],
            };
            batches[base + phase].push(ModelInstance::new(
                pos.map(f64::from), transform, 0xffffffff, LightCoords::FULL_BRIGHT, Overlay::NONE,
            ));
        };
        let left = render.display[face];
        let right = render.display[face + 1];
        if left == peak && right == peak {
            add(-near, 1.0 + far, centre);
        } else {
            add(-near, 0.5 - centre, 0.248 * left as f32 / sim::MICRO as f32);
            add(0.5 - centre, 0.5 + centre, centre);
            add(0.5 + centre, 1.0 + far, 0.248 * right as f32 / sim::MICRO as f32);
        }
    }
    let models = MODELS.lock().unwrap();
    let before = event.draw.usage().instances_used;
    for (model, batch) in models.iter().zip(&batches) {
        if let Some(model) = model && !batch.is_empty()
            && event.draw.draw_model_instances(*model, batch).is_err()
        {
            REJECTED.fetch_add(1, Ordering::Relaxed);
        }
    }
    VISIBLE.store(event.draw.usage().instances_used.saturating_sub(before), Ordering::Relaxed);
}

/// One quad of a pipe's power geometry. The sprite and cache key are separate; a replay only
/// submits the vertices.
#[derive(Clone, Copy)]
struct Quad {
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}

#[derive(Clone, PartialEq)]
struct Key {
    mask: u8,
    display: [i32; 6],
    offsets: [u64; 6],
    centre: [u64; 3],
    reach: [u32; 6],
}

static CACHE: LazyLock<Mutex<BTreeMap<[i32; 3], (Key, Vec<Quad>)>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub fn forget_chunk(chunk: (i32, i32)) {
    Arc::make_mut(&mut STRAIGHT.lock().unwrap())
        .retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
}

pub fn clear() {
    VISIBLE.store(0, Ordering::Relaxed);
    REJECTED.store(0, Ordering::Relaxed);
    *STRAIGHT.lock().unwrap() = Arc::new(Lines::new());
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
}

/// The geometry a pipe last submitted, for tests: (quads, faces drawn).
pub fn cached_quads(pos: [i32; 3]) -> Option<usize> {
    CACHE.lock().ok()?.get(&pos).map(|(_, quads)| quads.len())
}

/// A box given BCCE's `centre` (block coordinates) and `radius` (half extents): the positions
/// are the full block coordinates, while the UVs come from the box scaled by 0.5 and moved by
/// `offset` (`ModelUtil.mapBoxToUvs` on the moved, halved AABB; `createFace` with the unscaled
/// centre and radius).
fn power_box(out: &mut Vec<Quad>, centre: [f64; 3], radius: [f64; 3], offset: [f64; 3], skip: u8) {
    let min = std::array::from_fn::<f64, 3, _>(|axis| centre[axis] - radius[axis]);
    let max = std::array::from_fn::<f64, 3, _>(|axis| centre[axis] + radius[axis]);
    let uv_min = std::array::from_fn::<f64, 3, _>(|axis| (centre[axis] - radius[axis]) * 0.5 + offset[axis]);
    let uv_max = std::array::from_fn::<f64, 3, _>(|axis| (centre[axis] + radius[axis]) * 0.5 + offset[axis]);
    for face in 0..6usize {
        if skip & (1 << face) != 0 {
            continue;
        }
        let Some(quad) = geom::face(face, min, max) else { continue };
        let Some(uv_quad) = geom::face(face, uv_min, uv_max) else { continue };
        let mut uv = uv_quad.uv.map(|value| value as f32);
        match face {
            1 => uv.swap(1, 3),
            2 | 5 => uv.swap(0, 2),
            _ => {}
        }
        out.push(Quad {
            corners: quad.corners.map(|corner| corner.map(|value| value as f32)),
            uv,
        });
    }
}

/// `renderSidePower`: the box of a connected face, its outer end towards the neighbour.
fn side_quads(out: &mut Vec<Quad>, side: usize, power: f64, centre_power: f64, offset: f64, beyond: f64) {
    if power < 0.0 {
        return;
    }
    let radius = (0.248 * power).min(0.248);
    let centre_radius = 0.252 - 0.248 * centre_power;
    let normal = sim::NORMAL[side];
    let centre: [f64; 3] = std::array::from_fn(|axis| {
        0.5 + f64::from(normal[axis]) * (0.25 + 0.125 - centre_radius / 2.0 + beyond / 2.0)
    });
    let mut radii = [radius; 3];
    radii[sim::axis_of(side)] = 0.125 + centre_radius / 2.0 + beyond / 2.0;
    let step = f64::from(sim::AXIS_STEP[side]);
    let moved: [f64; 3] = std::array::from_fn(|axis| f64::from(normal[axis]) * offset * step / 32.0);
    power_box(out, centre, radii, moved, 1 << (side ^ 1));
}

fn centre_quads(out: &mut Vec<Quad>, power: f64, offset: [f64; 3]) {
    let radius = (0.248 * power).min(0.248);
    let centre = [0.5; 3];
    let radii = [radius; 3];
    let moved: [f64; 3] = std::array::from_fn(|axis| offset[axis] / 32.0);
    power_box(out, centre, radii, moved, 0);
}

/// One power pipe's column, from `block_entity_submit`.
pub fn submit(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: [i32; 3], state: BlockState, params: &sim::Params, reach: &Reach) {
    let states = host.block_states();
    let mask = mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned));
    if !params.extracts && !params.limiter && matches!(mask, 0 | 3 | 12 | 48) {
        let base = if params.medium == sim::Medium::Fe { 32 } else { 0 };
        if mask == 0 {
            forget(pos);
            draw.keep();
            return;
        }
        if MODELS.lock().unwrap()[base..base + 32].iter().all(Option::is_some) {
            Arc::make_mut(&mut STRAIGHT.lock().unwrap()).insert(pos, {
                let face = mask.trailing_zeros() as usize;
                (face, base, [reach.sides[face], reach.sides[face + 1]])
            });
            if reach.settled {
                draw.keep();
            }
            return;
        }
    }
    Arc::make_mut(&mut STRAIGHT.lock().unwrap()).remove(&pos);
    let Some(render) = client::for_render(pos, draw.partial()) else { return };
    if render.display.iter().all(|value| *value == 0) {
        CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&pos);
        return;
    }
    let key = Key {
        mask,
        display: render.display,
        offsets: render.offsets.map(f64::to_bits),
        centre: render.centre.map(f64::to_bits),
        reach: reach.sides.map(f32::to_bits),
    };
    let sprite = match params.medium {
        sim::Medium::Mj => POWER_FLOW,
        sim::Medium::Fe => FE_FLOW,
    };
    {
        let cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((known, quads)) = cache.get(&pos)
            && known == &key
        {
            for quad in quads {
                draw.quad(sprite, quad.corners, quad.uv, 0xFFFFFF);
            }
            return;
        }
    }
    let power: [f64; 6] = std::array::from_fn(|face| f64::from(render.display[face]) / sim::MICRO as f64);
    let centre_power = power.iter().copied().fold(0.0f64, f64::max);
    let mut quads = Vec::new();
    if centre_power > 0.0 {
        for side in 0..6usize {
            if mask & (1 << side) == 0 {
                continue;
            }
            side_quads(&mut quads, side, power[side], centre_power, render.offsets[side], f64::from(reach.sides[side]));
        }
        centre_quads(&mut quads, centre_power, render.centre);
    }
    for quad in &quads {
        draw.quad(sprite, quad.corners, quad.uv, 0xFFFFFF);
    }
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(pos, (key, quads));
}
