//! What a marking block draws on the client: connected volume boxes, path lines, the volume
//! marker's redstone direction beams, and the possible connections shown while a marker
//! connector is held.
//!
//! BCCE draws marker connections from `MarkerRenderer`, the volume signal beams from
//! `RenderMarkerVolume`, and the possible lines plus the box from `RenderTickListener`. Here the
//! beams come out of a marker block entity's own pass with package 01's `core::laser`, so they
//! keep BCCE's laser types, textures, row arithmetic, thickness and inset. A connection is drawn
//! by the marker closest to the camera: every marker of the connection widens its render bounds
//! to the whole connection, so a long line does not vanish when its first block leaves the
//! screen, and it is still drawn once rather than once per marker.
//!
//! Volume boxes have no block entity in BCCE either. `WorldDrawContext` has no textured quads,
//! so their outline is drawn as unlit world lines at the colour sampled from BCCE's own laser
//! sprites; `docs/wp19.md` records that difference.

use mod_api::*;

use super::graph::{Area, Connection, Graph, Kind, Pos};
use super::saved;
use super::volume::{self, VolumeData};
use crate::core::laser;
use std::sync::{LazyLock, Mutex};

/// BCCE's `marker_volume_connected`: (175, 30, 30).
const VOLUME_RED: u32 = 0xFF_AF_1E_1E;
/// BCCE's `marker_volume_signal`: (50, 115, 223).
const VOLUME_BLUE: u32 = 0xFF_32_73_DF;
/// BCCE's `stripes_read`: (75, 110, 228).
const STRIPES_READ: u32 = 0xFF_4B_6E_E4;
/// BCCE's `stripes_write`: (255, 237, 51).
const STRIPES_WRITE: u32 = 0xFF_FF_ED_33;
/// From BCCE's `LaserBoxRenderer.RENDER_SCALE` and `RenderMarkerVolume.SCALE`.
const BOX_SCALE: f32 = 1.0 / 16.05;
const SIGNAL_SCALE: f32 = 1.0 / 16.2;

static MARKER_CACHE: LazyLock<Mutex<saved::SavedMarkers>> =
    LazyLock::new(|| Mutex::new(saved::SavedMarkers::default()));
static BOX_CACHE: LazyLock<Mutex<VolumeData>> =
    LazyLock::new(|| Mutex::new(VolumeData::default()));

/// Read the synced level attachments once a client tick. Rendering hooks get an immutable host,
/// and `attachments()` needs a mutable one, so the snapshot is taken here.
pub fn refresh(host: &mut dyn ClientHost) {
    let marker_bytes = saved::MARKERS.get(host.attachments(), Holder::Level).unwrap_or_default();
    let box_bytes = saved::BOXES.get(host.attachments(), Holder::Level).unwrap_or_default();
    *MARKER_CACHE.lock().unwrap() = saved::SavedMarkers::decode(&marker_bytes);
    *BOX_CACHE.lock().unwrap() = VolumeData::decode(&box_bytes).unwrap_or_default();
}

/// The synced marker graphs, decoded only when the attachment's bytes changed.
pub fn markers() -> saved::SavedMarkers {
    MARKER_CACHE.lock().unwrap().clone()
}

pub fn boxes() -> VolumeData {
    BOX_CACHE.lock().unwrap().clone()
}

pub fn reset() {
    *MARKER_CACHE.lock().unwrap() = saved::SavedMarkers::default();
    *BOX_CACHE.lock().unwrap() = VolumeData::default();
}

fn camera(host: &dyn ClientHost) -> [f64; 3] {
    host.camera().map_or([0.0; 3], |camera| camera.position)
}

fn distance_sq(a: [f64; 3], b: Pos) -> f64 {
    (0..3).map(|axis| (a[axis] - (f64::from(b[axis]) + 0.5)).powi(2)).sum()
}

/// Whether `self_pos` is the marker of `positions` nearest the camera; ties go to the first
/// position in sort order, so exactly one marker draws a connection.
fn is_nearest(host: &dyn ClientHost, self_pos: Pos, positions: &[Pos]) -> bool {
    let eye = camera(host);
    let mut best = self_pos;
    let mut best_distance = distance_sq(eye, self_pos);
    for pos in positions {
        let distance = distance_sq(eye, *pos);
        if distance < best_distance || (distance == best_distance && *pos < best) {
            best = *pos;
            best_distance = distance;
        }
    }
    best == self_pos
}

/// The item in either hand is the marker connector.
pub fn holding_connector(host: &dyn ClientHost) -> bool {
    let Some(player) = host.local_player() else { return false };
    let Some(living) = host.living(player.entity()) else { return false };
    for hand in [Hand::Main, Hand::Off] {
        if living
            .hand_item(host, hand)
            .is_some_and(|stack| stack.item() == super::connector_key())
        {
            return true;
        }
    }
    false
}

fn looking_at_pair(host: &dyn ClientHost, a: Pos, b: Pos) -> bool {
    let Some(player) = host.local_player() else { return false };
    let entity = player.entity();
    let (Some(eye), Some([yaw, pitch])) = (entity.eye_position(host), entity.rotation(host)) else {
        return false;
    };
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let look = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    connector_uses_line(eye, look, a, b)
}

/// BCCE's `ItemMarkerConnector.MarkerLineInteraction`: the player's eye is within 3 blocks of
/// the closest point and within 0.3 of the line.
pub fn connector_uses_line(eye: [f64; 3], look: [f64; 3], a: Pos, b: Pos) -> bool {
    let line_start = center(a);
    let line_end = center(b);
    let mut ia = 0.0f64;
    let mut ib = 1.0f64;
    let mut step = 0.5f64;
    let mut best = line_start;
    let mut best_distance = f64::MAX;
    for _ in 0..10 {
        let point_a: [f64; 3] = std::array::from_fn(|axis| line_start[axis] + (line_end[axis] - line_start[axis]) * ia);
        let point_b: [f64; 3] = std::array::from_fn(|axis| line_start[axis] + (line_end[axis] - line_start[axis]) * ib);
        let closest_a = closest_on_ray(point_a, eye, look);
        let closest_b = closest_on_ray(point_b, eye, look);
        let da = squared(point_a, closest_a);
        let db = squared(point_b, closest_b);
        if da < db {
            best = point_a;
            best_distance = da;
            ib -= step;
        } else {
            best = point_b;
            best_distance = db;
            ia += step;
        }
        step /= 2.0;
    }
    let distance_to_point = squared(best, eye).sqrt();
    distance_to_point <= 3.0 && best_distance.sqrt() < 0.3
}

fn closest_on_ray(point: [f64; 3], origin: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let length = squared(direction, [0.0; 3]).sqrt();
    if length < 1e-9 {
        return origin;
    }
    let unit: [f64; 3] = direction.map(|value| value / length);
    let delta: [f64; 3] = std::array::from_fn(|axis| point[axis] - origin[axis]);
    let dot = (0..3).map(|axis| delta[axis] * unit[axis]).sum::<f64>();
    std::array::from_fn(|axis| origin[axis] + unit[axis] * dot)
}

fn squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

fn center(pos: Pos) -> [f64; 3] {
    [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]
}

fn local(world: [f64; 3], pos: Pos) -> [f32; 3] {
    std::array::from_fn(|axis| (world[axis] - f64::from(pos[axis])) as f32)
}

fn inset(mut from: [f64; 3], mut to: [f64; 3], by: f64) -> ([f64; 3], [f64; 3]) {
    let delta: [f64; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
    let length = squared(delta, [0.0; 3]).sqrt();
    if length < 1e-9 {
        return (from, to);
    }
    for axis in 0..3 {
        let unit = delta[axis] / length * by;
        from[axis] += unit;
        to[axis] -= unit;
    }
    (from, to)
}

fn beam(draw: &mut dyn BlockEntityDrawContext, pos: Pos, kind: &'static laser::Type, from: [f64; 3], to: [f64; 3], scale: f32, by: f64) {
    let (from, to) = inset(from, to, by);
    let beam = laser::Beam::new(kind, local(from, pos), local(to, pos)).scaled(scale);
    let _ = laser::draw(draw, beam);
}

/// One marker block entity's share of the drawing.
pub fn submit(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: Pos, kind: Kind, nbt: &Compound) {
    let markers = markers();
    let graph = markers.graph(kind);
    if !graph.has_marker(pos) {
        return;
    }
    let connector = holding_connector(host);

    if let Some(connection) = graph.connection_for(pos) {
        let positions = connection.markers();
        if is_nearest(host, pos, &positions) {
            draw_connection(draw, pos, connection);
        }
    }

    if connector {
        for other in graph.valid_connections(pos) {
            let mut pair = vec![pos, other];
            pair.sort();
            if !is_nearest(host, pos, &pair) {
                continue;
            }
            let kind = if looking_at_pair(host, pos, other) {
                &laser::MARKER_DEFAULT_POSSIBLE
            } else {
                match kind {
                    Kind::Volume => &laser::MARKER_VOLUME_POSSIBLE,
                    Kind::Path => &laser::MARKER_PATH_POSSIBLE,
                }
            };
            beam(draw, pos, kind, center(pos), center(other), 1.0 / 16.0, 0.125);
        }
    }

    if kind == Kind::Volume && byte(nbt, "Signals") != 0 {
        let taken = taken_axes(pos, graph);
        let from = center(pos);
        for axis in 0..3 {
            if taken[axis] {
                continue;
            }
            for sign in [-1.0f64, 1.0] {
                let mut to = from;
                to[axis] += sign * 64.0;
                beam(draw, pos, &laser::MARKER_VOLUME_SIGNAL, from, to, SIGNAL_SCALE, 1.0 / 16.0);
            }
        }
    }
}

fn taken_axes(pos: Pos, graph: &Graph) -> [bool; 3] {
    let mut taken = [false; 3];
    if let Some(connection) = graph.connection_for(pos)
        && let Connection::Volume { markers } = connection
    {
        for a in markers {
            for b in markers {
                if let Some(axis) = super::graph::direct_axis(*a, *b) {
                    taken[axis] = true;
                }
            }
        }
    }
    taken
}

fn draw_connection(draw: &mut dyn BlockEntityDrawContext, pos: Pos, connection: &Connection) {
    match connection {
        Connection::Volume { markers } => {
            let Some(area) = super::graph::Area::of(markers.iter().copied()) else { return };
            // `LaserBoxRenderer.makeLaserBox(box, type, center = true)`.
            let min = center(area.min);
            let max = center(area.max);
            let mut v = [[[[0.0f64; 3]; 2]; 2]; 2];
            v[0][0][0] = min;
            v[1][0][0] = [max[0], min[1], min[2]];
            v[0][1][0] = [min[0], max[1], min[2]];
            v[1][1][0] = [max[0], max[1], min[2]];
            v[0][0][1] = [min[0], min[1], max[2]];
            v[1][0][1] = [max[0], min[1], max[2]];
            v[0][1][1] = [min[0], max[1], max[2]];
            v[1][1][1] = max;
            let spanned = [
                area.max[0] - area.min[0] + 1 > 1,
                area.max[1] - area.min[1] + 1 > 1,
                area.max[2] - area.min[2] + 1 > 1,
            ];
            let mut edges: Vec<([f64; 3], [f64; 3])> = Vec::new();
            if spanned[0] {
                edges.push((v[0][0][0], v[1][0][0]));
                if spanned[1] {
                    edges.push((v[0][1][0], v[1][1][0]));
                    if spanned[2] {
                        edges.push((v[0][1][1], v[1][1][1]));
                    }
                }
                if spanned[2] {
                    edges.push((v[0][0][1], v[1][0][1]));
                }
            }
            if spanned[1] {
                edges.push((v[0][0][0], v[0][1][0]));
                if spanned[0] {
                    edges.push((v[1][0][0], v[1][1][0]));
                    if spanned[2] {
                        edges.push((v[1][0][1], v[1][1][1]));
                    }
                }
                if spanned[2] {
                    edges.push((v[0][0][1], v[0][1][1]));
                }
            }
            if spanned[2] {
                edges.push((v[0][0][0], v[0][0][1]));
                if spanned[0] {
                    edges.push((v[1][0][0], v[1][0][1]));
                    if spanned[1] {
                        edges.push((v[1][1][0], v[1][1][1]));
                    }
                }
                if spanned[1] {
                    edges.push((v[0][1][0], v[0][1][1]));
                }
            }
            for (from, to) in edges {
                beam(draw, pos, &laser::MARKER_VOLUME_CONNECTED, from, to, BOX_SCALE, 1.0 / 16.0);
            }
        }
        Connection::Path { order, looped } => {
            for pair in order.windows(2) {
                beam(draw, pos, &laser::MARKER_PATH_CONNECTED, center(pair[0]), center(pair[1]), 1.0 / 16.05, 0.125);
            }
            if *looped && order.len() > 2 {
                beam(draw, pos, &laser::MARKER_PATH_CONNECTED, center(order[order.len() - 1]), center(order[0]), 1.0 / 16.05, 0.125);
            }
        }
    }
}

/// Render bounds: the whole connection, all possible partners while the connector is held, or
/// the signal beams' 64-block reach.
pub fn bounds(host: &dyn ClientHost, pos: Pos, kind: Kind, nbt: &Compound) -> [f64; 6] {
    let markers = markers();
    let graph = markers.graph(kind);
    let mut min = [-1.0f64; 3];
    let mut max = [2.0f64; 3];
    let mut include = |at: Pos| {
        for axis in 0..3 {
            min[axis] = min[axis].min(f64::from(at[axis] - pos[axis]));
            max[axis] = max[axis].max(f64::from(at[axis] - pos[axis] + 1));
        }
    };
    if let Some(connection) = graph.connection_for(pos) {
        for at in connection.markers() {
            include(at);
        }
    }
    if holding_connector(host) {
        for at in graph.valid_connections(pos) {
            include(at);
        }
    }
    if kind == Kind::Volume && byte(nbt, "Signals") != 0 {
        min = [-65.0; 3];
        max = [66.0; 3];
    }
    [min[0], min[1], min[2], max[0], max[1], max[2]]
}

fn byte(nbt: &Compound, key: &str) -> i8 {
    match nbt.get(&key.into()) {
        Some(Tag::Byte(value)) => *value,
        _ => 0,
    }
}

/// Volume boxes after translucent terrain: unlit lines at BCCE's colours, and a small white cube
/// for every mounted add-on.
pub fn render_boxes(_host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let data = boxes();
    let mut lines = Vec::new();
    let mut quads = Vec::new();
    for volume_box in &data.boxes {
        let color = if volume_box.is_editing() {
            VOLUME_BLUE
        } else {
            match volume_box.machine_use() {
                Some(0) => STRIPES_WRITE,
                Some(1) => STRIPES_READ,
                _ => VOLUME_RED,
            }
        };
        box_lines(&volume_box.area(), color, &mut lines);
        for slot in volume_box.addons.keys().copied() {
            let bounds = volume::slot_box(slot, volume_box.area(), 1.0 / 16.0);
            cube_quads(bounds, 0x60_FF_FF_FF, &mut quads);
        }
    }
    if !lines.is_empty() {
        let _ = draw.lines(&lines);
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

fn box_lines(area: &Area, color: u32, out: &mut Vec<WorldLine>) {
    let min = [f64::from(area.min[0]), f64::from(area.min[1]), f64::from(area.min[2])];
    let max = [f64::from(area.max[0] + 1), f64::from(area.max[1] + 1), f64::from(area.max[2] + 1)];
    let corner = |bits: usize| -> [f64; 3] {
        std::array::from_fn(|axis| if bits >> axis & 1 == 0 { min[axis] } else { max[axis] })
    };
    for axis in 0..3 {
        for other in 0..8 {
            if other >> axis & 1 != 0 {
                continue;
            }
            let mut end = other;
            end |= 1 << axis;
            out.push(WorldLine::new(corner(other), corner(end), color, 3.0, WorldDepth::Tested));
        }
    }
}

fn cube_quads(bounds: [f64; 6], color: u32, out: &mut Vec<WorldQuad>) {
    let [x0, y0, z0, x1, y1, z1] = bounds;
    let corners = [
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
    ];
    for face in corners {
        out.push(WorldQuad::new(face, color, WorldDepth::Tested));
    }
}
