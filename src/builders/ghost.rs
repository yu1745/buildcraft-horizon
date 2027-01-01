//! Client-side blueprint ghosts, blueprints' 3D preview scenes, and the shared preview cache.
//!
//! The server sends the snapshot's content key, base, turning, status, pending bitmap, the path
//! and the two task queues (`block_entity_update_tag`). The decoded snapshot comes from the
//! on-demand snapshot cache (`client_snapshots`). Everything that depends on the snapshot or the
//! work structure is built once when that data changes: the cells for the model tier, the
//! visible-face list for the pipeline tier, the scene used by the builder screen and item
//! tooltip, and the cached laser geometry of the work box, path, task highlights and robot.
//!
//! Rendering follows `docs/architecture.md` 3.8: up to 1,024 pending cells use one tinted standalone
//! model with `draw.model` and `keep()`; larger ghosts use `pipeline_quads` with only uncovered
//! faces, limited to the view's shared quad capacity. A frame never scans or decodes a snapshot
//! and never bakes a laser beam: it only draws cached geometry.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use crate::core::laser;
use crate::util::Pos;

use super::client_snapshots;
use super::items;
use super::snapshot::rotate;
use super::snapshot::schematic::BlockKind;
use super::snapshot::snap::{self, Snapshot};
use super::surface::{self, Surface};
use super::task;

pub const GHOST_MODEL: &str = "buildcraftbuilders:block/ghost";
pub const GHOST_PIPELINE: &str = "buildcraftbuilders:ghost_quads";
const GHOST_SHADER: &str = "buildcraftbuilders:ghost";
const GHOST_SPRITE: &str = "buildcraftbuilders:blocks/builder/side";
const LAMP_SPRITE: &str = "minecraft:block/quartz_block_bottom";

const MODEL_CELLS: usize = 1024;
const MAX_PIPELINE_QUADS: usize = 4096;
const SCENE_BLOCKS: usize = 4096;
const MAX_CLIENT_TASKS: usize = 64;
const MAX_CLIENT_PATH: usize = 4096;
const MODEL_TINT: u32 = 0x80ff_ffff;
const QUAD_TINT: u32 = 0x80ff_ffff;
const FULL_LIGHT: u32 = 0xf0_00_f0;
const BOX_SCALE: f32 = 1.0 / 16.05;
const PATH_SCALE: f32 = 1.0 / 16.1;
const ROBOT_SCALE: f32 = 1.0 / 24.0;
const SNAPSHOT_KEY: &str = "SnapKey";
const SNAPSHOT_TYPE: &str = "SnapshotType";
const PENDING: &str = "Pending";
const BASE: &str = "Base";
const LOW: &str = "Low";
const HIGH: &str = "High";
const TURNS: &str = "Turns";
const PATH: &str = "Path";
const STATUS: &str = "Status";
const CLIENT_BREAK: &str = "ClientBreak";
const CLIENT_PLACE: &str = "ClientPlace";
const LAMP_OFF: u32 = 0x1f_10_1b;
const LAMP_GREEN: u32 = 0x77_dd_77;
const LAMP_RED: u32 = 0xdd_22_22;

static MODEL: LazyLock<Mutex<Option<ModelRef>>> = LazyLock::new(|| Mutex::new(None));
static PIPELINE: LazyLock<Mutex<Option<RenderPipelineRef>>> = LazyLock::new(|| Mutex::new(None));

#[derive(Clone, Debug)]
struct ClientTask {
    pos: Pos,
    power: i64,
    target: i64,
    items: Vec<(String, i32)>,
}

#[derive(Clone, Copy)]
struct CachedQuad {
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}

#[derive(Clone, Default)]
struct QuadBatch {
    sprite: &'static str,
    quads: Vec<CachedQuad>,
}

impl QuadBatch {
    fn new(sprite: &'static str) -> Self {
        Self { sprite, quads: Vec::new() }
    }

    fn push_beam(&mut self, beam: laser::Beam, origin: Pos) {
        self.sprite = beam.kind.sprite;
        for quad in laser::bake(beam) {
            let corners = quad.corners.map(|corner| {
                [
                    corner[0] - origin[0] as f32,
                    corner[1] - origin[1] as f32,
                    corner[2] - origin[2] as f32,
                ]
            });
            self.quads.push(CachedQuad { corners, uv: quad.uv });
        }
    }

    fn draw(&self, draw: &mut dyn BlockEntityDrawContext) {
        for quad in &self.quads {
            let _ = draw.quad(self.sprite, quad.corners, quad.uv, 0x00ff_ffff);
        }
    }
}

/// Everything that depends on task positions, the path or the building box, rebuilt only when the
/// server sends a different structure. Progress updates only replace `power` on the task lists.
#[derive(Clone, Default)]
struct WorkGeometry {
    workbox: QuadBatch,
    path: QuadBatch,
    highlights: Vec<WorldLine>,
    robot: QuadBatch,
    break_beams: Vec<Vec<CachedQuad>>,
}

/// One machine's ghost geometry and its screen preview, rebuilt only when the server sends a
/// different snapshot, turning, base or pending bitmap.
struct Machine {
    hash: Option<[u8; 32]>,
    turns: u8,
    base: Pos,
    low: Pos,
    high: Pos,
    pending_raw: Vec<u8>,
    model_mode: bool,
    model_cells: Arc<Vec<Pos>>,
    surface: Surface,
    scene: Option<Arc<SceneEntry>>,
    has_snapshot: bool,
    status: i32,
    path: Arc<Vec<Pos>>,
    break_tasks: Arc<Vec<ClientTask>>,
    place_tasks: Arc<Vec<ClientTask>>,
    prev_place: Arc<Vec<(Pos, i64)>>,
    geometry: Arc<WorkGeometry>,
    geometry_key: u64,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            hash: None,
            turns: 0,
            base: [0, 0, 0],
            low: [0, 0, 0],
            high: [0, 0, 0],
            pending_raw: Vec::new(),
            model_mode: false,
            model_cells: Arc::new(Vec::new()),
            surface: Surface::default(),
            scene: None,
            has_snapshot: false,
            status: -1,
            path: Arc::new(Vec::new()),
            break_tasks: Arc::new(Vec::new()),
            place_tasks: Arc::new(Vec::new()),
            prev_place: Arc::new(Vec::new()),
            geometry: Arc::new(WorkGeometry::default()),
            geometry_key: 0,
        }
    }
}

/// A preview scene with the size it was thinned to, keyed by content and turning.
pub struct SceneEntry {
    pub scene: Scene,
    pub shown: [i32; 3],
    pub blocks: usize,
    pub snapshot: Arc<Snapshot>,
}

static MACHINES: LazyLock<Mutex<BTreeMap<Pos, Machine>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub fn machine_hashes() -> Vec<[u8; 32]> {
    MACHINES.lock().unwrap().values().filter_map(|machine| machine.hash).collect()
}
#[derive(Default)]
struct View {
    key: Option<(Pos, usize)>,
    quads: Vec<PipelineQuad>,
}

static VIEW: LazyLock<Mutex<View>> = LazyLock::new(|| Mutex::new(View::default()));
static SCENES: LazyLock<Mutex<BTreeMap<([u8; 32], u8), Arc<SceneEntry>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub fn reset() {
    if let Ok(mut machines) = MACHINES.lock() {
        machines.clear();
        *VIEW.lock().unwrap() = View::default();
    }
    if let Ok(mut scenes) = SCENES.lock() {
        scenes.clear();
    }
}

pub fn client_reset() {
    reset();
}

pub fn forget_chunk(chunk: [i32; 2]) {
    let mut machines = MACHINES.lock().unwrap();
    let before = machines.len();
    machines.retain(|at, _| [at[0] >> 4, at[2] >> 4] != chunk);
    if machines.len() != before {
        VIEW.lock().unwrap().key = None;
    }
}

/// `standalone_models`: the translucent cube used by the small-ghost tier.
pub fn standalone_models(event: &mut StandaloneModelsEvent<'_>) {
    event.models.push(GHOST_MODEL.to_owned());
}

/// `register_render_pipelines`: the textured translucent pipeline for larger ghosts.
pub fn register_pipelines(event: &mut RegisterRenderPipelinesEvent<'_>) {
    let Ok(fragment) = Identifier::parse(GHOST_SHADER) else { return };
    let Ok(id) = Identifier::parse(GHOST_PIPELINE) else { return };
    let Ok(sprite) = Identifier::parse(GHOST_SPRITE) else { return };
    event.pipelines.push(
        RenderPipeline::new(id, fragment, PipelineBlend::Translucent, WorldDepth::Tested)
            .textured(PipelineTexture::Sprite(sprite)),
    );
}

pub fn resolve(host: &dyn ClientHost) {
    let model = Identifier::parse(GHOST_MODEL).ok().and_then(|id| host.render_assets().model(&id).ok());
    if let Ok(mut slot) = MODEL.lock() {
        *slot = model;
    }
    let pipeline = Identifier::parse(GHOST_PIPELINE)
        .ok()
        .and_then(|id| host.render_assets().render_pipeline(&id).ok());
    if let Ok(mut slot) = PIPELINE.lock() {
        *slot = pipeline;
    }
}

fn int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        Some(Tag::Short(value)) => i32::from(*value),
        Some(Tag::Byte(value)) => i32::from(*value),
        _ => 0,
    }
}

fn long(nbt: &Compound, key: &str) -> i64 {
    match nbt.get(&key.into()) {
        Some(Tag::Long(value)) => *value,
        Some(Tag::Int(value)) => i64::from(*value),
        _ => 0,
    }
}

fn text(nbt: &Compound, key: &str) -> Option<String> {
    match nbt.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string().ok(),
        _ => None,
    }
}

fn pos(nbt: &Compound, key: &str) -> Option<Pos> {
    match nbt.get(&key.into()) {
        Some(Tag::IntArray(values)) if values.len() == 3 => Some([values[0], values[1], values[2]]),
        _ => None,
    }
}

fn hash(nbt: &Compound) -> Option<[u8; 32]> {
    match nbt.get(&SNAPSHOT_KEY.into()) {
        Some(Tag::ByteArray(bytes)) if bytes.len() == 32 => bytes.as_slice().try_into().ok(),
        _ => None,
    }
}

fn pending_bytes(nbt: &Compound) -> Vec<u8> {
    match nbt.get(&PENDING.into()) {
        Some(Tag::ByteArray(bytes)) => bytes.clone(),
        _ => Vec::new(),
    }
}

fn path_positions(nbt: &Compound) -> Vec<Pos> {
    match nbt.get(&PATH.into()) {
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(|tag| match tag {
                Tag::IntArray(values) if values.len() == 3 => Some([values[0], values[1], values[2]]),
                _ => None,
            })
            .take(MAX_CLIENT_PATH)
            .collect(),
        _ => Vec::new(),
    }
}

fn client_tasks(nbt: &Compound, key: &str) -> Vec<ClientTask> {
    let Some(Tag::List(list)) = nbt.get(&key.into()) else { return Vec::new() };
    let mut tasks = Vec::new();
    for entry in list.iter().take(MAX_CLIENT_TASKS) {
        let Tag::Compound(item) = entry else { continue };
        let Some(at) = pos(item, "p") else { continue };
        let items = match item.get(&"items".into()) {
            Some(Tag::List(stacks)) => stacks
                .iter()
                .filter_map(|stack| {
                    let Tag::Compound(stack) = stack else { return None };
                    let id = text(stack, "id")?;
                    Some((id, int(stack, "c").max(1)))
                })
                .collect(),
            _ => Vec::new(),
        };
        tasks.push(ClientTask {
            pos: at,
            power: long(item, "w"),
            target: long(item, "t").max(1),
            items,
        });
    }
    tasks
}

fn face_corners([x, y, z]: Pos, side: usize) -> [[f64; 3]; 4] {
    let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
    match side {
        0 => [[x, y, z + 1.0], [x, y, z], [x + 1.0, y, z], [x + 1.0, y, z + 1.0]],
        1 => [[x, y + 1.0, z], [x, y + 1.0, z + 1.0], [x + 1.0, y + 1.0, z + 1.0], [x + 1.0, y + 1.0, z]],
        2 => [[x, y + 1.0, z], [x, y, z], [x + 1.0, y, z], [x + 1.0, y + 1.0, z]],
        3 => [[x, y + 1.0, z + 1.0], [x, y, z + 1.0], [x + 1.0, y, z + 1.0], [x + 1.0, y + 1.0, z + 1.0]],
        4 => [[x, y + 1.0, z], [x, y, z], [x, y, z + 1.0], [x, y + 1.0, z + 1.0]],
        _ => [[x + 1.0, y + 1.0, z], [x + 1.0, y, z], [x + 1.0, y, z + 1.0], [x + 1.0, y + 1.0, z + 1.0]],
    }
}

/// The screen's 3D preview of a snapshot, thinned by a three-dimensional stride to at most
/// `SCENE_BLOCKS` blocks (BCCE's `BlueprintGuiRenderer`). Built once per content/turning.
pub fn ensure_scene(host: &dyn ClientHost, snapshot: &Arc<Snapshot>, turns: u8) -> Option<Arc<SceneEntry>> {
    let key = (snapshot.key.hash, turns % 4);
    if let Ok(scenes) = SCENES.lock()
        && let Some(entry) = scenes.get(&key)
    {
        return Some(entry.clone());
    }
    let stride = task::preview_stride(snapshot.size, SCENE_BLOCKS);
    let glass = (snapshot.kind == snap::Kind::Template)
        .then(|| host.block_state_id("minecraft:lime_stained_glass"))
        .flatten();
    let mut states = BTreeMap::new();
    let shown = snapshot.size.map(|side| (side + stride - 1) / stride);
    let mut blocks = Vec::new();
    let step = stride.max(1) as usize;
    for z in (0..snapshot.size[2]).step_by(step) {
        for y in (0..snapshot.size[1]).step_by(step) {
            for x in (0..snapshot.size[0]).step_by(step) {
                let mut found = None;
                'cube: for dz in 0..stride {
                    for dy in 0..stride {
                        for dx in 0..stride {
                            let local = [x + dx, y + dy, z + dz];
                            let state = match snapshot.kind {
                                snap::Kind::Blueprint => snapshot.palette_index(local).and_then(|index| {
                                    *states.entry(index).or_insert_with(|| {
                                        let block = snapshot.palette.get(usize::from(index))?;
                                        (block.kind != BlockKind::Air)
                                            .then(|| block.rotated(turns).state)
                                            .and_then(|state| host.block_state_id(&state))
                                    })
                                }),
                                snap::Kind::Template => snapshot
                                    .filled(local)
                                    .then_some(glass)
                                    .flatten(),
                            };
                            if state.is_some() {
                                found = state;
                                break 'cube;
                            }
                        }
                    }
                }
                if let Some(state) = found {
                    let local = [x / stride, y / stride, z / stride];
                    let turned = rotate::turn_local(local, shown, turns);
                    blocks.push(SceneBlock::new(turned, state, None));
                }
            }
        }
    }
    let entry = Arc::new(SceneEntry {
        blocks: blocks.len(),
        scene: Scene::new(blocks),
        shown: rotate::turned_size(shown, turns),
        snapshot: snapshot.clone(),
    });
    if let Ok(mut scenes) = SCENES.lock() {
        if scenes.len() >= 64 {
            if let Some(first) = scenes.keys().next().copied() {
                scenes.remove(&first);
            }
        }
        scenes.insert(key, entry.clone());
    }
    Some(entry)
}

fn box_corner(min: [f64; 3], max: [f64; 3], bits: usize) -> [f64; 3] {
    std::array::from_fn(|axis| if bits >> axis & 1 == 0 { min[axis] } else { max[axis] })
}

/// BCCE's `LaserBoxRenderer.makeLaserBox`: each edge pulled 1/16 in from its ends.
fn box_beams(low: Pos, high: Pos, kind: &'static laser::Type, center: bool, scale: f32) -> Vec<laser::Beam> {
    let pad = if center { 0.5 } else { 0.0 };
    let extra = if center { 0.5 } else { 1.0 };
    let min = [
        f64::from(low[0]) + pad,
        f64::from(low[1]) + pad,
        f64::from(low[2]) + pad,
    ];
    let max = [
        f64::from(high[0]) + extra,
        f64::from(high[1]) + extra,
        f64::from(high[2]) + extra,
    ];
    let render = [
        !center || high[0] > low[0],
        !center || high[1] > low[1],
        !center || high[2] > low[2],
    ];
    let corners: [[[[f64; 3]; 2]; 2]; 2] = std::array::from_fn(|x| {
        std::array::from_fn(|y| std::array::from_fn(|z| box_corner(min, max, x | (y << 1) | (z << 2))))
    });
    let mut edges = Vec::new();
    let add = |from: [f64; 3], to: [f64; 3], axis: usize, edges: &mut Vec<laser::Beam>| {
        let mut from = from;
        let mut to = to;
        from[axis] += 1.0 / 16.0;
        to[axis] -= 1.0 / 16.0;
        let from: [f32; 3] = from.map(|value| value as f32);
        let to: [f32; 3] = to.map(|value| value as f32);
        edges.push(laser::Beam::new(kind, from, to).scaled(scale));
    };
    if render[0] {
        add(corners[0][0][0], corners[1][0][0], 0, &mut edges);
        if render[1] {
            add(corners[0][1][0], corners[1][1][0], 0, &mut edges);
            if render[2] {
                add(corners[0][1][1], corners[1][1][1], 0, &mut edges);
            }
        }
        if render[2] {
            add(corners[0][0][1], corners[1][0][1], 0, &mut edges);
        }
    }
    if render[1] {
        add(corners[0][0][0], corners[0][1][0], 1, &mut edges);
        if render[0] {
            add(corners[1][0][0], corners[1][1][0], 1, &mut edges);
            if render[2] {
                add(corners[1][0][1], corners[1][1][1], 1, &mut edges);
            }
        }
        if render[2] {
            add(corners[0][0][1], corners[0][1][1], 1, &mut edges);
        }
    }
    if render[2] {
        add(corners[0][0][0], corners[0][0][1], 2, &mut edges);
        if render[0] {
            add(corners[1][0][0], corners[1][0][1], 2, &mut edges);
            if render[1] {
                add(corners[1][1][0], corners[1][1][1], 2, &mut edges);
            }
        }
        if render[1] {
            add(corners[0][1][0], corners[0][1][1], 2, &mut edges);
        }
    }
    edges
}

fn structure_key(
    at: Pos,
    low: Pos,
    high: Pos,
    path: &[Pos],
    break_tasks: &[ClientTask],
    place_tasks: &[ClientTask],
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |value: i64| hash = (hash ^ value as u64).wrapping_mul(0x100_0000_01b3);
    for value in at.into_iter().chain(low).chain(high) {
        mix(i64::from(value));
    }
    for point in path {
        for value in *point {
            mix(i64::from(value));
        }
    }
    for task in break_tasks {
        for value in task.pos {
            mix(i64::from(value));
        }
        mix(task.target);
    }
    for task in place_tasks {
        for value in task.pos {
            mix(i64::from(value));
        }
        for (item, count) in &task.items {
            for byte in item.bytes() {
                mix(i64::from(byte));
            }
            mix(i64::from(*count));
        }
        mix(task.target);
    }
    hash
}

fn build_work_geometry(
    at: Pos,
    low: Pos,
    high: Pos,
    path: &[Pos],
    break_tasks: &[ClientTask],
    place_tasks: &[ClientTask],
) -> WorkGeometry {
    let mut geometry = WorkGeometry::default();
    geometry.workbox = QuadBatch::new(laser::STRIPES_WRITE.sprite);
    for beam in box_beams(low, high, &laser::STRIPES_WRITE, true, BOX_SCALE) {
        geometry.workbox.push_beam(beam, at);
    }
    geometry.path = QuadBatch::new(laser::STRIPES_WRITE_DIRECTION.sprite);
    for pair in path.windows(2) {
        let from = [
            f64::from(pair[0][0]) + 0.5,
            f64::from(pair[0][1]) + 0.5,
            f64::from(pair[0][2]) + 0.5,
        ];
        let to = [
            f64::from(pair[1][0]) + 0.5,
            f64::from(pair[1][1]) + 0.5,
            f64::from(pair[1][2]) + 0.5,
        ];
        let delta = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let length = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if length < 1.0e-4 {
            continue;
        }
        let dir = delta.map(|value| value / length);
        let one: [f32; 3] = std::array::from_fn(|axis| (from[axis] + dir[axis] * 0.1) as f32);
        let two: [f32; 3] = std::array::from_fn(|axis| (to[axis] - dir[axis] * 0.1) as f32);
        let beam = laser::Beam::new(&laser::STRIPES_WRITE_DIRECTION, one, two)
            .scaled(PATH_SCALE)
            .double_face(true);
        geometry.path.push_beam(beam, at);
    }
    for (tasks, kind, color) in [
        (break_tasks, &laser::POWER_LOW, 0xffff_4545),
        (place_tasks, &laser::POWER_HIGH, 0xff52_ff70),
    ] {
        for task in tasks.iter().take(crate::config::get().builder_tasks) {
            for beam in box_beams(task.pos, task.pos, kind, false, BOX_SCALE) {
                geometry.highlights.push(WorldLine::new(
                    beam.start.map(f64::from), beam.end.map(f64::from), color, 2.0, WorldDepth::Tested,
                ));
            }
        }
    }
    let mut sum = [0.0f64; 3];
    let mut counted = 0;
    for task in break_tasks.iter().take(crate::config::get().builder_tasks) {
        for axis in 0..3 {
            sum[axis] += f64::from(task.pos[axis]) + 0.5;
        }
        counted += 1;
    }
    if counted > 0 {
        let robot = [
            sum[0] / counted as f64,
            sum[1] / counted as f64 + 2.8,
            sum[2] / counted as f64,
        ];
        geometry.robot = QuadBatch::new(laser::POWER_HIGH.sprite);
        let radius = 0.24f64;
        let mut edges = Vec::new();
        for y in [-1.0f64, 1.0] {
            let yy = robot[1] + radius * y;
            for side in [-1.0f64, 1.0] {
                let d = radius * side;
                edges.push(([robot[0] - radius, yy, robot[2] + d], [robot[0] + radius, yy, robot[2] + d]));
                edges.push(([robot[0] + d, yy, robot[2] - radius], [robot[0] + d, yy, robot[2] + radius]));
            }
        }
        for x in [-1.0f64, 1.0] {
            for z in [-1.0f64, 1.0] {
                edges.push((
                    [robot[0] + radius * x, robot[1] - radius, robot[2] + radius * z],
                    [robot[0] + radius * x, robot[1] + radius, robot[2] + radius * z],
                ));
            }
        }
        for (from, to) in edges {
            let from: [f32; 3] = from.map(|value| value as f32);
            let to: [f32; 3] = to.map(|value| value as f32);
            let beam = laser::Beam::new(&laser::POWER_HIGH, from, to)
                .scaled(ROBOT_SCALE)
                .double_face(true);
            geometry.robot.push_beam(beam, at);
        }
        geometry.break_beams.reserve(counted);
        for task in break_tasks.iter().take(crate::config::get().builder_tasks) {
            let mut batch = QuadBatch::new(laser::POWER_FULL.sprite);
            let from = [robot[0] as f32, (robot[1] - 0.27) as f32, robot[2] as f32];
            let to = [
                task.pos[0] as f32 + 0.5,
                task.pos[1] as f32 + 0.5,
                task.pos[2] as f32 + 0.5,
            ];
            let beam = laser::Beam::new(&laser::POWER_FULL, from, to).double_face(true);
            batch.push_beam(beam, at);
            geometry.break_beams.push(batch.quads);
        }
    }
    geometry
}

fn update_machine(host: &dyn ClientHost, at: Pos, nbt: &Compound) {
    let kind = text(nbt, SNAPSHOT_TYPE);
    let active = matches!(kind.as_deref(), Some("blueprint" | "template"));
    let path = path_positions(nbt);
    if !active && path.is_empty() {
        if let Ok(mut machines) = MACHINES.lock() {
            if machines.remove(&at).is_some() {
                VIEW.lock().unwrap().key = None;
            }
        }
        return;
    }
    let content_hash = if active { hash(nbt) } else { None };
    let turns = u8::try_from(int(nbt, TURNS) & 3).unwrap_or(0);
    let base = pos(nbt, BASE).unwrap_or(at);
    let low = pos(nbt, LOW).unwrap_or(at);
    let high = pos(nbt, HIGH).unwrap_or(at);
    let pending = if active { pending_bytes(nbt) } else { Vec::new() };
    let status = int(nbt, STATUS);
    let break_tasks = if active { client_tasks(nbt, CLIENT_BREAK) } else { Vec::new() };
    let place_tasks = if active { client_tasks(nbt, CLIENT_PLACE) } else { Vec::new() };
    let geometry_key = structure_key(at, low, high, &path, &break_tasks, &place_tasks);
    let cached = content_hash.and_then(|key| client_snapshots::cached(&key));
    let same = MACHINES.lock().ok().and_then(|machines| {
        machines.get(&at).map(|known| {
            known.hash == content_hash
                && known.turns == turns
                && known.base == base
                && known.low == low
                && known.high == high
                && known.pending_raw == pending
                && *known.path == path
                && known.geometry_key == geometry_key
                && known.status == status
                && known.has_snapshot == cached.is_some()
        })
    });
    if same == Some(true) {
        if let Ok(mut machines) = MACHINES.lock()
            && let Some(machine) = machines.get_mut(&at)
        {
            let previous: Vec<(Pos, i64)> = machine
                .place_tasks
                .iter()
                .map(|task| (task.pos, task.power))
                .collect();
            machine.prev_place = Arc::new(previous);
            machine.break_tasks = Arc::new(break_tasks);
            machine.place_tasks = Arc::new(place_tasks);
        }
        return;
    }
    let old = MACHINES.lock().unwrap().remove(&at).unwrap_or_default();
    let prev_place = old.place_tasks.iter().map(|task| (task.pos, task.power)).collect();
    let geometry = Arc::new(build_work_geometry(at, low, high, &path, &break_tasks, &place_tasks));
    let has_snapshot = cached.is_some();
    let reuse = has_snapshot && old.has_snapshot && old.hash == content_hash
        && old.base == base && old.turns == turns;
    let mut surface = if reuse { old.surface } else { Surface::default() };
    let mut model_cells = Arc::new(Vec::new());
    if !reuse || old.pending_raw != pending {
        VIEW.lock().unwrap().key = None;
        if let Some(snapshot) = &cached {
            surface.update(snapshot, base, turns, &old.pending_raw, &pending);
            if surface.count() > 0 && surface.count() <= MODEL_CELLS {
                model_cells = Arc::new(surface.cells(snapshot, base, turns));
            }
        }
    } else {
        model_cells = old.model_cells;
    }
    let model_mode = !model_cells.is_empty();
    let scene = cached.as_ref().and_then(|snapshot| ensure_scene(host, snapshot, turns));
    let machine = Machine {
        hash: content_hash,
        turns,
        base,
        low,
        high,
        pending_raw: pending,
        model_mode,
        model_cells,
        surface,
        scene,
        has_snapshot,
        status,
        path: Arc::new(path),
        break_tasks: Arc::new(break_tasks),
        place_tasks: Arc::new(place_tasks),
        prev_place: Arc::new(prev_place),
        geometry,
        geometry_key,
    };
    if let Ok(mut machines) = MACHINES.lock() {
        machines.insert(at, machine);
    }
}

/// `block_entity_data_received`: the server merged new client fields; rebuild if they changed.
pub fn data_received(host: &dyn ClientHost, event: &mut BlockEntityDataReceivedEvent<'_>) {
    let Some(at) = event.entity.position(host) else { return };
    update_machine(host, at, event.tag);
}

/// `block_entity_client_tick`: ask for a snapshot that has not arrived, and build the ghost as
/// soon as it does. A refused key is remembered by `client_snapshots` and not asked again.
pub fn client_tick_at(host: &mut dyn ClientHost, at: Pos, nbt: &Compound) {
    if matches!(text(nbt, SNAPSHOT_TYPE).as_deref(), Some("blueprint" | "template"))
        && let Some(content_hash) = hash(nbt)
        && client_snapshots::cached(&content_hash).is_none()
        && !client_snapshots::is_refused(&content_hash)
    {
        client_snapshots::request(host, content_hash);
    }
    update_machine(host, at, nbt);
}

/// `client_tick_post`: ensures scenes exist for snapshots fetched for held items so the item
/// tooltip can draw without a host.
pub fn client_tick(host: &mut dyn ClientHost) {
    {
        let mut machines = MACHINES.lock().unwrap();
        if !machines.is_empty()
            && let Some(level) = host.local_player().and_then(|player| player.level(&*host))
            && let Some(block) = host.block_key(super::builder::BLOCK)
        {
            let before = machines.len();
            machines.retain(|at, _| level.block_state(&*host, *at).is_some_and(|state| state.block() == block));
            if before != machines.len() {
                VIEW.lock().unwrap().key = None;
            }
        }
    }
    for content_hash in client_snapshots::cached_hashes() {
        let known = SCENES.lock().ok().is_some_and(|scenes| scenes.contains_key(&(content_hash, 0)));
        if !known {
            if let Some(snapshot) = client_snapshots::cached(&content_hash) {
                let _ = ensure_scene(host, &snapshot, 0);
            }
        }
    }
}

/// `block_entity_render_bounding_box`: from the builder's block to the whole building box and
/// path (BCCE's `BoundingBoxUtil.makeFrom(builderPos, box, path)`).
pub fn bounding_box(event: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
    let mut low = [event.pos[0], event.pos[1], event.pos[2]];
    let mut high = low;
    if let Some(found) = pos(&event.entity.nbt, LOW) {
        low = std::array::from_fn(|axis| low[axis].min(found[axis]));
        high = std::array::from_fn(|axis| high[axis].max(found[axis]));
    }
    if let Some(found) = pos(&event.entity.nbt, HIGH) {
        low = std::array::from_fn(|axis| low[axis].min(found[axis]));
        high = std::array::from_fn(|axis| high[axis].max(found[axis]));
    }
    for point in path_positions(&event.entity.nbt) {
        low = std::array::from_fn(|axis| low[axis].min(point[axis]));
        high = std::array::from_fn(|axis| high[axis].max(point[axis]));
    }
    *event.bounds = std::array::from_fn(|axis| {
        if axis < 3 {
            low[axis] as f32 - event.pos[axis] as f32
        } else {
            high[axis - 3] as f32 + 1.0 - event.pos[axis - 3] as f32
        }
    });
}

fn draw_lamps(draw: &mut dyn BlockEntityDrawContext, status: i32) {
    let (green, red) = match status {
        3 => (LAMP_GREEN, LAMP_OFF),
        1 | 2 => (LAMP_OFF, LAMP_RED),
        0 => (LAMP_GREEN, LAMP_OFF),
        _ => (LAMP_OFF, LAMP_OFF),
    };
    const INSET: f32 = 0.4 / 16.0;
    const Y: f32 = 13.5 / 16.0;
    const GREEN_OFFSET: f32 = 1.5 / 16.0;
    const RED_OFFSET: f32 = 3.5 / 16.0;
    let faces = std::array::from_fn(|_| Some(CubeFace::new(LAMP_SPRITE)));
    let mut lamp = |center: [f32; 3], colour: u32| {
        let from = center.map(|value| value * 16.0 - 0.5);
        let to = center.map(|value| value * 16.0 + 0.5);
        let _ = draw.cube(from, to, faces, colour);
    };
    for face in 0..4 {
        let (green_pos, red_pos) = match face {
            0 => (
                [0.5 - GREEN_OFFSET, Y, 1.0 - INSET],
                [0.5 - RED_OFFSET, Y, 1.0 - INSET],
            ),
            1 => (
                [INSET, Y, 0.5 - GREEN_OFFSET],
                [INSET, Y, 0.5 - RED_OFFSET],
            ),
            2 => (
                [0.5 + GREEN_OFFSET, Y, INSET],
                [0.5 + RED_OFFSET, Y, INSET],
            ),
            _ => (
                [1.0 - INSET, Y, 0.5 + GREEN_OFFSET],
                [1.0 - INSET, Y, 0.5 + RED_OFFSET],
            ),
        };
        lamp(green_pos, green);
        lamp(red_pos, red);
    }
}

fn place_item_position(at: Pos, pos: Pos, progress: f64) -> [f32; 3] {
    let height = [
        f64::from(pos[0] - at[0]),
        f64::from(pos[1] - at[1]),
        f64::from(pos[2] - at[2]),
    ];
    let progress = progress.clamp(0.0, 1.0);
    let arc = (progress * std::f64::consts::PI).sin() * (height[1].abs() + 1.0);
    [
        (height[0] * progress + 0.5) as f32,
        (height[1] * progress + arc + 1.0) as f32,
        (height[2] * progress + 0.5) as f32,
    ]
}

fn draw_task_items(
    host: &dyn ClientHost,
    draw: &mut dyn BlockEntityDrawContext,
    machine: &Machine,
    at: Pos,
) {
    if machine.place_tasks.is_empty() {
        return;
    }
    let partial = f64::from(draw.partial().clamp(0.0, 1.0));
    for (index, task) in machine.place_tasks.iter().enumerate() {
        if task.items.is_empty() {
            continue;
        }
        let progress = task.power as f64 / task.target as f64;
        let current = place_item_position(at, task.pos, progress);
        let previous = machine
            .prev_place
            .iter()
            .find(|(pos, _)| *pos == task.pos)
            .map(|(_, power)| place_item_position(at, task.pos, *power as f64 / task.target as f64))
            .unwrap_or(current);
        let interpolated = std::array::from_fn(|axis| {
            (f64::from(previous[axis]) + (f64::from(current[axis]) - f64::from(previous[axis])) * partial) as f32
        });
        draw.push();
        draw.translate(interpolated);
        for (slot, (id, count)) in task.items.iter().enumerate() {
            let Some(key) = Identifier::parse(id).ok().and_then(|id| host.item_key(&id)) else {
                continue;
            };
            let mut stack = ItemStack::of(key);
            if *count > 1 {
                let _ = stack.set_count(u32::try_from(*count).unwrap_or(1));
            }
            let _ = draw.item(&stack, ItemDisplayContext::Ground, None, index as i32 + slot as i32);
        }
        draw.pop();
    }
}

fn draw_break_effects(draw: &mut dyn BlockEntityDrawContext, machine: &Machine) {
    if machine.break_tasks.is_empty() {
        return;
    }
    machine.geometry.robot.draw(draw);
    for (index, task) in machine.break_tasks.iter().enumerate() {
        let Some(quads) = machine.geometry.break_beams.get(index) else { continue };
        let fraction = (task.power as f64 / task.target as f64).clamp(0.0, 1.0);
        let bucket = ((fraction * 3.0).round() as usize).min(3);
        let sprite = laser::POWERS[bucket].sprite;
        for quad in quads {
            let _ = draw.quad(sprite, quad.corners, quad.uv, 0x00ff_ffff);
        }
    }
}

/// `block_entity_submit`: ghosts, the work box, path, task highlights, lamps and flying items.
/// Static frames call `keep()` so the small-ghost tier has zero per-frame cost.
pub fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Ok(machines) = MACHINES.lock() else { return };
    let Some(machine) = machines.get(&event.pos) else {
        if event.entity.nbt.is_empty() {
            event.draw.keep();
        }
        return;
    };
    let model = MODEL.lock().ok().and_then(|model| *model);
    let dynamic = !machine.break_tasks.is_empty() || !machine.place_tasks.is_empty();
    let has_drawable = machine.has_snapshot
        || !machine.path.is_empty()
        || !machine.geometry.workbox.quads.is_empty()
        || !machine.break_tasks.is_empty()
        || !machine.place_tasks.is_empty();
    if !has_drawable {
        return;
    }
    let here: [f32; 3] = event.pos.map(|value| value as f32);
    let light = event.draw.light();
    event.draw.set_light(FULL_LIGHT);
    if machine.has_snapshot && machine.model_mode && !machine.model_cells.is_empty()
        && let Some(model) = model
    {
        for cell in machine.model_cells.iter() {
            let offset: [f32; 3] = std::array::from_fn(|axis| cell[axis] as f32 - here[axis]);
            event.draw.push();
            event.draw.translate(offset);
            let _ = event.draw.model(model, MODEL_TINT);
            event.draw.pop();
        }
    }
    machine.geometry.workbox.draw(&mut *event.draw);
    machine.geometry.path.draw(&mut *event.draw);
    draw_break_effects(&mut *event.draw, machine);
    if machine.place_tasks.iter().any(|task| !task.items.is_empty()) {
        draw_task_items(host, &mut *event.draw, machine, event.pos);
    }
    draw_lamps(&mut *event.draw, machine.status);
    event.draw.set_light(light);
    // `keep()` also freezes the model path. Skip it while a moving item or robot depends on a
    // progress value that changes between server updates, and while the snapshot is still
    // arriving (its arrival is not a block entity change).
    if machine.has_snapshot && !dynamic && machine.surface.count() > 0 {
        event.draw.keep();
    }
}

/// `submit_custom_geometry`: the large-ghost tier submits cached visible faces through the
/// translucent pipeline, clipped to what remains of this view's shared 4,096-quad capacity.
pub fn custom_geometry(host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    let Ok(machines) = MACHINES.lock() else { return };
    for machine in machines.values().filter(|machine| !machine.geometry.highlights.is_empty()) {
        let usage = event.draw.usage();
        let room = usage.line_capacity.saturating_sub(usage.lines) as usize;
        let count = room.min(machine.geometry.highlights.len()) / 12 * 12;
        if count == 0 {
            break;
        }
        let _ = event.draw.lines(&machine.geometry.highlights[..count]);
    }
    let mut surfaces = machines.values().filter(|machine| machine.surface.count() > MODEL_CELLS)
        .map(|machine| &machine.surface).peekable();
    if surfaces.peek().is_none() {
        return;
    }
    let usage = event.draw.usage();
    let limit = MAX_PIPELINE_QUADS.min(usage.quad_capacity.saturating_sub(usage.quads) as usize);
    if limit == 0 {
        return;
    }
    let Some(camera) = host.camera() else { return };
    let key = (camera.position.map(|value| value.floor() as i32), limit);
    let mut view = VIEW.lock().unwrap();
    if view.key != Some(key) {
        view.quads = surface::nearest(surfaces, camera.position, limit).into_iter()
            .map(|(cell, side)| PipelineQuad::spanning(face_corners(cell, side), QUAD_TINT))
            .collect();
        view.key = Some(key);
    }
    if let Some(pipeline) = PIPELINE.lock().ok().and_then(|pipeline| *pipeline) {
        let _ = event.draw.pipeline_quads(pipeline, &view.quads);
    } else {
        let plain: Vec<WorldQuad> = view.quads.iter()
            .map(|quad| WorldQuad::new(quad.corners, QUAD_TINT, WorldDepth::Tested))
            .collect();
        let _ = event.draw.quads(&plain);
    }
}

/// The scene for a builder at `at`, if its snapshot has arrived.
pub fn machine_scene(at: Pos) -> Option<Arc<SceneEntry>> {
    MACHINES.lock().ok().and_then(|machines| machines.get(&at).and_then(|machine| machine.scene.clone()))
}

/// The preview scene of a content key at `turns` (0 for item tooltips).
pub fn scene_for(content_hash: &[u8; 32], turns: u8) -> Option<Arc<SceneEntry>> {
    SCENES.lock().ok().and_then(|scenes| scenes.get(&(*content_hash, turns % 4)).cloned())
}

/// `render_tooltip_pre`: the shared 3D preview under an item tooltip (BCCE's
/// `BlueprintTooltipOverlay` and `BlueprintPreviewFrame`).
pub fn render_tooltip_pre(
    draw: &mut dyn DrawContext,
    stack: Option<&ItemStack>,
    screen_width: i32,
    screen_height: i32,
    place: &mut TooltipPlace,
) {
    let Some(stack) = stack else { return };
    let Some((_, key)) = items::key_of_static(stack) else { return };
    let Some(entry) = scene_for(&key.hash, 0) else { return };
    const SIDE: f32 = 100.0;
    let margin = 4.0;
    if screen_width < (SIDE + 2.0 * margin) as i32 || screen_height < (SIDE + 8.0) as i32 {
        return;
    }
    let max_x = screen_width as f32 - SIDE - margin;
    let x = (place.x as f32 + 12.0).clamp(margin, max_x.max(margin));
    let mut y = place.y as f32 + 24.0;
    if y + SIDE + margin > screen_height as f32 {
        y = place.y as f32 - SIDE - 10.0;
    }
    let y = y.clamp(margin, (screen_height as f32 - SIDE - margin).max(margin));
    draw.fill([x - 4.0, y - 4.0, SIDE + 8.0, SIDE + 8.0], 0xf0_10_00_10);
    draw.fill([x - 3.0, y - 3.0, SIDE + 6.0, 1.0], 0xff_82_71_b3);
    draw.fill([x - 3.0, y - 2.0, 1.0, SIDE + 4.0], 0xff_66_55_8f);
    draw.fill([x + SIDE + 2.0, y - 2.0, 1.0, SIDE + 4.0], 0xff_66_55_8f);
    draw.fill([x - 3.0, y + SIDE + 2.0, SIDE + 6.0, 1.0], 0xff_42_36_5d);
    let view = preview_view(entry.shown, [x, y, SIDE, SIDE], 35.0, 20.0);
    let _ = draw.draw_scene([x, y, x + SIDE, y + SIDE], &entry.scene, view);
}

/// The camera a 3D preview uses: the box centre, a yaw/pitch in degrees and a scale that fits
/// the box's diagonal into `rect`.
pub fn preview_view(shown: [i32; 3], rect: [f32; 4], yaw: f32, pitch: f32) -> SceneView {
    let center: [f32; 3] = shown.map(|side| side as f32 / 2.0);
    let diagonal = (shown.iter().map(|side| f64::from(*side).powi(2)).sum::<f64>() + 1.0).sqrt();
    let scale = f64::from(rect[2].min(rect[3])) / (diagonal * 1.1);
    SceneView::new(center, yaw, pitch, scale as f32)
}

/// 采石场和建造标记共用建造者的十二棱端点算法。
pub fn construction_edges(low: Pos, high: Pos) -> Vec<laser::Beam> {
    box_beams(low, high, &laser::STRIPES_WRITE, true, 1.0 / 16.0)
}

/// 填充器由同步标签驱动。静态几何交给宿主保留，避免重复扫描工作区。
pub fn submit_filler(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>, cells: &[Pos]) {
    let n = &event.entity.nbt;
    let (Some(low), Some(high)) = (pos(n, LOW), pos(n, HIGH)) else { return };
    let breaks = client_tasks(n, "ClientBreak");
    let places = client_tasks(n, "ClientPlace");
    let machine = Machine {
        geometry: Arc::new(build_work_geometry(event.pos, low, high, &[], &breaks, &places)),
        break_tasks: Arc::new(breaks),
        place_tasks: Arc::new(places),
        ..Default::default()
    };
    let draw = &mut *event.draw;
    let light = draw.light();
    draw.set_light(FULL_LIGHT);
    if let Some(model) = MODEL.lock().ok().and_then(|v| *v) {
        for p in cells {
            draw.push();
            draw.translate(std::array::from_fn(|i| (p[i] - event.pos[i]) as f32));
            let _ = draw.model(model, MODEL_TINT);
            draw.pop();
        }
    }
    machine.geometry.workbox.draw(draw);
    draw_break_effects(draw, &machine);
    draw_task_items(host, draw, &machine, event.pos);
    draw.set_light(light);
    draw.keep();
}
