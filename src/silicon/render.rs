//! Client-side laser beam rendering: BCCE's `TileLaser` client endpoint jitter and `RenderLaser`.
//!
//! The server sends only the target and the render power in `block_entity_update_tag`. The
//! client picks the randomized target endpoint with `SafeTimeTracker(5, 10)` and redraws with
//! package 01's `core::laser`, so the beam's colours, start and end caps, rolling rows and four
//! sides match BCCE instead of being a second implementation.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::core::laser as beam;
use crate::util;

use super::laser::{
    beam_end, beam_start, power_index, SafeTimeTracker, CLIENT_MOVE_DELAY, CLIENT_MOVE_RANDOM,
    MAX_OUTPUT_PER_TICK,
};
use super::read_pos;

type Pos = [i32; 3];

struct ClientLaser {
    target: Option<Pos>,
    endpoint: Option<[f32; 3]>,
    last_tick: Option<i64>,
    tracker: SafeTimeTracker,
    rng: u64,
}

impl ClientLaser {
    fn new(pos: Pos) -> Self {
        Self {
            target: None,
            endpoint: None,
            last_tick: None,
            tracker: SafeTimeTracker::with_random(CLIENT_MOVE_DELAY, CLIENT_MOVE_RANDOM),
            rng: seed(pos),
        }
    }
}

static CLIENT_LASERS: LazyLock<Mutex<BTreeMap<Pos, ClientLaser>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub fn reset() {
    CLIENT_LASERS.lock().unwrap().clear();
}

pub fn forget_chunk(chunk: [i32; 2]) {
    CLIENT_LASERS.lock().unwrap().retain(|pos, _| [pos[0] >> 4, pos[2] >> 4] != chunk);
}

fn seed(pos: Pos) -> u64 {
    let mut value = 0x9e37_79b9_7f4a_7c15u64;
    for axis in pos {
        value ^= i64::from(axis) as u64;
        value = value.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value ^= value >> 29;
    }
    value | 1
}

fn next_u64(state: &mut u64) -> u64 {
    let mut value = *state;
    value ^= value >> 12;
    value ^= value << 25;
    value ^= value >> 27;
    *state = value;
    value.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn snapshot(nbt: &Compound) -> (Option<Pos>, i64) {
    let target = if util::byte(nbt, "has_target") != 0 {
        read_pos(nbt.get(&"target_pos".into()))
    } else {
        None
    };
    (target, util::long(nbt, "render_power"))
}

fn endpoint(target: Pos, rng: &mut u64) -> [f32; 3] {
    let random_x = next_u64(rng) as u32;
    let random_z = next_u64(rng) as u32;
    beam_end(target, random_x, random_z)
}

fn current_endpoint(host: &dyn ClientHost, pos: Pos, target: Pos) -> [f32; 3] {
    let now = host
        .level(host.dimension())
        .and_then(|level| level.game_time(host))
        .unwrap_or(0);
    let mut map = CLIENT_LASERS.lock().unwrap();
    let state = map.entry(pos).or_insert_with(|| ClientLaser::new(pos));
    if state.target != Some(target) {
        state.target = Some(target);
        state.endpoint = Some(endpoint(target, &mut state.rng));
    } else if state.last_tick != Some(now) {
        let random = next_u64(&mut state.rng);
        if state.tracker.mark_time_if_delay(now, random) {
            state.endpoint = Some(endpoint(target, &mut state.rng));
        }
    }
    state.last_tick = Some(now);
    state.endpoint.unwrap()
}

/// `RenderLaser`: draw the beam from the facing's start point to the client's target endpoint.
pub fn submit(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    pos: Pos,
    state: BlockState,
    nbt: &Compound,
) {
    let (target, render_power) = snapshot(nbt);
    let (Some(target), Some(index)) = (target, power_index(render_power, MAX_OUTPUT_PER_TICK)) else {
        CLIENT_LASERS.lock().unwrap().remove(&pos);
        draw.keep();
        return;
    };
    let facing = state
        .property(&host.block_states(), "facing")
        .ok()
        .flatten()
        .and_then(util::direction)
        .unwrap_or(0);
    let endpoint = current_endpoint(host, pos, target);
    let start = beam_start([0, 0, 0], facing);
    let end: [f32; 3] = std::array::from_fn(|axis| endpoint[axis] - pos[axis] as f32);
    let _ = beam::draw(draw, beam::Beam::new(beam::POWERS[index], start, end));
}

/// BCCE's `getRenderBoundingBox`: the laser block extended to the target block, so the beam stays
/// visible when the laser itself is outside the view frustum.
pub fn bounds(
    pos: Pos,
    nbt: &Compound,
) -> Option<[f32; 6]> {
    let (target, _) = snapshot(nbt);
    let target = target?;
    let relative: Pos = std::array::from_fn(|axis| target[axis] - pos[axis]);
    let mut min = [0.0f32; 3];
    let mut max = [1.0f32; 3];
    for axis in 0..3 {
        min[axis] = min[axis].min(relative[axis] as f32);
        max[axis] = max[axis].max(relative[axis] as f32 + 1.0);
    }
    Some([min[0], min[1], min[2], max[0], max[1], max[2]])
}
