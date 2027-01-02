//! `DefaultPipeConnection` on the client: how far a pipe's arm goes on past its own block to meet
//! a neighbour that does not fill its block (a tank stands 2 texels in, a chest 1). The block
//! state's arm ends at the block's edge; `body` draws the rest and `fluid::render` fills it.
//!
//! A client may not read another block's shape, so the face is found with a ray along the arm's
//! axis. BCCE takes the shape's bounds instead: the same for everything a box long enough to
//! cross the axis.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::transport::{block_key, client, sim};
use crate::util::Pos;

/// Client ticks an answer is used for: a neighbour may be replaced without the pipe's own state
/// changing.
const FRESH: i64 = 20;
/// The furthest an arm goes: a neighbour that is no nearer leaves it at the block's edge.
const MOST: f64 = 0.5;

/// How far each arm goes past the block's edge, in blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reach {
    pub sides: [f32; 6],
    /// Every neighbour of a joined side was there to ask. While one is not, the pipe asks again.
    pub settled: bool,
}

struct Known {
    mask: u8,
    until: i64,
    reach: Reach,
}

static KNOWN: LazyLock<Mutex<HashMap<Pos, Known>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset() {
    KNOWN.lock().unwrap().clear();
}

pub fn forget_chunk(chunk: (i32, i32)) {
    KNOWN.lock().unwrap().retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
}

/// The reach of the pipe at `pos`, joined on the sides of `mask`.
pub fn of(host: &dyn ClientHost, pos: Pos, mask: u8) -> Reach {
    let now = client::now();
    if let Some(known) = KNOWN.lock().unwrap().get(&pos)
        && known.mask == mask
        && known.reach.settled
        && known.until > now
    {
        return known.reach;
    }
    let mut reach = Reach { settled: true, ..Reach::default() };
    let level = host.local_player().and_then(|player| player.level(host));
    for side in (0..6u8).filter(|side| mask & (1 << side) != 0) {
        match level.and_then(|level| gap(host, level, pos, side)) {
            Some(gap) => reach.sides[side as usize] = gap,
            None => reach.settled = false,
        }
    }
    KNOWN.lock().unwrap().insert(pos, Known { mask, until: now + FRESH, reach });
    reach
}

/// What lies between the edge of the pipe's block and its neighbour on `side`; `None` while the
/// neighbour is not loaded.
fn gap(host: &dyn ClientHost, level: LevelRef, pos: Pos, side: u8) -> Option<f32> {
    let around = sim::offset(pos, side);
    if level.block_state(host, around)?.block() == block_key() {
        return Some(0.0);
    }
    let normal = sim::NORMAL[side as usize].map(f64::from);
    let centre = pos.map(|at| f64::from(at) + 0.5);
    let along = |distance: f64| std::array::from_fn::<f64, 3, _>(|axis| centre[axis] + normal[axis] * distance);
    let hit = level.clip(host, along(0.5 + 1e-4), along(0.5 + MOST), ClipBlock::Collider, ClipFluid::None)?;
    if hit.miss || hit.inside || hit.block != around {
        return Some(0.0);
    }
    let distance: f64 = (0..3).map(|axis| (hit.location[axis] - centre[axis]) * normal[axis]).sum();
    Some((distance - 0.5).clamp(0.0, MOST) as f32)
}
