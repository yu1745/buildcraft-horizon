//! `PipeFlowRendererPower` / `PipeFlowRendererFE`: the column of power a pipe holds, drawn as a
//! box per connected face plus a centre cube. The size comes from each face's `displayPower`
//! (`sqrt(average / maxPower)`), so 25% load is a column of half the pipe's width. The sprite is
//! `power_flow` or `fe_flow`, full bright and cutout, walking along the flow direction.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::fluid::geom;
use crate::transport::power::sim;
use crate::transport::power::{client, kind_of_state};
use crate::transport::mask_of;

const POWER_FLOW: &str = "buildcrafttransport:pipes/power_flow";
const FE_FLOW: &str = "buildcrafttransport:pipes/fe_flow";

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
}

static CACHE: LazyLock<Mutex<BTreeMap<[i32; 3], (Key, Vec<Quad>)>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub fn forget_chunk(chunk: (i32, i32)) {
    CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
}

pub fn clear() {
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
}

/// The geometry a pipe last submitted, for tests: (quads, faces drawn).
pub fn cached_quads(pos: [i32; 3]) -> Option<usize> {
    CACHE.lock().ok()?.get(&pos).map(|(_, quads)| quads.len())
}

fn interp(t: f64, a: f64, b: f64) -> f64 {
    a + (b - a) * t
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
        out.push(Quad {
            corners: quad.corners.map(|corner| corner.map(|value| value as f32)),
            uv: uv_quad.uv.map(|value| value as f32),
        });
    }
}

/// `renderSidePower`: the box of a connected face, its outer end towards the neighbour.
fn side_quads(out: &mut Vec<Quad>, side: usize, power: f64, centre_power: f64, offset: f64) {
    if power < 0.0 {
        return;
    }
    let radius = (0.248 * power).min(0.248);
    let centre_radius = 0.252 - 0.248 * centre_power;
    let normal = sim::NORMAL[side];
    let centre: [f64; 3] = std::array::from_fn(|axis| {
        0.5 + f64::from(normal[axis]) * (0.25 + 0.125 - centre_radius / 2.0)
    });
    let mut radii = [radius; 3];
    radii[sim::axis_of(side)] = 0.125 + centre_radius / 2.0;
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
pub fn submit(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: [i32; 3], state: BlockState) {
    let kind = kind_of_state(host, state);
    let Some(params) = sim::params_named(kind) else { return };
    let Some(render) = client::for_render(pos, draw.partial()) else { return };
    if render.display.iter().all(|value| *value == 0) {
        CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&pos);
        return;
    }
    let states = host.block_states();
    let mask = mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned));
    let key = Key {
        mask,
        display: render.display,
        offsets: render.offsets.map(f64::to_bits),
        centre: render.centre.map(f64::to_bits),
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
            side_quads(&mut quads, side, power[side], centre_power, render.offsets[side]);
        }
        centre_quads(&mut quads, centre_power, render.centre);
    }
    for quad in &quads {
        draw.quad(sprite, quad.corners, quad.uv, 0xFFFFFF);
    }
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(pos, (key, quads));
}

/// The texture offset a face is drawn with, exposed for the acceptance's comparison.
pub fn face_offset(pos: [i32; 3], face: usize, partial: f32) -> Option<f64> {
    let render = client::for_render(pos, partial)?;
    Some(interp(f64::from(partial), render.offsets[face], render.offsets[face]))
}
