//! Client-side blueprint ghosts, blueprints' 3D preview scenes, and the shared preview cache.
//!
//! The server sends only the snapshot's content key, the base, turning and a pending bitmap
//! (`block_entity_update_tag`). The decoded snapshot comes from the on-demand snapshot cache
//! (`client_snapshots`). Everything that depends on the snapshot is built once, when the data
//! changes: the cells for the model tier, the visible-face list for the pipeline tier, and the
//! scene used by the builder screen and item tooltip.
//!
//! Rendering follows `ARCHITECTURE.md` 3.8: up to 1,024 pending cells use one tinted standalone
//! model with `draw.model` and `keep()`; larger ghosts use `pipeline_quads` with only uncovered
//! faces, limited to the view's shared quad capacity. A frame never scans or decodes a snapshot.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use crate::util::Pos;

use super::client_snapshots;
use super::items;
use super::snapshot::rotate;
use super::snapshot::schematic::BlockKind;
use super::snapshot::snap::{self, Snapshot};
use super::task;

pub const GHOST_MODEL: &str = "buildcraftbuilders:block/ghost";
pub const GHOST_PIPELINE: &str = "buildcraftbuilders:ghost_quads";
const GHOST_SHADER: &str = "buildcraftbuilders:ghost";
const GHOST_SPRITE: &str = "buildcraftbuilders:blocks/builder/side";

const MODEL_CELLS: usize = 1024;
const MAX_PIPELINE_QUADS: usize = 4096;
const SCENE_BLOCKS: usize = 4096;
const MODEL_TINT: u32 = 0x80ff_ffff;
const QUAD_TINT: u32 = 0x80ff_ffff;
const FULL_LIGHT: u32 = 0xf0_00_f0;
const SNAPSHOT_KEY: &str = "SnapKey";
const PENDING: &str = "Pending";
const BASE: &str = "Base";
const LOW: &str = "Low";
const HIGH: &str = "High";
const TURNS: &str = "Turns";
const STEPS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

static MODEL: LazyLock<Mutex<Option<ModelRef>>> = LazyLock::new(|| Mutex::new(None));
static PIPELINE: LazyLock<Mutex<Option<RenderPipelineRef>>> = LazyLock::new(|| Mutex::new(None));

/// One machine's ghost geometry and its screen preview, rebuilt only when the server sends a
/// different snapshot, turning, base or pending bitmap.
#[derive(Clone)]
struct Machine {
    hash: Option<[u8; 32]>,
    turns: u8,
    base: Pos,
    low: Pos,
    high: Pos,
    pending_raw: Vec<u8>,
    pending_cells: usize,
    model_mode: bool,
    model_cells: Arc<Vec<Pos>>,
    quads: Arc<Vec<PipelineQuad>>,
    scene: Option<Arc<SceneEntry>>,
    has_snapshot: bool,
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
            pending_cells: 0,
            model_mode: false,
            model_cells: Arc::new(Vec::new()),
            quads: Arc::new(Vec::new()),
            scene: None,
            has_snapshot: false,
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
static SCENES: LazyLock<Mutex<BTreeMap<([u8; 32], u8), Arc<SceneEntry>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub fn reset() {
    if let Ok(mut machines) = MACHINES.lock() {
        machines.clear();
    }
    if let Ok(mut scenes) = SCENES.lock() {
        scenes.clear();
    }
}

pub fn client_reset() {
    reset();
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

fn bit(mask: &[u8], index: usize) -> bool {
    mask.get(index / 8).is_some_and(|byte| byte >> (index % 8) & 1 == 1)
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
        .then(|| host.block_state_id("minecraft:lime_stained_glass[level=15]"))
        .flatten();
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
                                snap::Kind::Blueprint => snapshot.entry(local).and_then(|block| {
                                    (block.kind != BlockKind::Air)
                                        .then(|| block.rotated(turns).state)
                                        .and_then(|state| host.block_state_id(&state))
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
        shown,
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

fn build_machine_geometry(
    host: &dyn ClientHost,
    snapshot: &Arc<Snapshot>,
    base: Pos,
    turns: u8,
    pending: &[u8],
    scene: Option<Arc<SceneEntry>>,
) -> Machine {
    let mut cells = Vec::new();
    let cells_count = snapshot.cells();
    for index in 0..cells_count {
        if !bit(pending, index) {
            continue;
        }
        let Some(local) = snap::local_of(snapshot.size, index) else { continue };
        if snapshot.kind == snap::Kind::Blueprint {
            let Some(palette) = snapshot.palette_index(local) else { continue };
            if snapshot.palette.get(palette as usize).is_none_or(|entry| entry.kind == BlockKind::Air) {
                continue;
            }
        } else if !snapshot.filled(local) {
            continue;
        }
        cells.push(snapshot.to_world(base, turns, local));
    }
    let pending_cells = cells.len();
    let model_mode = pending_cells > 0 && pending_cells <= MODEL_CELLS;
    let mut model_cells = Vec::new();
    let mut quads = Vec::new();
    if model_mode {
        model_cells = cells;
    } else if pending_cells > MODEL_CELLS {
        let set: HashSet<Pos> = cells.iter().copied().collect();
        let mut shown = BTreeSet::new();
        'cells: for cell in &cells {
            for (side, step) in STEPS.iter().enumerate() {
                let neighbour = [cell[0] + step[0], cell[1] + step[1], cell[2] + step[2]];
                if set.contains(&neighbour) {
                    continue;
                }
                let key = (*cell, side);
                if shown.insert(key) {
                    quads.push(PipelineQuad::spanning(face_corners(*cell, side), QUAD_TINT));
                    if quads.len() >= MAX_PIPELINE_QUADS {
                        break 'cells;
                    }
                }
            }
        }
    }
    Machine {
        hash: Some(snapshot.key.hash),
        turns,
        base,
        low: [0; 3],
        high: [0; 3],
        pending_raw: pending.to_vec(),
        pending_cells,
        model_mode,
        model_cells: Arc::new(model_cells),
        quads: Arc::new(quads),
        scene,
        has_snapshot: true,
    }
}

fn update_machine(host: &dyn ClientHost, at: Pos, nbt: &Compound) {
    let Some(content_hash) = hash(nbt) else {
        if let Ok(mut machines) = MACHINES.lock() {
            machines.remove(&at);
        }
        return;
    };
    let turns = u8::try_from(int(nbt, TURNS) & 3).unwrap_or(0);
    let base = pos(nbt, BASE).unwrap_or(at);
    let low = pos(nbt, LOW).unwrap_or(at);
    let high = pos(nbt, HIGH).unwrap_or(at);
    let pending = pending_bytes(nbt);
    let same = MACHINES.lock().ok().and_then(|machines| {
        machines.get(&at).map(|known| {
            known.has_snapshot
                && known.hash == Some(content_hash)
                && known.turns == turns
                && known.base == base
                && known.pending_raw == pending
        })
    });
    if same == Some(true) {
        if let Ok(mut machines) = MACHINES.lock()
            && let Some(machine) = machines.get_mut(&at)
        {
            machine.low = low;
            machine.high = high;
        }
        return;
    }
    let Some(snapshot) = client_snapshots::cached(&content_hash) else {
        if let Ok(mut machines) = MACHINES.lock() {
            let machine = machines.entry(at).or_default();
            machine.hash = Some(content_hash);
            machine.turns = turns;
            machine.base = base;
            machine.low = low;
            machine.high = high;
            machine.pending_raw = pending;
            machine.has_snapshot = false;
        }
        return;
    };
    let scene = ensure_scene(host, &snapshot, turns);
    let mut machine = build_machine_geometry(host, &snapshot, base, turns, &pending, scene);
    machine.low = low;
    machine.high = high;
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
    if let Some(content_hash) = hash(nbt)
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
    for content_hash in client_snapshots::cached_hashes() {
        let known = SCENES.lock().ok().is_some_and(|scenes| scenes.contains_key(&(content_hash, 0)));
        if !known {
            if let Some(snapshot) = client_snapshots::cached(&content_hash) {
                let _ = ensure_scene(host, &snapshot, 0);
            }
        }
    }
}

/// `block_entity_render_bounding_box`: from the builder's block to the whole building box.
pub fn bounding_box(event: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
    let (Some(low), Some(high)) = (pos(&event.entity.nbt, LOW), pos(&event.entity.nbt, HIGH)) else {
        return;
    };
    *event.bounds = std::array::from_fn(|axis| {
        if axis < 3 {
            low[axis] as f32 - event.pos[axis] as f32 - 1.0
        } else {
            high[axis - 3] as f32 + 1.0 - event.pos[axis - 3] as f32 + 1.0
        }
    });
}

/// `block_entity_submit`: the small-ghost tier draws one tinted cube per pending cell through
/// the model path and keeps the result until the block entity changes.
pub fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(model) = MODEL.lock().ok().and_then(|model| *model) else { return };
    let Ok(machines) = MACHINES.lock() else { return };
    let Some(machine) = machines.get(&event.pos) else { return };
    if !machine.model_mode || machine.model_cells.is_empty() {
        return;
    }
    let here: [f32; 3] = event.pos.map(|value| value as f32);
    let light = event.draw.light();
    event.draw.set_light(FULL_LIGHT);
    for cell in machine.model_cells.iter() {
        let offset: [f32; 3] = std::array::from_fn(|axis| cell[axis] as f32 - here[axis]);
        event.draw.push();
        event.draw.translate(offset);
        let _ = event.draw.model(model, MODEL_TINT);
        event.draw.pop();
    }
    event.draw.set_light(light);
    event.draw.keep();
}

/// `submit_custom_geometry`: the large-ghost tier submits cached visible faces through the
/// translucent pipeline, clipped to what remains of this view's shared 4,096-quad capacity.
pub fn custom_geometry(_host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    let pipeline = PIPELINE.lock().ok().and_then(|pipeline| *pipeline);
    let Ok(machines) = MACHINES.lock() else { return };
    let mut submitted = false;
    for machine in machines.values() {
        if !machine.has_snapshot || machine.model_mode || machine.quads.is_empty() {
            continue;
        }
        let quads = &machine.quads;
        let usage = event.draw.usage();
        let left = usage.quad_capacity.saturating_sub(usage.quads) as usize;
        if left == 0 {
            break;
        }
        let take = quads.len().min(left);
        if take == 0 {
            continue;
        }
        if let Some(pipeline) = pipeline {
            let _ = event.draw.pipeline_quads(pipeline, &quads[..take]);
            submitted = true;
        } else {
            let plain: Vec<WorldQuad> = quads[..take]
                .iter()
                .map(|quad| WorldQuad::new(quad.corners, QUAD_TINT, WorldDepth::Tested))
                .collect();
            let _ = event.draw.quads(&plain);
            submitted = true;
        }
    }
    let _ = submitted;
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
    let _ = draw.draw_scene([x, y, SIDE, SIDE], &entry.scene, view);
}

/// The camera a 3D preview uses: the box centre, a yaw/pitch in degrees and a scale that fits
/// the box's diagonal into `rect`.
pub fn preview_view(shown: [i32; 3], rect: [f32; 4], yaw: f32, pitch: f32) -> SceneView {
    let center: [f32; 3] = shown.map(|side| side as f32 / 2.0);
    let diagonal = (shown.iter().map(|side| f64::from(*side).powi(2)).sum::<f64>() + 1.0).sqrt();
    let scale = f64::from(rect[2].min(rect[3])) / (diagonal * 1.1);
    SceneView::new(center, yaw, pitch, scale as f32)
}
