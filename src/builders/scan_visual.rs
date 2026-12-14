//! The architect table's scan animation: one packet per tick with the cells scanned that tick
//! (BCCE `NET_SCAN`), a 5-tick fading green cube at each, and the scan box outline drawn with
//! package 19's marker laser box.
//!
//! Nothing is built or drawn while no scan is running: the client state is empty, an atomic
//! flag short-circuits both the tick and the render, and the outline function returns at once.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::util::Pos;

/// BCCE's fading green cube lives for five ticks.
pub const FADE_TICKS: u64 = 5;

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ScanBeam {
    pub table: Vec<i32>,
    pub min: Vec<i32>,
    pub max: Vec<i32>,
    /// World positions, flat x, y, z.
    pub cells: Vec<i32>,
}

static TO_CLIENT: OnceLock<ToClient<ScanBeam>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Beam {
    table: Pos,
    born: u64,
    cell: Pos,
}

#[derive(Clone, Copy)]
struct BoxOutline {
    table: Pos,
    min: Pos,
    max: Pos,
    last: u64,
}

#[derive(Default)]
struct Client {
    tick: u64,
    cells: Vec<Beam>,
    boxes: BTreeMap<(Pos, Pos, Pos), BoxOutline>,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

pub fn reset() {
    if let Ok(mut client) = CLIENT.lock() {
        *client = Client::default();
    }
    ACTIVE.store(false, Ordering::Relaxed);
}

pub fn register_payloads(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = TO_CLIENT.set(payloads.play_to_client_typed(
        PayloadId("buildcraftbuilders:architect_scan".into()),
        receive,
    ));
}

fn positions(bytes: &[i32]) -> Option<Pos> {
    (bytes.len() == 3).then(|| [bytes[0], bytes[1], bytes[2]])
}

fn receive(payload: ScanBeam, _: &mut dyn IPayloadContext) -> Result<(), String> {
    let Some(table) = positions(&payload.table) else { return Err("scan table needs three numbers".into()) };
    let Some(min) = positions(&payload.min) else { return Err("scan box min needs three numbers".into()) };
    let Some(max) = positions(&payload.max) else { return Err("scan box max needs three numbers".into()) };
    if payload.cells.len() % 3 != 0 || payload.cells.len() / 3 > 900 {
        return Err("scan cell batch is malformed".into());
    }
    let Ok(mut client) = CLIENT.lock() else { return Ok(()) };
    let now = client.tick;
    for cell in payload.cells.chunks_exact(3) {
        client.cells.push(Beam { table, born: now, cell: [cell[0], cell[1], cell[2]] });
    }
    client.boxes.insert((table, min, max), BoxOutline { table, min, max, last: now });
    ACTIVE.store(true, Ordering::Relaxed);
    Ok(())
}

/// One packet per tick: the cells just scanned and the box they belong to.
pub fn send(host: &mut dyn ServerHost, level: LevelRef, table: Pos, min: Pos, max: Pos, scanned: &[Pos]) {
    if scanned.is_empty() {
        return;
    }
    let Some(token) = TO_CLIENT.get() else { return };
    let cells = scanned.iter().flat_map(|pos| *pos).collect();
    let _ = token.send_in_level(
        host,
        level,
        &ScanBeam {
            table: table.to_vec(),
            min: min.to_vec(),
            max: max.to_vec(),
            cells,
        },
    );
}

/// `client_tick_post`: count ticks and drop what has reached the end of its fade. No allocation
/// or lock while the screen has no scan.
pub fn client_tick() {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut client) = CLIENT.lock() else { return };
    client.tick = client.tick.wrapping_add(1);
    let now = client.tick;
    client.cells.retain(|beam| now.wrapping_sub(beam.born) < FADE_TICKS);
    client.boxes.retain(|_, outline| now.wrapping_sub(outline.last) < FADE_TICKS);
    if client.cells.is_empty() && client.boxes.is_empty() {
        ACTIVE.store(false, Ordering::Relaxed);
    }
}

/// `block_entity_submit` of the architect table: its own scanned cells as green fading cubes.
pub fn render_cells(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: Pos) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let beams: Vec<(Pos, u64)> = {
        let Ok(client) = CLIENT.lock() else { return };
        client
            .cells
            .iter()
            .filter(|beam| beam.table == pos)
            .map(|beam| (beam.cell, beam.born))
            .collect()
    };
    if beams.is_empty() {
        return;
    }
    let now = CLIENT.lock().map(|client| client.tick).unwrap_or(0);
    let _ = host;
    for (cell, born) in beams {
        let age = now.wrapping_sub(born).min(FADE_TICKS);
        let alpha = ((FADE_TICKS - age) as f32 / FADE_TICKS as f32 * 0.7 * 255.0) as u32;
        let tint = ((alpha & 0xFF) << 24) | 0x00_40_FF_40;
        let offset: [f32; 3] = std::array::from_fn(|axis| (cell[axis] - pos[axis]) as f32 * 16.0);
        let low = std::array::from_fn(|axis| offset[axis] + 2.0);
        let high = std::array::from_fn(|axis| offset[axis] + 14.0);
        // A plain white sprite that the block entity draw's GUI atlas carries (the pipe
        // package's coloured item box); the tint makes it the scan's green.
        let faces = std::array::from_fn(|_| Some(CubeFace::new("buildcrafttransport:pipes/colour_item_box")));
        let _ = draw.cube(low, high, faces, tint);
    }
}

/// The client-side bounds of the scan this table is drawing, relative to its block position,
/// so the block entity is not culled before its cubes are submitted.
pub fn bounds_for(table: Pos) -> Option<[f32; 6]> {
    if !ACTIVE.load(Ordering::Relaxed) {
        return None;
    }
    let client = CLIENT.lock().ok()?;
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    let mut any = false;
    let mut include = |min: Pos, max: Pos| {
        any = true;
        for axis in 0..3 {
            low[axis] = low[axis].min((min[axis] - table[axis]) as f32);
            high[axis] = high[axis].max((max[axis] - table[axis] + 1) as f32);
        }
    };
    for beam in client.cells.iter().filter(|beam| beam.table == table) {
        include(beam.cell, beam.cell);
    }
    for outline in client.boxes.values().filter(|outline| outline.table == table) {
        include(outline.min, outline.max);
    }
    any.then(|| [low[0], low[1], low[2], high[0], high[1], high[2]])
}

/// `render_level_stage`: the outline of every scan box still animating, through package 19's
/// marker box laser. Empty state returns before taking any lock or pipeline.
pub fn render_boxes(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let boxes: Vec<(Pos, Pos)> = match CLIENT.lock() {
        Ok(client) => client.boxes.values().map(|outline| (outline.min, outline.max)).collect(),
        Err(_) => return,
    };
    for (min, max) in boxes {
        crate::core::marker::client::render_outline(host, draw, min, max);
    }
}

