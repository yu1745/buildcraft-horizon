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
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

/// From BCCE's `LaserBoxRenderer.RENDER_SCALE` and `RenderMarkerVolume.SCALE`.
const BOX_SCALE: f32 = 1.0 / 16.05;
const SIGNAL_SCALE: f32 = 1.0 / 16.2;

/// The pipelines `render_boxes` draws with: one per sprite, because a pipeline binds one texture.
const PIPELINES: [(&str, &str); 5] = [
    ("buildcraftcore:marker_volume_connected", "buildcraftcore:block/lasers/marker_volume_connected"),
    ("buildcraftcore:marker_volume_signal", "buildcraftcore:block/lasers/marker_volume_signal"),
    ("buildcraftcore:stripes_read", "buildcraftcore:block/lasers/stripes_read"),
    ("buildcraftcore:stripes_write", "buildcraftcore:block/lasers/stripes_write"),
    ("buildcraftcore:marker_addon", "minecraft:block/quartz_block_top"),
];
const CONNECTED: usize = 0;
const SIGNAL: usize = 1;
const READ: usize = 2;
const WRITE: usize = 3;
const ADDON: usize = 4;

static RESOLVED: LazyLock<Mutex<[Option<RenderPipelineRef>; PIPELINES.len()]>> =
    LazyLock::new(|| Mutex::new([None; PIPELINES.len()]));

/// `Hooks::register_render_pipelines`: one textured pipeline per sprite the volume boxes use.
pub fn register_pipelines(event: &mut RegisterRenderPipelinesEvent<'_>) {
    let fragment = Identifier::parse("buildcraftcore:marker_sprite").expect("a static id");
    for (id, sprite) in PIPELINES {
        let id = Identifier::parse(id).expect("a static id");
        let sprite = Identifier::parse(sprite).expect("a static id");
        event.pipelines.push(
            RenderPipeline::new(
                id.clone(),
                fragment.clone(),
                PipelineBlend::Translucent,
                WorldDepth::Tested,
            )
            .textured(PipelineTexture::Sprite(sprite)),
        );
    }
}

/// `client_setup` / `client_resources_reloaded`: resolve every pipeline, and again after a reload
/// (an old handle is `Stale`).
pub fn resolve_pipelines(host: &dyn ClientHost) {
    let mut resolved = [None; PIPELINES.len()];
    for (index, (id, _)) in PIPELINES.iter().enumerate() {
        if let Ok(id) = Identifier::parse(id) {
            resolved[index] = host.render_assets().render_pipeline(&id).ok();
        }
    }
    if let Ok(mut cache) = RESOLVED.lock() {
        *cache = resolved;
    }
}

/// One connection with the lookups rendering repeats every frame.
#[derive(Clone)]
struct Cached {
    connection: Connection,
    members: Vec<Pos>,
    /// The axes the connection already uses (BCCE's `getConnectedAxis`), for signal beams.
    taken: [bool; 3],
}

/// The whole client-side marker state: decoded once per changed attachment, then shared by
/// every block entity with an `Arc` instead of decoded and cloned per block entity per frame.
#[derive(Default)]
struct ClientMarkers {
    markers: saved::SavedMarkers,
    volume: Vec<Cached>,
    path: Vec<Cached>,
    volume_at: BTreeMap<Pos, usize>,
    path_at: BTreeMap<Pos, usize>,
}

impl ClientMarkers {
    fn new(markers: &saved::SavedMarkers) -> Self {
        let mut client = ClientMarkers { markers: markers.clone(), ..ClientMarkers::default() };
        for kind in [Kind::Volume, Kind::Path] {
            let graph = markers.graph(kind);
            let (cache, index) = match kind {
                Kind::Volume => (&mut client.volume, &mut client.volume_at),
                Kind::Path => (&mut client.path, &mut client.path_at),
            };
            for connection in graph.connections() {
                let members = connection.markers();
                let mut taken = [false; 3];
                for a in &members {
                    for b in &members {
                        if let Some(axis) = super::graph::direct_axis(*a, *b) {
                            taken[axis] = true;
                        }
                    }
                }
                let at = cache.len();
                for pos in &members {
                    index.insert(*pos, at);
                }
                cache.push(Cached { connection: connection.clone(), members, taken });
            }
        }
        client
    }

    fn connection(&self, kind: Kind, pos: Pos) -> Option<&Cached> {
        let index = match kind {
            Kind::Volume => &self.volume_at,
            Kind::Path => &self.path_at,
        };
        index.get(&pos).and_then(|at| match kind {
            Kind::Volume => self.volume.get(*at),
            Kind::Path => self.path.get(*at),
        })
    }

    fn graph(&self, kind: Kind) -> &Graph {
        self.markers.graph(kind)
    }
}

static MARKER_CACHE: LazyLock<Mutex<Arc<ClientMarkers>>> =
    LazyLock::new(|| Mutex::new(Arc::new(ClientMarkers::default())));
static LAST_MARKERS: LazyLock<Mutex<Vec<u8>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static BOX_CACHE: LazyLock<Mutex<Arc<VolumeData>>> =
    LazyLock::new(|| Mutex::new(Arc::new(VolumeData::default())));
static LAST_BOXES: LazyLock<Mutex<Vec<u8>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// The connector held, read once per frame rather than twice per block entity: the hand does not
/// change within one client tick, and rendering repeats it for every marker in view.
static CONNECTOR: LazyLock<Mutex<(i64, bool)>> = LazyLock::new(|| Mutex::new((i64::MIN, false)));
static TICK: LazyLock<Mutex<i64>> = LazyLock::new(|| Mutex::new(i64::MIN));

/// Read the synced level attachments once a client tick. Rendering hooks get an immutable host,
/// and `attachments()` needs a mutable one, so the snapshot is taken here.
pub fn refresh(host: &mut dyn ClientHost) {
    if let Ok(mut tick) = TICK.lock() {
        *tick = tick.saturating_add(1);
    }
    let marker_bytes = saved::MARKERS.get(host.attachments(), Holder::Level).unwrap_or_default();
    let box_bytes = saved::BOXES.get(host.attachments(), Holder::Level).unwrap_or_default();
    if LAST_MARKERS.lock().map(|last| *last != marker_bytes).unwrap_or(true) {
        let markers = saved::SavedMarkers::decode(&marker_bytes);
        *MARKER_CACHE.lock().unwrap() = Arc::new(ClientMarkers::new(&markers));
        if let Ok(mut last) = LAST_MARKERS.lock() {
            *last = marker_bytes;
        }
    }
    if LAST_BOXES.lock().map(|last| *last != box_bytes).unwrap_or(true) {
        *BOX_CACHE.lock().unwrap() = Arc::new(VolumeData::decode(&box_bytes).unwrap_or_default());
        if let Ok(mut last) = LAST_BOXES.lock() {
            *last = box_bytes;
        }
    }
}

/// The synced marker graphs, decoded only when the attachment's bytes changed.
fn markers() -> Arc<ClientMarkers> {
    MARKER_CACHE.lock().unwrap().clone()
}

fn boxes() -> Arc<VolumeData> {
    BOX_CACHE.lock().unwrap().clone()
}

pub fn reset() {
    *MARKER_CACHE.lock().unwrap() = Arc::new(ClientMarkers::default());
    *BOX_CACHE.lock().unwrap() = Arc::new(VolumeData::default());
    LAST_MARKERS.lock().map(|mut last| last.clear());
    LAST_BOXES.lock().map(|mut last| last.clear());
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

/// The connector held, answered once per game time.
fn connector_held(host: &dyn ClientHost) -> bool {
    let game_time = TICK.lock().map(|tick| *tick).unwrap_or(i64::MIN);
    if let Ok(mut cache) = CONNECTOR.lock()
        && cache.0 == game_time
    {
        return cache.1;
    }
    let held = holding_connector(host);
    if let Ok(mut cache) = CONNECTOR.lock() {
        *cache = (game_time, held);
    }
    held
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
    if !markers.graph(kind).has_marker(pos) {
        return;
    }
    let connector = connector_held(host);

    if let Some(connection) = markers.connection(kind, pos) {
        match &connection.connection {
            // A box outline is one small shape: the marker nearest the camera draws it once.
            Connection::Volume { .. } => {
                if is_nearest(host, pos, &connection.members) {
                    draw_connection(draw, pos, &connection.connection);
                }
            }
            // A long path is one segment per marker: each block entity pays for its own piece
            // instead of one marker paying for all 64 in a single `submit` call.
            Connection::Path { order, looped } => draw_path_segment(draw, pos, order, *looped),
        }
    }

    if connector {
        for other in markers.graph(kind).valid_connections(pos) {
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
        let taken = markers.connection(kind, pos).map_or([false; 3], |connection| connection.taken);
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

/// The segment of a path that starts at `pos`.
fn draw_path_segment(draw: &mut dyn BlockEntityDrawContext, pos: Pos, order: &[Pos], looped: bool) {
    if let Some(next) = super::graph::segment_from(order, looped, pos) {
        beam(draw, pos, &laser::MARKER_PATH_CONNECTED, center(pos), center(next), 1.0 / 16.05, 0.125);
    }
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
    let mut min = [-1.0f64; 3];
    let mut max = [2.0f64; 3];
    let mut include = |at: Pos| {
        for axis in 0..3 {
            min[axis] = min[axis].min(f64::from(at[axis] - pos[axis]));
            max[axis] = max[axis].max(f64::from(at[axis] - pos[axis] + 1));
        }
    };
    if let Some(connection) = markers.connection(kind, pos) {
        for at in &connection.members {
            include(*at);
        }
    }
    if connector_held(host) {
        for at in markers.graph(kind).valid_connections(pos) {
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

/// Volume boxes after translucent terrain: `LaserBoxRenderer`'s textured edges (`center = false`)
/// through the laser pipelines, and `AddonDefaultRenderer`'s opaque `quartz_block_top` cube.
pub fn render_boxes(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let data = boxes();
    if data.boxes.is_empty() {
        return;
    }
    let Some(pipelines) = RESOLVED.lock().map(|cache| *cache).ok() else { return };
    let me = host.local_player().map(|player| player.uuid());
    let mut batches: [Vec<PipelineQuad>; PIPELINES.len()] = Default::default();
    for volume_box in &data.boxes {
        // BCCE: the editing player alone sees the blue signal laser; everyone else sees the red
        // box, or the machine's stripes.
        let batch = if volume_box.editing.is_some() && volume_box.editing == me {
            SIGNAL
        } else {
            match volume_box.machine_use() {
                Some(0) => WRITE,
                Some(1) => READ,
                _ => CONNECTED,
            }
        };
        for beam in box_edges(&volume_box.area()) {
            for quad in laser::bake(beam) {
                batches[batch].push(pipeline_quad(quad, 0xFF_FF_FF_FF));
            }
        }
        for slot in volume_box.addons.keys().copied() {
            let bounds = volume::slot_box(slot, volume_box.area(), 1.0 / 16.0);
            addon_quads(bounds, &mut batches[ADDON]);
        }
    }
    for (index, quads) in batches.iter().enumerate() {
        if quads.is_empty() {
            continue;
        }
        if let Some(pipeline) = pipelines[index] {
            let _ = draw.pipeline_quads(pipeline, quads);
        }
    }
}

/// One box outline through the same marker box laser (`LaserBoxRenderer`), for a machine that
/// marks an area (the architect table's scan box).
pub fn render_outline(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, min: Pos, max: Pos) {
    let Some(pipelines) = RESOLVED.lock().map(|cache| *cache).ok() else { return };
    let Some(pipeline) = pipelines[CONNECTED] else { return };
    let area = super::graph::Area { min, max };
    let quads: Vec<PipelineQuad> = box_edges(&area)
        .into_iter()
        .flat_map(laser::bake)
        .map(|quad| pipeline_quad(quad, 0xFF_FF_FF_FF))
        .collect();
    if !quads.is_empty() {
        let _ = draw.pipeline_quads(pipeline, &quads);
    }
    let _ = host;
}

/// `LaserBoxRenderer.makeLaserBox(..., center = false)`: every edge of the box from the block's
/// lower corner to the upper corner + 1, each end pulled 1/16 in along the edge.
fn box_edges(area: &Area) -> Vec<laser::Beam> {
    let min = [f64::from(area.min[0]), f64::from(area.min[1]), f64::from(area.min[2])];
    let max = [f64::from(area.max[0] + 1), f64::from(area.max[1] + 1), f64::from(area.max[2] + 1)];
    let corner = |bits: usize| -> [f64; 3] {
        std::array::from_fn(|axis| if bits >> axis & 1 == 0 { min[axis] } else { max[axis] })
    };
    let mut edges = Vec::new();
    for axis in 0..3 {
        for other in 0..8 {
            if other >> axis & 1 != 0 {
                continue;
            }
            let mut end = other;
            end |= 1 << axis;
            let mut from = corner(other);
            let mut to = corner(end);
            // `makeLaser`: `min + face(positive) * 1/16`, `max + face(negative) * 1/16`.
            from[axis] += 1.0 / 16.0;
            to[axis] -= 1.0 / 16.0;
            let from: [f32; 3] = from.map(|value| value as f32);
            let to: [f32; 3] = to.map(|value| value as f32);
            edges.push(laser::Beam::new(&laser::MARKER_VOLUME_CONNECTED, from, to).scaled(BOX_SCALE));
        }
    }
    edges
}

fn pipeline_quad(quad: laser::Quad, color: u32) -> PipelineQuad {
    let corners = quad.corners.map(|corner| corner.map(f64::from));
    let [u0, v0, u1, v1] = quad.uv;
    let uv = [
        [u0 / 16.0, v0 / 16.0],
        [u0 / 16.0, v1 / 16.0],
        [u1 / 16.0, v1 / 16.0],
        [u1 / 16.0, v0 / 16.0],
    ];
    PipelineQuad::new(corners, uv, color)
}

/// BCCE's `AddonQuadRenderer.box`: the six faces of the 2/16 cube, each with its own shade and the
/// `quartz_block_top` sprite.
fn addon_quads(bounds: [f64; 6], out: &mut Vec<PipelineQuad>) {
    let [x0, y0, z0, x1, y1, z1] = bounds;
    let uv = [[0.0f32, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
    // `AddonQuadRenderer.box`'s order and winding. Both Z faces are 204; the old port had 255 on +Z.
    let faces: [(u32, [[f64; 3]; 4]); 6] = [
        (204, [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]]),
        (204, [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]),
        (127, [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]]),
        (255, [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]]),
        (153, [[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]]),
        (153, [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]]),
    ];
    for (shade, corners) in faces {
        let color = 0xFF_00_00_00 | (u32::from(shade) * 0x00_01_01_01);
        out.push(PipelineQuad::new(corners, uv, color));
    }
}

/// 规划器面板只读取最近一次同步的附件，不逐帧解码整张体积框表。
pub fn volume_snapshot() -> Arc<VolumeData> {
    boxes()
}
