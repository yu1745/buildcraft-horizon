//! `PipeFlowRendererFluids`: the fluid a pipe holds, drawn as a box a connected face, the centre
//! cube, and the column a vertical pipe fills. The sprite is the fluid's still texture, tiled a
//! block at a time and shifted by the client's texture offset (`client::FLOW_MULTIPLIER`).

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::fluid::{geom, render as fluid_render, table};
use crate::transport::fluid::{client, sim};
use crate::transport::reach::Reach;
use crate::transport::{kind_of_state, mask_of};

/// The arm a connected face reaches (`Pipe.DEFAULT_CONNECTION_DISTANCE`).
const CONNECTED: f64 = 0.25;

/// One quad of a pipe's fluid geometry. The sprite and tint come from the fluid and alpha, which
/// are part of the cache key, so a replay only re-submits the vertices.
#[derive(Clone, Copy)]
struct Quad {
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}

#[derive(Clone, PartialEq)]
struct Key {
    fluid: String,
    alpha: u8,
    mask: u8,
    capacity: u64,
    amounts: [u64; 7],
    offsets: [[u64; 3]; 7],
    reach: [u32; 6],
}

static CACHE: LazyLock<Mutex<BTreeMap<[i32; 3], (Key, Vec<Quad>)>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// A chunk left the client: its pipes' cached geometry is not reusable.
pub fn forget_chunk(chunk: (i32, i32)) {
    CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
}

pub fn clear() {
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
}

/// The geometry a pipe last submitted, for the acceptance's server/client comparison.
pub fn cached_quads(pos: [i32; 3]) -> Option<usize> {
    CACHE.lock().ok()?.get(&pos).map(|(_, quads)| quads.len())
}

/// The axis of `Direction` number `face` (down/up are Y, north/south Z, west/east X).
fn axis_of(face: usize) -> usize {
    match face {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 0,
    }
}

fn gas(id: &str) -> bool {
    table::by_id(id).is_some_and(|fluid| fluid.gas())
}

fn draw_face(
    out: &mut Vec<Quad>,
    face: usize,
    min: [f64; 3],
    max: [f64; 3],
    offset: [f64; 3],
) -> usize {
    let Some(quad) = geom::face(face, min, max) else { return 0 };
    // The face's `uv` is in texels of 16 a block; its corners are (u0,v0), (u0,v1), (u1,v1),
    // (u1,v0). The texture walk shifts both by `offset`, and the face is cut where that shift
    // crosses a sprite boundary, so a quad never samples outside its sprite.
    let axis = axis_of(face);
    let (u_offset, v_offset) = match axis {
        1 => (offset[0], offset[2]),
        0 => (offset[2], offset[1]),
        _ => (offset[0], offset[1]),
    };
    let (u0, v0, u1, v1) = (quad.uv[0], quad.uv[1], quad.uv[2], quad.uv[3]);
    if u1 <= u0 || v1 <= v0 {
        return 0;
    }
    let shift_u = u_offset * 16.0;
    let shift_v = v_offset * 16.0;
    let mut u_cuts = vec![u0];
    let mut boundary = ((u0 + shift_u) / 16.0).ceil() * 16.0 - shift_u;
    while boundary < u1 - 1e-7 {
        if boundary > u0 + 1e-7 {
            u_cuts.push(boundary);
        }
        boundary += 16.0;
    }
    u_cuts.push(u1);
    let mut v_cuts = vec![v0];
    let mut boundary = ((v0 + shift_v) / 16.0).ceil() * 16.0 - shift_v;
    while boundary < v1 - 1e-7 {
        if boundary > v0 + 1e-7 {
            v_cuts.push(boundary);
        }
        boundary += 16.0;
    }
    v_cuts.push(v1);
    let mut drawn = 0;
    let point = |u: f64, v: f64| -> [f32; 3] {
        let a = (u - u0) / (u1 - u0);
        let b = (v - v0) / (v1 - v0);
        std::array::from_fn(|axis| {
            (quad.corners[0][axis]
                + (quad.corners[3][axis] - quad.corners[0][axis]) * a
                + (quad.corners[1][axis] - quad.corners[0][axis]) * b) as f32
        })
    };
    for u_pair in u_cuts.windows(2) {
        let (ua, ub) = (u_pair[0], u_pair[1]);
        if ub <= ua + 1e-7 {
            continue;
        }
        for v_pair in v_cuts.windows(2) {
            let (va, vb) = (v_pair[0], v_pair[1]);
            if vb <= va + 1e-7 {
                continue;
            }
            let frac = |value: f64, shift: f64| ((value + shift) / 16.0).rem_euclid(1.0) * 16.0;
            let uv = [frac(ua, shift_u) as f32, frac(va, shift_v) as f32, frac(ub, shift_u) as f32, frac(vb, shift_v) as f32];
            let corners = [point(ua, va), point(ua, vb), point(ub, vb), point(ub, va)];
            out.push(Quad { corners, uv });
            drawn += 1;
        }
    }
    drawn
}

/// A box of fluid `min`..`max`, its height by `amount / capacity` (gas hangs from the ceiling).
fn box_of(
    out: &mut Vec<Quad>,
    min: [f64; 3],
    max: [f64; 3],
    amount: f64,
    capacity: f64,
    offset: [f64; 3],
    is_gas: bool,
    skip: u8,
) {
    if capacity <= 0.0 || amount <= 0.0 {
        return;
    }
    let mut min = min;
    let mut max = max;
    let height = (amount / capacity).clamp(0.0, 1.0);
    if is_gas {
        min[1] = max[1] - (max[1] - min[1]) * height;
    } else {
        max[1] = min[1] + (max[1] - min[1]) * height;
    }
    if max[1] <= min[1] || max[0] <= min[0] || max[2] <= min[2] {
        return;
    }
    for face in 0..6 {
        if skip & (1 << face) != 0 {
            continue;
        }
        draw_face(out, face, min, max, offset);
    }
}

/// One fluid pipe's fluid, from `block_entity_submit`.
pub fn submit(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: [i32; 3], state: BlockState, reach: &Reach) {
    let kind = kind_of_state(host, state);
    let Some(params) = sim::params_named(kind) else { return };
    let Some(render) = client::for_render(pos, draw.partial()) else { return };
    if render.amounts.iter().all(|amount| *amount <= 0.0) {
        CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&pos);
        return;
    }
    let Some(look) = fluid_render::look(&render.fluid) else { return };
    let alpha = fluid_render::alpha();
    let alpha_index = match alpha {
        fluid_render::Alpha::Full => 0,
        fluid_render::Alpha::Half => 1,
    };
    let sprite = match alpha {
        fluid_render::Alpha::Full => look.sprite.as_str(),
        fluid_render::Alpha::Half => look.half.as_str(),
    };
    let is_gas = gas(&render.fluid);
    let capacity = f64::from(params.capacity);
    let states = host.block_states();
    let mask = mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned));
    let key = Key {
        fluid: render.fluid.clone(),
        alpha: alpha_index,
        mask,
        capacity: capacity.to_bits(),
        amounts: std::array::from_fn(|index| render.amounts[index].to_bits()),
        offsets: std::array::from_fn(|index| std::array::from_fn(|axis| render.offsets[index][axis].to_bits())),
        reach: reach.sides.map(f32::to_bits),
    };
    {
        let cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((known, quads)) = cache.get(&pos)
            && known == &key
        {
            for quad in quads {
                draw.quad(sprite, quad.corners, quad.uv, look.rgb);
            }
            return;
        }
    }
    let mut quads = Vec::new();
    let mut horizontal = false;
    let vertical = mask & (1 << if is_gas { 0 } else { 1 }) != 0;
    for face in 0..6usize {
        if mask & (1 << face) == 0 {
            continue;
        }
        let amount = render.amounts[face];
        if axis_of(face) != 1 && amount > 0.0 {
            horizontal = true;
        }
        let normal = sim::NORMAL[face];
        let connected = CONNECTED + f64::from(reach.sides[face]);
        let center: [f64; 3] = std::array::from_fn(|axis| 0.5 + f64::from(normal[axis]) * (0.245 + connected / 2.0));
        let mut radius = [0.24; 3];
        let axis = axis_of(face);
        radius[axis] = 0.005 + connected / 2.0;
        if axis == 1 {
            let share = (amount / capacity).clamp(0.0, 1.0).sqrt();
            radius[0] = share * 0.24;
            radius[2] = share * 0.24;
        }
        let min = std::array::from_fn(|axis| center[axis] - radius[axis]);
        let max = std::array::from_fn(|axis| center[axis] + radius[axis]);
        let (amount, capacity) = if axis == 1 { (1.0, 1.0) } else { (amount, capacity) };
        // The cap toward the centre is hidden by the centre cube; the outer one is the visible
        // end of a line (and of the topmost vertical pipe), so it stays.
        box_of(&mut quads, min, max, amount, capacity, render.offsets[face], is_gas, 1 << (face ^ 1));
    }
    let amount = render.amounts[sim::CENTER];
    let mut horizontal_position = 0.26;
    if horizontal || !vertical {
        let min = [0.26, 0.26, 0.26];
        let max = [0.74, 0.74, 0.74];
        box_of(&mut quads, min, max, amount, capacity, render.offsets[sim::CENTER], is_gas, 0);
        horizontal_position += (max[1] - min[1]) * (amount / capacity).clamp(0.0, 1.0);
    }
    if vertical && horizontal_position < 0.74 {
        let share = (amount / capacity).clamp(0.0, 1.0).sqrt();
        let min_xz = 0.5 - 0.24 * share;
        let max_xz = 0.5 + 0.24 * share;
        let min_y = if is_gas { 0.26 } else { horizontal_position };
        let max_y = if is_gas { 1.0 - horizontal_position } else { 0.74 };
        box_of(
            &mut quads,
            [min_xz, min_y, min_xz],
            [max_xz, max_y, max_xz],
            1.0,
            1.0,
            render.offsets[sim::CENTER],
            is_gas,
            0,
        );
    }
    for quad in &quads {
        draw.quad(sprite, quad.corners, quad.uv, look.rgb);
    }
    CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(pos, (key, quads));
}
