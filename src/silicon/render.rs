use mod_api::*;

use crate::core::laser as beam;
use crate::util;

use super::laser::{beam_end, beam_start, power_index, MAX_OUTPUT_PER_TICK};
use super::read_pos;

type Pos = [i32; 3];

fn snapshot(nbt: &Compound) -> (Option<Pos>, i64) {
    let target = if util::byte(nbt, "has_target") != 0 {
        read_pos(nbt.get(&"target_pos".into()))
    } else {
        None
    };
    (target, util::long(nbt, "render_power"))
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
        draw.keep();
        return;
    };
    let facing = state
        .property(&host.block_states(), "facing")
        .ok()
        .flatten()
        .and_then(util::direction)
        .unwrap_or(0);
    let jitter = util::long(nbt, "jitter") as u64;
    let endpoint = beam_end(target, jitter as u32, (jitter >> 32) as u32);
    let start = beam_start([0, 0, 0], facing);
    let end: [f32; 3] = std::array::from_fn(|axis| endpoint[axis] - pos[axis] as f32);
    let _ = beam::draw(draw, beam::Beam::new(beam::POWERS[index], start, end));
    draw.keep();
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
