//! The client's copy of a power pipe: what the server last told of its six faces and the texture
//! offsets that walk along the pipe (`PipeFlowPower.onTick` on the client, `getOffsetsForRender`).

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::transport::power::sim::AXIS_STEP;
use crate::transport::power::wire;
use crate::util::Pos;

/// `PipeFlowPower` and `PipeFlowForgeEnergy` both step the flow texture 2.4 blocks a tick.
pub const FLOW_MULTIPLIER: f64 = 2.4;
/// The most pipes a client keeps; the oldest leaves when it is full.
const MAX_PIPES: usize = 8192;

#[derive(Clone, Debug)]
struct Known {
    filled: u8,
    display: [i32; 6],
    flow: [i8; 6],
    /// The six face offsets, in `[0, 16)`.
    offset: [f64; 6],
    offset_last: [f64; 6],
    /// The centre's per-axis offset, in `[0, 16)`.
    centre: [f64; 3],
}

impl Known {
    fn new() -> Self {
        Self { filled: 0, display: [0; 6], flow: [0; 6], offset: [0.0; 6], offset_last: [0.0; 6], centre: [0.0; 3] }
    }

    /// `onTick` on the client: `diff = flow.value * 2.4 * step`; each face's offset and each
    /// axis's centre advance by `16 + diff` (and `16 + diff/2`), wrapping at 16.
    fn tick(&mut self) {
        self.offset_last = self.offset;
        for face in 0..6 {
            let diff = f64::from(self.flow[face]) * FLOW_MULTIPLIER * f64::from(AXIS_STEP[face]);
            self.offset[face] = (self.offset[face] + 16.0 + diff).rem_euclid(16.0);
            let axis = axis_of(face);
            self.centre[axis] = (self.centre[axis] + 16.0 + diff / 2.0).rem_euclid(16.0);
        }
    }
}

fn axis_of(face: usize) -> usize {
    match face {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 0,
    }
}

#[derive(Default)]
struct Client {
    now: i64,
    loss: bool,
    pipes: BTreeMap<Pos, Known>,
    /// The limit shift of each pipe, from its block entity update tag: the texture the limiter
    /// draws depends on it.
    limits: BTreeMap<Pos, u8>,
    pub received: u64,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

fn lock() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn reset() {
    *lock() = Client::default();
    super::render::clear();
}


pub fn forget_chunk(chunk: (i32, i32)) {
    let mut client = lock();
    client.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    client.limits.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    super::render::forget_chunk(chunk);
}

pub fn tick() {
    let mut client = lock();
    client.now += 1;
    for pipe in client.pipes.values_mut() {
        if pipe.display != [0; 6] {
            pipe.tick();
        }
    }
}

/// A message arrived: its display values and flows become the client's copy.
pub fn received(_host: &dyn ClientHost, message: &wire::Message) {
    let mut client = lock();
    client.loss = message.loss;
    if message.snapshot
        && let Some(first) = message.entries.first()
    {
        let chunk = (first.pos[0] >> 4, first.pos[2] >> 4);
        client.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    }
    if client.pipes.len() >= MAX_PIPES {
        if let Some(oldest) = client.pipes.keys().next().copied() {
            client.pipes.remove(&oldest);
        }
    }
    client.received += message.entries.len() as u64;
    for entry in &message.entries {
        if entry.reset {
            client.pipes.remove(&entry.pos);
            client.limits.remove(&entry.pos);
            super::render::forget(entry.pos);
            continue;
        }
        let known = client.pipes.entry(entry.pos).or_insert_with(Known::new);
        known.filled = entry.filled;
        known.display = entry.display;
        known.flow = entry.flow;
    }
}

/// The block entity's `limitShift` arrived (an update tag of a power pipe).
pub fn received_limit(pos: Pos, shift: u8) {
    lock().limits.insert(pos, shift.min(6));
}

pub fn filled_of(pos: Pos) -> u8 {
    lock().pipes.get(&pos).map_or(0, |known| known.filled)
}

pub fn displays(start: Pos, end: Pos) -> String {
    let client = lock();
    let values: Vec<_> = client.pipes.iter()
        .filter(|(pos, _)| (0..3).all(|axis| (start[axis]..=end[axis]).contains(&pos[axis])))
        .map(|(pos, known)| format!("{},{},{}={}", pos[0], pos[1], pos[2], known.display.iter().max().unwrap()))
        .collect();
    values.join(" ")
}

pub fn loss_enabled() -> bool {
    lock().loss
}

pub fn limit_of(pos: Pos) -> u8 {
    lock().limits.get(&pos).copied().unwrap_or(0)
}

/// What one pipe is drawn as, at `partial` between the last and current client tick.
pub struct Render {
    pub display: [i32; 6],
    pub offsets: [f64; 6],
    pub centre: [f64; 3],
}

pub fn for_render(pos: Pos, partial: f32) -> Option<Render> {
    let client = lock();
    let known = client.pipes.get(&pos)?;
    let t = f64::from(partial.clamp(0.0, 1.0));
    Some(Render {
        display: known.display,
        offsets: std::array::from_fn(|face| known.offset_last[face] * (1.0 - t) + known.offset[face] * t),
        centre: known.centre,
    })
}

/// The client's copy of a pipe's displays, flows and texture offsets, for the acceptance.
pub fn details_of(pos: Pos) -> Option<([i32; 6], [i8; 6], [f64; 6], [f64; 3])> {
    let client = lock();
    let known = client.pipes.get(&pos)?;
    Some((known.display, known.flow, known.offset, known.centre))
}

