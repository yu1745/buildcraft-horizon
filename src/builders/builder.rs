//! `buildcraftbuilders:builder`: BCCE's `TileBuilder` and the `SnapshotBuilder` state machine
//! on Horizon.
//!
//! The block entity is the durable truth: its item slots, its four fluid tanks (an attachment),
//! its MJ battery in NBT, and the active task reservations. `storage::get` is called only when
//! a snapshot key changes or the chunk loads; each active builder keeps one decoded `Arc`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::core::marker;
use crate::energy::MjHandler;
use crate::fluid::store::{self as fluid_store, MachineSpec, TankSpec};
use crate::fluid::store::FluidId;
use crate::inventory::handler::{Access, Part};
use crate::inventory::host::{self, HandlerSpec, Layout};
use crate::mj::MjBattery;
use crate::util::Pos;

use super::items;
use super::place;
use super::rules;
use super::snapshot::nbt::Nbt;
use super::snapshot::rotate;
use super::snapshot::rules::Lookup as _;
use super::snapshot::schematic::{self, BlockKind, DeferredStack, SchematicBlock, SchematicEntity};
use super::snapshot::snap::{self, Kind, Snapshot};
use super::storage;
use super::task::{self, BreakTask, PlaceTask};

pub const BLOCK: &str = "buildcraftbuilders:builder";
pub const ITEM: &str = "buildcraftbuilders:builder";
pub const MENU: &str = "buildcraftbuilders:builder";

pub const SNAPSHOT_SLOT: usize = 0;
pub const RESOURCE_START: usize = 1;
pub const SLOTS: usize = 1 + task::RESOURCE_SLOTS;
pub const DATA_SLOTS: usize = 205;

const SNAP_KEY: &str = "SnapKey";
const SNAPSHOT_TYPE: &str = "SnapshotType";
const PATH: &str = "Path";
const BASE_POSES: &str = "BasePoses";
const BASE_INDEX: &str = "BaseIndex";
const BASE: &str = "Base";
const LOW: &str = "Low";
const HIGH: &str = "High";
const TURNS: &str = "Turns";
const NEED_MATERIAL: &str = "NeedMaterial";
const CAN_ROTATE: &str = "CanRotate";
const CAN_EXCAVATE: &str = "CanExcavate";
const REDSTONE_MODULE: &str = "RedstoneModule";
const BATTERY: &str = "battery";
const BUILDER_STATE: &str = "BuilderState";
const PENDING_POWER_REFUND: &str = "pendingPowerRefund";
const BREAK_TASKS: &str = "breakTasks";
const PLACE_TASKS: &str = "placeTasks";
const PENDING_MASK: &str = "Pending";
const DONE: &str = "Done";
const PAUSED: &str = "Paused";
const STATUS: &str = "Status";
const DISPLAY: &str = "Display";
const DISPLAY_FLUIDS: &str = "DisplayFluids";
const PATH_PROGRESS: &str = "PathProgress";
static TANK_SPEC: OnceLock<&'static MachineSpec> = OnceLock::new();
const PLACED_COUNT: &str = "Placed";
const BROKEN_COUNT: &str = "Broken";
const SKIPPED_COUNT: &str = "Skipped";
const STUCK_COUNT: &str = "Stuck";
const CLIENT_FIELDS: [&str; 20] = [
    SNAP_KEY,
    SNAPSHOT_TYPE,
    BASE,
    LOW,
    HIGH,
    TURNS,
    PATH,
    NEED_MATERIAL,
    CAN_ROTATE,
    CAN_EXCAVATE,
    PENDING_MASK,
    PAUSED,
    DONE,
    STATUS,
    DISPLAY,
    DISPLAY_FLUIDS,
    BATTERY,
    PATH_PROGRESS,
    "ClientBreak",
    "ClientPlace",
];

const STEPS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
const SIDES: [Part; 7] = [
    Part::Side(0),
    Part::Side(1),
    Part::Side(2),
    Part::Side(3),
    Part::Side(4),
    Part::Side(5),
    Part::Center,
];

pub static LAYOUT: Layout = Layout {
    slots: SLOTS,
    handlers: &[
        HandlerSpec {
            name: "snapshot",
            first: SNAPSHOT_SLOT,
            slots: 1,
            access: Access::Both,
            parts: &SIDES,
            limit: 1,
            filter: None,
        },
        HandlerSpec {
            name: "resources",
            first: RESOURCE_START,
            slots: task::RESOURCE_SLOTS,
            access: Access::Both,
            parts: &SIDES,
            limit: u32::MAX,
            filter: None,
        },
    ],
};

pub fn tank_spec() -> &'static MachineSpec {
    *TANK_SPEC.get().expect("the builder tanks are registered before any hook asks")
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

fn flag(nbt: &Compound, key: &str, default: bool) -> bool {
    match nbt.get(&key.into()) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => default,
    }
}

fn text(nbt: &Compound, key: &str) -> Option<String> {
    match nbt.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string().ok(),
        _ => None,
    }
}

fn position(nbt: &Compound, key: &str) -> Option<Pos> {
    match nbt.get(&key.into()) {
        Some(Tag::IntArray(values)) if values.len() == 3 => Some([values[0], values[1], values[2]]),
        _ => None,
    }
}

fn positions(nbt: &Compound, key: &str) -> Vec<Pos> {
    match nbt.get(&key.into()) {
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(|tag| match tag {
                Tag::IntArray(values) if values.len() == 3 => Some([values[0], values[1], values[2]]),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn put_int(nbt: &mut Compound, key: &str, value: i32) {
    nbt.insert(key.into(), Tag::Int(value));
}

fn put_long(nbt: &mut Compound, key: &str, value: i64) {
    nbt.insert(key.into(), Tag::Long(value));
}

fn put_flag(nbt: &mut Compound, key: &str, value: bool) {
    nbt.insert(key.into(), Tag::Byte(i8::from(value)));
}

fn put_text(nbt: &mut Compound, key: &str, value: &str) {
    nbt.insert(key.into(), Tag::String(value.into()));
}

fn put_position(nbt: &mut Compound, key: &str, pos: Pos) {
    nbt.insert(key.into(), Tag::IntArray(pos.to_vec()));
}

fn put_positions(nbt: &mut Compound, key: &str, positions: &[Pos]) {
    nbt.insert(
        key.into(),
        Tag::List(positions.iter().map(|pos| Tag::IntArray(pos.to_vec())).collect()),
    );
}

fn put_battery(nbt: &mut Compound, battery: &MjBattery) {
    nbt.insert(
        BATTERY.into(),
        Tag::Compound(Compound::from([("stored".into(), Tag::Long(battery.stored()))])),
    );
}

struct BatteryHandler {
    at: BlockSide,
    capacity: i64,
}

impl BatteryHandler {
    fn read(host: &mut dyn ServerHost, at: BlockSide, capacity: i64) -> (MjBattery, i64) {
        let data = host.block_entity(at.level, at.pos).and_then(|entity| entity.data(host)).unwrap_or_default();
        let stored = match data.get(&BATTERY.into()) {
            Some(Tag::Compound(compound)) => long(compound, "stored"),
            _ => 0,
        };
        (MjBattery::with_stored(capacity, stored), long(&data, "EnergyReceived").max(0))
    }
}

impl MjHandler for BatteryHandler {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        Self::read(host, self.at, self.capacity).0.stored()
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        self.capacity
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let (mut battery, received) = Self::read(host, self.at, self.capacity);
        let excess = battery.add_checking(micro, true);
        let accepted = micro.max(0) - excess.max(0);
        if accepted <= 0 {
            return 0;
        }
        let Some(entity) = host.block_entity(self.at.level, self.at.pos) else { return 0 };
        let mut data = Compound::new();
        data.insert(
            BATTERY.into(),
            Tag::Compound(Compound::from([("stored".into(), Tag::Long(battery.stored()))])),
        );
        data.insert("EnergyReceived".into(), Tag::Long(received.saturating_add(accepted)));
        if !entity.merge_data(host, data).unwrap_or(false) {
            return 0;
        }
        crate::gui::menu::reloaded(host, self.at.level, self.at.pos);
        accepted
    }

    fn can_insert(&self) -> bool {
        true
    }
}

fn read_battery(nbt: &Compound) -> MjBattery {
    let stored = match nbt.get(&BATTERY.into()) {
        Some(Tag::Compound(compound)) => long(compound, "stored"),
        _ => 0,
    };
    MjBattery::with_stored(crate::config::get().builder_capacity, stored)
}

/// Power the saved builder state says was withdrawn from the battery for active (or refund-pending)
/// work. Stable across reloads so a cancelled job can never refund the same microMJ twice.
fn saved_power_refund(nbt: &Compound) -> i64 {
    let Some(Tag::Compound(state)) = nbt.get(&BUILDER_STATE.into()) else { return 0 };
    let mut refund = long(state, PENDING_POWER_REFUND).max(0);
    for key in [BREAK_TASKS, PLACE_TASKS] {
        if let Some(Tag::List(tasks)) = state.get(&key.into()) {
            for task in tasks {
                if let Tag::Compound(task) = task {
                    refund = refund.saturating_add(long(task, "reservedPower").max(0));
                }
            }
        }
    }
    refund
}

/// Put up to `amount` back in the battery and return what could not fit.
fn refund_to_battery(nbt: &mut Compound, amount: i64) -> i64 {
    if amount <= 0 {
        return 0;
    }
    let mut battery = read_battery(nbt);
    let room = battery.room();
    let accepted = amount.min(room);
    battery.set_stored(battery.stored().saturating_add(accepted));
    put_battery(nbt, &battery);
    amount - accepted
}

fn store_pending_refund(nbt: &mut Compound, pending: i64) {
    if pending > 0 {
        let mut state = Compound::new();
        put_long(&mut state, PENDING_POWER_REFUND, pending);
        nbt.insert(BUILDER_STATE.into(), Tag::Compound(state));
    } else {
        nbt.remove(&BUILDER_STATE.into());
    }
}

fn hash_of(bytes: &[u8]) -> Option<[u8; 32]> {
    bytes.try_into().ok()
}

fn snap_hash(nbt: &Compound) -> Option<[u8; 32]> {
    match nbt.get(&SNAP_KEY.into()) {
        Some(Tag::ByteArray(bytes)) => hash_of(bytes),
        _ => None,
    }
}

fn put_hash(nbt: &mut Compound, hash: [u8; 32]) {
    nbt.insert(SNAP_KEY.into(), Tag::ByteArray(hash.to_vec()));
}

fn facing_of(host: &dyn Host, state: BlockState) -> Option<u8> {
    let name = host.block_state_string(state)?;
    let (_, properties) = rules::split_state(&name);
    let facing = properties.get("facing")?;
    rotate::DIRS.iter().position(|known| known == facing).map(|index| index as u8)
}

fn snapshot_type_name(kind: Option<Kind>) -> &'static str {
    match kind {
        None => "none",
        Some(Kind::Blueprint) => "blueprint",
        Some(Kind::Template) => "template",
    }
}

fn snapshot_type_of(nbt: &Compound) -> Option<Kind> {
    match text(nbt, SNAPSHOT_TYPE).as_deref() {
        Some("blueprint") => Some(Kind::Blueprint),
        Some("template") => Some(Kind::Template),
        _ => None,
    }
}

/// One palette entry as this builder sees it after rotation: its expected state and what the
/// cell costs. The cache lives in the runtime, never rebuilt per tick.
#[derive(Clone)]
struct TurnedBlock {
    block: SchematicBlock,
    place_items: Vec<rules::Stack>,
    all_items: Vec<rules::Stack>,
    fluids: Vec<rules::FluidAmount>,
}

#[derive(Clone)]
struct HostPlaceTask {
    task: PlaceTask,
    items: Vec<rules::Stack>,
    fluids: Vec<rules::FluidAmount>,
    charged: bool,
    /// The selector for a template cell (the block that will be placed), when any.
    template_item: Option<String>,
}

#[derive(Default)]
struct Orders {
    break_order: Vec<usize>,
    place_order: Vec<usize>,
    check_order: Vec<usize>,
}

struct Runtime {
    dimension: String,
    pos: Pos,
    hash: [u8; 32],
    kind: Kind,
    snapshot: Arc<Snapshot>,
    path: Vec<Pos>,
    base_poses: Vec<Pos>,
    base_index: usize,
    base: Pos,
    turns: u8,
    low: Pos,
    high: Pos,
    size: [i32; 3],
    positions: Option<Vec<Pos>>,
    positions_cursor: usize,
    orders: Option<Orders>,
    orders_ready: bool,
    order_stage: u8,
    order_state: task::OrderState,
    check_results: Vec<u8>,
    pending_mask: Vec<u8>,
    unknown: usize,
    correct: usize,
    to_break: usize,
    to_place: usize,
    break_cursor: usize,
    place_cursor: usize,
    check_cursor: usize,
    break_tasks: Vec<BreakTask>,
    place_tasks: Vec<HostPlaceTask>,
    recheck: Vec<usize>,
    recheck_set: BTreeSet<usize>,
    world_changes: Vec<Pos>,
    deferred_pending: BTreeSet<usize>,
    deferred_cursor: usize,
    failed_entities: BTreeSet<usize>,
    entities: Vec<SchematicEntity>,
    entities_present: Vec<bool>,
    turned: Vec<Option<TurnedBlock>>,
    need_material: bool,
    can_rotate: bool,
    can_excavate: bool,
    reserved_items: Vec<rules::Stack>,
    reserved_fluids: Vec<rules::FluidAmount>,
    pending_power_refund: i64,
    battery: MjBattery,
    energy_received: i64,
    energy_spent: i64,
    last_pending_hash: u64,
    last_structure_hash: u64,
    last_sync_tick: i64,
    ticks: i64,
    display_items: Vec<rules::Stack>,
    display_fluids: Vec<rules::FluidAmount>,
    display_dirty: bool,
    paused: bool,
    done: bool,
    placed: i64,
    broken: i64,
    skipped: i64,
    stuck: i64,
    status: i32,
    debug_skip: String,
}

impl Runtime {
    fn cells(&self) -> usize {
        self.snapshot.cells()
    }

    fn local_of(&self, index: usize) -> Option<[i32; 3]> {
        snap::local_of(self.snapshot.size, index)
    }

    fn world_of(&self, index: usize) -> Option<Pos> {
        let local = self.local_of(index)?;
        Some(self.snapshot.to_world(self.base, self.turns, local))
    }

    fn index_of_world(&self, pos: Pos) -> Option<usize> {
        let offset = self.snapshot.offset_pos(self.base, self.turns);
        let delta = [pos[0] - offset[0], pos[1] - offset[1], pos[2] - offset[2]];
        let local = task::world_to_local(self.snapshot.size, self.turns, delta)?;
        snap::index_of(self.snapshot.size, local)
    }

    fn contains_world(&self, pos: Pos) -> bool {
        let inside = (0..3).all(|axis| pos[axis] >= self.low[axis] && pos[axis] <= self.high[axis]);
        inside && self.index_of_world(pos).is_some()
    }

    fn update_counts(&mut self, index: usize, next: u8) {
        let previous = self.check_results.get(index).copied().unwrap_or(task::CHECK_UNKNOWN);
        if previous == next {
            return;
        }
        let dec = |count: &mut usize| *count = count.saturating_sub(1);
        let inc = |count: &mut usize| *count = count.saturating_add(1);
        match previous {
            task::CHECK_UNKNOWN => dec(&mut self.unknown),
            task::CHECK_CORRECT => dec(&mut self.correct),
            task::CHECK_TO_BREAK => dec(&mut self.to_break),
            task::CHECK_TO_PLACE => dec(&mut self.to_place),
            _ => {}
        }
        match next {
            task::CHECK_UNKNOWN => inc(&mut self.unknown),
            task::CHECK_CORRECT => inc(&mut self.correct),
            task::CHECK_TO_BREAK => inc(&mut self.to_break),
            task::CHECK_TO_PLACE => inc(&mut self.to_place),
            _ => {}
        }
        if let Some(slot) = self.check_results.get_mut(index) {
            *slot = next;
        }
        if let Some(byte) = self.pending_mask.get_mut(index / 8) {
            let bit = 1u8 << (index % 8);
            if next == task::CHECK_CORRECT {
                *byte &= !bit;
            } else {
                *byte |= bit;
            }
        }
        self.display_dirty = true;
    }

    fn active_break_indices(&self) -> Vec<usize> {
        self.break_tasks
            .iter()
            .filter_map(|item| self.index_of_world(item.pos))
            .collect()
    }

    fn active_place_indices(&self) -> Vec<usize> {
        self.place_tasks
            .iter()
            .filter_map(|item| self.index_of_world(item.task.pos))
            .collect()
    }
}

static RUNTIMES: LazyLock<Mutex<BTreeMap<(String, Pos), Runtime>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
static RUNTIMES_ANY: AtomicBool = AtomicBool::new(false);
static CHANGED: LazyLock<Mutex<Vec<(String, Pos)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// Players who opened a builder menu (from `player_container_open`/`close`). A snapshot
/// inserted while one is open is attributed to them, so the creative waiver matches BCCE's
/// "inserted by a creative player"; a pipe or hopper insertion with no menu open never waives
/// materials.
static OPENERS: LazyLock<Mutex<BTreeMap<(String, Pos), Vec<u128>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
static OPENERS_ANY: AtomicBool = AtomicBool::new(false);

fn menu_open_for(dimension: &str, at: Pos) -> bool {
    if !OPENERS_ANY.load(Ordering::Relaxed) {
        return false;
    }
    OPENERS.lock().is_ok_and(|openers| {
        if openers.is_empty() {
            return false;
        }
        openers.get(&(dimension.to_owned(), at)).is_some_and(|players| !players.is_empty())
    })
}

fn creative_opener_for(host: &dyn ServerHost, dimension: &str, at: Pos) -> bool {
    if !OPENERS_ANY.load(Ordering::Relaxed) {
        return false;
    }
    OPENERS.lock().is_ok_and(|openers| {
        if openers.is_empty() {
            return false;
        }
        openers.get(&(dimension.to_owned(), at)).is_some_and(|players| {
            players
                .iter()
                .any(|player| host.player(*player).is_some_and(|player| player.is_creative(host) == Some(true)))
        })
    })
}

pub fn reset() {
    if let Ok(mut runtimes) = RUNTIMES.lock() {
        runtimes.clear();
        RUNTIMES_ANY.store(false, Ordering::Relaxed);
    }
    if let Ok(mut changed) = CHANGED.lock() {
        changed.clear();
    }
    if let Ok(mut openers) = OPENERS.lock() {
        openers.clear();
        OPENERS_ANY.store(false, Ordering::Relaxed);
    }
}

pub fn chunk_unloaded(dimension: &str, chunk: [i32; 2]) {
    let unloaded = |name: &str, at: Pos| name == dimension && [at[0] >> 4, at[2] >> 4] == chunk;
    if RUNTIMES_ANY.load(Ordering::Relaxed) {
        let mut runtimes = RUNTIMES.lock().unwrap();
        runtimes.retain(|(name, at), _| !unloaded(name, *at));
        RUNTIMES_ANY.store(!runtimes.is_empty(), Ordering::Relaxed);
    }
    if OPENERS_ANY.load(Ordering::Relaxed) {
        let mut openers = OPENERS.lock().unwrap();
        openers.retain(|(name, at), _| !unloaded(name, *at));
        OPENERS_ANY.store(!openers.is_empty(), Ordering::Relaxed);
    }
}

pub fn clear_at(dimension: &str, pos: Pos) {
    if let Ok(mut runtimes) = RUNTIMES.lock() {
        runtimes.remove(&(dimension.to_owned(), pos));
        RUNTIMES_ANY.store(!runtimes.is_empty(), Ordering::Relaxed);
    }
    if let Ok(mut openers) = OPENERS.lock() {
        openers.remove(&(dimension.to_owned(), pos));
        OPENERS_ANY.store(!openers.is_empty(), Ordering::Relaxed);
    }
}

pub fn block_changed(dimension: &str, pos: Pos) {
    if !RUNTIMES_ANY.load(Ordering::Relaxed) {
        return;
    }
    // Only a change inside a live builder's box can affect it. Ignoring everything else keeps
    // fill commands and the builder's own placements from filling the queue and makes changes
    // made before a builder existed irrelevant.
    let relevant = RUNTIMES.lock().ok().is_some_and(|runtimes| {
        runtimes
            .iter()
            .any(|((dim, _), runtime)| dim == dimension && runtime.contains_world(pos))
    });
    if !relevant {
        return;
    }
    if let Ok(mut changed) = CHANGED.lock() {
        if changed.len() < 8192 && !changed.iter().any(|(dim, at)| dim == dimension && *at == pos) {
            changed.push((dimension.to_owned(), pos));
        }
    }
}

/// Apply queued world changes once per level tick. No block scanning happens in `block_changed`
/// itself; this drains at most 64 entries and invalidates only builders whose box contains them.
pub fn world_tick(host: &mut dyn ServerHost) {
    if CHANGED.lock().is_ok_and(|changed| changed.is_empty()) {
        return;
    }
    let dimension = host.dimension().to_owned();
    let batch: Vec<Pos> = {
        let Ok(mut changed) = CHANGED.lock() else { return };
        if changed.is_empty() {
            return;
        }
        let mut batch = Vec::new();
        changed.retain(|(dim, pos)| {
            if *dim != dimension {
                return true;
            }
            if batch.len() < 64 {
                batch.push(*pos);
                false
            } else {
                true
            }
        });
        batch
    };
    if batch.is_empty() {
        return;
    }
    let mut runtimes = match RUNTIMES.lock() {
        Ok(runtimes) => runtimes,
        Err(_) => return,
    };
    for (_, runtime) in runtimes.iter_mut().filter(|((dim, _), _)| *dim == dimension) {
        if runtime.check_results.is_empty() {
            continue;
        }
        for pos in &batch {
            if runtime.contains_world(*pos) && runtime.world_changes.len() < 256 {
                runtime.world_changes.push(*pos);
            }
        }
    }
}

impl Runtime {
    fn cancel_tasks_at_world(&mut self, pos: Pos) {
        let mut refund = 0i64;
        self.break_tasks.retain(|task| {
            if task.pos == pos {
                refund = refund.saturating_add(task.reserved);
                false
            } else {
                true
            }
        });
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.place_tasks.len());
        for task in self.place_tasks.drain(..) {
            if task.task.pos == pos {
                refund = refund.saturating_add(task.task.reserved);
                removed.push(task);
            } else {
                kept.push(task);
            }
        }
        self.place_tasks = kept;
        if refund > 0 {
            self.queue_power_refund(refund);
        }
        for task in removed {
            self.release_place_reservation(&task);
        }
    }

    fn queue_power_refund(&mut self, power: i64) {
        if power <= 0 {
            return;
        }
        self.pending_power_refund = self.pending_power_refund.saturating_add(power);
        self.flush_power_refund();
    }

    fn flush_power_refund(&mut self) {
        if self.pending_power_refund <= 0 {
            return;
        }
        let free = self.battery.room();
        let refunded = self.pending_power_refund.min(free);
        if refunded > 0 {
            self.battery.set_stored(self.battery.stored().saturating_add(refunded));
            self.pending_power_refund -= refunded;
        }
    }

    fn reserve_place(&mut self, task: &HostPlaceTask) {
        if !task.charged {
            return;
        }
        for stack in &task.items {
            rules::merge_stack_public(&mut self.reserved_items, stack.clone());
        }
        for fluid in &task.fluids {
            if let Some(existing) = self.reserved_fluids.iter_mut().find(|known| known.fluid == fluid.fluid) {
                existing.amount = existing.amount.saturating_add(fluid.amount);
            } else {
                self.reserved_fluids.push(fluid.clone());
            }
        }
    }

    fn release_place_reservation(&mut self, task: &HostPlaceTask) {
        if !task.charged {
            return;
        }
        for stack in &task.items {
            subtract_stack(&mut self.reserved_items, &stack.item, stack.data.as_deref(), stack.count);
        }
        for fluid in &task.fluids {
            if let Some(existing) = self.reserved_fluids.iter_mut().find(|known| known.fluid == fluid.fluid) {
                existing.amount = existing.amount.saturating_sub(fluid.amount);
            }
        }
        self.reserved_fluids.retain(|fluid| fluid.amount > 0);
    }
}

fn subtract_stack(list: &mut Vec<rules::Stack>, item: &str, data: Option<&[u8]>, count: i32) {
    let mut left = count.max(0);
    for entry in list.iter_mut() {
        if left == 0 {
            break;
        }
        if entry.item == item && entry.data.as_deref() == data {
            let take = entry.count.min(left).max(0);
            entry.count -= take;
            left -= take;
        }
    }
    list.retain(|entry| entry.count > 0);
}

fn normalize_fluid(id: &str) -> String {
    let id = crate::fluid::store::FluidId::new(id).0;
    crate::fluid::table::stored_id(&id).to_owned()
}

fn available_builder_items(
    host: &dyn Host,
    items: &[Option<ItemStack>],
    reserved: &[rules::Stack],
    wanted: &rules::Stack,
) -> i32 {
    let have: i32 = items
        .iter()
        .skip(RESOURCE_START)
        .flatten()
        .filter(|stack| same_stack(host, stack, wanted))
        .map(|stack| stack.count() as i32)
        .sum();
    let held: i32 = reserved
        .iter()
        .filter(|entry| entry.item == wanted.item && entry.data == wanted.data)
        .map(|entry| entry.count.max(0))
        .sum();
    have.saturating_sub(held)
}

fn has_items_for(
    host: &dyn Host,
    items: &[Option<ItemStack>],
    reserved: &[rules::Stack],
    wanted: &[rules::Stack],
) -> bool {
    wanted.iter().all(|need| {
        available_builder_items(host, items, reserved, need) >= need.count.max(0)
    })
}

fn has_fluids_for(
    host: &mut dyn ServerHost,
    pos: Pos,
    reserved: &[rules::FluidAmount],
    wanted: &[rules::FluidAmount],
) -> bool {
    let contents = fluid_store::contents(host, pos, tank_spec());
    wanted.iter().all(|need| {
        let id = normalize_fluid(&need.fluid);
        let have: u64 = contents
            .iter()
            .filter(|(fluid, _)| fluid.as_ref().is_some_and(|fluid| fluid.0 == id))
            .map(|(_, amount)| *amount)
            .sum();
        let held: u64 = reserved
            .iter()
            .filter(|entry| normalize_fluid(&entry.fluid) == id)
            .map(|entry| u64::from(entry.amount))
            .sum();
        have >= held + u64::from(need.amount)
    })
}

fn stack_signature(host: &dyn Host, stack: &ItemStack) -> Option<Vec<u8>> {
    let Tag::Compound(mut tag) = crate::inventory::nbt::stack_tag(host, stack) else { return None };
    tag.remove(&"Slot".into());
    for key in ["count", "Count"] {
        if tag.contains_key(&key.into()) {
            tag.insert(key.into(), Tag::Int(1));
        }
    }
    Tag::Compound(tag).to_network_bytes().ok()
}

fn same_stack(host: &dyn Host, have: &ItemStack, wanted: &rules::Stack) -> bool {
    if have.item().id(host) != wanted.item {
        return false;
    }
    match &wanted.data {
        Some(data) => stack_signature(host, have).as_deref() == Some(data.as_slice()),
        None => true,
    }
}

fn insert_stack_into_slots(
    host: &dyn Host,
    items: &mut [Option<ItemStack>],
    stack: ItemStack,
) -> Option<ItemStack> {
    let max = host.max_stack_size(stack.item()).unwrap_or(64).max(1);
    let mut left = stack.count();
    for slot in items.iter_mut().skip(RESOURCE_START) {
        if left == 0 {
            break;
        }
        match slot {
            None => {
                let take = left.min(max);
                let mut copy = stack.clone();
                let _ = copy.set_count(take);
                *slot = Some(copy);
                left -= take;
            }
            Some(existing) if existing.is_stackable_with(&stack) && existing.count() < max => {
                let take = left.min(max - existing.count());
                let _ = existing.set_count(existing.count() + take);
                left -= take;
            }
            _ => {}
        }
    }
    (left > 0).then(|| {
        let mut rest = stack;
        let _ = rest.set_count(left);
        rest
    })
}

fn drain_fluids(
    host: &mut dyn ServerHost,
    pos: Pos,
    wanted: &[rules::FluidAmount],
) -> Option<Vec<(String, Option<fluid_store::GameStack>)>> {
    fluid_store::edit(host, pos, tank_spec(), |tanks| {
        let before = tanks.save();
        for need in wanted {
            let stack = fluid_store::GameStack {
                fluid: FluidId::new(&need.fluid),
                components: None,
                amount: u64::from(need.amount),
            };
            if tanks.drain_fluid(&stack, false).map_or(0, |taken| taken.amount) != stack.amount {
                tanks.load(&before);
                return None;
            }
        }
        Some(before)
    })?
}

fn insert_drop(host: &mut dyn ServerHost, level: LevelRef, at: Pos, items: &mut [Option<ItemStack>], stack: ItemStack) {
    if let Some(rest) = insert_stack_into_slots(&*host, items, stack.clone()) {
        let center = [f64::from(at[0]) + 0.5, f64::from(at[1]) + 1.5, f64::from(at[2]) + 0.5];
        let _ = level.spawn_item(host, center[0], center[1], center[2], rest, 10);
    }
}

fn init_runtime(
    host: &mut dyn ServerHost,
    at: Pos,
    nbt: &Compound,
    key: &snap::Key,
    kind: Kind,
    facing: u8,
) -> Option<Runtime> {
    let snapshot = Arc::new(storage::get(host, key)?);
    let can_rotate = flag(nbt, CAN_ROTATE, snapshot.key.header.as_ref().map_or(true, |header| header.can_rotate));
    let can_excavate = flag(nbt, CAN_EXCAVATE, snapshot.key.header.as_ref().map_or(true, |header| header.can_excavate));
    let need_material = flag(nbt, NEED_MATERIAL, true);
    let path = positions(nbt, PATH);
    let mut base_poses = if path.len() >= 2 {
        task::expand_path(&path)
    } else {
        let step = STEPS[(facing as usize ^ 1) % 6];
        vec![[at[0] + step[0], at[1] + step[1], at[2] + step[2]]]
    };
    if base_poses.is_empty() {
        let step = STEPS[(facing as usize ^ 1) % 6];
        base_poses.push([at[0] + step[0], at[1] + step[1], at[2] + step[2]]);
    }
    let base_index = int(nbt, BASE_INDEX).clamp(0, base_poses.len().saturating_sub(1) as i32) as usize;
    let base0 = base_poses[base_index];
    let turns = if can_rotate { snapshot.turns_for(facing) } else { 0 };
    let size = snapshot.turned_size(turns);
    let entities: Vec<SchematicEntity> = snapshot.entities.iter().map(|entity| entity.rotated(snapshot.size, turns)).collect();
    let entities_present = vec![false; entities.len()];
    let offset0 = snapshot.offset_pos(base0, turns);
    let direction = STEPS[(facing as usize ^ 1) % 6];
    let low = task::shift_off_builder(offset0, size, at, direction);
    let shift = [low[0] - offset0[0], low[1] - offset0[1], low[2] - offset0[2]];
    let base = [base0[0] + shift[0], base0[1] + shift[1], base0[2] + shift[2]];
    let high = [low[0] + size[0] - 1, low[1] + size[1] - 1, low[2] + size[2] - 1];
    let cells = snapshot.cells();
    let palette_len = snapshot.palette.len();
    let mut battery = read_battery(nbt);
    let mut pending_power_refund = saved_power_refund(nbt);
    // A reloaded job refunds every saved reservation and rechecks the live world. This is the
    // same rule as `SnapshotBuilder.deserializeNBT`; no stale target is trusted.
    if pending_power_refund > 0 {
        let free = battery.room();
        battery.set_stored(battery.stored().saturating_add(pending_power_refund.min(free)));
        pending_power_refund = (pending_power_refund - free).max(0);
    }
    Some(Runtime {
        dimension: host.dimension().to_owned(),
        pos: at,
        hash: key.hash,
        kind,
        snapshot,
        path,
        base_poses,
        base_index,
        base,
        turns,
        low,
        high,
        size,
        positions: None,
        positions_cursor: 0,
        orders: None,
        orders_ready: false,
        order_stage: 0,
        order_state: task::OrderState::default(),
        check_results: vec![task::CHECK_UNKNOWN; cells],
        pending_mask: task::pending_mask(cells),
        unknown: cells,
        correct: 0,
        to_break: 0,
        to_place: 0,
        break_cursor: 0,
        place_cursor: 0,
        check_cursor: 0,
        break_tasks: Vec::new(),
        place_tasks: Vec::new(),
        recheck: Vec::new(),
        recheck_set: BTreeSet::new(),
        world_changes: Vec::new(),
        deferred_pending: BTreeSet::new(),
        deferred_cursor: 0,
        failed_entities: BTreeSet::new(),
        entities,
        entities_present,
        turned: vec![None; palette_len],
        need_material,
        can_rotate,
        can_excavate,
        reserved_items: Vec::new(),
        reserved_fluids: Vec::new(),
        pending_power_refund,
        battery,
        energy_received: long(nbt, "EnergyReceived").max(0),
        energy_spent: long(nbt, "EnergySpent").max(0),
        last_pending_hash: 0,
        last_structure_hash: 0,
        last_sync_tick: -100,
        ticks: 0,
        display_items: Vec::new(),
        display_fluids: Vec::new(),
        display_dirty: true,
        paused: false,
        done: false,
        placed: long(nbt, PLACED_COUNT),
        broken: long(nbt, BROKEN_COUNT),
        skipped: long(nbt, SKIPPED_COUNT),
        stuck: long(nbt, STUCK_COUNT),
        status: 0,
        debug_skip: String::new(),
    })
}

fn turned_block<'a>(
    host: &mut dyn ServerHost,
    runtime: &'a mut Runtime,
    palette_index: u16,
) -> Option<&'a TurnedBlock> {
    let index = palette_index as usize;
    let need = runtime.turned.get(index).is_none_or(Option::is_none);
    if need {
        let original = runtime.snapshot.palette.get(index)?.clone();
        let block = original.rotated(runtime.turns);
        let nbt = block.tile_nbt.as_deref().and_then(super::nbt_convert::decode);
        let matching = rules::matching(&block.state, nbt.as_ref());
        let resolver = rules::Resolver { host: &*host };
        let place_items = if block.kind == BlockKind::Default {
            schematic::placement_items(&matching, &block, nbt.as_ref(), &resolver)
        } else {
            Vec::new()
        };
        let deferred_items = if block.kind == BlockKind::Default {
            schematic::deferred_required_items(&block, &resolver, &|bytes| super::nbt_convert::decode(bytes))
        } else {
            Vec::new()
        };
        let mut all_items = Vec::new();
        for stack in &place_items {
            rules::merge_stack_public(&mut all_items, stack.clone());
        }
        for stack in &deferred_items {
            rules::merge_stack_public(&mut all_items, stack.clone());
        }
        let fluids = schematic::block_required_fluids(&matching, &block, nbt.as_ref(), &resolver);
        runtime.turned[index] = Some(TurnedBlock {
            block,
            place_items,
            all_items,
            fluids,
        });
    }
    runtime.turned.get(index).and_then(Option::as_ref)
}

fn ensure_orders(runtime: &mut Runtime, builder_pos: Pos) {
    if runtime.orders_ready {
        return;
    }
    let center = [
        f64::from(runtime.low[0]) + f64::from(runtime.size[0]) / 2.0,
        f64::from(runtime.low[1]) + f64::from(runtime.size[1]) / 2.0,
        f64::from(runtime.low[2]) + f64::from(runtime.size[2]) / 2.0,
    ];
    let cells = runtime.cells();
    if cells <= 1024 {
        if runtime.positions.is_none() {
            let mut positions = Vec::with_capacity(cells);
            for index in 0..cells {
                let Some(local) = snap::local_of(runtime.snapshot.size, index) else { continue };
                positions.push(runtime.snapshot.to_world(runtime.base, runtime.turns, local));
            }
            runtime.positions = Some(positions);
            runtime.positions_cursor = cells;
        }
        let positions = runtime.positions.as_ref().expect("positions were just built");
        runtime.orders = Some(Orders {
            break_order: task::sort_break_order(positions, center, builder_pos),
            place_order: task::sort_place_order(positions, builder_pos),
            check_order: task::sort_check_order(positions, center),
        });
        runtime.orders_ready = true;
        return;
    }
    // Large blueprints expand positions and sort each order in fixed slices over more ticks so
    // a 64³ snapshot never builds a million-key sort or a 262k-entry position list in one
    // callback.
    if runtime.positions.is_none() {
        runtime.positions = Some(vec![[0; 3]; cells]);
        runtime.positions_cursor = 0;
    }
    if runtime.positions_cursor < cells {
        let end = (runtime.positions_cursor + task::POSITIONS_PER_TICK).min(cells);
        let size = runtime.snapshot.size;
        let base = runtime.base;
        let turns = runtime.turns;
        let snapshot = runtime.snapshot.clone();
        let positions = runtime.positions.as_mut().expect("positions allocated");
        for index in runtime.positions_cursor..end {
            if let Some(local) = snap::local_of(size, index) {
                positions[index] = snapshot.to_world(base, turns, local);
            }
        }
        runtime.positions_cursor = end;
        if end < cells {
            return;
        }
    }
    let positions = runtime.positions.as_ref().expect("positions ready");
    let done = runtime
        .order_state
        .step(positions, runtime.order_stage, center, builder_pos);
    if !done {
        return;
    }
    let finished = std::mem::take(&mut runtime.order_state.output);
    let orders = runtime.orders.get_or_insert_with(Orders::default);
    match runtime.order_stage {
        0 => {
            orders.break_order = finished;
            runtime.order_stage = 1;
            runtime.order_state = task::OrderState::default();
        }
        1 => {
            orders.place_order = finished;
            runtime.order_stage = 2;
            runtime.order_state = task::OrderState::default();
        }
        _ => {
            orders.check_order = finished;
            runtime.order_stage = 3;
            runtime.orders_ready = true;
        }
    }
}

fn target_is_air(runtime: &Runtime, index: usize) -> bool {
    match runtime.kind {
        Kind::Template => {
            let Some(local) = runtime.local_of(index) else { return true };
            !runtime.snapshot.filled(local)
        }
        Kind::Blueprint => {
            let Some(local) = runtime.local_of(index) else { return true };
            runtime
                .snapshot
                .entry(local)
                .is_none_or(|block| block.kind == BlockKind::Air)
        }
    }
}

fn block_correct(host: &mut dyn ServerHost, level: LevelRef, runtime: &mut Runtime, index: usize) -> bool {
    let Some(pos) = runtime.world_of(index) else { return false };
    match runtime.kind {
        Kind::Template => {
            let Some(local) = runtime.local_of(index) else { return false };
            if !runtime.snapshot.filled(local) {
                return level
                    .block_state(&*host, pos)
                    .and_then(|state| host.block_state_string(state))
                    .is_some_and(|name| matches!(name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"));
            }
            !level
                .block_state(&*host, pos)
                .and_then(|state| host.block_state_string(state))
                .is_some_and(|name| matches!(name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"))
        }
        Kind::Blueprint => {
            let Some(local) = runtime.local_of(index) else { return false };
            let Some(palette_index) = runtime.snapshot.palette_index(local) else { return false };
            let Some(block) = runtime.snapshot.palette.get(palette_index as usize).cloned() else { return false };
            if block.kind == BlockKind::Air {
                return true;
            }
            let rotated = block.rotated(runtime.turns);
            place::is_built(host, level, pos, &rotated)
        }
    }
}

fn can_place_index(host: &mut dyn ServerHost, level: LevelRef, runtime: &mut Runtime, index: usize) -> bool {
    let Some(pos) = runtime.world_of(index) else { return false };
    match runtime.kind {
        Kind::Template => {
            let Some(local) = runtime.local_of(index) else { return false };
            if !runtime.snapshot.filled(local) {
                return true;
            }
            let Some(world) = level.block_state(&*host, pos) else { return false };
            let empty = host
                .block_state_string(world)
                .is_some_and(|name| matches!(name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"));
            empty || host.block_states().replaceable(world).unwrap_or(false)
        }
        Kind::Blueprint => {
            let Some(local) = runtime.local_of(index) else { return false };
            let Some(palette_index) = runtime.snapshot.palette_index(local) else { return false };
            let Some(block) = runtime.snapshot.palette.get(palette_index as usize).cloned() else { return false };
            if block.kind == BlockKind::Air {
                return true;
            }
            let rotated = block.rotated(runtime.turns);
            place::can_build(host, level, pos, &rotated, false)
        }
    }
}

fn is_ready_to_place(host: &mut dyn ServerHost, level: LevelRef, runtime: &Runtime, index: usize) -> bool {
    match runtime.kind {
        Kind::Template => true,
        Kind::Blueprint => {
            let Some(local) = runtime.local_of(index) else { return false };
            let Some(palette_index) = runtime.snapshot.palette_index(local) else { return false };
            let Some(block) = runtime.snapshot.palette.get(palette_index as usize) else { return false };
            let rotated = block.rotated(runtime.turns);
            let Some(pos) = runtime.world_of(index) else { return false };
            let mut required = rotated.required_offsets.clone();
            if rotated.kind == BlockKind::Fluid {
                // `SchematicBlockFluid.getRequiredBlockOffsets`: horizontal walls and the block
                // below must be built first, or a source would flow into unbuilt cells.
                required.extend([
                    [1, 0, 0],
                    [-1, 0, 0],
                    [0, 0, 1],
                    [0, 0, -1],
                    [0, -1, 0],
                ]);
            }
            for offset in &required {
                let other = [pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]];
                if let Some(other_index) = runtime.index_of_world(other)
                    && runtime.check_results.get(other_index).copied() != Some(task::CHECK_CORRECT)
                {
                    return false;
                }
            }
            if let Some(step) = schematic::second_half(&rotated.state) {
                let other = [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]];
                let Some(other_index) = runtime.index_of_world(other) else { return false };
                let Some(other_local) = runtime.local_of(other_index) else { return false };
                let Some(other_block) = runtime.snapshot.entry(other_local) else { return false };
                let other_rotated = other_block.rotated(runtime.turns);
                let want = rotated.state.as_str();
                let second = if want.contains("part=foot") {
                    Some(want.replace("part=foot", "part=head"))
                } else if want.contains("half=lower") {
                    Some(want.replace("half=lower", "half=upper"))
                } else {
                    None
                };
                if second.as_deref() != Some(other_rotated.state.as_str()) {
                    return false;
                }
            }
            let _ = level;
            let _ = host;
            true
        }
    }
}

fn template_selector(
    host: &dyn Host,
    items: &[Option<ItemStack>],
    reserved: &[rules::Stack],
) -> Option<rules::Stack> {
    let mut seen = BTreeSet::new();
    for slot in items.iter().skip(RESOURCE_START).flatten() {
        let id = slot.item().id(host).to_owned();
        if !seen.insert(id.clone()) {
            continue;
        }
        if host.item_block(slot.item()).is_none() {
            continue;
        }
        let wanted = rules::Stack { item: id, count: 1, data: None };
        if available_builder_items(host, items, reserved, &wanted) >= 1 {
            return Some(wanted);
        }
    }
    None
}

fn place_requirements(
    host: &mut dyn ServerHost,
    runtime: &mut Runtime,
    items: &[Option<ItemStack>],
    index: usize,
) -> Option<(Vec<rules::Stack>, Vec<rules::FluidAmount>, Option<String>)> {
    match runtime.kind {
        Kind::Template => {
            let selector = template_selector(&*host, items, &runtime.reserved_items)?;
            Some((vec![selector], Vec::new(), None))
        }
        Kind::Blueprint => {
            let local = runtime.local_of(index)?;
            let palette_index = runtime.snapshot.palette_index(local)?;
            let turned = turned_block(host, runtime, palette_index)?;
            if turned.block.kind == BlockKind::Air {
                return None;
            }
            // Deferred container contents are paid for as they are inserted, not when the
            // container itself is placed (`BlueprintBuilder.hasEnoughToPlaceItems`).
            let items = turned.place_items.clone();
            let fluids = turned.fluids.clone();
            Some((items, fluids, None))
        }
    }
}

fn has_enough_requirements(
    host: &mut dyn ServerHost,
    runtime: &Runtime,
    items: &[Option<ItemStack>],
    wanted_items: &[rules::Stack],
    wanted_fluids: &[rules::FluidAmount],
) -> bool {
    if !runtime.need_material {
        if runtime.kind == Kind::Template {
            return wanted_items.iter().all(|need| available_builder_items(&*host, items, &runtime.reserved_items, need) >= 1);
        }
        return true;
    }
    has_items_for(&*host, items, &runtime.reserved_items, wanted_items)
        && has_fluids_for(host, runtime.pos, &runtime.reserved_fluids, wanted_fluids)
}

fn has_enough_index(
    host: &mut dyn ServerHost,
    runtime: &mut Runtime,
    items: &[Option<ItemStack>],
    index: usize,
) -> bool {
    let Some((wanted_items, wanted_fluids, _)) = place_requirements(host, runtime, items, index) else {
        return false;
    };
    has_enough_requirements(host, runtime, items, &wanted_items, &wanted_fluids)
}

fn check_cell(host: &mut dyn ServerHost, level: LevelRef, runtime: &mut Runtime, index: usize) -> bool {
    let Some(pos) = runtime.world_of(index) else { return false };
    if !level.is_loaded(&*host, pos) {
        return false;
    }
    let Some(world) = level.block_state(&*host, pos) else { return false };
    let world_empty = host
        .block_state_string(world)
        .is_some_and(|name| matches!(name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"));
    let target_air = target_is_air(runtime, index);
    let correct = if target_air {
        world_empty
    } else {
        block_correct(host, level, runtime, index)
    };
    let can_place = if target_air || correct { false } else { can_place_index(host, level, runtime, index) };
    let next = task::classify(target_air, world_empty, correct, can_place);
    let changed = runtime.check_results.get(index).copied() != Some(next);
    runtime.update_counts(index, next);
    if next == task::CHECK_CORRECT && runtime.kind == Kind::Blueprint {
        let deferred = runtime
            .local_of(index)
            .and_then(|local| runtime.snapshot.palette_index(local))
            .and_then(|palette| runtime.snapshot.palette.get(palette as usize))
            .map(|block| block.deferred.clone())
            .unwrap_or_default();
        if deferred.is_empty() {
            runtime.deferred_pending.remove(&index);
        } else {
            let missing = deferred
                .iter()
                .any(|entry| place::missing_deferred_count(host, level, pos, entry) > 0);
            if missing {
                runtime.deferred_pending.insert(index);
            } else {
                runtime.deferred_pending.remove(&index);
            }
        }
    } else if next != task::CHECK_CORRECT {
        runtime.deferred_pending.remove(&index);
    }
    changed
}

fn cancel_place_task(runtime: &mut Runtime, task: HostPlaceTask) {
    runtime.release_place_reservation(&task);
    if task.task.reserved > 0 {
        runtime.queue_power_refund(task.task.reserved);
    }
}

fn remove_correct_tasks(runtime: &mut Runtime) {
    let mut refund = 0i64;
    let mut done_break = Vec::new();
    for (slot, task) in runtime.break_tasks.iter().enumerate() {
        let correct = runtime
            .index_of_world(task.pos)
            .and_then(|index| runtime.check_results.get(index))
            .is_some_and(|result| *result == task::CHECK_CORRECT);
        if correct {
            done_break.push(slot);
        }
    }
    for slot in done_break.into_iter().rev() {
        let task = runtime.break_tasks.remove(slot);
        refund = refund.saturating_add(task.reserved);
    }
    let mut done_place = Vec::new();
    for (slot, task) in runtime.place_tasks.iter().enumerate() {
        let correct = runtime
            .index_of_world(task.task.pos)
            .and_then(|index| runtime.check_results.get(index))
            .is_some_and(|result| *result == task::CHECK_CORRECT);
        if correct {
            done_place.push(slot);
        }
    }
    for slot in done_place.into_iter().rev() {
        let task = runtime.place_tasks.remove(slot);
        refund = refund.saturating_add(task.task.reserved);
        runtime.release_place_reservation(&task);
    }
    if refund > 0 {
        runtime.queue_power_refund(refund);
    }
}

fn add_break_tasks(host: &mut dyn ServerHost, level: LevelRef, runtime: &mut Runtime) {
    if !runtime.can_excavate {
        let mut refund = 0i64;
        for task in runtime.break_tasks.drain(..) {
            refund = refund.saturating_add(task.reserved);
        }
        if refund > 0 {
            runtime.queue_power_refund(refund);
        }
        return;
    }
    if runtime.to_break == 0 {
        return;
    }
    let Some(orders) = runtime.orders.as_ref() else { return };
    let active = runtime.active_break_indices();
    let (found, cursor) = task::pending_slice(
        &orders.break_order,
        runtime.break_cursor,
        &runtime.check_results,
        task::CHECK_TO_BREAK,
        &active,
    );
    runtime.break_cursor = cursor;
    let space = crate::config::get().builder_tasks.saturating_sub(runtime.break_tasks.len());
    for index in found.into_iter().take(space) {
        let Some(pos) = runtime.world_of(index) else { continue };
        if !level.is_loaded(&*host, pos) {
            continue;
        }
        if !place::can_excavate(&*host, level, pos) {
            continue;
        }
        runtime.break_tasks.push(BreakTask { pos, power: 0, reserved: 0 });
    }
}

fn add_place_tasks(host: &mut dyn ServerHost, level: LevelRef, runtime: &mut Runtime, items: &[Option<ItemStack>]) {
    if runtime.can_excavate && !runtime.break_tasks.is_empty() {
        return;
    }
    if runtime.to_place == 0 {
        return;
    }
    let active = runtime.active_place_indices();
    let Some(orders) = runtime.orders.as_ref() else { return };
    let (found, cursor) = task::pending_slice(
        &orders.place_order,
        runtime.place_cursor,
        &runtime.check_results,
        task::CHECK_TO_PLACE,
        &active,
    );
    runtime.place_cursor = cursor;
    let space = crate::config::get().builder_tasks.saturating_sub(runtime.place_tasks.len());
    let mut added = 0usize;
    let found_count = found.len();
    let mut skipped = String::new();
    for index in found {
        if added >= space {
            break;
        }
        if !has_enough_index(host, runtime, items, index) {
            skipped = format!("not_enough@{index}");
            continue;
        }
        if !is_ready_to_place(host, level, runtime, index) {
            skipped = format!("not_ready@{index}");
            continue;
        }
        if !can_place_index(host, level, runtime, index) {
            skipped = format!("cannot_place@{index}");
            continue;
        }
        let Some((req_items, req_fluids, template_item)) = place_requirements(host, runtime, items, index) else {
            skipped = format!("no_requirements@{index}");
            continue;
        };
        let pos = match runtime.world_of(index) {
            Some(pos) => pos,
            None => continue,
        };
        if !level.is_loaded(&*host, pos) {
            continue;
        }
        let task = HostPlaceTask {
            task: PlaceTask { pos, power: 0, reserved: 0 },
            items: req_items,
            fluids: req_fluids,
            charged: runtime.need_material,
            template_item,
        };
        runtime.reserve_place(&task);
        runtime.place_tasks.push(task);
        added += 1;
    }
    if found_count > 0 || !skipped.is_empty() {
        runtime.debug_skip = format!("found={found_count},added={added},{skipped}");
    }
}

fn decode_deferred_stack(host: &dyn Host, entry: &DeferredStack) -> Option<rules::Stack> {
    let tag = super::nbt_convert::decode(&entry.nbt)?;
    let resolver = rules::Resolver { host };
    resolver.item_from_nbt(&tag)
}

fn execute_break(
    host: &mut dyn ServerHost,
    level: LevelRef,
    runtime: &mut Runtime,
    items: &mut [Option<ItemStack>],
    task: BreakTask,
) -> bool {
    match place::excavate(host, level, task.pos) {
        Some(drops) => {
            for stack in drops {
                insert_drop(host, level, runtime.pos, items, stack);
            }
            runtime.broken = runtime.broken.saturating_add(1);
            runtime.energy_spent = runtime.energy_spent.saturating_add(task.reserved);
            true
        }
        _ => {
            runtime.queue_power_refund(task.reserved);
            false
        }
    }
}

fn refund_item_stacks(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: Pos,
    items: &mut [Option<ItemStack>],
    stacks: Vec<ItemStack>,
) {
    for stack in stacks {
        insert_drop(host, level, at, items, stack);
    }
}

/// Take the exact ItemStacks a placement needs from the resource slots. On the first shortfall
/// everything already taken goes back, so a failed precheck changes nothing.
fn take_place_items(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: Pos,
    items: &mut [Option<ItemStack>],
    wanted: &[rules::Stack],
) -> Option<Vec<ItemStack>> {
    let mut taken = Vec::new();
    for need in wanted {
        let mut left = need.count.max(0);
        for slot in items.iter_mut().skip(RESOURCE_START) {
            if left == 0 {
                break;
            }
            let Some(stack) = slot.as_ref() else { continue };
            if !same_stack(&*host, stack, need) {
                continue;
            }
            let take = left.min(stack.count() as i32).max(0);
            if take == 0 {
                continue;
            }
            let mut piece = stack.clone();
            let _ = piece.set_count(take as u32);
            taken.push(piece);
            *slot = stack.clone().shrink(take as u32).filter(|rest| rest.count() > 0);
            left -= take;
        }
        if left > 0 {
            refund_item_stacks(host, level, at, items, taken);
            return None;
        }
    }
    Some(taken)
}

fn air_at(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level
        .block_state(host, pos)
        .and_then(|state| host.block_state_string(state))
        .is_some_and(|name| matches!(name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"))
}

fn execute_place(
    host: &mut dyn ServerHost,
    level: LevelRef,
    runtime: &mut Runtime,
    items: &mut [Option<ItemStack>],
    task: HostPlaceTask,
) -> bool {
    let pos = task.task.pos;
    if runtime.kind == Kind::Template {
        // TemplateHandlerDefault: use the selector item on the spot, facing up. The item is
        // still needed even in creative/no-material mode, but then it is not consumed.
        let Some(selector) = task.items.first() else { return false };
        let taken = if task.charged {
            take_place_items(host, level, runtime.pos, items, std::slice::from_ref(selector))
        } else {
            None
        };
        if task.charged && taken.is_none() {
            return false;
        }
        let Some(stack) = taken
            .as_ref()
            .and_then(|stacks| stacks.first().cloned())
            .or_else(|| {
                items
                    .iter()
                    .skip(RESOURCE_START)
                    .flatten()
                    .find(|stack| same_stack(&*host, stack, selector))
                    .cloned()
            })
        else {
            if let Some(stacks) = taken {
                refund_item_stacks(host, level, runtime.pos, items, stacks);
            }
            return false;
        };
        let placed = template_use_selector(host, level, pos, stack);
        if !placed && let Some(stacks) = taken {
            refund_item_stacks(host, level, runtime.pos, items, stacks);
        }
        if placed {
            runtime.placed = runtime.placed.saturating_add(1);
        }
        return placed;
    }
    let Some(index) = runtime.index_of_world(pos) else { return false };
    let Some(local) = runtime.local_of(index) else { return false };
    let Some(palette_index) = runtime.snapshot.palette_index(local) else { return false };
    let Some(turned) = turned_block(host, runtime, palette_index) else { return false };
    let block = turned.block.clone();
    let fluids = turned.fluids.clone();
    let mut previous_tanks = None;
    let taken = if runtime.need_material {
        let Some(stacks) = take_place_items(host, level, runtime.pos, items, &task.items) else {
            return false;
        };
        if !fluids.is_empty() {
            previous_tanks = drain_fluids(host, runtime.pos, &fluids);
            if previous_tanks.is_none() {
                refund_item_stacks(host, level, runtime.pos, items, stacks);
                return false;
            }
        }
        Some(stacks)
    } else {
        None
    };
    if !place::place_transaction(host, level, pos, &block) {
        if let Some(stacks) = taken {
            refund_item_stacks(host, level, runtime.pos, items, stacks);
            if let Some(before) = previous_tanks {
                let _ = fluid_store::edit(host, runtime.pos, tank_spec(), |tanks| tanks.load(&before));
            }
        }
        return false;
    }
    if !block.deferred.is_empty() {
        runtime.deferred_pending.insert(index);
    }
    runtime.placed = runtime.placed.saturating_add(1);
    true
}

/// `TemplateHandlerDefault`: use the selector item on the destination cell, facing up. Horizon's
/// `level_use_item_on_block` resolves a click on air to the cell above it (air is not marked
/// replaceable for that path), so click a solid neighbour whose face points into `pos` instead;
/// the item still runs its whole placement path. A floating cell with no solid neighbour falls
/// back to placing the item's block directly.
fn template_use_selector(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    stack: ItemStack,
) -> bool {
    let directions = [
        (Direction::Up, [0, -1, 0]),
        (Direction::Down, [0, 1, 0]),
        (Direction::North, [0, 0, 1]),
        (Direction::South, [0, 0, -1]),
        (Direction::West, [1, 0, 0]),
        (Direction::East, [-1, 0, 0]),
    ];
    for (face, offset) in directions {
        let neighbour = [pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]];
        let Some(state) = level.block_state(&*host, neighbour) else { continue };
        if host.block_states().replaceable(state).unwrap_or(false) || air_at(&*host, level, neighbour) {
            continue;
        }
        let result = mod_api::backend_mut_of(&mut *host)
            .and_then(|backend| backend.level_use_item_on_block(level, neighbour, stack.clone(), face).ok());
        if result.is_some_and(|answer| {
            matches!(
                answer,
                InteractionResult::Success | InteractionResult::SuccessServer | InteractionResult::Consume
            )
        }) && !air_at(&*host, level, pos)
        {
            return true;
        }
    }
    let item_block = host.item_block(stack.item());
    let Some(block_key) = item_block else { return false };
    let Some(state) = host.block_state_default(block_key) else { return false };
    let Some(state_name) = host.block_state_string(state) else { return false };
    let block = schematic::SchematicBlock {
        kind: BlockKind::Default,
        state: state_name.clone(),
        is_flowing: false,
        required_offsets: Vec::new(),
        ignored_properties: Vec::new(),
        tile_nbt: None,
        deferred: Vec::new(),
        tile_rotation: 0,
        place_block: state_name,
        update_offsets: Vec::new(),
        replaceable: Vec::new(),
    };
    place::place_transaction(host, level, pos, &block)
}

/// Fill already placed containers from the blueprint's deferred contents: at most 64 cells
/// examined and 8 stacks inserted per tick (`BlueprintBuilder.processDeferredInventoryContents`).
fn process_deferred_inventory(
    host: &mut dyn ServerHost,
    level: LevelRef,
    runtime: &mut Runtime,
    items: &mut [Option<ItemStack>],
) -> bool {
    if runtime.deferred_pending.is_empty() {
        return true;
    }
    let pending: Vec<usize> = runtime.deferred_pending.iter().copied().collect();
    let count = pending.len().min(task::DEFERRED_SCAN_BUDGET);
    let start = runtime.deferred_cursor % pending.len();
    runtime.deferred_cursor = (start + count) % pending.len();
    let mut inserted_stacks = 0usize;
    let mut finished = Vec::new();
    for step in 0..count {
        let index = pending[(start + step) % pending.len()];
        if runtime.check_results.get(index).copied() != Some(task::CHECK_CORRECT) {
            continue;
        }
        let Some(local) = runtime.local_of(index) else { continue };
        let Some(palette_index) = runtime.snapshot.palette_index(local) else { continue };
        let Some(block) = runtime.snapshot.palette.get(palette_index as usize).cloned() else { continue };
        let rotated = block.rotated(runtime.turns);
        let Some(pos) = runtime.world_of(index) else { continue };
        let mut missing_any = false;
        for entry in &rotated.deferred {
            let missing = place::missing_deferred_count(host, level, pos, entry);
            if missing == 0 {
                continue;
            }
            if inserted_stacks >= task::DEFERRED_INSERT_BUDGET {
                missing_any = true;
                continue;
            }
            let Some(wanted) = decode_deferred_stack(&*host, entry) else {
                missing_any = true;
                continue;
            };
            let Some(item_key) = Identifier::parse(&wanted.item).ok().and_then(|id| host.item_key(&id)) else {
                missing_any = true;
                continue;
            };
            let max = host.max_stack_size(item_key).unwrap_or(64).max(1);
            let amount = missing.min(max);
            let (taken, to_insert) = if runtime.need_material {
                let Some(stacks) = take_place_items(
                    host,
                    level,
                    runtime.pos,
                    items,
                    std::slice::from_ref(&rules::Stack {
                        item: wanted.item.clone(),
                        count: amount as i32,
                        data: wanted.data.clone(),
                    }),
                ) else {
                    missing_any = true;
                    continue;
                };
                (Some(stacks), amount)
            } else {
                (None, amount)
            };
            let requested = to_insert.min(amount);
            let inserted = place::insert_deferred_count(host, level, pos, entry, requested);
            if inserted < requested
                && let Some(stacks) = taken
            {
                // The target inventory changed between the simulation and the write: never
                // delete the remainder. Put back the unused portion.
                let mut unused = requested - inserted;
                let mut refund = Vec::new();
                for mut stack in stacks {
                    if unused == 0 {
                        break;
                    }
                    let take = unused.min(stack.count());
                    unused -= take;
                    let mut kept = stack.clone();
                    let _ = kept.set_count(take);
                    refund.push(kept);
                    let _ = stack.set_count(stack.count() - take);
                }
                refund_item_stacks(host, level, runtime.pos, items, refund);
            }
            if inserted > 0 {
                inserted_stacks += 1;
                runtime.display_dirty = true;
            }
            if inserted < missing {
                missing_any = true;
            }
        }
        if !missing_any {
            finished.push(index);
        }
    }
    for index in finished {
        runtime.deferred_pending.remove(&index);
    }
    runtime.deferred_pending.is_empty()
}

static NEXT_ENTITY_UUID: AtomicU64 = AtomicU64::new(1);

fn entity_world_pos(runtime: &Runtime, entity: &SchematicEntity) -> [f64; 3] {
    [
        f64::from(runtime.low[0]) + entity.pos[0],
        f64::from(runtime.low[1]) + entity.pos[1],
        f64::from(runtime.low[2]) + entity.pos[2],
    ]
}

fn entity_in_box(runtime: &Runtime, position: [f64; 3]) -> bool {
    (0..3).all(|axis| {
        let low = f64::from(runtime.low[axis]);
        let high = low + f64::from(runtime.size[axis]);
        position[axis] >= low && position[axis] < high
    })
}

fn entity_requirements(host: &dyn Host, entity: &SchematicEntity) -> Option<Vec<rules::Stack>> {
    let tag = super::nbt_convert::decode(&entity.nbt)?;
    let matching = rules::matching_entity(&entity.kind, Some(&tag));
    if !matching.iter().any(|rule| rule.capture) {
        return None;
    }
    let resolver = rules::Resolver { host };
    let mut merged = Vec::new();
    for stack in super::snapshot::rules::required_entity_items(&matching, &tag, &resolver) {
        rules::merge_stack_public(&mut merged, stack);
    }
    Some(merged)
}

fn entity_uuid(index: usize, runtime: &Runtime) -> Nbt {
    let serial = NEXT_ENTITY_UUID.fetch_add(1, Ordering::Relaxed) ^ (index as u64).rotate_left(17);
    let mut words = [0u32; 4];
    for (slot, word) in words.iter_mut().enumerate() {
        let mut value = serial ^ (slot as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for byte in &runtime.hash[(slot * 8)..(slot * 8 + 8)] {
            value = (value ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
        }
        *word = (value ^ (value >> 32)) as u32;
    }
    // UUID version 4 / RFC 4122 variant bits.
    words[1] = (words[1] & 0xffff_0fff) | 0x0000_4000;
    words[2] = (words[2] & 0x3fff_ffff) | 0x8000_0000;
    Nbt::IntArray(words.iter().map(|word| *word as i32).collect())
}

fn spawn_entity(
    host: &mut dyn ServerHost,
    runtime: &Runtime,
    index: usize,
    entity: &SchematicEntity,
) -> Option<()> {
    let position = entity_world_pos(runtime, entity);
    let hanging = [
        runtime.low[0] + entity.hanging_pos[0],
        runtime.low[1] + entity.hanging_pos[1],
        runtime.low[2] + entity.hanging_pos[2],
    ];
    let mut tag = super::nbt_convert::decode(&entity.nbt)?;
    schematic::strip_entity(&mut tag);
    let Nbt::Compound(compound) = &mut tag else { return None };
    compound.insert(
        "Pos".into(),
        Nbt::List(vec![Nbt::Double(position[0]), Nbt::Double(position[1]), Nbt::Double(position[2])]),
    );
    compound.insert("UUID".into(), entity_uuid(index, runtime));
    let uses_block_pos = matches!(compound.get("block_pos"), Some(Nbt::IntArray(values)) if values.len() == 3);
    let is_hanging = ["TileX", "TileY", "TileZ", "Facing"]
        .iter()
        .all(|key| compound.contains_key(*key));
    if uses_block_pos {
        compound.insert("block_pos".into(), Nbt::IntArray(hanging.to_vec()));
        if compound.contains_key("Facing") {
            compound.insert("Facing".into(), Nbt::Byte(entity.hanging_facing as i8));
        }
        if compound.contains_key("facing") {
            let two_d = match entity.hanging_facing {
                3 => 0,
                4 => 1,
                2 => 2,
                5 => 3,
                other => other.rem_euclid(4),
            };
            compound.insert("facing".into(), Nbt::Byte(two_d as i8));
        }
    } else if is_hanging {
        compound.insert("TileX".into(), Nbt::Int(hanging[0]));
        compound.insert("TileY".into(), Nbt::Int(hanging[1]));
        compound.insert("TileZ".into(), Nbt::Int(hanging[2]));
        compound.insert("Facing".into(), Nbt::Byte(entity.hanging_facing as i8));
    } else {
        let (mut yaw, pitch) = match compound.get("Rotation") {
            Some(Nbt::List(list)) if list.len() >= 2 => {
                let yaw = match &list[0] {
                    Nbt::Float(value) => f64::from(*value),
                    Nbt::Double(value) => *value,
                    _ => 0.0,
                };
                let pitch = match &list[1] {
                    Nbt::Float(value) => f64::from(*value),
                    Nbt::Double(value) => *value,
                    _ => 0.0,
                };
                (yaw, pitch)
            }
            _ => (0.0, 0.0),
        };
        if runtime.turns % 4 != 0 {
            yaw += 90.0 * f64::from(runtime.turns % 4);
        }
        compound.insert(
            "Rotation".into(),
            Nbt::List(vec![Nbt::Float(yaw as f32), Nbt::Float(pitch as f32)]),
        );
    }
    let data = super::nbt_convert::nbt_to_compound(&tag)?;
    host.summon(&runtime.dimension, &entity.kind, position, data)?;
    Some(())
}

fn entity_is_present(host: &mut dyn ServerHost, level: LevelRef, runtime: &Runtime, entity: &SchematicEntity) -> bool {
    let expected = entity_world_pos(runtime, entity);
    let Some(entities) = level.all_entities(&*host) else { return false };
    for handle in entities {
        let Some((position, kind)) = mod_api::backend_of(&*host)
            .map(|backend| (backend.entity_position(handle), backend.entity_kind(handle)))
            .and_then(|(position, kind)| Some((position?, kind?)))
        else {
            continue;
        };
        if kind.id(&*host) != entity.kind {
            continue;
        }
        let distance = (0..3).map(|axis| (position[axis] - expected[axis]).powi(2)).sum::<f64>();
        if distance < 0.01 {
            return true;
        }
    }
    false
}

/// Spawn missing snapshot entities, kill capturable extras, and report whether every entity is
/// in place. Spawning and removal require a full battery (`entity_required_buffer_fraction = 1`).
fn execute_entities(
    host: &mut dyn ServerHost,
    level: LevelRef,
    runtime: &mut Runtime,
    items: &mut [Option<ItemStack>],
) -> bool {
    if runtime.entities.is_empty() {
        runtime.entities_present.clear();
        return true;
    }
    let existing = level.all_entities(&*host).unwrap_or_default();
    let mut seen: Vec<([f64; 3], String, EntityRef)> = Vec::new();
    for entity in existing {
        let Some((position, kind)) = mod_api::backend_of(&*host)
            .map(|backend| (backend.entity_position(entity), backend.entity_kind(entity)))
            .and_then(|(position, kind)| Some((position?, kind?)))
        else {
            continue;
        };
        if !entity_in_box(runtime, position) {
            continue;
        }
        let id = kind.id(&*host).to_string();
        if matches!(id.as_str(), "minecraft:player" | "minecraft:item" | "minecraft:experience_orb") {
            continue;
        }
        seen.push((position, id, entity));
    }
    let mut matched = vec![false; runtime.entities.len()];
    let mut extra = Vec::new();
    for (position, id, handle) in &seen {
        let mut found = None;
        for (index, entity) in runtime.entities.iter().enumerate() {
            if entity.kind != *id {
                continue;
            }
            let expected = entity_world_pos(runtime, entity);
            let distance = (0..3).map(|axis| (position[axis] - expected[axis]).powi(2)).sum::<f64>();
            if distance < 0.01 {
                found = Some(index);
                break;
            }
        }
        if let Some(index) = found {
            matched[index] = true;
        } else if rules::matching_entity(id, None).iter().any(|rule| rule.capture)
            && Identifier::parse(id).ok().and_then(|id| host.item_key(&id)).is_some()
        {
            extra.push(*handle);
        }
    }
    let battery_full = runtime.battery.stored() >= runtime.battery.capacity();
    if !extra.is_empty() && battery_full {
        for entity in extra {
            if let Some(backend) = mod_api::backend_mut_of(&mut *host) {
                let _ = backend.entity_discard(entity);
            }
        }
    }
    let missing: Vec<usize> = (0..runtime.entities.len())
        .filter(|index| !matched[*index] && !runtime.failed_entities.contains(index))
        .collect();
    if !missing.is_empty() && battery_full {
        for index in missing {
            let entity = runtime.entities[index].clone();
            let Some(needs) = entity_requirements(&*host, &entity) else {
                runtime.failed_entities.insert(index);
                continue;
            };
            let taken = if runtime.need_material && !needs.is_empty() {
                match take_place_items(host, level, runtime.pos, items, &needs) {
                    Some(stacks) => Some(stacks),
                    None => continue,
                }
            } else {
                None
            };
            if spawn_entity(host, runtime, index, &entity).is_none() {
                if let Some(stacks) = taken {
                    refund_item_stacks(host, level, runtime.pos, items, stacks);
                }
                runtime.failed_entities.insert(index);
                continue;
            }
            if !entity_is_present(host, level, runtime, &entity) {
                if let Some(stacks) = taken {
                    refund_item_stacks(host, level, runtime.pos, items, stacks);
                }
                runtime.failed_entities.insert(index);
                continue;
            }
            matched[index] = true;
            runtime.display_dirty = true;
        }
    }
    if matched != runtime.entities_present {
        runtime.entities_present = matched;
        runtime.display_dirty = true;
    }
    runtime.entities_present.iter().all(|present| *present) && runtime.failed_entities.is_empty()
}

fn refresh_display(
    host: &mut dyn ServerHost,
    level: LevelRef,
    runtime: &mut Runtime,
    force: bool,
) {
    if !runtime.display_dirty && !force {
        return;
    }
    runtime.display_dirty = false;
    runtime.display_items.clear();
    runtime.display_fluids.clear();
    match runtime.kind {
        Kind::Template => {
            // Templates display the selector item when one is present in the GUI data; the
            // actual resource requirement is shown by the resource slots.
        }
        Kind::Blueprint => {
            let mut counts: BTreeMap<(String, Option<Vec<u8>>), i32> = BTreeMap::new();
            let mut fluids: Vec<rules::FluidAmount> = Vec::new();
            let mut scanned = 0usize;
            let max_scan = if runtime.cells() <= 4096 { runtime.cells() } else { 8192 };
            for index in 0..runtime.cells() {
                if runtime.check_results.get(index).copied() == Some(task::CHECK_CORRECT) {
                    continue;
                }
                let Some(local) = runtime.local_of(index) else { continue };
                let Some(palette_index) = runtime.snapshot.palette_index(local) else { continue };
                if runtime.snapshot.palette.get(palette_index as usize).is_none_or(|block| block.kind == BlockKind::Air) {
                    continue;
                }
                if runtime.cells() > 4096 && scanned >= max_scan {
                    break;
                }
                scanned += 1;
                let Some(turned) = turned_block(host, runtime, palette_index) else { continue };
                for stack in &turned.all_items {
                    let key = (stack.item.clone(), stack.data.clone());
                    *counts.entry(key).or_insert(0) += stack.count.max(0);
                }
                for fluid in &turned.fluids {
                    if let Some(existing) = fluids.iter_mut().find(|known| known.fluid == fluid.fluid) {
                        existing.amount = existing.amount.saturating_add(fluid.amount);
                    } else {
                        fluids.push(fluid.clone());
                    }
                }
            }
            for index in runtime.deferred_pending.clone() {
                let Some(pos) = runtime.world_of(index) else { continue };
                let Some(local) = runtime.local_of(index) else { continue };
                let Some(palette_index) = runtime.snapshot.palette_index(local) else { continue };
                let Some(block) = runtime.snapshot.palette.get(palette_index as usize).cloned() else { continue };
                let rotated = block.rotated(runtime.turns);
                for entry in &rotated.deferred {
                    let missing = place::missing_deferred_count(host, level, pos, entry);
                    if missing == 0 {
                        continue;
                    }
                    let Some(stack) = decode_deferred_stack(&*host, entry) else { continue };
                    let key = (stack.item.clone(), stack.data.clone());
                    *counts.entry(key).or_insert(0) += missing as i32;
                }
            }
            for (index, entity) in runtime.entities.clone().iter().enumerate() {
                if runtime.entities_present.get(index).copied().unwrap_or(false)
                    || runtime.failed_entities.contains(&index)
                {
                    continue;
                }
                if let Some(needs) = entity_requirements(&*host, entity) {
                    for stack in needs {
                        let key = (stack.item.clone(), stack.data.clone());
                        *counts.entry(key).or_insert(0) += stack.count.max(0);
                    }
                }
            }
            for ((item, data), count) in counts {
                if count > 0 {
                    runtime.display_items.push(rules::Stack { item, count, data });
                }
            }
            runtime.display_fluids = fluids;
        }
    }
}

fn client_break_tag(host: &dyn ServerHost, level: LevelRef, runtime: &Runtime) -> Tag {
    let mut entries = Vec::new();
    for task in runtime.break_tasks.iter().take(crate::config::get().builder_tasks) {
        let target = level
            .block_state(host, task.pos)
            .and_then(|world| host.block_states().destroy_speed(world))
            .map_or(0, |hardness| {
                task::break_target(hardness, 1.0, crate::config::get().builder_break)
            });
        let mut item = Compound::new();
        put_position(&mut item, "p", task.pos);
        put_long(&mut item, "w", task.power);
        put_long(&mut item, "t", target);
        entries.push(Tag::Compound(item));
    }
    Tag::List(entries)
}

fn client_place_tag(runtime: &Runtime) -> Tag {
    let mut entries = Vec::new();
    for task in runtime.place_tasks.iter().take(crate::config::get().builder_tasks) {
        let mut item = Compound::new();
        put_position(&mut item, "p", task.task.pos);
        put_long(&mut item, "w", task.task.power);
        put_long(&mut item, "t", task::place_target(runtime.pos, task.task.pos));
        let stacks: Vec<Tag> = task
            .items
            .iter()
            .map(|stack| {
                let mut entry = Compound::new();
                put_text(&mut entry, "id", &stack.item);
                put_int(&mut entry, "c", stack.count.max(1));
                Tag::Compound(entry)
            })
            .collect();
        item.insert("items".into(), Tag::List(stacks));
        entries.push(Tag::Compound(item));
    }
    Tag::List(entries)
}

fn mix_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash = (*hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
    }
    *hash = (*hash ^ 0xff).wrapping_mul(0x100_0000_01b3);
}

fn mix_i64(hash: &mut u64, value: i64) {
    *hash = (*hash ^ value as u64).wrapping_mul(0x100_0000_01b3);
}

fn client_structure_hash(runtime: &Runtime) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for value in runtime.low.into_iter().chain(runtime.high).chain(runtime.base) {
        mix_i64(&mut hash, i64::from(value));
    }
    mix_i64(&mut hash, i64::from(runtime.turns));
    mix_i64(&mut hash, i64::from(runtime.status));
    mix_i64(&mut hash, i64::from(runtime.paused));
    mix_i64(&mut hash, i64::from(runtime.done));
    mix_bytes(&mut hash, &runtime.hash);
    for pos in &runtime.path {
        for value in *pos {
            mix_i64(&mut hash, i64::from(value));
        }
    }
    hash
}

fn client_progress_hash(runtime: &Runtime) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    mix_bytes(&mut hash, &runtime.pending_mask);
    for task in &runtime.break_tasks {
        for value in task.pos {
            mix_i64(&mut hash, i64::from(value));
        }
        hash = (hash ^ task.power as u64).wrapping_mul(0x100_0000_01b3);
    }
    for task in &runtime.place_tasks {
        for value in task.task.pos {
            mix_i64(&mut hash, i64::from(value));
        }
        for stack in &task.items {
            mix_bytes(&mut hash, stack.item.as_bytes());
            mix_i64(&mut hash, i64::from(stack.count));
        }
        if let Some(item) = &task.template_item {
            mix_bytes(&mut hash, item.as_bytes());
        }
        hash = (hash ^ task.task.power as u64).wrapping_mul(0x100_0000_01b3);
    }
    hash
}

fn maybe_sync_client(host: &mut dyn ServerHost, at: Pos, runtime: &mut Runtime, nbt: &mut Compound) {
    let structure = client_structure_hash(runtime);
    let structure_changed = runtime.last_structure_hash != structure;
    let due = runtime.last_sync_tick < 0 || runtime.ticks - runtime.last_sync_tick >= 10;
    if !structure_changed && !due {
        return;
    }
    let progress = client_progress_hash(runtime);
    if !structure_changed && progress == runtime.last_pending_hash {
        runtime.last_structure_hash = structure;
        return;
    }
    {
        nbt.insert(PENDING_MASK.into(), Tag::ByteArray(runtime.pending_mask.clone()));
        let level = host.level(&runtime.dimension);
        let breaks = level
            .map(|level| client_break_tag(&*host, level, runtime))
            .unwrap_or(Tag::List(Vec::new()));
        nbt.insert("ClientBreak".into(), breaks);
        nbt.insert("ClientPlace".into(), client_place_tag(runtime));
        if runtime.path.is_empty() {
            nbt.remove(&PATH.into());
        } else {
            put_positions(nbt, PATH, &runtime.path);
        }
        // The structural fields are already in nbt by the caller.
        host.block_entity_sync(at);
        runtime.last_pending_hash = progress;
        runtime.last_structure_hash = structure;
        runtime.last_sync_tick = runtime.ticks;
    }
}

fn write_builder_state(nbt: &mut Compound, runtime: &Runtime) {
    let mut state = Compound::new();
    if runtime.pending_power_refund > 0 {
        put_long(&mut state, PENDING_POWER_REFUND, runtime.pending_power_refund);
    }
    let mut breaks = Vec::new();
    for task in &runtime.break_tasks {
        let mut item = Compound::new();
        put_position(&mut item, "pos", task.pos);
        put_long(&mut item, "power", task.power);
        put_long(&mut item, "reservedPower", task.reserved);
        breaks.push(Tag::Compound(item));
    }
    state.insert(BREAK_TASKS.into(), Tag::List(breaks));
    let mut places = Vec::new();
    for task in &runtime.place_tasks {
        let mut item = Compound::new();
        put_position(&mut item, "pos", task.task.pos);
        put_long(&mut item, "power", task.task.power);
        put_long(&mut item, "reservedPower", task.task.reserved);
        places.push(Tag::Compound(item));
    }
    state.insert(PLACE_TASKS.into(), Tag::List(places));
    if runtime.done {
        store_pending_refund(nbt, runtime.pending_power_refund);
        put_int(nbt, "CompletedCells", runtime.correct as i32);
    } else {
        nbt.insert(BUILDER_STATE.into(), Tag::Compound(state));
    }
    put_int(nbt, BASE_INDEX, runtime.base_index as i32);
    put_positions(nbt, BASE_POSES, &runtime.base_poses);
    put_position(nbt, BASE, runtime.base);
    put_position(nbt, LOW, runtime.low);
    put_position(nbt, HIGH, runtime.high);
    put_int(nbt, TURNS, i32::from(runtime.turns));
    put_battery(nbt, &runtime.battery);
    put_long(nbt, "EnergyReceived", runtime.energy_received);
    put_long(nbt, "EnergySpent", runtime.energy_spent);
    put_flag(nbt, NEED_MATERIAL, runtime.need_material);
    put_flag(nbt, CAN_ROTATE, runtime.can_rotate);
    put_flag(nbt, CAN_EXCAVATE, runtime.can_excavate);
    put_flag(nbt, DONE, runtime.done);
    put_flag(nbt, PAUSED, runtime.paused);
    put_int(nbt, STATUS, runtime.status);
    put_long(nbt, PLACED_COUNT, runtime.placed);
    put_long(nbt, BROKEN_COUNT, runtime.broken);
    put_long(nbt, SKIPPED_COUNT, runtime.skipped);
    put_long(nbt, STUCK_COUNT, runtime.stuck);
    put_int(nbt, PATH_PROGRESS, runtime.base_index as i32);
    put_text(
        nbt,
        SNAPSHOT_TYPE,
        if runtime.done { "none" } else { snapshot_type_name(Some(runtime.kind)) },
    );
    if !runtime.done {
        put_hash(nbt, runtime.hash);
    }
    put_text(nbt, "OwnerName", "");
}

fn reset_for_base(runtime: &mut Runtime) {
    let mut refund = 0i64;
    for task in runtime.break_tasks.drain(..) {
        refund = refund.saturating_add(task.reserved);
    }
    let draining: Vec<HostPlaceTask> = runtime.place_tasks.drain(..).collect();
    for task in draining {
        refund = refund.saturating_add(task.task.reserved);
        runtime.release_place_reservation(&task);
    }
    if refund > 0 {
        runtime.queue_power_refund(refund);
    }
    runtime.positions = None;
    runtime.positions_cursor = 0;
    runtime.orders = None;
    runtime.orders_ready = false;
    runtime.order_stage = 0;
    runtime.order_state = task::OrderState::default();
    let cells = runtime.cells();
    runtime.check_results = vec![task::CHECK_UNKNOWN; cells];
    runtime.pending_mask = task::pending_mask(cells);
    runtime.unknown = cells;
    runtime.correct = 0;
    runtime.to_break = 0;
    runtime.to_place = 0;
    runtime.break_cursor = 0;
    runtime.place_cursor = 0;
    runtime.check_cursor = 0;
    runtime.recheck.clear();
    runtime.recheck_set.clear();
    runtime.world_changes.clear();
    runtime.deferred_pending.clear();
    runtime.reserved_items.clear();
    runtime.reserved_fluids.clear();
    runtime.deferred_cursor = 0;
    runtime.failed_entities.clear();
    runtime.display_dirty = true;
    runtime.done = false;
    runtime.last_sync_tick = -100;
}

fn configure_base(host: &mut dyn ServerHost, runtime: &mut Runtime, builder_pos: Pos, facing: u8) {
    let base0 = runtime
        .base_poses
        .get(runtime.base_index)
        .copied()
        .unwrap_or(builder_pos);
    let turns = if runtime.can_rotate { runtime.snapshot.turns_for(facing) } else { 0 };
    if turns != runtime.turns {
        runtime.turned.fill(None);
        runtime.turns = turns;
    }
    runtime.size = runtime.snapshot.turned_size(runtime.turns);
    runtime.entities = runtime
        .snapshot
        .entities
        .iter()
        .map(|entity| entity.rotated(runtime.snapshot.size, runtime.turns))
        .collect();
    runtime.entities_present = vec![false; runtime.entities.len()];
    let offset0 = runtime.snapshot.offset_pos(base0, runtime.turns);
    let direction = STEPS[(facing as usize ^ 1) % 6];
    runtime.low = task::shift_off_builder(offset0, runtime.size, builder_pos, direction);
    let shift = [
        runtime.low[0] - offset0[0],
        runtime.low[1] - offset0[1],
        runtime.low[2] - offset0[2],
    ];
    runtime.base = [base0[0] + shift[0], base0[1] + shift[1], base0[2] + shift[2]];
    runtime.high = [
        runtime.low[0] + runtime.size[0] - 1,
        runtime.low[1] + runtime.size[1] - 1,
        runtime.low[2] + runtime.size[2] - 1,
    ];
    let _ = host;
    reset_for_base(runtime);
}

fn next_base_index(runtime: &Runtime) -> Option<usize> {
    if runtime.base_poses.len() <= 1 {
        return None;
    }
    let boxes: Vec<(Pos, Pos)> = runtime
        .base_poses
        .iter()
        .map(|base| {
            let low = runtime.snapshot.offset_pos(*base, runtime.turns);
            let size = runtime.size;
            (low, [low[0] + size[0] - 1, low[1] + size[1] - 1, low[2] + size[2] - 1])
        })
        .collect();
    task::next_disjoint_base(&boxes, runtime.base_index)
}

fn finish_snapshot(
    host: &mut dyn ServerHost,
    level: LevelRef,
    runtime: &Runtime,
    items: &mut Vec<Option<ItemStack>>,
    nbt: &mut Compound,
) {
    if let Some(Some(stack)) = items.get(SNAPSHOT_SLOT).cloned() {
        *items.get_mut(SNAPSHOT_SLOT).unwrap() = None;
        if let Some(rest) = insert_stack_into_slots(&*host, items, stack) {
            let center = [
                f64::from(runtime.pos[0]) + 0.5,
                f64::from(runtime.pos[1]) + 1.5,
                f64::from(runtime.pos[2]) + 0.5,
            ];
            let _ = level.spawn_item(host, center[0], center[1], center[2], rest, 10);
        }
    }
    if runtime.base_poses.len() > 1 {
        let owner = runtime
            .snapshot
            .key
            .header
            .as_ref()
            .map(|header| header.owner)
            .unwrap_or(0);
        award_path_builder(host, owner);
    }
    let _ = host.set_block_property(runtime.pos, "snapshot_type", "none");
    put_text(nbt, SNAPSHOT_TYPE, "none");
    put_flag(nbt, DONE, true);
}

fn clear_preview(nbt: &mut Compound) {
    for key in [SNAP_KEY, PENDING_MASK] {
        nbt.insert(key.into(), Tag::ByteArray(Vec::new()));
    }
    for key in ["ClientBreak", "ClientPlace"] {
        nbt.insert(key.into(), Tag::List(Vec::new()));
    }
}

fn award_path_builder(host: &mut dyn ServerHost, owner: u128) {
    struct Always;
    impl CriterionTest for Always {
        fn test(&self, _: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
            Ok(true)
        }
    }
    let Some(player) = host.player(owner) else { return };
    if let Ok(trigger) = Identifier::parse("buildcraftbuilders:paving_the_way") {
        let _ = player.trigger_criterion(host, &trigger, Arc::new(Always));
    }
}

/// The builder's tick. Returns whether the block entity payload changed.
fn tick_builder(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: Pos,
    facing: u8,
    nbt: &mut Compound,
    items: &mut Vec<Option<ItemStack>>,
    menu_open: bool,
) -> (bool, Option<Vec<i32>>) {
    let dimension = host.dimension().to_owned();
    let key = (dimension.clone(), at);
    let item_key = items.get(SNAPSHOT_SLOT).and_then(Option::as_ref).and_then(|stack| items::key_of(&*host, stack));
    let inserted_creative = creative_opener_for(&*host, &dimension, at);
    let new_hash = item_key.as_ref().map(|(_, key)| key.hash);
    let mut changed = false;
    let mut runtime = RUNTIMES.lock().ok().and_then(|mut map| {
        let runtime = map.remove(&key);
        RUNTIMES_ANY.store(!map.is_empty(), Ordering::Relaxed);
        runtime
    });
    if runtime.as_ref().is_some_and(|runtime| Some(runtime.hash) != new_hash) {
        if let Some(old) = runtime.take() {
            let mut state = old;
            let mut refund = state.pending_power_refund;
            for task in state.break_tasks.drain(..) {
                refund = refund.saturating_add(task.reserved);
            }
            let draining: Vec<HostPlaceTask> = state.place_tasks.drain(..).collect();
            for task in draining {
                refund = refund.saturating_add(task.task.reserved);
                state.release_place_reservation(&task);
            }
            let leftover = refund_to_battery(nbt, refund);
            store_pending_refund(nbt, leftover);
            changed = true;
        }
    }
    if item_key.is_none() {
        let was_active = snapshot_type_of(nbt).is_some();
        let had_runtime = runtime.is_some();
        if let Some(mut old) = runtime.take() {
            let mut refund = old.pending_power_refund;
            for task in old.break_tasks.drain(..) {
                refund = refund.saturating_add(task.reserved);
            }
            for task in old.place_tasks.drain(..) {
                refund = refund.saturating_add(task.task.reserved);
            }
            let leftover = refund_to_battery(nbt, refund);
            store_pending_refund(nbt, leftover);
            changed = true;
        } else {
            let pending = saved_power_refund(nbt);
            if pending > 0 {
                let leftover = refund_to_battery(nbt, pending);
                store_pending_refund(nbt, leftover);
                if leftover < pending {
                    changed = true;
                }
            }
        }
        if snapshot_type_of(nbt).is_some() {
            put_text(nbt, SNAPSHOT_TYPE, "none");
            clear_preview(nbt);
            changed = true;
        }
        if had_runtime || was_active {
            if host.set_block_property(at, "snapshot_type", "none") {
                changed = true;
            }
        }
        if was_active {
            put_flag(nbt, PAUSED, false);
            put_flag(nbt, DONE, false);
            put_int(nbt, STATUS, -1);
            host.block_entity_sync(at);
        }
        let menu = menu_open.then(|| crate::builders::builder_gui::menu_data(host, at, nbt, items, None));
        return (changed, menu);
    }
    if let Some(active) = runtime.as_mut() {
        // The MJ capability writes straight into the block entity's saved compound
        // (`MjBatteryReceiver`), so the entity is the single truth for what was delivered.
        active.battery = read_battery(nbt);
        active.energy_received = long(nbt, "EnergyReceived").max(0);
    }
    let (kind, key_item) = item_key.expect("checked above");
    let header = key_item.header.clone().unwrap_or_default();
    let key_changed = snap_hash(nbt) != Some(key_item.hash);
    if runtime.is_none() {
        // The item's header is the source of the three switches until the player toggles them
        // in the GUI. A pipe/hopper insertion has no creative player and therefore costs items.
        if key_changed || !nbt.contains_key(&NEED_MATERIAL.into()) {
            put_flag(nbt, NEED_MATERIAL, !(header.allow_creative && inserted_creative));
            put_flag(nbt, CAN_ROTATE, header.can_rotate);
            put_flag(nbt, CAN_EXCAVATE, header.can_excavate);
        }
        let Some(init) = init_runtime(host, at, nbt, &key_item, kind, facing) else {
            put_text(nbt, SNAPSHOT_TYPE, snapshot_type_name(Some(kind)));
            put_hash(nbt, key_item.hash);
            put_int(nbt, STATUS, -1);
            let menu = menu_open.then(|| crate::builders::builder_gui::menu_data(host, at, nbt, items, None));
            return (true, menu);
        };
        let _ = host.set_block_property(at, "snapshot_type", snapshot_type_name(Some(kind)));
        nbt.remove(&BUILDER_STATE.into());
        runtime = Some(init);
        changed = true;
    }
    let mut rt_owned = runtime.take().expect("runtime exists");
    let (changed, menu) = {
    let runtime = &mut rt_owned;
    // Block changes are collected by `world_tick` and applied here, where the runtime's
    // battery and task reservations are written back to the block entity at the end of the
    // tick. Refunds for cancelled tasks therefore survive the next tick's NBT read.
    for pos in std::mem::take(&mut runtime.world_changes) {
        if let Some(index) = runtime.index_of_world(pos) {
            runtime.update_counts(index, task::CHECK_UNKNOWN);
            runtime.cancel_tasks_at_world(pos);
            runtime.deferred_pending.remove(&index);
            if runtime.recheck_set.insert(index) {
                runtime.recheck.push(index);
            }
        }
    }
    let now_need_material = flag(nbt, NEED_MATERIAL, runtime.need_material);
    let now_can_rotate = flag(nbt, CAN_ROTATE, runtime.can_rotate);
    let now_can_excavate = flag(nbt, CAN_EXCAVATE, runtime.can_excavate);
    if runtime.need_material != now_need_material || runtime.can_excavate != now_can_excavate {
        runtime.need_material = now_need_material;
        runtime.can_excavate = now_can_excavate;
        reset_for_base(runtime);
    }
    if runtime.can_rotate != now_can_rotate {
        runtime.can_rotate = now_can_rotate;
        configure_base(host, runtime, at, facing);
    }
    let state = level.block_state(&*host, at);
    let installed = flag(nbt, REDSTONE_MODULE, false)
        || state
            .and_then(|state| host.block_state_string(state))
            .is_some_and(|name| rules::split_state(&name).1.get("redstone_module").is_some_and(|value| value == "true"));
    let powered = !installed || level.has_neighbor_signal(&*host, at);
    runtime.paused = !powered;
    runtime.status = if runtime.done {
        3
    } else if runtime.paused {
        2
    } else if runtime.battery.stored() <= 0 {
        1
    } else {
        0
    };
    if !powered {
        put_flag(nbt, PAUSED, true);
    } else {
        put_flag(nbt, PAUSED, false);
        runtime.ticks = runtime.ticks.saturating_add(1);
        if runtime.battery.stored() > crate::config::get().builder_capacity * 2 {
            let _ = runtime.battery.tick_loss();
        }
        if runtime.battery.stored() > 0 && !runtime.done {
            // Orders are built a bounded slice per tick; for a 3x3x3 snapshot all three are
            // ready in this first working tick.
            ensure_orders(runtime, at);
            if runtime.orders_ready {
                runtime.flush_power_refund();
                if !runtime.recheck.is_empty() {
                    let take = runtime.recheck.len().min(crate::config::get().builder_initial);
                    let batch: Vec<usize> = runtime.recheck.drain(..take).collect();
                    for index in &batch {
                        runtime.recheck_set.remove(index);
                    }
                    for index in batch {
                        let _ = check_cell(host, level, runtime, index);
                    }
                }
                let checks = if runtime.unknown > 0 {
                    crate::config::get().builder_initial
                } else {
                    crate::config::get().builder_checks
                };
                let order_len = runtime.orders.as_ref().map(|orders| orders.check_order.len()).unwrap_or(0);
                if order_len > 0 {
                    for _ in 0..checks {
                        let index = runtime.orders.as_ref().expect("checked above").check_order
                            [runtime.check_cursor % order_len];
                        let _ = check_cell(host, level, runtime, index);
                        runtime.check_cursor = (runtime.check_cursor + 1) % order_len;
                    }
                }
                remove_correct_tasks(runtime);
                add_break_tasks(host, level, runtime);
                add_place_tasks(host, level, runtime, items);
                let max = task::max_work_power(runtime.battery.stored(), crate::config::get().builder_capacity);
                if !runtime.break_tasks.is_empty() {
                    let share = max / runtime.break_tasks.len() as i64;
                    let mut done_breaks = Vec::new();
                    for index in 0..runtime.break_tasks.len() {
                        let task = runtime.break_tasks[index];
                        if !level.is_loaded(&*host, task.pos) {
                            continue;
                        }
                        let target = {
                            let Some(world) = level.block_state(&*host, task.pos) else { continue };
                            let hardness = host.block_states().destroy_speed(world).unwrap_or(0.0);
                            task::break_target(hardness, 1.0, crate::config::get().builder_break)
                        };
                        if runtime.break_tasks[index].advance(target, share, |wanted| runtime.battery.extract_between(0, wanted)) {
                            done_breaks.push(index);
                        }
                    }
                    for index in done_breaks.into_iter().rev() {
                        let task = runtime.break_tasks.remove(index);
                        if execute_break(host, level, runtime, items, task) {
                            if let Some(i) = runtime.index_of_world(task.pos) {
                                let _ = check_cell(host, level, runtime, i);
                            }
                        } else if let Some(i) = runtime.index_of_world(task.pos) {
                            let _ = check_cell(host, level, runtime, i);
                        }
                    }
                }
                if !runtime.place_tasks.is_empty() {
                    let share = max / runtime.place_tasks.len() as i64;
                    let mut done_places = Vec::new();
                    for index in 0..runtime.place_tasks.len() {
                        let task = runtime.place_tasks[index].task;
                        if !level.is_loaded(&*host, task.pos) {
                            continue;
                        }
                        let target = task::place_target(at, task.pos);
                        if runtime.place_tasks[index].task.advance(target, share, |wanted| runtime.battery.extract_between(0, wanted)) {
                            done_places.push(index);
                        }
                    }
                    for index in done_places.into_iter().rev() {
                        let task = runtime.place_tasks.remove(index);
                        let task_pos = task.task.pos;
                        let placed = execute_place(host, level, runtime, items, task.clone());
                        if placed {
                            runtime.energy_spent = runtime.energy_spent.saturating_add(task.task.reserved);
                            runtime.release_place_reservation(&task);
                            if let Some(i) = runtime.index_of_world(task_pos) {
                                let _ = check_cell(host, level, runtime, i);
                            }
                        } else {
                            cancel_place_task(runtime, task);
                            if let Some(i) = runtime.index_of_world(task_pos) {
                                let _ = check_cell(host, level, runtime, i);
                            }
                        }
                    }
                }
                let inventories_done = process_deferred_inventory(host, level, runtime, items);
                let entities_done = if matches!(runtime.kind, Kind::Blueprint) {
                    execute_entities(host, level, runtime, items)
                } else {
                    true
                };
                if runtime.unknown == 0 && runtime.correct == runtime.cells()
                    && runtime.break_tasks.is_empty()
                    && runtime.place_tasks.is_empty()
                    && inventories_done
                    && entities_done
                {
                    if let Some(next) = next_base_index(runtime) {
                        runtime.base_index = next;
                        configure_base(host, runtime, at, facing);
                        changed = true;
                    } else {
                        runtime.done = true;
                        runtime.status = 3;
                        finish_snapshot(host, level, runtime, items, nbt);
                        changed = true;
                    }
                }
            }
        }
    }
    write_builder_state(nbt, runtime);
    if runtime.done {
        clear_preview(nbt);
        host.block_entity_sync(at);
    } else {
        maybe_sync_client(host, at, runtime, nbt);
    }
    if menu_open {
        refresh_display(host, level, runtime, false);
    }
    let menu = if menu_open {
        let view = menu_view(runtime);
        Some(crate::builders::builder_gui::menu_data(host, at, nbt, items, Some(&view)))
    } else {
        None
    };
    (changed, menu)
    };
    if !rt_owned.done && let Ok(mut map) = RUNTIMES.lock() {
        map.insert(key, rt_owned);
        RUNTIMES_ANY.store(true, Ordering::Relaxed);
    }
    (changed, menu)
}

pub fn level_loaded(dimension: &str) {
    if let Ok(mut runtimes) = RUNTIMES.lock() {
        runtimes.retain(|(dim, _), _| dim != dimension);
        RUNTIMES_ANY.store(!runtimes.is_empty(), Ordering::Relaxed);
    }
    if let Ok(mut openers) = OPENERS.lock() {
        openers.retain(|(dim, _), _| dim != dimension);
        OPENERS_ANY.store(!openers.is_empty(), Ordering::Relaxed);
    }
}

pub fn container_opened(dimension: &str, pos: Pos, player: u128, menu: &str) {
    if menu != MENU {
        return;
    }
    if let Ok(mut openers) = OPENERS.lock() {
        let players = openers.entry((dimension.to_owned(), pos)).or_default();
        if !players.contains(&player) {
            players.push(player);
        }
        OPENERS_ANY.store(!openers.is_empty(), Ordering::Relaxed);
    }
}

pub fn container_closed(dimension: &str, pos: Pos, player: u128, menu: &str) {
    if menu != MENU {
        return;
    }
    if let Ok(mut openers) = OPENERS.lock() {
        if let Some(players) = openers.get_mut(&(dimension.to_owned(), pos)) {
            players.retain(|known| *known != player);
            if players.is_empty() {
                openers.remove(&(dimension.to_owned(), pos));
            }
        }
        OPENERS_ANY.store(!openers.is_empty(), Ordering::Relaxed);
    }
}

fn menu_view(runtime: &Runtime) -> crate::builders::builder_gui::MenuView {
    let owner = runtime
        .snapshot
        .key
        .header
        .as_ref()
        .map(|header| header.owner_name.clone())
        .unwrap_or_default();
    crate::builders::builder_gui::MenuView {
        need_material: runtime.need_material,
        can_rotate: runtime.can_rotate,
        can_excavate: runtime.can_excavate,
        paused: runtime.paused,
        done: runtime.done,
        status: runtime.status,
        battery_mj: (runtime.battery.stored() / 1_000_000) as i32,
        base_index: runtime.base_index as i32,
        base_count: runtime.base_poses.len() as i32,
        placed: runtime.placed as i32,
        broken: runtime.broken as i32,
        skipped: runtime.skipped as i32,
        stuck: runtime.stuck as i32,
        owner,
        display_items: runtime.display_items.clone(),
        display_fluids: runtime.display_fluids.clone(),
    }
}

pub struct BuilderBlock;

/// `TileBC_Neptune.addDrops` → `TankManager.addDrops` → `ItemFragileFluidContainer`: every
/// millibucket a builder holds comes out as fragile fluid shards (500 mB each, the last one
/// carrying the remainder). The pre-remove hook writes the same `custom_data.fluid` shape the
/// tank block uses so the shard item reads both identically.
fn builder_fluid_shards(fluid: &str, amount: u32) -> Vec<ItemStack> {
    let Some(item) = crate::core::items::FRAGILE_KEY.get().copied() else { return Vec::new() };
    let mut out = Vec::new();
    for part in crate::fluid::drops::shard_amounts(u64::from(amount)) {
        let mut saved = Compound::new();
        saved.insert("id".into(), Tag::String(fluid.into()));
        saved.insert("amount".into(), Tag::Int(i32::try_from(part).unwrap_or(i32::MAX)));
        let mut data = Compound::new();
        data.insert("fluid".into(), Tag::Compound(saved));
        let mut components = Compound::new();
        components.insert("minecraft:custom_data".into(), Tag::Compound(data));
        let mut stack = ItemStack::of(item);
        if stack.set_components(components).is_ok() {
            out.push(stack);
        }
    }
    out
}

fn consume_one_held(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    hand: Hand,
) {
    if player.is_creative(&*host) == Some(true) {
        return;
    }
    let Some(slot) = crate::core::hand_slot(&*host, &player, hand) else { return };
    let Some(slots) = player.inventory_slots(&*host) else { return };
    let Some((_, stack)) = slots.iter().find(|(index, _)| *index == slot) else { return };
    let rest = stack.clone().shrink(1).filter(|rest| rest.count() > 0);
    let _ = player.set_inventory_slot(host, slot, rest);
}

fn return_module_item(
    host: &mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
    at: Pos,
) {
    let Some(key) = Identifier::parse(crate::core::items::REDSTONE_CONTROL_MODULE)
        .ok()
        .and_then(|id| host.item_key(&id))
    else {
        return;
    };
    let stack = ItemStack::of(key);
    if player.give_stack(&mut *host, stack.clone()).is_err() {
        let _ = level.spawn_item(
            host,
            f64::from(at[0]) + 0.5,
            f64::from(at[1]) + 0.5,
            f64::from(at[2]) + 0.5,
            stack,
            10,
        );
    }
}

/// `RedstoneModuleInteractions.onRightClickBlock`: install the control module with its item,
/// remove it with a wrench. Both sides claim the click so no menu opens and no second item use
/// follows.
pub fn redstone_module_click(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    let Some(stack) = click.stack else { return Flow::Continue };
    let dimension = click.dimension.key().id().to_owned();
    let module_id = crate::core::items::REDSTONE_CONTROL_MODULE;
    match host {
        HostSide::Client(client) => {
            let Some(level) = client.level(&dimension) else { return Flow::Continue };
            let Some(state) = level.block_state(&*client, click.pos) else { return Flow::Continue };
            let Some(name) = client.block_state_string(state) else { return Flow::Continue };
            if !name.starts_with(BLOCK) {
                return Flow::Continue;
            }
            let module = stack.item().id(&*client) == module_id;
            let wrench = crate::core::wrench::is_wrench(&*client, stack);
            let installed = name.contains("redstone_module=true");
            if !((module && !installed) || (wrench && installed)) {
                return Flow::Continue;
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
        HostSide::Server(server) => {
            let Some(level) = server.level(&dimension) else { return Flow::Continue };
            let Some(state) = level.block_state(&*server, click.pos) else { return Flow::Continue };
            let Some(name) = server.block_state_string(state) else { return Flow::Continue };
            if !name.starts_with(BLOCK) {
                return Flow::Continue;
            }
            let module = stack.item().id(&*server) == module_id;
            let wrench = crate::core::wrench::is_wrench(&*server, stack);
            let Some(entity) = server.block_entity(level, click.pos) else { return Flow::Continue };
            let mut nbt = entity.data(&*server).unwrap_or_default();
            let installed = flag(&nbt, REDSTONE_MODULE, false) || name.contains("redstone_module=true");
            if module && !installed {
                put_flag(&mut nbt, REDSTONE_MODULE, true);
                if entity.replace_data(&mut *server, nbt).is_err() {
                    return Flow::Continue;
                }
                let _ = server.set_block_property(click.pos, "redstone_module", "true");
                if let Some(player) = server.player(click.player) {
                    consume_one_held(&mut *server, player, click.hand);
                }
            } else if wrench && installed {
                put_flag(&mut nbt, REDSTONE_MODULE, false);
                if entity.replace_data(&mut *server, nbt).is_err() {
                    return Flow::Continue;
                }
                let _ = server.set_block_property(click.pos, "redstone_module", "false");
                if let Some(player) = server.player(click.player) {
                    return_module_item(&mut *server, level, player, click.pos);
                }
            } else {
                return Flow::Continue;
            }
            crate::gui::menu::reloaded(&*server, level, click.pos);
            *event.use_block = TriState::False;
            *event.use_item = TriState::False;
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for BuilderBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let facing = super::architect::placement_facing(event.context.yaw);
        Some(level.state_with_property(event.state, "facing", rotate::DIRS[facing as usize]))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(&*host)?;
        let entity = host.block_entity(level, event.click.pos)?;
        let _ = entity.set_data_slots(host, vec![0; DATA_SLOTS]);
        crate::gui::menu::open(host, &event.click, level)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(&*host)?;
        if let Some(entity) = host.block_entity(level, event.click.pos) {
            let _ = entity.set_data_slots(host, vec![0; DATA_SLOTS]);
        }
        crate::gui::menu::open(host, &event.click, level)
    }

    fn remove_block(&self, _: &dyn LevelHost, event: &mut RemoveBlockEvent) -> Option<BlockState> {
        clear_at(event.dimension.key().id(), [event.pos.x, event.pos.y, event.pos.z]);
        None
    }
}

pub struct BuilderItem;

#[mod_api::horizon_part]
impl ItemPart for BuilderItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let pos: Pos = event.pos;
        let dimension = host.dimension().to_owned();
        let Some(level) = host.level(&dimension) else { return };
        let Some(state) = level.block_state(&*host, pos) else { return };
        let Some(facing) = facing_of(&*host, state) else { return };
        let front = [pos[0] + STEPS[(facing as usize ^ 1) % 6][0], pos[1] + STEPS[(facing as usize ^ 1) % 6][1], pos[2] + STEPS[(facing as usize ^ 1) % 6][2]];
        if let Some(path) = marker::path_at(&*host, front) {
            if path.len() >= 2 {
                let copied = path;
                let _ = marker::take_path(host, level, front);
                if let Some(entity) = host.block_entity(level, pos) {
                    let mut nbt = entity.data(&*host).unwrap_or_default();
                    put_positions(&mut nbt, PATH, &copied);
                    put_positions(&mut nbt, BASE_POSES, &task::expand_path(&copied));
                    put_int(&mut nbt, BASE_INDEX, 0);
                    let _ = entity.replace_data(host, nbt);
                    crate::gui::menu::reloaded(host, level, pos);
                }
            }
        }
    }
}

pub struct BuilderEntity;

#[mod_api::horizon_part]
impl BlockPart for BuilderEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for BuilderEntity {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos: Pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(stored) = fluid_store::held_in(level, pos) {
            for (_, fluid) in stored.tanks {
                let Some(fluid) = fluid else { continue };
                if fluid.amount == 0 || fluid.fluid.0.is_empty() {
                    continue;
                }
                event.drops.extend(builder_fluid_shards(
                    &fluid.fluid.0,
                    u32::try_from(fluid.amount).unwrap_or(u32::MAX),
                ));
            }
        }
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        crate::builders::ghost::client_tick_at(host, event.pos, &event.entity.nbt);
    }

    fn block_entity_data_received(&self, host: &dyn ClientHost, event: &mut BlockEntityDataReceivedEvent<'_>) {
        crate::builders::ghost::data_received(host, event);
    }

    fn block_entity_on_load(&self, mut side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = &mut side {
            let host = &mut **host;
            if let (Some(level), Some(pos)) = (event.entity.level(&*host), event.entity.position(&*host)) {
                if let Some(dimension) = level.dimension().id(&*host) {
                    clear_at(&dimension, pos);
                }
            }
        }
        crate::gui::menu::on_load(side, event);
    }

    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        (event.slot == 0).then(|| items::is_used_snapshot(event.stack))
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let at = event.pos;
        let idle_candidate = event.entity.items.get(SNAPSHOT_SLOT).and_then(Option::as_ref).is_none()
            && (event.entity.nbt.is_empty()
                || (snapshot_type_of(&event.entity.nbt).is_none()
                    && !event.entity.nbt.contains_key(&BUILDER_STATE.into())));
        if idle_candidate
            && !RUNTIMES_ANY.load(Ordering::Relaxed)
            && !OPENERS_ANY.load(Ordering::Relaxed)
        {
            crate::gui::menu::grown_if_pending(&*host, event);
            return;
        }
        let dimension = host.dimension().to_owned();
        let Some(level) = host.level(&dimension) else { return };
        let menu_open = menu_open_for(&dimension, at);
        let facing = level
            .block_state(&*host, at)
            .and_then(|state| facing_of(&*host, state))
            .unwrap_or(2);
        let mut nbt = event.entity.nbt.clone();
        let mut items = event.entity.items.clone();
        if items.len() < SLOTS {
            items.resize(SLOTS, None);
        }
        let (changed, data) = tick_builder(&mut *host, level, at, facing, &mut nbt, &mut items, menu_open);
        crate::gui::menu::grown(&*host, event);
        let payload_changed = changed
            || nbt != event.entity.nbt
            || data.as_ref().is_some_and(|data| *data != event.entity.data)
            || items != event.entity.items;
        if payload_changed {
            event.entity.items = items;
            event.entity.nbt = nbt;
            if let Some(data) = data {
                event.entity.data = data;
            }
            *event.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        for key in CLIENT_FIELDS {
            if let Some(value) = event.entity.nbt.get(&key.into()) {
                tag.insert(key.into(), value.clone());
            }
        }
        Some(tag)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        crate::builders::ghost::submit(host, event);
    }

    fn block_entity_render_bounding_box(&self, _: &dyn ClientHost, event: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        crate::builders::ghost::bounding_box(event);
    }

    fn block_entity_view_distance(&self, _: &dyn ClientHost, event: &mut BlockEntityViewDistanceEvent<'_>) {
        event.distance = 256.0;
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&crate::builders::builder_gui::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &crate::builders::builder_gui::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &crate::builders::builder_gui::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &crate::builders::builder_gui::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &crate::builders::builder_gui::SCREEN);
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let kind = r.block_entity_type("builder").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, BuilderEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, BuilderBlock);
    let item = r.item_key(ITEM);
    r.item_part(item, BuilderItem);
    let rules = crate::gui::menu::Rules {
        filters: &[(0, items::is_used_snapshot)],
        ..Default::default()
    };
    crate::gui::menu::declare(BLOCK, MENU, rules);
    let container = rules.container(SLOTS, MENU);
    r.block_container(&block, container);
    host::expose(r, &kind, &LAYOUT);
    let spec = fluid_store::declare(
        r,
        kind,
        block,
        MachineSpec::new(vec![
            TankSpec::new("tank1", task::FLUID_TANK_CAPACITY_MB).configured(|| crate::config::get().builder_tank),
            TankSpec::new("tank2", task::FLUID_TANK_CAPACITY_MB).configured(|| crate::config::get().builder_tank),
            TankSpec::new("tank3", task::FLUID_TANK_CAPACITY_MB).configured(|| crate::config::get().builder_tank),
            TankSpec::new("tank4", task::FLUID_TANK_CAPACITY_MB).configured(|| crate::config::get().builder_tank),
        ]),
    );
    let _ = TANK_SPEC.set(spec);
    r.block_capability(&crate::energy::MJ, &block, |_host, at, _state, _| {
        Some(Box::new(BatteryHandler { at, capacity: crate::config::get().builder_capacity }) as Box<dyn MjHandler>)
    });
    Ok(())
}

/// One line of server-side state for the acceptance script (`bc builder`).
pub fn debug_report(host: &mut dyn ServerHost, at: Pos) -> String {
    let dimension = host.dimension().to_owned();
    let runtime = RUNTIMES.lock().ok().and_then(|map| map.get(&(dimension.clone(), at)).map(|runtime| {
        let reserved: i64 = runtime.break_tasks.iter().map(|task| task.reserved).sum::<i64>()
            + runtime.place_tasks.iter().map(|task| task.task.reserved).sum::<i64>();
        (
            runtime.kind,
            runtime.status,
            runtime.paused,
            runtime.done,
            runtime.battery.stored(),
            runtime.battery.capacity(),
            runtime.energy_received,
            runtime.energy_spent,
            reserved,
            runtime.pending_power_refund,
            runtime.base_index,
            runtime.base_poses.len(),
            runtime.placed,
            runtime.broken,
            runtime.break_tasks.len(),
            runtime.place_tasks.len(),
            runtime.deferred_pending.len(),
            runtime.unknown,
            runtime.correct,
            runtime.cells(),
            runtime.to_break,
            runtime.to_place,
            runtime.need_material,
            runtime.can_rotate,
            runtime.can_excavate,
            runtime.low,
            runtime.high,
            runtime.debug_skip.clone(),
            runtime.break_tasks.iter().map(|task| format!("{},{},{}:{}:{}", task.pos[0], task.pos[1], task.pos[2], task.power, task.reserved)).collect::<Vec<_>>().join(";"),
            runtime.place_tasks.iter().map(|task| format!("{},{},{}:{}:{}", task.task.pos[0], task.task.pos[1], task.task.pos[2], task.task.power, task.task.reserved)).collect::<Vec<_>>().join(";"),
        )
    }));
    if let Some(r) = runtime {
        return format!(
            "kind={} status={} paused={} done={} battery={} capacity={} received={} spent={} reserved={} pending_refund={} base_index={} bases={} placed={} broken={} break_tasks={} place_tasks={} deferred={} unknown={} correct={} cells={} to_break={} to_place={} need_material={} can_rotate={} can_excavate={} low=[{},{},{}] high=[{},{},{}] skip={} bt=[{}] pt=[{}]",
            match r.0 { Kind::Blueprint => "blueprint", Kind::Template => "template" },
            r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8, r.9, r.10, r.11, r.12, r.13, r.14, r.15, r.16, r.17, r.18, r.19, r.20, r.21, r.22, r.23, r.24,
            r.25[0], r.25[1], r.25[2], r.26[0], r.26[1], r.26[2], r.27, r.28, r.29
        );
    }
    let Some(level) = host.level(&dimension) else { return "none".into() };
    let Some(data) = host.block_entity(level, at).and_then(|entity| entity.data(host)) else {
        return "kind=unloaded".into();
    };
    let battery = read_battery(&data);
    let low = position(&data, LOW).unwrap_or([0; 3]);
    let high = position(&data, HIGH).unwrap_or([0; 3]);
    let kind = text(&data, SNAPSHOT_TYPE).unwrap_or_else(|| "none".into());
    let status = int(&data, STATUS);
    let done = flag(&data, DONE, false);
    let completed = if done { int(&data, "CompletedCells") } else { 0 };
    let paused = flag(&data, PAUSED, false);
    let base_index = int(&data, BASE_INDEX);
    let placed = long(&data, PLACED_COUNT);
    let broken = long(&data, BROKEN_COUNT);
    let received = long(&data, "EnergyReceived").max(0);
    let spent = long(&data, "EnergySpent").max(0);
    format!(
        "kind={kind} status={status} paused={paused} done={done} battery={} capacity={} received={received} spent={spent} reserved=0 pending_refund=0 base_index={base_index} bases=0 placed={placed} broken={broken} break_tasks=0 place_tasks=0 deferred=0 unknown=0 correct={completed} cells={completed} to_break=0 to_place=0 need_material=false can_rotate=false can_excavate=false low=[{},{},{}] high=[{},{},{}] skip=",
        battery.stored(),
        battery.capacity(),
        low[0], low[1], low[2], high[0], high[1], high[2]
    )
}

/// The 24 requirement display cells and four fluids, as the GUI receives them (`bc builder display`).
pub fn debug_display(host: &mut dyn ServerHost, at: Pos) -> String {
    let dimension = host.dimension().to_owned();
    let Some(level) = host.level(&dimension) else { return "none".into() };
    let Some(runtime) = RUNTIMES.lock().ok().and_then(|mut map| map.get_mut(&(dimension, at)).map(|runtime| {
        refresh_display(host, level, runtime, false);
        (runtime.display_items.clone(), runtime.display_fluids.clone())
    })) else {
        return "none".into();
    };
    let items: Vec<String> = runtime
        .0
        .iter()
        .take(task::DISPLAY_SLOTS)
        .map(|stack| format!("{}x{}", stack.item, stack.count))
        .collect();
    let fluids: Vec<String> = runtime
        .1
        .iter()
        .map(|fluid| format!("{}x{}", fluid.fluid, fluid.amount))
        .collect();
    format!("items=[{}] fluids=[{}]", items.join(","), fluids.join(","))
}

/// Test command: set the stored MJ directly (`bc builder charge`). Deliberately leaves
/// `EnergyReceived` alone so an energy audit can tell a command from an engine.
pub fn debug_charge(host: &mut dyn ServerHost, at: Pos, mj: i64) -> Result<String, String> {
    let dimension = host.dimension().to_owned();
    let level = host.level(&dimension).ok_or("no level")?;
    let entity = host.block_entity(level, at).ok_or("no builder there")?;
    let micro = mj.max(0).saturating_mul(1_000_000).min(crate::config::get().builder_capacity);
    let data = Compound::from([(
        BATTERY.into(),
        Tag::Compound(Compound::from([("stored".into(), Tag::Long(micro))])),
    )]);
    entity.merge_data(host, data).map_err(|error| format!("{error:?}"))?;
    crate::gui::menu::reloaded(host, level, at);
    if let Ok(mut runtimes) = RUNTIMES.lock()
        && let Some(runtime) = runtimes.get_mut(&(dimension, at))
    {
        runtime.battery = MjBattery::with_stored(crate::config::get().builder_capacity, micro);
    }
    Ok(format!("charged {micro} microMJ at {at:?}"))
}

/// 供填充器查询可退预扣额，并把附件中已交付的能量转入电池。
pub fn filler_reserved(nbt: &Compound) -> i64 {
    saved_power_refund(nbt)
}

pub fn credit_filler(nbt: &mut Compound, amount: i64) {
    let mut battery = read_battery(nbt);
    let received = amount - battery.add_checking(amount, true);
    put_battery(nbt, &battery);
    put_long(nbt, "EnergyReceived", long(nbt, "EnergyReceived").saturating_add(received));
}

pub fn filler_stored(nbt: &Compound) -> i64 {
    read_battery(nbt).stored()
}

pub fn cancel_filler(dimension: &str, at: Pos, nbt: &mut Compound) {
    clear_at(dimension, at);
    let reserved = saved_power_refund(nbt);
    let left = refund_to_battery(nbt, reserved);
    store_pending_refund(nbt, left);
    put_flag(nbt, DONE, false);
}

/// 不经快照库的模板入口。沿用按维度和坐标索引的任务、排序及卸载路径。
pub fn filler_step(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: Pos,
    nbt: &mut Compound,
    items: &mut Vec<Option<ItemStack>>,
    low: Pos,
    high: Pos,
    selected: impl Fn(Pos) -> bool,
) {
    let key = (host.dimension().to_owned(), at);
    let old = RUNTIMES.lock().unwrap().remove(&key);
    let mut owned = old.unwrap_or_else(|| {
        let size = std::array::from_fn(|i| high[i] - low[i] + 1);
        let snapshot = Arc::new(Snapshot::template(size, 2));
        let cells = snapshot.cells();
        Runtime {
            dimension: host.dimension().to_owned(),
            pos: at,
            hash: [0; 32],
            kind: Kind::Template,
            snapshot,
            path: vec![],
            base_poses: vec![low],
            base_index: 0,
            base: low,
            turns: 0,
            low,
            high,
            size,
            positions: None,
            positions_cursor: 0,
            orders: None,
            orders_ready: false,
            order_stage: 0,
            order_state: task::OrderState::default(),
            check_results: vec![task::CHECK_UNKNOWN; cells],
            pending_mask: task::pending_mask(cells),
            unknown: cells,
            correct: 0,
            to_break: 0,
            to_place: 0,
            break_cursor: 0,
            place_cursor: 0,
            check_cursor: 0,
            break_tasks: Vec::new(),
            place_tasks: Vec::new(),
            recheck: Vec::new(),
            recheck_set: BTreeSet::new(),
            world_changes: Vec::new(),
            deferred_pending: BTreeSet::new(),
            deferred_cursor: 0,
            failed_entities: BTreeSet::new(),
            entities: vec![],
            entities_present: vec![],
            turned: vec![None; 1],
            need_material: true,
            can_rotate: false,
            can_excavate: flag(nbt, CAN_EXCAVATE, true),
            reserved_items: Vec::new(),
            reserved_fluids: Vec::new(),
            pending_power_refund: saved_power_refund(nbt),
            battery: read_battery(nbt),
            energy_received: long(nbt, "EnergyReceived").max(0),
            energy_spent: long(nbt, "EnergySpent").max(0),
            last_pending_hash: 0,
            last_structure_hash: 0,
            last_sync_tick: -100,
            ticks: 0,
            display_items: Vec::new(),
            display_fluids: Vec::new(),
            display_dirty: true,
            paused: false,
            done: false,
            placed: long(nbt, PLACED_COUNT),
            broken: long(nbt, BROKEN_COUNT),
            skipped: long(nbt, SKIPPED_COUNT),
            stuck: long(nbt, STUCK_COUNT),
            status: 0,
            debug_skip: String::new(),
        }
    });
    let runtime = &mut owned;
    runtime.battery = read_battery(nbt);
    runtime.energy_received = long(nbt, "EnergyReceived");
    runtime.flush_power_refund();
    runtime.ticks += 1;
    // 分片生成位图，避免一刻计算整个大体积。
    if runtime.status >= 0 {
        let end = (runtime.status as usize + 16384).min(runtime.cells());
        let snapshot = Arc::make_mut(&mut runtime.snapshot);
        for i in runtime.status as usize..end {
            if let Some(local) = snap::local_of(snapshot.size, i) {
                snapshot.set_filled(local, selected(local));
            }
        }
        runtime.status = if end == runtime.cells() {
            -1
        } else {
            end as i32
        };
    }
    if runtime.status < 0 {
        ensure_orders(runtime, at);
    }
    if runtime.orders_ready {
        for pos in std::mem::take(&mut runtime.world_changes) {
            if let Some(i) = runtime.index_of_world(pos) {
                runtime.cancel_tasks_at_world(pos);
                runtime.update_counts(i, task::CHECK_UNKNOWN);
            }
        }
        let count = runtime.cells();
        // 模板只区分空气和非空气。一次读出方块键，避免每格反复转成状态字符串。
        let air = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"]
            .map(|name| host.block_key(name));
        for _ in 0..count.min(if runtime.unknown > 0 { 256 } else { 128 }) {
            let index = runtime.orders.as_ref().unwrap().check_order[runtime.check_cursor];
            if let Some(pos) = runtime.world_of(index)
                && level.is_loaded(&*host, pos)
                && let Some(key) = level.block(&*host, pos)
            {
                let empty = air.contains(&Some(key));
                let target_air = target_is_air(runtime, index);
                let next = task::classify(target_air, empty, empty == target_air, empty);
                runtime.update_counts(index, next);
            }
            runtime.check_cursor = (runtime.check_cursor + 1) % count;
        }
        // 建造者第零槽是图纸，填充器没有此槽。仅为调用期间借用同一布局。
        items.insert(0, None);
        remove_correct_tasks(runtime);
        add_break_tasks(host, level, runtime);
        if runtime.place_tasks.len() < task::MAX_QUEUED_TASKS && runtime.to_place > 0
            && runtime.break_tasks.is_empty()
        {
            // 模板任意格都取同一优先级的材料。每种只查一次可用量，仍逐任务预留、提交时扣料。
            let (found, cursor) = task::pending_slice(
                &runtime.orders.as_ref().unwrap().place_order, runtime.place_cursor,
                &runtime.check_results, task::CHECK_TO_PLACE, &runtime.active_place_indices(),
            );
            runtime.place_cursor = cursor;
            let mut selected = None;
            let mut left = 0;
            for index in found {
                if runtime.place_tasks.len() == task::MAX_QUEUED_TASKS {
                    break;
                }
                if left == 0 {
                    let Some(stack) = template_selector(&*host, items, &runtime.reserved_items) else {
                        break;
                    };
                    left = available_builder_items(&*host, items, &runtime.reserved_items, &stack);
                    selected = Some(stack);
                }
                let Some(pos) = runtime.world_of(index) else { continue };
                if !level.is_loaded(&*host, pos) || !air_at(&*host, level, pos) {
                    continue;
                }
                let task = HostPlaceTask {
                    task: PlaceTask { pos, power: 0, reserved: 0 },
                    items: vec![selected.as_ref().unwrap().clone()],
                    fluids: Vec::new(), charged: true, template_item: None,
                };
                runtime.reserve_place(&task);
                runtime.place_tasks.push(task);
                left -= 1;
            }
        }
        let max = task::max_work_power(runtime.battery.stored(), task::BATTERY_CAPACITY);
        if !runtime.break_tasks.is_empty() {
            let share = max / runtime.break_tasks.len() as i64;
            let mut done_breaks = Vec::new();
            for index in 0..runtime.break_tasks.len() {
                let task = runtime.break_tasks[index];
                if !level.is_loaded(&*host, task.pos) {
                    continue;
                }
                let target = {
                    let Some(world) = level.block_state(&*host, task.pos) else {
                        continue;
                    };
                    let hardness = host.block_states().destroy_speed(world).unwrap_or(0.0);
                    task::break_target(hardness, 1.0, task::BREAKING_ENERGY_MULTIPLIER)
                };
                if runtime.break_tasks[index].advance(target, share, |wanted| {
                    runtime.battery.extract_between(0, wanted)
                }) {
                    done_breaks.push(index);
                }
            }
            for index in done_breaks.into_iter().rev() {
                let task = runtime.break_tasks.remove(index);
                if execute_break(host, level, runtime, items, task) {
                    if let Some(i) = runtime.index_of_world(task.pos) {
                        let _ = check_cell(host, level, runtime, i);
                    }
                } else if let Some(i) = runtime.index_of_world(task.pos) {
                    let _ = check_cell(host, level, runtime, i);
                }
            }
        }
        if !runtime.place_tasks.is_empty() {
            let share = max / runtime.place_tasks.len() as i64;
            let mut done_places = Vec::new();
            for index in 0..runtime.place_tasks.len() {
                let task = runtime.place_tasks[index].task;
                if !level.is_loaded(&*host, task.pos) {
                    continue;
                }
                let target = task::place_target(at, task.pos);
                if runtime.place_tasks[index]
                    .task
                    .advance(target, share, |wanted| {
                        runtime.battery.extract_between(0, wanted)
                    })
                {
                    done_places.push(index);
                }
            }
            for index in done_places.into_iter().rev() {
                let task = runtime.place_tasks.remove(index);
                let task_pos = task.task.pos;
                let placed = if !air_at(host, level, task_pos) {
                    false
                } else if let Some(block) = task.items.first().and_then(|s| super::filler::simple_block(&s.item)) {
                    // 普通方块无需模拟点击相邻方块，使用蓝图同一套事务和库存退款。
                    if let Some(taken) = take_place_items(host, level, at, items, &task.items) {
                        if place::place_transaction(host, level, task_pos, &block) {
                            runtime.placed = runtime.placed.saturating_add(1);
                            true
                        } else {
                            refund_item_stacks(host, level, at, items, taken);
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    execute_place(host, level, runtime, items, task.clone())
                };
                if placed {
                    runtime.energy_spent = runtime.energy_spent.saturating_add(task.task.reserved);
                    runtime.release_place_reservation(&task);
                    if let Some(i) = runtime.index_of_world(task_pos) {
                        let _ = check_cell(host, level, runtime, i);
                    }
                } else {
                    cancel_place_task(runtime, task);
                    if let Some(i) = runtime.index_of_world(task_pos) {
                        let _ = check_cell(host, level, runtime, i);
                    }
                }
            }
        }

        items.remove(0);
        runtime.done = runtime.correct == count
            && runtime.break_tasks.is_empty()
            && runtime.place_tasks.is_empty();
    }
    write_builder_state(nbt, runtime);
    put_int(nbt, "ToBreak", runtime.to_break as i32);
    put_int(nbt, "ToPlace", runtime.to_place as i32);
    let structure = client_structure_hash(runtime);
    if runtime.last_structure_hash != structure || runtime.ticks - runtime.last_sync_tick >= 10 {
        let progress = client_progress_hash(runtime);
        if runtime.last_structure_hash != structure || runtime.last_pending_hash != progress {
            nbt.insert("ClientBreak".into(), client_break_tag(host, level, runtime));
            nbt.insert("ClientPlace".into(), client_place_tag(runtime));
            host.block_entity_sync(at);
            runtime.last_structure_hash = structure;
            runtime.last_pending_hash = progress;
        }
        runtime.last_sync_tick = runtime.ticks;
    }
    // 循环完成后沿用已建好的位图和排序，等待世界变化，不重新分配整个体积。
    if !runtime.done || int(nbt, "Mode") == 2 {
        RUNTIMES.lock().unwrap().insert(key, owned);
        RUNTIMES_ANY.store(true, Ordering::Relaxed);
    }
}

/// 复用建造者控制模块的生存扣料和拆卸返还，状态只存于方块属性。
pub fn filler_module(host: &mut dyn ServerHost, level: LevelRef, click: &BlockClick<'_>) -> bool {
    let Some(stack) = click.stack else { return false };
    let Some(player) = host.player(click.player) else { return false };
    let installed = crate::util::property(host, level, click.pos, "redstone_module").as_deref() == Some("true");
    if !installed && stack.item().id(host) == crate::core::items::REDSTONE_CONTROL_MODULE
        && host.set_block_property(click.pos, "redstone_module", "true")
    {
        consume_one_held(host, player, click.hand);
        true
    } else if installed && crate::core::wrench::is_wrench(host, stack)
        && host.set_block_property(click.pos, "redstone_module", "false")
    {
        return_module_item(host, level, player, click.pos);
        true
    } else {
        false
    }
}
// WP27 只在此子模块读取建造者私有运行态，避免向其它系统暴露整张任务表。
#[path = "../robotics/construction.rs"]
pub(crate) mod construction;
