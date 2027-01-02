//! The client side: the half-pipe crossings the server tells of, drawn where each is between two
//! game ticks. The client's own clock is no measure of the server's tick (it lags by what the time
//! packets leave), so a crossing that begins is counted from when its news came, `lag` ticks on:
//! by then the next half's news is there too, and an item does not wait at a pipe's centre.

pub mod batch;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::transport::{sim, sim::NORMAL, wire::Start};
use crate::util::Pos;

/// How many ticks behind the server's timeline the halves are drawn (spike-01: 0 gives pauses of
/// up to 0.7 tick at a pipe's centre when the machine is busy, 3 gives none).
pub const DEFAULT_LAG: i64 = 3;
/// How long a pipe whose block entity changed is asked every frame: until its items' news is there.
const AWAKE: i64 = 40;

/// One half of a crossing as the client sees it.
#[derive(Clone, Debug, PartialEq)]
struct Segment {
    stack: ItemStack,
    side: u8,
    to_center: bool,
    colour: Option<u8>,
    started: i64,
    finishes: i64,
    /// When the half began on the client's own clock.
    local_start: i64,
    ticks: i64,
}

impl Segment {
    fn new(item: &sim::Item<ItemStack>, local_start: i64) -> Self {
        Self {
            stack: item.stack.clone(),
            side: item.side,
            to_center: item.to_center,
            colour: item.colour,
            started: item.started,
            finishes: item.finishes,
            local_start,
            ticks: (item.finishes - item.started).max(1),
        }
    }

    fn over(&self, now: i64) -> bool {
        self.local_start + self.ticks <= now
    }

    /// Where the item is in its pipe, in blocks from the block's lower corner.
    fn at(&self, now: i64, partial: f32) -> [f32; 3] {
        let through = ((now - self.local_start) as f32 + partial) / self.ticks as f32;
        let normal = NORMAL[self.side as usize];
        let edge = std::array::from_fn::<f32, 3, _>(|axis| 0.5 + 0.5 * normal[axis] as f32);
        let (from, to) = if self.to_center { (edge, [0.5; 3]) } else { ([0.5; 3], edge) };
        std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * through.clamp(0.0, 1.0))
    }
}

#[derive(Default)]
pub struct Client {
    /// Client ticks since the level came up.
    pub now: i64,
    pub lag: i64,
    awake: HashMap<Pos, i64>,
    moving: HashMap<Pos, batch::Motion>,
    pipes: HashMap<Pos, Vec<Segment>>,
    /// Crossings the server has told of.
    pub received: u64,
    /// Times the pipes were asked to draw, for the tests.
    pub submits: u64,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client { lag: DEFAULT_LAG, ..Default::default() }));

/// A new level came up: nothing of the old one is drawn.
pub fn reset() {
    batch::reset();
    let mut client = CLIENT.lock().unwrap();
    *client = Client { lag: client.lag, ..Default::default() };
}

/// `lag<N>`: how many ticks behind the server the items are drawn.
pub fn set_lag(lag: i64) {
    CLIENT.lock().unwrap().lag = lag.clamp(0, 20);
}

/// Client ticks since the level came up.
pub fn now() -> i64 {
    CLIENT.lock().unwrap().now
}

pub fn tick() {
    let mut client = CLIENT.lock().unwrap();
    client.now += 1;
    let now = client.now;
    client.awake.retain(|_, until| *until > now);
}

/// The pipe's block entity changed (its data came, from a chunk or an update): it may be about to
/// show items, so it is not left asleep until their news is there.
pub fn wake(pos: Pos) {
    let mut client = CLIENT.lock().unwrap();
    let until = client.now + AWAKE;
    client.awake.insert(pos, until);
}

/// Pipes of a chunk the client no longer has: forgotten.
pub fn forget_chunk(chunk: (i32, i32)) {
    let mut client = CLIENT.lock().unwrap();
    client.moving.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    client.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    client.awake.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
}

/// Crossings the server told of: a tick's new ones, or with `snapshot` the whole state of the
/// pipes in a chunk, which replaces what was known of every pipe in that chunk.
pub fn received(host: &dyn ClientHost, starts: &[Start], snapshot: bool) {
    let mut client = CLIENT.lock().unwrap();
    let now = client.now;
    client.received += starts.len() as u64;
    let chunk = snapshot.then(|| starts.first().map(|start| (start.pos[0] >> 4, start.pos[2] >> 4))).flatten();
    if let Some(chunk) = chunk {
        client.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    }
    // A chunk's state is as old as the client's clock says; the clock trails the server's tick.
    let server_now = host.clock().map_or(now, |clock| clock.game_time);
    for start in starts {
        let item = &start.item;
        let local_start = if snapshot {
            now - server_now.saturating_sub(item.started).max(0) + client.lag
        } else {
            now + client.lag
        };
        if local_start + (item.finishes - item.started).max(1) <= now {
            // Over and done before it came: not drawn at all.
            continue;
        }
        client.awake.insert(start.pos, now + AWAKE);
        client.pipes.entry(start.pos).or_default().push(Segment::new(item, local_start));
    }
}

/// Draws the items of the pipe at `pos` as its block entity; a pipe with nothing to show is left
/// asleep (`draw.keep()`) until its block entity changes or its items' news comes.
pub fn submit(draw: &mut dyn BlockEntityDrawContext, pos: Pos, animated: bool) {
    let mut client = CLIENT.lock().unwrap();
    client.submits += 1;
    if client.moving.contains_key(&pos) {
        draw.keep();
        return;
    }
    let now = client.now;
    let awake = client.awake.get(&pos).is_some_and(|until| *until > now);
    if let Some(segments) = client.pipes.get_mut(&pos) {
        segments.retain(|segment| !segment.over(now));
        if segments.is_empty() {
            client.pipes.remove(&pos);
        }
    }
    let Some(segments) = client.pipes.get(&pos) else {
        if !awake && !animated {
            draw.keep();
        }
        return;
    };
    let partial = draw.partial();
    let settings = crate::config::get();
    for segment in segments.iter().take(settings.pipe_items) {
        draw.push();
        draw.translate(segment.at(now, partial));
        let direction = if segment.to_center { segment.side ^ 1 } else { segment.side };
        let direction = if settings.rotation == 0 || (settings.rotation == 1 && direction < 2) { 5 } else { direction };
        let (yaw, roll) = match direction {
            2 => (90.0, 0.0),  // north
            3 => (-90.0, 0.0), // south
            4 => (180.0, 0.0), // west
            0 => (0.0, -90.0), // down
            1 => (0.0, 90.0),  // up
            _ => (0.0, 0.0),   // east
        };
        if yaw != 0.0 {
            draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0, 0.0, 0.0]);
        }
        if roll != 0.0 {
            draw.rotate_about([0.0, 0.0, 1.0], roll, [0.0, 0.0, 0.0]);
        }
        draw.translate([0.0, -0.2, 0.0]);
        draw.item(&segment.stack, ItemDisplayContext::Ground, None, 0);
        draw.pop();
        if let Some(colour) = segment.colour {
            draw.push();
            draw.translate(segment.at(now, partial));
            let tint = LIGHT_HEX[15 - colour.min(15) as usize];
            let faces = std::array::from_fn(|_| Some(CubeFace::new("buildcrafttransport:pipes/colour_item_box")));
            let _ = draw.cube([-3.2, -3.2, -3.2], [3.2, 3.2, 3.2], faces, tint);
            draw.pop();
        }
    }
}

/// `ColourUtil.LIGHT_HEX`.
const LIGHT_HEX: [u32; 16] = [
    0x18_14_14, 0xbe_2b_27, 0x00_7f_0e, 0x89_50_2d, 0x25_31_93, 0x7e_34_bf, 0x29_97_99, 0xa0_a7_a7,
    0x7a_7a_7a, 0xd9_71_99, 0x39_d5_2e, 0xff_d9_1c, 0x66_aa_ff, 0xd9_43_c6, 0xea_78_35, 0xe4_e4_e4,
];

/// What the client has drawn and been told, for a test to read.
pub fn counts() -> (u64, u64, usize) {
    let client = CLIENT.lock().unwrap();
    (client.received, client.submits, client.pipes.values().map(Vec::len).sum())
}

pub fn moving(pos: Pos) -> bool {
    CLIENT.lock().unwrap().moving.contains_key(&pos)
}

pub fn invalidate(pos: Pos) {
    CLIENT.lock().unwrap().moving.remove(&pos);
}
