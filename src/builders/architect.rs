//! `buildcraftbuilders:architect`: BCCE's `BlockArchitectTable` and `TileArchitectTable`.
//!
//! A table takes a blank blueprint or template in slot 0 and puts a used one in slot 1. Its
//! front cell names the volume: a volume box is claimed (and locked) or a marker area is taken,
//! exactly as `TileArchitectTable.onPlacedBy`. The scan then runs at BCCE's fixed number of
//! cells a tick, in the box iterator's XZY order; the finished snapshot is written to the
//! library before the blank item is consumed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::{LazyLock, Mutex};
use std::sync::atomic::{AtomicU32, Ordering};

use mod_api::*;

use crate::core::marker;
use crate::util::Pos;

use super::items::{self, Kind};
use super::nbt_convert;
use super::rules;
use super::snapshot::nbt::Nbt;
use super::snapshot::schematic::{self, BlockKind, DeferredStack, SchematicBlock, SchematicEntity};
use super::snapshot::snap::{self, Header, Snapshot};
use super::storage;

pub const BLOCK: &str = "buildcraftbuilders:architect";
pub const MENU: &str = "buildcraftbuilders:architect";
const OWNER: &str = "Owner";

const MIN: &str = "Min";
const MAX: &str = "Max";
const MARKER_BOX: &str = "MarkerBox";
const SCANNING: &str = "Scanning";
const SNAPSHOT_TYPE: &str = "SnapshotType";
const VALID: &str = "Valid";
const NAME: &str = "Name";
const ALLOW_CREATIVE: &str = "AllowCreative";
const CAN_ROTATE: &str = "CanRotate";
const CAN_EXCAVATE: &str = "CanExcavate";
const PROGRESS: &str = "Progress";
const SAVE_FAILED: &str = "SaveFailed";
pub const DATA_SLOTS: usize = 4 + 32;
const NAME_SLOTS: usize = 32;

struct ScanJob {
    snapshot: Snapshot,
    cursor: usize,
    palette: BTreeMap<Vec<u8>, u16>,
    ticks: u32,
    kind: Kind,
    failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FinishStage {
    Entities,
    Encode,
    Save,
    Publish,
}

/// A finished scan whose remaining work is spread over later ticks. BCCE does it all in the
/// tick that reads the last cell; Horizon keeps the same total time and progress but bounds each
/// tick's work so a large save cannot overrun the host's callback budget.
struct Finishing {
    snapshot: Snapshot,
    min: Pos,
    stage: FinishStage,
}

static JOBS: LazyLock<Mutex<BTreeMap<(String, Pos), ScanJob>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static FINISHING: LazyLock<Mutex<BTreeMap<(String, Pos), Finishing>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Tables opened by a player without creative mode or permission 2: their next tick clears
/// `AllowCreative` in the saved data (`setSnapshotSettingsFromPlayer`'s cap).
static NO_CREATIVE: LazyLock<Mutex<BTreeSet<(String, Pos)>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));
/// How many save-failure lines the owner was actually sent (the tests' `bc snapshot tells`).
static SAVE_FAILED_TELLS: AtomicU32 = AtomicU32::new(0);

/// Whole-server-tick durations of the tick that ran each phase. The host exposes no wall clock
/// to wasm mods (`Instant::now` panics), so these are read from `tick_times()` on the next tick:
/// each value upper-bounds that tick's `block_entity_tick`, including the rest of the tick.
const PHASES: [&str; 8] = ["scan", "scan_end", "entities", "encode", "save", "publish", "idle", "total"];
const PHASE_SCAN: usize = 0;
const PHASE_SCAN_END: usize = 1;
const PHASE_ENTITIES: usize = 2;
const PHASE_ENCODE: usize = 3;
const PHASE_SAVE: usize = 4;
const PHASE_PUBLISH: usize = 5;
const PHASE_IDLE: usize = 6;
const PHASE_TOTAL: usize = 7;
static TIMING_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Default)]
struct Timing {
    max_ns: [u64; 8],
    previous_tick_times: Vec<u64>,
    last_phase: usize,
    ticks: u64,
    scans: u64,
}

static TIMING: LazyLock<Mutex<Timing>> = LazyLock::new(|| Mutex::new(Timing::default()));

/// Enables the per-phase clock reads used to find a tick that overruns the host's budget.
pub fn timing_enable(on: bool) {
    TIMING_ON.store(on, Ordering::Relaxed);
}

pub fn timing_reset() {
    if let Ok(mut timing) = TIMING.lock() {
        *timing = Timing::default();
    }
}

pub fn timing_report() -> String {
    let timing = TIMING.lock().unwrap_or_else(|error| error.into_inner());
    let mut out = format!("ticks={} scans={}", timing.ticks, timing.scans);
    for (index, name) in PHASES.iter().enumerate() {
        let _ = write!(out, " {name}={:.3}", timing.max_ns[index] as f64 / 1e6);
    }
    out
}

fn timing_begin_tick(host: &dyn ServerHost) {
    let times = host.tick_times();
    if let Ok(mut timing) = TIMING.lock() {
        if timing.previous_tick_times.len() == times.len() {
            let latest = timing
                .previous_tick_times
                .iter()
                .zip(&times)
                .filter(|(old, new)| old != new)
                .map(|(_, new)| *new)
                .max()
                .unwrap_or(0);
            if latest > 0 {
                let phase = timing.last_phase.min(PHASE_TOTAL);
                timing.max_ns[phase] = timing.max_ns[phase].max(latest);
                timing.max_ns[PHASE_TOTAL] = timing.max_ns[PHASE_TOTAL].max(latest);
            }
        }
        timing.previous_tick_times = times;
        timing.ticks += 1;
    }
}

fn timing_set_phase(phase: usize, scan_finished: bool) {
    if let Ok(mut timing) = TIMING.lock() {
        timing.last_phase = phase;
        if scan_finished {
            timing.scans += 1;
        }
    }
}

pub fn reset() {
    if let Ok(mut jobs) = JOBS.lock() {
        jobs.clear();
    }
    if let Ok(mut finishing) = FINISHING.lock() {
        finishing.clear();
    }
    if let Ok(mut tables) = NO_CREATIVE.lock() {
        tables.clear();
    }
    SAVE_FAILED_TELLS.store(0, Ordering::Relaxed);
    timing_enable(false);
    timing_reset();
}

fn int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        Some(Tag::Short(value)) => i32::from(*value),
        Some(Tag::Byte(value)) => i32::from(*value),
        _ => 0,
    }
}

fn flag(nbt: &Compound, key: &str, default: bool) -> bool {
    match nbt.get(&key.into()) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => default,
    }
}

fn text(nbt: &Compound, key: &str) -> String {
    match nbt.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string().unwrap_or_default(),
        _ => String::new(),
    }
}

fn position(nbt: &Compound, key: &str) -> Option<[i32; 3]> {
    match nbt.get(&key.into()) {
        Some(Tag::IntArray(values)) if values.len() == 3 => Some([values[0], values[1], values[2]]),
        Some(Tag::Long(value)) => {
            let packed = *value as u64;
            Some([(packed & 0xfff) as i32, ((packed >> 12) & 0xfff) as i32, ((packed >> 24) & 0xfff) as i32])
        }
        _ => None,
    }
}

fn put_position(nbt: &mut Compound, key: &str, pos: [i32; 3]) {
    nbt.insert(key.into(), Tag::IntArray(pos.to_vec()));
}

fn put_int(nbt: &mut Compound, key: &str, value: i32) {
    nbt.insert(key.into(), Tag::Int(value));
}

fn put_text(nbt: &mut Compound, key: &str, value: &str) {
    nbt.insert(key.into(), Tag::String(value.into()));
}

fn put_flag(nbt: &mut Compound, key: &str, value: bool) {
    nbt.insert(key.into(), Tag::Byte(i8::from(value)));
}

/// BCCE's scan buffers never survive `readData` or a broken block: a loaded or re-placed table
/// starts from its first cell, not from the cursor an earlier instance left in memory.
fn clear_job(dimension: &str, pos: Pos) {
    if let Ok(mut jobs) = JOBS.lock() {
        jobs.remove(&(dimension.to_owned(), pos));
    }
    if let Ok(mut finishing) = FINISHING.lock() {
        finishing.remove(&(dimension.to_owned(), pos));
    }
}

/// `Direction`'s step vector, in `snap::facing` order (down, up, north, south, west, east).
const STEPS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

fn facing_of(host: &dyn Host, state: BlockState) -> Option<u8> {
    let name = host.block_state_string(state)?;
    let (_, properties) = super::snapshot::rules::split_state(&name);
    let facing = properties.get("facing")?;
    super::snapshot::rotate::DIRS.iter().position(|known| known == facing).map(|index| index as u8)
}

/// `BlockBCBase_Neptune.getStateForPlacement`: the four-way `facing` stores the player's
/// horizontal look direction turned around, so the model's front faces the player.
pub(super) fn placement_facing(yaw: f32) -> u8 {
    // `Direction.fromYRot`: quarter 0 is south, 1 west, 2 north, 3 east; the state stores the
    // opposite. `DIRS` is down, up, north, south, west, east.
    const OPPOSITE: [u8; 4] = [2, 5, 3, 4];
    let quarter = (yaw / 90.0 + 0.5).floor() as i32;
    OPPOSITE[quarter.rem_euclid(4) as usize]
}

fn front(pos: Pos, facing: u8) -> Pos {
    // `TileArchitectTable.onPlacedBy` and `finishScanning` use `facing.getOpposite()`: the
    // scanned cell is the table's back, away from the player.
    let step = STEPS[(facing as usize ^ 1) % 6];
    [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]]
}

fn output_stack(host: &dyn Host, snapshot: &Snapshot) -> Option<ItemStack> {
    items::used_stack(host, snapshot.kind, &snapshot.key, snapshot.key.header.as_ref()?)
}

pub(super) fn is_air_name(name: &str) -> bool {
    matches!(name, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

/// Whether the block is a real fluid block (not merely waterlogged): water/lava or a declared
/// world fluid whose block id is the fluid id.
pub(super) fn is_fluid_block(host: &dyn Host, id: &str) -> bool {
    id == "minecraft:water"
        || id == "minecraft:lava"
        || host.fluid_key(id).is_some()
}

fn read_block_entity(host: &mut dyn ServerHost, level: LevelRef, at: Pos) -> Option<Nbt> {
    let entity = host.block_entity(level, at)?;
    let data = entity.data(&*host)?;
    Some(nbt_convert::tag_to_nbt(&Tag::Compound(data)))
}

/// `SchematicBlockDefault.init` for one block: its state, its block entity data with item
/// lists moved to the deferred contents, and the rule-derived dependencies.
pub fn scan_block(host: &mut dyn ServerHost, level: LevelRef, at: Pos) -> Option<SchematicBlock> {
    let state = level.block_state(&*host, at)?;
    let name = host.block_state_string(state)?;
    let (id, _) = super::snapshot::rules::split_state(&name);
    if is_air_name(&name) {
        return Some(SchematicBlock::air());
    }
    if is_fluid_block(&*host, &id) {
        let flowing = level
            .fluid_state(&*host, at)
            .is_some_and(|fluid| !fluid.source);
        return Some(SchematicBlock {
            kind: BlockKind::Fluid,
            state: name,
            is_flowing: flowing,
            required_offsets: vec![[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, -1, 0]],
            ignored_properties: Vec::new(),
            tile_nbt: None,
            deferred: Vec::new(),
            tile_rotation: 0,
            place_block: id.to_string(),
            update_offsets: Vec::new(),
            replaceable: Vec::new(),
        });
    }
    if schematic::is_privileged(&id) {
        return Some(SchematicBlock::air());
    }
    let mut nbt = read_block_entity(host, level, at);
    let rules_for = rules::matching(&name, nbt.as_ref());
    if rules_for.iter().any(|rule| rule.ignore) {
        return Some(SchematicBlock::air());
    }
    // Move every item list into deferred contents and out of the block entity data.
    let mut deferred = Vec::new();
    if let Some(tag) = nbt.as_mut() {
        for path in super::snapshot::rules::item_list_paths(&rules_for) {
            if let Some(Nbt::List(items)) = tag.get_path(&path) {
                for (slot, item) in items.iter().enumerate() {
                    if let Some(bytes) = nbt_convert::encode(item) {
                        let stored = item
                            .as_compound()
                            .and_then(|compound| compound.get("Slot"))
                            .and_then(Nbt::as_i64)
                            .map_or(slot as i32, |slot| slot as i32);
                        deferred.push(DeferredStack { slot: stored, side: -1, nbt: bytes });
                    }
                }
            }
            tag.remove_path(&path);
        }
        schematic::strip_block_entity(&id, tag);
    }
    let place_block = rules_for
        .iter()
        .find_map(|rule| rule.place_block.clone())
        .unwrap_or_else(|| id.to_string());
    let mut required: Vec<[i32; 3]> = Vec::new();
    let mut update: Vec<[i32; 3]> = Vec::new();
    let mut replaceable: Vec<String> = vec![id.to_string(), place_block.clone()];
    let mut ignored: Vec<String> = Vec::new();
    let mut has_update_rules = false;
    for rule in &rules_for {
        if let Some(offsets) = &rule.required_block_offsets {
            for offset in offsets {
                if !required.contains(offset) {
                    required.push(*offset);
                }
            }
        }
        if let Some(offsets) = &rule.update_block_offsets {
            has_update_rules = true;
            for offset in offsets {
                if !update.contains(offset) {
                    update.push(*offset);
                }
            }
        }
        if let Some(names) = &rule.ignored_properties {
            for name in names {
                if !ignored.contains(name) {
                    ignored.push(name.clone());
                }
            }
        }
        if let Some(blocks) = &rule.can_be_replaced_with_blocks {
            for block in blocks {
                if !replaceable.contains(block) {
                    replaceable.push(block.clone());
                }
            }
        }
    }
    for offset in schematic::virtual_required_offsets(&name) {
        if !required.contains(&offset) {
            required.push(offset);
        }
    }
    if !has_update_rules {
        update.push([0, 0, 0]);
        for step in STEPS {
            update.push(step);
        }
    }
    let tile_nbt = nbt.and_then(|tag| nbt_convert::encode(&tag));
    Some(SchematicBlock {
        kind: BlockKind::Default,
        state: name,
        is_flowing: false,
        required_offsets: required,
        ignored_properties: ignored,
        tile_nbt,
        deferred,
        tile_rotation: 0,
        place_block,
        update_offsets: update,
        replaceable,
    })
}

/// The entities a blueprint keeps: an item of the same id must exist, and the type's rules
/// must say `capture`. Players, items and experience orbs pass through.
pub fn scan_entities(host: &mut dyn ServerHost, level: LevelRef, snapshot: &mut Snapshot) {
    let low: [f64; 3] = snapshot.offset.map(f64::from);
    let high: [f64; 3] = std::array::from_fn(|axis| low[axis] + f64::from(snapshot.size[axis]));
    let Some(entities) = level.all_entities(&*host) else { return };
    for entity in entities {
        let Some((position, kind)) = mod_api::backend_of(&*host)
            .map(|backend| (backend.entity_position(entity), backend.entity_kind(entity)))
            .and_then(|(position, kind)| Some((position?, kind?)))
        else {
            continue;
        };
        // The box is half-open, exactly what `Snapshot::sanitize` accepts: a point on the
        // upper edge belongs to the neighbouring box, not this one.
        if !(0..3).all(|axis| position[axis] >= low[axis] && position[axis] < high[axis]) {
            continue;
        }
        let id = kind.id(&*host).to_string();
        if matches!(id.as_str(), "minecraft:player" | "minecraft:item" | "minecraft:experience_orb") {
            continue;
        }
        if Identifier::parse(&id).ok().and_then(|id| host.item_key(&id)).is_none() {
            continue;
        }
        let Some(nbt) = mod_api::backend_mut_of(&mut *host).and_then(|backend| backend.entity_nbt(entity)) else {
            continue;
        };
        let mut tag = nbt_convert::tag_to_nbt(&Tag::Compound(nbt));
        let rules_for = rules::matching_entity(&id, Some(&tag));
        if !rules_for.iter().any(|rule| rule.capture) {
            continue;
        }
        schematic::strip_entity(&mut tag);
        // The inventory policy only copies an armor stand's two item lists.
        for path in super::snapshot::rules::item_list_paths(&rules_for) {
            if !schematic::entity_item_paths_allowed(&id) {
                tag.remove_path(&path);
            }
        }
        let local = [
            position[0] - low[0],
            position[1] - low[1],
            position[2] - low[2],
        ];
        let fallback = [local[0].floor() as i32, local[1].floor() as i32, local[2].floor() as i32];
        let (hanging, hanging_facing) = schematic::hanging_from_nbt(&tag, fallback);
        let hanging_pos = [
            hanging[0] - snapshot.offset[0],
            hanging[1] - snapshot.offset[1],
            hanging[2] - snapshot.offset[2],
        ];
        let Some(nbt) = nbt_convert::encode(&tag) else { continue };
        snapshot.entities.push(SchematicEntity {
            kind: id,
            nbt,
            pos: local,
            hanging_pos,
            hanging_facing,
            rotation: 0,
        });
    }
}

enum CellResult {
    Scanned,
    /// The chunk is not loaded: stay on this cell until it is.
    Waiting,
    /// The palette is full: the snapshot cannot be represented (BCCE's `saveFailed`).
    Failed,
}

/// One cell of a running scan, in canonical (x,y,z) index order.
fn scan_cell(host: &mut dyn ServerHost, level: LevelRef, job: &mut ScanJob, origin: Pos, local: [i32; 3]) -> CellResult {
    let at = [origin[0] + local[0], origin[1] + local[1], origin[2] + local[2]];
    if !level.is_loaded(&*host, at) {
        return CellResult::Waiting;
    }
    // A chunk can report loaded a tick before its blocks are readable (still generating).
    // `scan_block` would turn that missing state into air; wait instead.
    let Some(state) = level.block_state(&*host, at) else {
        return CellResult::Waiting;
    };
    if job.kind == Kind::Template {
        // BCCE's template scan is `!level.isEmptyBlock`: it never runs the blueprint rules, so
        // bedrock, barriers and rule-ignored blocks are still filled cells.
        let Some(name) = host.block_state_string(state) else {
            return CellResult::Waiting;
        };
        job.snapshot.set_filled(local, !is_air_name(&name));
        return CellResult::Scanned;
    }
    let Some(block) = scan_block(host, level, at) else { return CellResult::Scanned };
    if block.is_air() {
        job.snapshot.set_palette_index(local, 0);
        return CellResult::Scanned;
    }
    let Some(index) = snap::palette_index(&mut job.snapshot.palette, &mut job.palette, block) else {
        return CellResult::Failed;
    };
    job.snapshot.set_palette_index(local, index);
    CellResult::Scanned
}

/// Starts a scan if the table is ready. `false` when the box is invalid.
fn start(host: &mut dyn ServerHost, level: LevelRef, at: Pos, nbt: &Compound, kind: Kind) -> Result<ScanJob, String> {
    let (Some(min), Some(max)) = (position(nbt, MIN), position(nbt, MAX)) else {
        return Err("no box".into());
    };
    let size = [max[0] - min[0] + 1, max[1] - min[1] + 1, max[2] - min[2] + 1];
    if size.iter().any(|side| *side < 1) || !snap::valid_size(size) {
        return Err("box too large".into());
    }
    let Some(state) = level.block_state(&*host, at) else { return Err("no table".into()) };
    let Some(facing) = facing_of(&*host, state) else { return Err("table has no facing".into()) };
    let mut snapshot = match kind {
        Kind::Blueprint => Snapshot::blueprint(size, facing),
        Kind::Template => Snapshot::template(size, facing),
    };
    snapshot.offset = [min[0] - front(at, facing)[0], min[1] - front(at, facing)[1], min[2] - front(at, facing)[2]];
    Ok(ScanJob { snapshot, cursor: 0, palette: BTreeMap::new(), ticks: 0, kind, failed: false })
}

/// The table's item slots: 0 is the blank input, 1 the used output.
fn input_kind(host: &dyn Host, stack: &ItemStack) -> Option<Kind> {
    items::kind_of(host, stack)
}

pub struct ArchitectEntity;

#[mod_api::horizon_part]
impl BlockPart for ArchitectEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for ArchitectEntity {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let loaded = match &side {
            HostSide::Server(host) => event.entity.position(&**host).map(|pos| (host.dimension(), pos)),
            HostSide::Client(_) => None,
        };
        if let Some((dimension, pos)) = loaded {
            clear_job(dimension, pos);
        }
        crate::gui::menu::on_load(side, event);
    }

    /// Only a blueprint or template goes into the input slot, for hoppers too.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        (event.slot == 0).then(|| items::is_snapshot_item(event.stack))
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        super::scan_visual::render_cells(host, event.draw, event.pos);
    }

    fn block_entity_render_bounding_box(&self, _: &dyn ClientHost, event: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        if let Some(bounds) = super::scan_visual::bounds_for(event.pos) {
            for axis in 0..3 {
                event.bounds[axis] = bounds[axis];
                event.bounds[axis + 3] = bounds[axis + 3];
            }
        }
    }

    fn block_entity_view_distance(&self, _: &dyn ClientHost, event: &mut BlockEntityViewDistanceEvent<'_>) {
        event.distance = 256.0;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let timing = TIMING_ON.load(Ordering::Relaxed);
        if timing {
            timing_begin_tick(&*host);
        }
        let mut phase = PHASE_IDLE;
        let at = event.pos;
        let dimension = host.dimension().to_owned();
        let Some(level) = host.level(&dimension) else { return };
        // The name field's Enter reaches the machine through this tick, as BCCE's container
        crate::gui::text::drain(host, event, &super::architect_gui::SCREEN);
        let mut nbt = event.entity.nbt.clone();
        let input = event.entity.items.first().cloned().flatten();
        let output = event.entity.items.get(1).cloned().flatten();
        let mut changed = false;
        if NO_CREATIVE.lock().is_ok_and(|mut tables| tables.remove(&(dimension.clone(), at))) {
            put_flag(&mut nbt, ALLOW_CREATIVE, false);
            changed = true;
        }
        let mut valid = flag(&nbt, VALID, false);
        let failed = flag(&nbt, SAVE_FAILED, false);
        let requested = input.as_ref().and_then(|stack| input_kind(&*host, stack));

        let key = (dimension.clone(), at);
        let finishing_kind = FINISHING.lock().ok().and_then(|finishing| finishing.get(&key).map(|entry| entry.snapshot.kind));
        let mut finishing_exists = finishing_kind.is_some();
        if finishing_exists && (!valid || failed || output.is_some() || requested != finishing_kind) {
            if let Ok(mut finishing) = FINISHING.lock() {
                finishing.remove(&key);
            }
            finishing_exists = false;
            put_flag(&mut nbt, SCANNING, false);
            put_int(&mut nbt, PROGRESS, 0);
            changed = true;
        }
        let mut job_exists = JOBS.lock().is_ok_and(|jobs| jobs.contains_key(&key));
        let should_scan = valid && !failed && output.is_none() && requested.is_some() && !finishing_exists;
        if job_exists && (!should_scan || requested != JOBS.lock().ok().and_then(|jobs| jobs.get(&key).map(|job| job.kind))) {
            if let Ok(mut jobs) = JOBS.lock() {
                jobs.remove(&key);
            }
            job_exists = false;
        }
        if should_scan && !job_exists && let Some(kind) = requested {
            match start(host, level, at, &nbt, kind) {
                Ok(job) => {
                    if let Ok(mut jobs) = JOBS.lock() {
                        jobs.insert(key.clone(), job);
                    }
                    put_int(&mut nbt, PROGRESS, 0);
                    put_flag(&mut nbt, SCANNING, true);
                    changed = true;
                }
                Err(reason) => {
                    put_flag(&mut nbt, VALID, false);
                    put_text(&mut nbt, "Error", &reason);
                    valid = false;
                    changed = true;
                }
            }
        }
        if !should_scan && job_exists {
            if let Ok(mut jobs) = JOBS.lock() {
                jobs.remove(&key);
            }
            put_flag(&mut nbt, SCANNING, false);
            put_int(&mut nbt, PROGRESS, 0);
            changed = true;
        }
        // `readData` clears a scan whose buffers did not survive the save; the flag is persisted
        // each tick, so a reloaded table with no job must not claim to be scanning.
        if !job_exists && !should_scan && flag(&nbt, SCANNING, false) {
            put_flag(&mut nbt, SCANNING, false);
            put_int(&mut nbt, PROGRESS, 0);
            changed = true;
        }

        // One bounded slice of the scan.
        let mut failed_scan = false;
        let mut completed = false;
        let mut scanned: Vec<Pos> = Vec::new();
        // Out of the table while the world is read: a host call may come back into `clear_job`.
        let running = JOBS.lock().ok().and_then(|mut jobs| jobs.remove(&key));
        if let Some(mut job) = running {
            let min = position(&nbt, MIN).unwrap_or([0; 3]);
            let per_tick = job.kind_max();
            let cells = job.snapshot.cells();
            // XZY: x fastest, then z, then y.
            let [sx, sy, sz] = job.snapshot.size;
            for _ in 0..per_tick {
                if job.cursor >= cells {
                    break;
                }
                let cursor = job.cursor;
                let x = (cursor % sx as usize) as i32;
                let z = ((cursor / sx as usize) % sz as usize) as i32;
                let y = (cursor / (sx as usize * sz as usize)) as i32;
                match scan_cell(host, level, &mut job, min, [x, y, z]) {
                    CellResult::Scanned => {
                        job.cursor += 1;
                        scanned.push([min[0] + x, min[1] + y, min[2] + z]);
                    }
                    CellResult::Waiting => break,
                    CellResult::Failed => {
                        job.failed = true;
                        failed_scan = true;
                        break;
                    }
                }
                let _ = sy;
            }
            job.ticks += 1;
            if !failed_scan {
                put_int(&mut nbt, PROGRESS, ((job.cursor as f64 / cells.max(1) as f64) * 1000.0) as i32);
                changed = true;
                if job.cursor >= cells {
                    completed = true;
                }
            }
            if let Ok(mut jobs) = JOBS.lock() {
                jobs.insert(key.clone(), job);
            }
        }
        if !scanned.is_empty()
            && let (Some(min), Some(max)) = (position(&nbt, MIN), position(&nbt, MAX))
        {
            super::scan_visual::send(host, level, at, min, max, &scanned);
        }
        if completed {
            phase = PHASE_SCAN_END;
        } else if job_exists || !scanned.is_empty() {
            phase = PHASE_SCAN;
        }
        if failed_scan {
            if let Ok(mut jobs) = JOBS.lock() {
                jobs.remove(&key);
            }
            put_flag(&mut nbt, SAVE_FAILED, true);
            put_flag(&mut nbt, SCANNING, false);
            put_int(&mut nbt, PROGRESS, 0);
            put_text(&mut nbt, "Error", "snapshot palette is too large");
            tell_save_failed(host, owner_of(&event.entity.nbt), at);
            changed = true;
        }
        if completed {
            let mut job = JOBS.lock().ok().and_then(|mut jobs| jobs.remove(&key));
            if let Some(job) = job.as_mut() {
                let min = position(&nbt, MIN).unwrap_or([0; 3]);
                job.snapshot.key.header = Some(Header {
                    owner: owner_of(&event.entity.nbt),
                    owner_name: text(&nbt, "OwnerName"),
                    // Horizon exposes no wall clock: BCCE's `new Date()` is game ticks at 50 ms.
                    created: current_millis(host, level),
                    name: text(&nbt, NAME),
                    allow_creative: flag(&nbt, ALLOW_CREATIVE, false),
                    can_rotate: flag(&nbt, CAN_ROTATE, true),
                    can_excavate: flag(&nbt, CAN_EXCAVATE, true),
                });
                if job.snapshot.kind == snap::Kind::Blueprint {
                    job.snapshot.offset = [
                        min[0] - front(at, job.snapshot.facing)[0],
                        min[1] - front(at, job.snapshot.facing)[1],
                        min[2] - front(at, job.snapshot.facing)[2],
                    ];
                }
                put_int(&mut nbt, PROGRESS, 999);
                let stage = if job.snapshot.kind == snap::Kind::Blueprint {
                    FinishStage::Entities
                } else {
                    FinishStage::Encode
                };
                if let Ok(mut finishing) = FINISHING.lock() {
                    finishing.insert(key.clone(), Finishing { snapshot: job.snapshot.clone(), min, stage });
                }
                changed = true;
            }
        }

        // One bounded finishing step a tick: entities, key+encode check, library save, publish.
        if !completed && !failed_scan {
            let step = FINISHING.lock().ok().and_then(|mut finishing| finishing.remove(&key));
            if let Some(mut entry) = step {
                match entry.stage {
                    FinishStage::Entities => {
                        if entry.snapshot.kind == snap::Kind::Blueprint {
                            let mut base = entry.snapshot.clone();
                            base.offset = [0; 3];
                            scan_entities_for(host, level, &mut base, entry.min);
                            entry.snapshot.entities = base.entities;
                        }
                        entry.stage = FinishStage::Encode;
                        if let Ok(mut finishing) = FINISHING.lock() {
                            finishing.insert(key.clone(), entry);
                        }
                        changed = true;
                        phase = PHASE_ENTITIES;
                    }
                    FinishStage::Encode => {
                        entry.snapshot.compute_key();
                        // The saved bytes are the only copy the library ever reads back. If
                        // they do not decode (an entity outside the box, a bad palette), fail
                        // the save and keep the input instead of writing a snapshot that
                        // vanishes on the next load.
                        let reloads = Snapshot::from_bytes(&entry.snapshot.to_bytes()).is_some();
                        if !reloads {
                            put_flag(&mut nbt, SAVE_FAILED, true);
                            put_text(&mut nbt, "Error", "snapshot does not load back");
                            put_flag(&mut nbt, SCANNING, false);
                            put_int(&mut nbt, PROGRESS, 0);
                            tell_save_failed(host, owner_of(&event.entity.nbt), at);
                        } else {
                            entry.stage = FinishStage::Save;
                            if let Ok(mut finishing) = FINISHING.lock() {
                                finishing.insert(key.clone(), entry);
                            }
                        }
                        changed = true;
                        phase = PHASE_ENCODE;
                    }
                    FinishStage::Save => {
                        if storage::save(host, &entry.snapshot) {
                            entry.stage = FinishStage::Publish;
                            if let Ok(mut finishing) = FINISHING.lock() {
                                finishing.insert(key.clone(), entry);
                            }
                        } else {
                            put_flag(&mut nbt, SAVE_FAILED, true);
                            put_text(&mut nbt, "Error", "cannot save snapshot");
                            put_flag(&mut nbt, SCANNING, false);
                            put_int(&mut nbt, PROGRESS, 0);
                            tell_save_failed(host, owner_of(&event.entity.nbt), at);
                        }
                        changed = true;
                        phase = PHASE_SAVE;
                    }
                    FinishStage::Publish => {
                        if let Some(stack) = output_stack(&*host, &entry.snapshot) {
                            event.entity.items.resize(2, None);
                            event.entity.items[0] = input.clone().and_then(|stack| stack.shrink(1));
                            event.entity.items[1] = Some(stack);
                            put_int(&mut nbt, PROGRESS, 1000);
                            put_flag(&mut nbt, SCANNING, false);
                            super::library::broadcast_list(host);
                            award_architect(host, owner_of(&event.entity.nbt));
                            let _ = host.block_entity_sync(at);
                        } else {
                            put_flag(&mut nbt, SAVE_FAILED, true);
                            put_flag(&mut nbt, SCANNING, false);
                            put_int(&mut nbt, PROGRESS, 0);
                            tell_save_failed(host, owner_of(&event.entity.nbt), at);
                        }
                        changed = true;
                        phase = PHASE_PUBLISH;
                    }
                }
            }
        }

        // Keep the menu's data slots current.
        let mut data = Vec::with_capacity(DATA_SLOTS);
        data.push(int(&nbt, PROGRESS).clamp(0, 1000));
        data.push(
            i32::from(flag(&nbt, ALLOW_CREATIVE, false))
                | (i32::from(flag(&nbt, CAN_ROTATE, true)) << 1)
                | (i32::from(flag(&nbt, CAN_EXCAVATE, true)) << 2)
                | (i32::from(valid) << 3),
        );
        data.push(int(&nbt, SNAPSHOT_TYPE));
        data.push(if failed { 1 } else { 0 });
        crate::gui::data::pack_text(&text(&nbt, NAME), NAME_SLOTS, &mut data);
        if event.entity.data != data {
            event.entity.data = data;
            changed = true;
        }
        crate::gui::menu::grown(host, event);
        if changed {
            event.entity.nbt = nbt;
            *event.reply = BlockEntityTickReply::Changed;
        }
        if timing {
            timing_set_phase(phase, completed);
        }
    }

    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&super::architect_gui::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &super::architect_gui::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &super::architect_gui::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &super::architect_gui::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &super::architect_gui::SCREEN);
    }
}

impl ScanJob {
    fn kind_max(&self) -> usize {
        match self.kind {
            Kind::Template => 900,
            Kind::Blueprint => 300,
        }
    }
}

fn scan_entities_for(host: &mut dyn ServerHost, level: LevelRef, snapshot: &mut Snapshot, origin: Pos) {
    // `scan_entities` reads the base from the snapshot's offset; the caller sets it to the box's
    // lower corner here.
    snapshot.offset = origin;
    scan_entities(host, level, snapshot);
}

fn current_millis(host: &dyn ServerHost, level: LevelRef) -> i64 {
    level.game_time(host).map_or(0, |ticks| ticks.saturating_mul(50))
}

/// The owner's UUID as the table stores it (four big-endian unsigned words).
fn owner_of(nbt: &Compound) -> u128 {
    match nbt.get(&OWNER.into()) {
        Some(Tag::IntArray(values)) if values.len() == 4 => {
            (values[0] as u32 as u128)
                | ((values[1] as u32 as u128) << 32)
                | ((values[2] as u32 as u128) << 64)
                | ((values[3] as u32 as u128) << 96)
        }
        _ => 0,
    }
}

/// BCCE's `saveFailed` notice: BCCE only logs plus sends the owner a system line.
fn tell_save_failed(host: &mut dyn ServerHost, owner: u128, at: Pos) {
    let player = host.player(owner);
    if let Some(player) = player {
        let line = Text::translate(
            "buildcraft.architect.save_failed",
            vec![Text::literal(format!("{}, {}, {}", at[0], at[1], at[2]))],
        );
        if player.tell(host, line).unwrap_or(false) {
            SAVE_FAILED_TELLS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub fn save_failed_tells() -> u32 {
    SAVE_FAILED_TELLS.load(Ordering::Relaxed)
}

/// `AdvancementUtil.unlockAdvancement(owner, buildcraftbuilders:architect)`. Horizon exposes no
/// direct grant, so the imported advancement names this mod trigger.
fn award_architect(host: &mut dyn ServerHost, owner: u128) {
    struct Always;
    impl CriterionTest for Always {
        fn test(&self, _: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
            Ok(true)
        }
    }
    let Some(player) = host.player(owner) else { return };
    if let Ok(trigger) = Identifier::parse("buildcraftbuilders:architect_scanned") {
        let _ = player.trigger_criterion(host, &trigger, Arc::new(Always));
    }
}

/// BCCE `canPlayerUseCreativeBlueprintMode`: creative mode or permission level 2.
pub fn can_use_creative(host: &dyn Host, player: PlayerRef) -> bool {
    player.is_creative(host) == Some(true) || player.permission_level(host).is_some_and(|level| level >= 2)
}

/// The table block: its front cell claims a volume box or takes a marker area on placement.
pub struct ArchitectBlock;

#[mod_api::horizon_part]
impl BlockPart for ArchitectBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let facing = placement_facing(event.context.yaw);
        let name = super::snapshot::rotate::DIRS[facing as usize];
        Some(level.state_with_property(event.state, "facing", name))
    }

    fn use_item_on(&self, _: &mut dyn ServerHost, _: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        Some(InteractionResult::TryWithEmptyHand)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        let pos: Pos = event.click.pos;
        if let Some(player) = host.player(event.click.player)
            && !can_use_creative(&*host, player)
            && let Ok(mut tables) = NO_CREATIVE.lock()
        {
            tables.insert((host.dimension().to_owned(), pos));
        }
        if let Some(entity) = host.block_entity(level, pos) {
            let data = entity.data(&*host).unwrap_or_default();
            // The data slots are built in the tick; give the host an empty list so the menu opens.
            let mut slots = Vec::with_capacity(DATA_SLOTS);
            slots.resize(DATA_SLOTS, 0);
            let _ = entity.set_data_slots(host, slots);
            let _ = data;
        }
        crate::gui::menu::open(host, event.click, level)
    }

    fn remove_block(&self, _: &dyn LevelHost, event: &mut RemoveBlockEvent) -> Option<BlockState> {
        clear_job(event.dimension.key().id(), [event.pos.x, event.pos.y, event.pos.z]);
        None
    }
}

/// Block item placement: read the front cell's volume and store the bounds.
pub struct ArchitectItem;

#[mod_api::horizon_part]
impl ItemPart for ArchitectItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let pos: Pos = event.pos;
        let dimension = host.dimension().to_owned();
        let Some(level) = host.level(&dimension) else { return };
        let Some(state) = level.block_state(&*host, pos) else { return };
        let Some(facing) = facing_of(&*host, state) else { return };
        let front = front(pos, facing);
        let owner = event.placer.map(|player| player.uuid());
        let owner_name = event.placer.and_then(|player| player.name(&*host));

        let mut min = None;
        let mut max = None;
        let mut marker_box = false;
        // A volume box in the cell the table faces.
        let mut boxes = marker::saved::boxes(&*host);
        if let Some(volume_box) = boxes.at(front).cloned() {
            let area = volume_box.area();
            min = Some(area.min);
            max = Some(area.max);
            if let Some(entry) = boxes.at_mut(front) {
                entry.locks.push(marker::volume::Lock {
                    cause: pos,
                    block: BLOCK.to_owned(),
                    targets: vec![
                        marker::volume::LockTarget::Remove,
                        marker::volume::LockTarget::Resize,
                        marker::volume::LockTarget::UsedByMachine(1),
                    ],
                });
            }
            marker::saved::store_boxes(host, &boxes);
        } else if let Some(area) = marker::area_at(&*host, front) {
            let taken = marker::take_area(host, level, front).unwrap_or(area);
            min = Some(taken.min);
            max = Some(taken.max);
            marker_box = true;
        }
        if let Some(entity) = host.block_entity(level, pos) {
            let mut nbt = entity.data(&*host).unwrap_or_default();
            match (min, max) {
                (Some(min), Some(max)) => {
                    put_position(&mut nbt, MIN, min);
                    put_position(&mut nbt, MAX, max);
                    put_flag(&mut nbt, VALID, true);
                    put_flag(&mut nbt, MARKER_BOX, marker_box);
                    put_text(&mut nbt, NAME, "<unnamed>");
                }
                _ => put_flag(&mut nbt, VALID, false),
            }
            put_int(&mut nbt, SNAPSHOT_TYPE, 1);
            if let Some(owner) = owner {
                let words = [
                    (owner & 0xffff_ffff) as i32,
                    ((owner >> 32) & 0xffff_ffff) as i32,
                    ((owner >> 64) & 0xffff_ffff) as i32,
                    ((owner >> 96) & 0xffff_ffff) as i32,
                ];
                nbt.insert(OWNER.into(), Tag::IntArray(words.to_vec()));
            }
            if let Some(name) = owner_name {
                put_text(&mut nbt, "OwnerName", &name);
            }
            let _ = entity.replace_data(host, nbt);
            let _ = host.block_entity_sync(pos);
        }
        let valid = min.is_some();
        if let Ok(state) = state.with(&host.block_states(), "valid", if valid { "true" } else { "false" }) {
            let _ = level.set_block(&mut *host, pos, state, BlockUpdateFlags::CLIENTS);
        }
    }
}

/// `place_one`: put one scanned cell back in the world. This is the foundation package 21 uses;
/// it places the block and replaces the block entity's data, without charging materials.
pub fn place_one(host: &mut dyn ServerHost, level: LevelRef, at: Pos, block: &SchematicBlock) -> Option<BlockState> {
    if block.kind == BlockKind::Air {
        return None;
    }
    let (id, properties) = super::snapshot::rules::split_state(&block.state);
    let key = block_key_of(host, &id)?;
    let constraints: Vec<StateConstraint> = properties
        .iter()
        .map(|(name, value)| StateConstraint::new(name.clone(), value.clone()))
        .collect();
    let state: BlockState = host.block_states().of(key, &constraints).ok()?.into();
    if level.set_block(&mut *host, at, state, BlockUpdateFlags::CLIENTS).ok() != Some(true) {
        return None;
    }
    if let Some(bytes) = &block.tile_nbt
        && let Some(tag) = nbt_convert::decode(bytes)
        && let Some(entity) = host.block_entity(level, at)
    {
        let mut tag = tag;
        schematic::strip_block_entity(&block.place_block, &mut tag);
        if let Some(compound) = nbt_convert::nbt_to_compound(&tag) {
            let _ = entity.replace_data(host, compound);
        }
    }
    Some(state)
}

fn block_key_of(host: &dyn Host, id: &str) -> Option<BlockKey> {
    host.block_key(id)
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let kind = r.block_entity_type("architect").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, ArchitectEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, ArchitectBlock);
    let item = r.item_key(BLOCK);
    r.item_part(item, ArchitectItem);
    let rules = crate::gui::menu::Rules {
        outputs: &[1],
        filters: &[(0, items::is_snapshot_item)],
        ..Default::default()
    };
    crate::gui::menu::declare(BLOCK, MENU, rules);
    r.block_container(&block, rules.container(2, MENU));
    Ok(())
}
