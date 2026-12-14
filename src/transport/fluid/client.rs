//! The client's copy of a fluid pipe: what the server last told of its seven sections, eased
//! toward it (`PipeFlowFluids.Section.tickClient`), and the texture offset that walks along the
//! pipe (`getOffsetsForRender`). The client's own tick is its clock; a message's age is counted in
//! those ticks, as BCCE counts it in the level's game time.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::transport::fluid::wire::{self, Entry};
use crate::util::Pos;

/// `PipeFlowFluids.FLOW_MULTIPLIER`: blocks a tick the texture walks.
pub const FLOW_MULTIPLIER: f64 = 0.016;
/// The most pipes a client keeps; the oldest leaves when it is full.
const MAX_PIPES: usize = 8192;

#[derive(Clone, Debug)]
struct Known {
    fluid: Option<String>,
    target: [u32; 7],
    this: [u32; 7],
    last: [u32; 7],
    ticks: [i32; 7],
    last_message: i64,
    last_message_minus1: i64,
    offset: [[f64; 3]; 7],
    offset_last: [[f64; 3]; 7],
}

impl Known {
    fn new() -> Self {
        Self {
            fluid: None,
            target: [0; 7],
            this: [0; 7],
            last: [0; 7],
            ticks: [0; 7],
            last_message: 0,
            last_message_minus1: 0,
            offset: [[0.0; 3]; 7],
            offset_last: [[0.0; 3]; 7],
        }
    }

    /// `Section.tickClient`: the amount walks toward the target by `delta / msgDelta` a tick.
    fn tick(&mut self) {
        self.last = self.this;
        for index in 0..7 {
            let target = self.target[index];
            if target != self.this[index] {
                let delta = i64::from(target) - i64::from(self.this[index]);
                let gap = (self.last_message - self.last_message_minus1).clamp(1, 60);
                if delta.unsigned_abs() < gap as u64 {
                    self.this[index] = target;
                } else {
                    let step = delta / gap;
                    self.this[index] = (i64::from(self.this[index]) + step).max(0) as u32;
                }
            }
        }
        self.offset_last = self.offset;
        for index in 0..7 {
            if self.this[index] == 0 && self.last[index] == 0 {
                self.offset[index] = [0.0; 3];
                continue;
            }
            if index == 6 {
                let mut direction = [0.0f64; 3];
                for face in 0..6 {
                    if self.ticks[face] > 0 {
                        let normal = crate::transport::fluid::sim::NORMAL[face];
                        for axis in 0..3 {
                            direction[axis] += f64::from(normal[axis]);
                        }
                    }
                }
                for face in 0..6 {
                    if self.ticks[face] < 0 {
                        let normal = crate::transport::fluid::sim::NORMAL[face];
                        for axis in 0..3 {
                            direction[axis] -= f64::from(normal[axis]);
                        }
                    }
                }
                for axis in 0..3 {
                    direction[axis] = direction[axis].signum();
                    self.offset[index][axis] += direction[axis] * -FLOW_MULTIPLIER;
                }
            } else {
                let mult = self.ticks[index].signum() as f64;
                let normal = crate::transport::fluid::sim::NORMAL[index];
                for axis in 0..3 {
                    self.offset[index][axis] = self.offset_last[index][axis] + f64::from(normal[axis]) * (-FLOW_MULTIPLIER * mult);
                }
            }
            let mut wrap = [0.0f64; 3];
            for axis in 0..3 {
                wrap[axis] = if self.offset[index][axis] >= 0.5 {
                    -1.0
                } else if self.offset[index][axis] <= -0.5 {
                    1.0
                } else {
                    0.0
                };
            }
            if wrap != [0.0; 3] {
                for axis in 0..3 {
                    self.offset[index][axis] += wrap[axis];
                    self.offset_last[index][axis] += wrap[axis];
                }
            }
        }
    }
}

#[derive(Default)]
struct Client {
    now: i64,
    pipes: BTreeMap<Pos, Known>,
    pub received: u64,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

fn lock() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn reset() {
    let mut client = lock();
    *client = Client::default();
}

pub fn forget_chunk(chunk: (i32, i32)) {
    let mut client = lock();
    client.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
}

pub fn tick() {
    let mut client = lock();
    client.now += 1;
    for pipe in client.pipes.values_mut() {
        pipe.tick();
    }
}

/// A message arrived: the amounts and directions it carries become the target.
pub fn received(host: &dyn ClientHost, message: &wire::Message) {
    let _ = host;
    let mut client = lock();
    let now = client.now;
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
        let known = client.pipes.entry(entry.pos).or_insert_with(Known::new);
        known.fluid = entry.fluid.clone();
        for index in 0..7 {
            known.target[index] = entry.amounts[index];
            if message.snapshot {
                known.this[index] = entry.amounts[index];
                known.last[index] = entry.amounts[index];
            }
            known.ticks[index] = wire::ticks_of(entry.dirs[index]);
        }
        known.last_message_minus1 = known.last_message;
        known.last_message = now;
    }
}

/// What one pipe is drawn as: the fluid, its seven interpolated amounts, and the texture offsets.
pub struct Render {
    pub fluid: String,
    pub amounts: [f64; 7],
    pub offsets: [[f64; 3]; 7],
}

pub fn for_render(pos: Pos, partial: f32) -> Option<Render> {
    let client = lock();
    let known = client.pipes.get(&pos)?;
    let fluid = known.fluid.clone()?;
    let p = f64::from(partial.clamp(0.0, 1.0));
    Some(Render {
        fluid,
        amounts: std::array::from_fn(|index| {
            f64::from(known.last[index]) * (1.0 - p) + f64::from(known.this[index]) * p
        }),
        offsets: std::array::from_fn(|index| {
            std::array::from_fn(|axis| known.offset_last[index][axis] * (1.0 - p) + known.offset[index][axis] * p)
        }),
    })
}

/// The pipes the client knows, for the acceptance script's client report.
pub fn known(pos: Pos) -> Option<(String, [u32; 7])> {
    let client = lock();
    let pipe = client.pipes.get(&pos)?;
    Some((pipe.fluid.clone()?, pipe.target))
}

/// Test aid: fill a client pipe with a message as the server would send it.
#[cfg(test)]
pub fn feed(entry: Entry, snapshot: bool) {
    let mut client = lock();
    client.now += 1;
    if let Some(known) = client.pipes.get_mut(&entry.pos) {
        known.fluid = entry.fluid;
        for index in 0..7 {
            known.target[index] = entry.amounts[index];
            known.ticks[index] = wire::ticks_of(entry.dirs[index]);
            if snapshot {
                known.this[index] = entry.amounts[index];
                known.last[index] = entry.amounts[index];
            }
        }
    }
}
