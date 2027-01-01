//! The robot entity: a content-declared mob whose vanilla tick is cancelled and whose state lives
//! in the `buildcraftrobotics:robot` entity attachment (the saved truth), a per-entity table (the
//! tick's working copy), and the `buildcraftrobotics:robot_view` synced attachment (what the client
//! draws). Every state change is written to the attachment as it happens: the host saves entities
//! before `entity_leave_level`, `level_save` and `chunk_unload` fire, so none of those hooks can be
//! the only write point.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::core::{
    board_by_id, board_by_key, damage_units, step_toward, Battery, RobotView, StationBook, StationKey,
    StationState, MAX_CARGO_SLOTS, MAX_WEARABLES, NULL_ROBOT_ID,
    RESTORED_LEASE_GRACE_TICKS, ROBOT_HALF_SIZE, Wearable,
};

pub const MOD: &str = "buildcraftrobotics";
pub const KIND: &str = "buildcraftrobotics:robot";
pub const STATE_NAME: &str = "robot";
pub const VIEW_NAME: &str = "robot_view";
pub const BOOK_NAME: &str = "robots";

/// BCCE `EntityRobot`: the box is 0.5 wide, 0.5 tall; the renderer shifts the 8x8x8 cube up by
/// 0.25 from the entity's feet to the box centre.
pub const SIZE: [f32; 3] = [0.5, 0.5, 0.25];

thread_local! {
    static KEY: Cell<Option<EntityTypeKey>> = const { Cell::new(None) };
}

static ROBOTS: LazyLock<Mutex<BTreeMap<u32, LiveRobot>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Robots whose attachment was changed by a capability handler inside a host transaction. The
/// hot table is stale until the next tick or the next command/read reloads the attachment.
static TOUCHED: LazyLock<Mutex<BTreeSet<u32>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));
/// Every dimension's live station book. The attachment is written on every change, so this cache
/// is only a decode shortcut; it is dropped when the level unloads or the server stops.
static BOOKS: LazyLock<Mutex<BTreeMap<String, Arc<StationBook>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Source entities BCCE's `hurt` refuses: enemies (`instanceof Enemy`) and falling blocks, by
/// dimension and entity id, learned at `entity_join_level` (the damage hook has no entity lookup).
static HOSTILE: LazyLock<Mutex<BTreeMap<(String, u32), Hostile>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// Robots whose battery could not absorb a hit; converted to drops on their next tick (the damage
/// hook's level host cannot spawn or discard).
static CONVERT: LazyLock<Mutex<BTreeSet<u32>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));
/// Rotates which robot's entity NBT is compared with the state, at most one per 20 ticks.
static POLL_CURSOR: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hostile {
    Enemy,
    FallingBlock,
}

fn robots() -> &'static Mutex<BTreeMap<u32, LiveRobot>> {
    &ROBOTS
}

pub fn set_key(key: EntityTypeKey) {
    KEY.with(|held| held.set(Some(key)));
}

pub fn is_robot(host: &dyn Host, entity: EntityRef) -> bool {
    KEY.with(|key| key.get().is_some_and(|key| entity.kind(host) == Some(key)))
}

// ---------------------------------------------------------------------------------------
// State and its NBT form
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct FluidStack {
    pub fluid: String,
    pub amount: u32,
}

#[derive(Clone, Debug)]
pub struct RobotState {
    pub job: super::ai::Job,
    pub zone: Option<std::sync::Arc<super::zone::map::Area>>,
    pub charger: Option<StationKey>,
    pub robot_id: i64,
    pub board_id: String,
    pub battery: Battery,
    pub item_active: bool,
    pub asleep: bool,
    pub ticks_charging: i32,
    pub owner_id: String,
    pub owner_name: String,
    pub main_station_released_manually: bool,
    pub aim_yaw: f32,
    pub aim_pitch: f32,
    pub item_in_use: Option<ItemStack>,
    pub cargo: [Option<ItemStack>; MAX_CARGO_SLOTS],
    pub wearables: Vec<ItemStack>,
    pub fluid: Option<FluidStack>,
    pub linked_station: Option<StationKey>,
    pub last_main_station: Option<StationKey>,
    pub current_station: Option<StationKey>,
    pub target: Option<[f64; 3]>,
    pub speed: f64,
    pub stalled_ticks: u32,
}

impl RobotState {
    pub fn work_cell(&self, p: [i32; 3]) -> bool {
        self.zone.as_ref().is_none_or(|area| super::zone::map::get(area, [p[0], p[2]]))
    }
}

impl Default for RobotState {
    fn default() -> Self {
        Self {
            job: Default::default(),
            zone: None,
            charger: None,
            robot_id: NULL_ROBOT_ID,
            board_id: String::new(),
            battery: Battery::default(),
            item_active: false,
            asleep: true,
            ticks_charging: 0,
            owner_id: String::new(),
            owner_name: String::new(),
            main_station_released_manually: false,
            aim_yaw: 0.0,
            aim_pitch: 0.0,
            item_in_use: None,
            cargo: std::array::from_fn(|_| None),
            wearables: Vec::new(),
            fluid: None,
            linked_station: None,
            last_main_station: None,
            current_station: None,
            target: None,
            speed: crate::config::get().robot_speed,
            stalled_ticks: 0,
        }
    }
}

impl RobotState {
    pub fn new(board: &str, energy: i64) -> Self {
        let mut state = Self::default();
        state.board_id = board_by_id(board).id.to_owned();
        state.battery.set_stored(energy);
        state.asleep = false;
        state
    }
}

fn text(data: &Compound, key: &str) -> Option<String> {
    match data.get(&key.into()) {
        Some(Tag::String(value)) => Some(value.to_string_lossy()),
        _ => None,
    }
}

fn long(data: &Compound, key: &str) -> i64 {
    match data.get(&key.into()) {
        Some(Tag::Long(value)) => *value,
        Some(Tag::Int(value)) => i64::from(*value),
        Some(Tag::Byte(value)) => i64::from(*value),
        _ => 0,
    }
}

fn int(data: &Compound, key: &str) -> i32 {
    match data.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        Some(Tag::Short(value)) => i32::from(*value),
        Some(Tag::Byte(value)) => i32::from(*value),
        _ => 0,
    }
}

fn byte(data: &Compound, key: &str, fallback: i8) -> i8 {
    match data.get(&key.into()) {
        Some(Tag::Byte(value)) => *value,
        _ => fallback,
    }
}

fn float(data: &Compound, key: &str) -> f32 {
    match data.get(&key.into()) {
        Some(Tag::Float(bits)) => f32::from_bits(*bits),
        _ => 0.0,
    }
}

fn double(data: &Compound, key: &str) -> f64 {
    match data.get(&key.into()) {
        Some(Tag::Double(bits)) => f64::from_bits(*bits),
        _ => 0.0,
    }
}

fn write_station(key: StationKey) -> Compound {
    let mut index = Compound::new();
    index.insert("x".into(), Tag::Int(key.pos[0]));
    index.insert("y".into(), Tag::Int(key.pos[1]));
    index.insert("z".into(), Tag::Int(key.pos[2]));
    let mut out = Compound::new();
    out.insert("index".into(), Tag::Compound(index));
    out.insert("side".into(), Tag::Byte(key.side));
    out
}

fn read_station(data: &Compound) -> Option<StationKey> {
    let Tag::Compound(index) = data.get(&"index".into())? else {
        return None;
    };
    Some(StationKey {
        pos: [int(index, "x"), int(index, "y"), int(index, "z")],
        side: byte(data, "side", -1),
    })
}

fn write_uuid(value: &str) -> Tag {
    let compact: String = value.chars().filter(|c| *c != '-').collect();
    if compact.len() == 32
        && let Ok(uuid) = u128::from_str_radix(&compact, 16)
    {
        return Tag::IntArray((0..4).map(|i| (uuid >> (96 - i * 32)) as u32 as i32).collect());
    }
    Tag::String(value.into())
}

fn read_uuid(tag: Option<&Tag>) -> String {
    match tag {
        Some(Tag::String(value)) => value.to_string_lossy(),
        Some(Tag::IntArray(words)) if words.len() == 4 => {
            let mut uuid = 0u128;
            for word in words {
                uuid = (uuid << 32) | u128::from(*word as u32);
            }
            let hex = format!("{uuid:032x}");
            format!(
                "{}-{}-{}-{}-{}",
                &hex[0..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..32]
            )
        }
        _ => String::new(),
    }
}

fn encode_item(host: &dyn Host, stack: &ItemStack) -> Option<Compound> {
    stack.to_nbt(host)
}

fn decode_item(host: &dyn Host, data: &Compound) -> Option<ItemStack> {
    ItemStack::from_nbt(host, data)
}

fn encode_state(host: &dyn Host, state: &RobotState) -> Compound {
    let mut root = Compound::new();
    if let Some(pos) = state.job.work {
        root.insert("bcWork".into(), Tag::IntArray(pos.to_vec()));
        root.insert("bcProgress".into(), Tag::Int(i32::from(state.job.progress)));
    }
    if state.job.returning { root.insert("bcReturn".into(), Tag::Byte(1)); }
    if let Some(area) = state.job.area { root.insert("bcArea".into(), Tag::IntArray(area.concat())); }
    if let Some(zone) = &state.zone
        && let Some(bytes) = super::zone::codec::encode(zone)
    {
        root.insert("bcZone".into(), Tag::ByteArray(bytes.into()));
    }
    root.insert("boardId".into(), Tag::String(board_by_id(&state.board_id).id.into()));
    root.insert("robotId".into(), Tag::Long(state.robot_id));
    let mut battery = Compound::new();
    battery.insert("stored".into(), Tag::Long(state.battery.stored));
    battery.insert("capacity".into(), Tag::Long(state.battery.capacity));
    root.insert("battery".into(), Tag::Compound(battery));
    root.insert("chargeRemainder".into(), Tag::Long(state.battery.charge_remainder));
    root.insert("itemActive".into(), Tag::Byte(i8::from(state.item_active)));
    root.insert("asleep".into(), Tag::Byte(i8::from(state.asleep)));
    root.insert("ticksCharging".into(), Tag::Int(state.ticks_charging));
    if !state.owner_id.is_empty() || !state.owner_name.is_empty() {
        let mut owner = Compound::new();
        if !state.owner_id.is_empty() {
            owner.insert("Id".into(), write_uuid(&state.owner_id));
        }
        if !state.owner_name.is_empty() {
            owner.insert("Name".into(), Tag::String(state.owner_name.as_str().into()));
        }
        root.insert("owner".into(), Tag::Compound(owner));
    }
    root.insert("mainStationReleasedManually".into(), Tag::Byte(i8::from(state.main_station_released_manually)));
    root.insert("aimYaw".into(), Tag::Float(state.aim_yaw.to_bits()));
    root.insert("aimPitch".into(), Tag::Float(state.aim_pitch.to_bits()));
    if let Some(stack) = &state.item_in_use
        && let Some(tag) = encode_item(host, stack)
    {
        root.insert("itemInUse".into(), Tag::Compound(tag));
    }
    let mut items = Vec::new();
    for (slot, stack) in state.cargo.iter().enumerate() {
        let Some(stack) = stack else { continue };
        let Some(mut tag) = encode_item(host, stack) else { continue };
        tag.insert("Slot".into(), Tag::Byte(slot as i8));
        items.push(Tag::Compound(tag));
    }
    root.insert("Items".into(), Tag::List(items));
    if let Some(key) = state.linked_station {
        root.insert("linkedStation".into(), Tag::Compound(write_station(key)));
    }
    if let Some(key) = state.last_main_station {
        root.insert("lastMainStation".into(), Tag::Compound(write_station(key)));
    }
    if let Some(key) = state.charger {
        root.insert("bcCharger".into(), Tag::Compound(write_station(key)));
    }
    if let Some(key) = state.current_station {
        root.insert("currentStation".into(), Tag::Compound(write_station(key)));
    }
    if !state.wearables.is_empty() {
        let list = state
            .wearables
            .iter()
            .filter_map(|stack| encode_item(host, stack).map(Tag::Compound))
            .collect();
        root.insert("wearables".into(), Tag::List(list));
    }
    if let Some(tank) = &state.fluid {
        let mut fluid = Compound::new();
        fluid.insert("fluid".into(), Tag::String(tank.fluid.as_str().into()));
        fluid.insert("amount".into(), Tag::Int(tank.amount.min(i32::MAX as u32) as i32));
        root.insert("tank".into(), Tag::Compound(fluid));
    }
    if let Some(target) = state.target {
        let list = target
            .iter()
            .map(|value| Tag::Double(value.to_bits()))
            .collect();
        root.insert("bcTarget".into(), Tag::List(list));
    }
    root.insert("bcSpeed".into(), Tag::Double(state.speed.to_bits()));
    root.insert("bcStalled".into(), Tag::Int(state.stalled_ticks as i32));
    root
}

fn decode_state(host: &dyn Host, data: &Compound) -> RobotState {
    let mut state = RobotState::default();
    if let Some(Tag::IntArray(p)) = data.get(&"bcWork".into()) {
        state.job.work = p.as_slice().try_into().ok();
        state.job.progress = int(data,"bcProgress").clamp(0,65535) as u16;
    }
    state.job.returning = byte(data,"bcReturn",0) != 0;
    if let Some(Tag::IntArray(p)) = data.get(&"bcArea".into()) && p.len()==6 && (0..3).all(|i|p[i]<=p[i+3]) {
        state.job.area = Some([[p[0],p[1],p[2]],[p[3],p[4],p[5]]]);
    }
    if state.job.area.is_some() && let Some(Tag::ByteArray(bytes)) = data.get(&"bcZone".into()) {
        state.zone = super::zone::codec::decode(bytes).map(std::sync::Arc::new);
    }
    state.board_id = text(data, "boardId").unwrap_or_default();
    state.robot_id = match data.get(&"robotId".into()) {
        Some(_) => long(data, "robotId"),
        None => NULL_ROBOT_ID,
    };
    if let Some(Tag::Compound(battery)) = data.get(&"battery".into()) {
        let capacity = long(battery, "capacity").max(0);
        let capacity = if capacity == 0 { crate::config::get().robot_capacity } else { capacity };
        let stored = long(battery, "stored").clamp(0, capacity);
        state.battery = Battery::with_stored(capacity, stored);
    }
    state.battery.charge_remainder = long(data, "chargeRemainder").clamp(0, 999_999);
    if state.battery.is_full() {
        state.battery.charge_remainder = 0;
    }
    state.item_active = byte(data, "itemActive", 0) != 0;
    if data.get(&"asleep".into()).is_some() {
        state.asleep = byte(data, "asleep", 1) != 0;
    }
    state.ticks_charging = int(data, "ticksCharging");
    if let Some(Tag::Compound(owner)) = data.get(&"owner".into()) {
        state.owner_id = read_uuid(owner.get(&"Id".into()));
        state.owner_name = text(owner, "Name").unwrap_or_default();
    }
    state.main_station_released_manually = byte(data, "mainStationReleasedManually", 0) != 0;
    state.aim_yaw = float(data, "aimYaw");
    state.aim_pitch = float(data, "aimPitch");
    if let Some(Tag::Compound(stack)) = data.get(&"itemInUse".into()) {
        state.item_in_use = decode_item(host, stack);
    }
    if let Some(Tag::List(items)) = data.get(&"Items".into()) {
        for item in items {
            let Tag::Compound(tag) = item else { continue };
            let slot = byte(tag, "Slot", -1);
            if !(0..MAX_CARGO_SLOTS as i8).contains(&slot) {
                continue;
            }
            state.cargo[slot as usize] = decode_item(host, tag);
        }
    }
    if let Some(Tag::Compound(station)) = data.get(&"linkedStation".into()) {
        state.linked_station = read_station(station);
    }
    if let Some(Tag::Compound(station)) = data.get(&"lastMainStation".into()) {
        state.last_main_station = read_station(station);
    }
    if let Some(Tag::Compound(station)) = data.get(&"bcCharger".into()) {
        state.charger = read_station(station);
    }
    if let Some(Tag::Compound(station)) = data.get(&"currentStation".into()) {
        state.current_station = read_station(station);
    }
    if let Some(Tag::List(wearables)) = data.get(&"wearables".into()) {
        for item in wearables {
            if let Tag::Compound(tag) = item
                && let Some(stack) = decode_item(host, tag)
            {
                state.wearables.push(stack);
            }
        }
    }
    if let Some(Tag::Compound(tank)) = data.get(&"tank".into())
        && let Some(fluid) = text(tank, "fluid")
    {
        state.fluid = Some(FluidStack { fluid, amount: int(tank, "amount").max(0) as u32 });
    }
    if let Some(Tag::List(target)) = data.get(&"bcTarget".into())
        && target.len() == 3
    {
        let mut out = [0.0; 3];
        for (axis, value) in target.iter().enumerate() {
            if let Tag::Double(bits) = value {
                out[axis] = f64::from_bits(*bits);
            }
        }
        state.target = Some(out);
    }
    state.speed = if data.get(&"bcSpeed".into()).is_some() {
        double(data, "bcSpeed")
    } else {
        crate::config::get().robot_speed
    };
    state.stalled_ticks = int(data, "bcStalled").max(0) as u32;
    state
}

/// The robot state as the compound stored in the entity attachment and in a packed robot item.
pub fn state_to_compound(host: &dyn Host, state: &RobotState) -> Compound {
    encode_state(host, state)
}

pub fn state_from_compound(host: &dyn Host, data: &Compound) -> RobotState {
    decode_state(host, data)
}

pub static STATE: AttachmentType<Compound> = AttachmentType {
    namespace: MOD,
    name: STATE_NAME,
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |data| Ok(data.clone()), decode: |data| Ok(data.clone()) }),
    copy_on_death: false,
    sync: false,
};

// 航行中电量独立存入同一实体的事务附件。主附件的 battery 不再重复存 stored。
// 原存档、物品和 BCCE NBT 仍使用完整 battery。航点变化或到达时写完整状态。
static FLIGHT_ENERGY: AttachmentType<i64> = AttachmentType {
    namespace: MOD,
    name: "flight_energy",
    default: || 0,
    codec: Some(AttachmentCodec {
        encode: |value| {
            let mut data = Compound::new();
            data.insert("stored".into(), Tag::Long(*value));
            Ok(data)
        },
        decode: |data| Ok(long(data, "stored")),
    }),
    copy_on_death: false,
    sync: false,
};

pub static VIEW: AttachmentType<Vec<u8>> = AttachmentType {
    namespace: MOD,
    name: VIEW_NAME,
    default: Vec::new,
    codec: Some(AttachmentCodec {
        encode: |bytes| {
            let mut data = Compound::new();
            data.insert("v1".into(), Tag::ByteArray(bytes.clone().into()));
            Ok(data)
        },
        decode: |data| match data.get(&"v1".into()) {
            Some(Tag::ByteArray(bytes)) => Ok(bytes.to_vec()),
            _ => Err(AttachmentError::Decode),
        },
    }),
    copy_on_death: false,
    sync: true,
};

pub static BOOK: AttachmentType<Vec<u8>> = AttachmentType {
    namespace: MOD,
    name: BOOK_NAME,
    default: Vec::new,
    codec: Some(AttachmentCodec {
        encode: |bytes| {
            if bytes.len() > 4 * 1024 * 1024 {
                return Err(AttachmentError::Encode);
            }
            let mut data = Compound::new();
            data.insert("v1".into(), Tag::ByteArray(bytes.clone().into()));
            Ok(data)
        },
        decode: |data| match data.get(&"v1".into()) {
            Some(Tag::ByteArray(bytes)) if bytes.len() <= 4 * 1024 * 1024 => Ok(bytes.to_vec()),
            _ => Err(AttachmentError::Decode),
        },
    }),
    copy_on_death: false,
    sync: false,
};

// ---------------------------------------------------------------------------------------
// The per-dimension registry book
// ---------------------------------------------------------------------------------------

fn cached_book(dimension: &str) -> Option<Arc<StationBook>> {
    BOOKS.lock().ok().and_then(|books| books.get(dimension).cloned())
}

fn put_book_cache(dimension: &str, book: Arc<StationBook>) {
    if let Ok(mut books) = BOOKS.lock() {
        books.insert(dimension.to_owned(), book);
    }
}

/// Reads the level's book into the cache if it is not loaded yet.
fn load_book_in(host: &mut dyn ServerHost, dimension: &str) -> Arc<StationBook> {
    if let Some(book) = cached_book(dimension) {
        return book;
    }
    let bytes = BOOK.get_existing(host.attachments(), Holder::Level).ok().flatten().unwrap_or_default();
    let book = Arc::new(StationBook::decode(&bytes).unwrap_or_default());
    put_book_cache(dimension, book.clone());
    book
}

fn store_book_in(host: &mut dyn ServerHost, dimension: &str, book: StationBook) {
    let bytes = book.encode();
    put_book_cache(dimension, Arc::new(book));
    let _ = BOOK.set(host.attachments(), Holder::Level, bytes);
}

pub fn with_book_in<R>(
    host: &mut dyn ServerHost,
    dimension: &str,
    edit: impl FnOnce(&mut StationBook) -> R,
) -> R {
    let before = load_book_in(host, dimension);
    let mut book = (*before).clone();
    let answer = edit(&mut book);
    if book != *before {
        for (&key, station) in &book.stations {
            if before.station_state(key) != station.state(true) {
                super::station::refresh(dimension, key.pos);
            }
        }
        store_book_in(host, dimension, book);
    }
    answer
}

pub fn with_book<R>(host: &mut dyn ServerHost, edit: impl FnOnce(&mut StationBook) -> R) -> R {
    let dimension = host.dimension().to_owned();
    with_book_in(host, &dimension, edit)
}

pub fn book_snapshot_in(host: &mut dyn ServerHost, dimension: &str) -> Arc<StationBook> {
    load_book_in(host, dimension)
}

pub fn book_snapshot(host: &mut dyn ServerHost) -> Arc<StationBook> {
    let dimension = host.dimension().to_owned();
    load_book_in(host, &dimension)
}

pub fn level_loaded(host: &mut dyn ServerHost, dimension: &str, now: i64) {
    let before = load_book_in(host, dimension);
    let mut book = (*before).clone();
    book.init_restored_deadlines(now.saturating_add(RESTORED_LEASE_GRACE_TICKS));
    if book != *before {
        for (&key, station) in &book.stations {
            if before.station_state(key) != station.state(true) {
                super::station::refresh(dimension, key.pos);
            }
        }
        store_book_in(host, dimension, book);
    }
}

pub fn flush_book(host: &mut dyn ServerHost, dimension: &str) {
    if let Some(book) = cached_book(dimension) {
        let _ = BOOK.set(host.attachments(), Holder::Level, book.encode());
    }
}

pub fn forget_book(dimension: &str) {
    if let Ok(mut books) = BOOKS.lock() {
        books.remove(dimension);
    }
}

/// Compares one robot's entity NBT with the last seen BCCE keys, at most once every 20 ticks per
/// level (rotating through the loaded robots). `/data merge entity` writes into entity NBT while
/// the attachment stays the truth; any change made there is folded into the state, rebroadcast in
/// the view and saved to the attachment, so the three layers stay consistent.
pub fn poll_external_nbt(host: &mut dyn ServerHost, dimension: &str, tick:i64) {
    if tick < 0 || tick % 20 != 0 {
        return;
    }
    let ids: Vec<u32> = robots()
        .lock()
        .map(|table| {
            table
                .values()
                .filter(|hot| hot.dimension == dimension)
                .map(|hot| hot.entity.id())
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    let cursor = POLL_CURSOR.fetch_add(1, Ordering::Relaxed) as usize;
    let entity_id = ids[cursor % ids.len()];
    let Some(mut hot) = take_hot(entity_id) else { return };
    if hot.dimension != dimension {
        put_hot(hot);
        return;
    }
    if let Some(entity) = host.entity(entity_id) {
        let now = bbce_nbt(host, entity);
        if hot.nbt_seen.as_ref() != Some(&now) {
            let seen = hot.nbt_seen.clone().unwrap_or_default();
            let mut base = encode_state(&*host, &hot.state);
            apply_nbt_diff(&mut base, &seen, &now);
            let state = decode_state(&*host, &base);
            if encode_state(&*host, &state) != encode_state(&*host, &hot.state) {
                hot.parked = 0;
                hot.state = state;
                hot.wearables = wearables_meta(&*host, &hot.state);
                sync_view(host, &mut hot);
                save_state(host, hot.entity, &hot.state);
            }
            hot.nbt_seen = Some(now);
        }
    }
    put_hot(hot);
}

pub fn mark_touched(entity: EntityRef) {
    PARKED_CACHE.set(None);
    if let Some(hot) = robots().lock().unwrap().get_mut(&entity.id()) {
        hot.parked = 0;
    }
    if let Ok(mut touched) = TOUCHED.lock() {
        touched.insert(entity.id());
    }
}

pub fn take_touched(entity: EntityRef) -> bool {
    TOUCHED.lock().map(|mut touched| touched.remove(&entity.id())).unwrap_or(false)
}

pub fn read_state(host: &mut dyn ServerHost, entity: EntityRef) -> RobotState {
    load_saved(host, entity)
}

pub fn write_state(host: &mut dyn ServerHost, entity: EntityRef, state: &RobotState) {
    save_state(host, entity, state);
}

// ---------------------------------------------------------------------------------------
// The hot table and the three layers
// ---------------------------------------------------------------------------------------

struct LiveRobot {
    entity: EntityRef,
    dimension: String,
    state: RobotState,
    view: Option<RobotView>,
    wearables: Vec<Wearable>,
    /// The BCCE keys last seen in the entity's own NBT (`/data merge` writes there).
    nbt_seen: Option<Compound>,
    dirty: bool,
    // 变更通知提前唤醒，静默写槽按原取工具的时点复查。
    parked: u8,
    // 停靠后尚未经过原生生物更新、已进入整组休眠、已复核共享隐身位。
    visibility: ParkedVisibility,
}

/// The BCCE robot keys in an entity's save NBT. `/data merge entity` changes these; `/data get`
/// and `/data remove` work on them too.
const NBT_KEYS: &[&str] = &[
    "boardId",
    "robotId",
    "battery",
    "itemActive",
    "asleep",
    "ticksCharging",
    "chargeRemainder",
    "owner",
    "mainStationReleasedManually",
    "aimYaw",
    "aimPitch",
    "itemInUse",
    "Items",
    "linkedStation",
    "lastMainStation",
    "currentStation",
    "bcCharger",
    "wearables",
    "tank",
    "bcTarget",
    "bcSpeed",
    "bcStalled",
];

fn bbce_nbt(host: &mut dyn ServerHost, entity: EntityRef) -> Compound {
    let mut out = Compound::new();
    let Some(raw) = entity.nbt(host) else { return out };
    for key in NBT_KEYS {
        if let Some(tag) = raw.get(&(*key).into()) {
            out.insert((*key).into(), tag.clone());
        }
    }
    out
}

/// Applies the difference between `seen` and `now` onto `base` as `/data merge` does: compounds
/// merge recursively (so `{battery:{stored:5}}` keeps the capacity already in `base`), scalars and
/// lists replace, and a key removed from the entity NBT is removed from `base`.
fn apply_nbt_diff(base: &mut Compound, seen: &Compound, now: &Compound) {
    let mut keys: Vec<String> = seen.keys().map(|key| key.to_string_lossy()).collect();
    for key in now.keys() {
        let name = key.to_string_lossy();
        if !keys.contains(&name) {
            keys.push(name);
        }
    }
    for name in keys {
        let key = name.as_str().into();
        match (seen.get(&key), now.get(&key)) {
            (Some(left), Some(right)) if left == right => {}
            (Some(Tag::Compound(left)), Some(Tag::Compound(right))) => {
                if let Some(Tag::Compound(map)) = base.get_mut(&key) {
                    apply_nbt_diff(map, left, right);
                } else {
                    base.insert(key, Tag::Compound(right.clone()));
                }
            }
            (None, Some(Tag::Compound(right))) => {
                if let Some(Tag::Compound(map)) = base.get_mut(&key) {
                    apply_nbt_diff(map, &Compound::new(), right);
                } else {
                    base.insert(key, Tag::Compound(right.clone()));
                }
            }
            (_, Some(right)) => {
                base.insert(key, right.clone());
            }
            (_, None) => {
                base.remove(&key);
            }
        }
    }
}

/// BCCE `ArmorItem.getDefense()`: the `minecraft:armor` add-value attribute of an armor stack.
/// `None` for a non-armor item (BCCE's `instanceof ArmorItem` test).
fn armor_defense(host: &dyn Host, stack: &ItemStack) -> Option<i32> {
    let component = ComponentId::new("minecraft:attribute_modifiers")?;
    let resource = ItemResource::of(stack);
    let Tag::List(entries) = resource.value(host, &component)? else { return None };
    let mut total = 0.0f64;
    let mut armor = false;
    for entry in entries {
        let Tag::Compound(entry) = entry else { continue };
        let Some(Tag::String(kind)) = entry.get(&"type".into()) else { continue };
        if kind.to_string_lossy() != "minecraft:armor" {
            continue;
        }
        armor = true;
        let amount = match entry.get(&"amount".into()) {
            Some(Tag::Double(bits)) => f64::from_bits(*bits),
            Some(Tag::Float(bits)) => f64::from(f32::from_bits(*bits)),
            Some(Tag::Int(value)) => f64::from(*value),
            Some(Tag::Short(value)) => f64::from(*value),
            _ => 0.0,
        };
        let add = match entry.get(&"operation".into()) {
            Some(Tag::String(operation)) => operation.to_string_lossy() == "add_value",
            None => true,
            _ => false,
        };
        if add {
            total += amount;
        }
    }
    armor.then(|| total.round() as i32)
}

fn wearables_meta(host: &dyn Host, state: &RobotState) -> Vec<Wearable> {
    state
        .wearables
        .iter()
        .map(|stack| match armor_defense(host, stack) {
            Some(defense) => Wearable::Armor(defense),
            None => Wearable::Other,
        })
        .collect()
}

fn view_of(state: &RobotState) -> RobotView {
    let board = board_by_id(&state.board_id);
    let (docked, dock_pos, dock_side) = match state.current_station {
        Some(key) => (true, key.pos, key.side),
        None => (false, [0; 3], -1),
    };
    RobotView {
        board_index: board.model_index,
        energy: state.battery.stored,
        capacity: state.battery.capacity,
        asleep: state.asleep,
        docked,
        dock_pos,
        dock_side,
        aim_yaw: state.aim_yaw,
        aim_pitch: state.aim_pitch,
    }
}

fn save_state(host: &mut dyn ServerHost, entity: EntityRef, state: &RobotState) {
    let mut data = encode_state(&*host, state);
    let holder = Holder::Entity(entity.id());
    if in_flight(state) {
        if let Some(Tag::Compound(battery)) = data.get_mut(&"battery".into()) {
            battery.remove(&"stored".into());
        }
        let _ = FLIGHT_ENERGY.set(host.attachments(), holder, state.battery.stored);
    } else {
        let _ = FLIGHT_ENERGY.remove(host.attachments(), holder);
    }
    let _ = STATE.set(host.attachments(), holder, data);
}

fn in_flight(state: &RobotState) -> bool {
    state.target.is_some() && (state.job.returning || state.job.work.is_some())
}

fn load_saved(host: &mut dyn ServerHost, entity: EntityRef) -> RobotState {
    if let Some(mut data) = STATE.get_existing(host.attachments(), Holder::Entity(entity.id())).ok().flatten() {
        if let Some(Tag::Compound(battery)) = data.get_mut(&"battery".into())
            && battery.get(&"stored".into()).is_none()
            && let Ok(Some(value)) = FLIGHT_ENERGY.get_existing(host.attachments(), Holder::Entity(entity.id()))
        {
            battery.insert("stored".into(), Tag::Long(value));
        }
        return decode_state(&*host, &data);
    }
    // A `/summon` may carry BCCE's saved keys directly in the entity's NBT.
    if let Some(nbt) = entity.nbt(host)
        && nbt.get(&"boardId".into()).is_some()
    {
        return decode_state(&*host, &nbt);
    }
    RobotState::default()
}

fn sync_view(host: &mut dyn ServerHost, hot: &mut LiveRobot) -> bool {
    let mut view = view_of(&hot.state);
    // 跨维度传送时保留站键，但不得在新维度相同坐标上绘制旧主站的机器人。
    if let Some(key) = hot.state.current_station {
        view.docked = station_is_bound(host, &hot.dimension, key, hot.state.robot_id);
    }
    if hot.view == Some(view) {
        return false;
    }
    // 站点模型依赖同步的插件外观，旧站和新站都要重新核对。
    if let Some(old) = hot.view.filter(|old| old.docked) {
        super::station::refresh(&hot.dimension, old.dock_pos);
    }
    if view.docked {
        super::station::refresh(&hot.dimension, view.dock_pos);
    }
    // 停靠时模型由站点绘制。关闭原生实体的重复提交，
    // 离站时恢复实体插值渲染。这里只在停靠状态切换或加入世界时同步。
    if hot.view.is_none_or(|old| old.docked != view.docked) {
        hot.visibility = ParkedVisibility::Pending;
        let _ = hot.entity.set_invisible(host, view.docked);
    }
    hot.view = Some(view);
    // 停站外观只由管道同步。移除实体绘制附件，客户端无需逐刻跨 WASM
    // 边界枚举和解码整批静止机器人。首次加载也清理旧存档的显示附件。
    if view.docked {
        let _ = VIEW.remove(host.attachments(), Holder::Entity(hot.entity.id()));
    } else {
        let _ = VIEW.set(host.attachments(), Holder::Entity(hot.entity.id()), view.encode());
    }
    true
}

/// Writes the synced view straight from an attachment-level state change (a capability handler
/// inside a transaction). The hot table is reloaded from the attachment on the next tick.
fn publish_view(host: &mut dyn ServerHost, entity: EntityRef, state: &RobotState) {
    if state.current_station.is_none() {
        let _ = VIEW.set(host.attachments(), Holder::Entity(entity.id()), view_of(state).encode());
    }
}

fn put_hot(hot: LiveRobot) {
    PARKED_CACHE.set(None);
    if let Ok(mut table) = robots().lock() {
        table.insert(hot.entity.id(), hot);
    }
}

fn take_hot(entity: u32) -> Option<LiveRobot> {
    PARKED_CACHE.set(None);
    robots().lock().ok().and_then(|mut table| table.remove(&entity))
}

fn load_live(host: &mut dyn ServerHost, entity: EntityRef, dimension: &str) -> LiveRobot {
    let _ = take_touched(entity);
    let state = load_saved(host, entity);
    let mut hot = LiveRobot {
        entity,
        dimension: dimension.to_owned(),
        state,
        view: None,
        wearables: Vec::new(),
        nbt_seen: Some(bbce_nbt(host, entity)),
        parked: 0,
        visibility: ParkedVisibility::Pending,
        dirty: false,
    };
    hot.wearables = wearables_meta(&*host, &hot.state);
    sync_view(host, &mut hot);
    hot
}

fn ensure_robot_id(host: &mut dyn ServerHost, dimension: &str, state: &mut RobotState) {
    if state.robot_id > 0 && state.robot_id != NULL_ROBOT_ID {
        let id = state.robot_id;
        let _ = with_book_in(host, dimension, |book| book.register_robot(id));
        return;
    }
    let id = with_book_in(host, dimension, |book| {
        let id = book.next_robot_id();
        book.register_robot(id);
        id
    });
    state.robot_id = id;
}

/// Whether `key` names a station in `dimension`'s book that is claimed by `robot_id`.
fn station_is_bound(host: &mut dyn ServerHost, dimension: &str, key: StationKey, robot_id: i64) -> bool {
    if let Ok(books) = BOOKS.lock()
        && let Some(book) = books.get(dimension)
    {
        return book.stations.get(&key).is_some_and(|station| station.robot_id == robot_id);
    }
    let book = load_book_in(host, dimension);
    book.stations.get(&key).is_some_and(|station| station.robot_id == robot_id)
}

// ---------------------------------------------------------------------------------------
// Public access for 27/28 and the commands
// ---------------------------------------------------------------------------------------

pub fn robots_snapshot(host: &mut dyn ServerHost) -> Vec<(u32, EntityRef, RobotState, [f64; 3])> {
    robots_snapshot_entries(host, None)
        .into_iter()
        .map(|(id, entity, state, pos)| (id, entity, state, pos.unwrap_or([0.0; 3])))
        .collect()
}

/// Loaded robots in one dimension, for packages 27 and 28. `pos` is the box centre (`None` when
/// the host's current level is not `dimension`, because `EntityRef::position` only reads the
/// active level).
pub fn robots_snapshot_in(
    host: &mut dyn ServerHost,
    dimension: &str,
) -> Vec<(EntityRef, RobotState, Option<[f64; 3]>)> {
    robots_snapshot_entries(host, Some(dimension))
        .into_iter()
        .map(|(_, entity, state, pos)| (entity, state, pos))
        .collect()
}

fn robots_snapshot_entries(
    host: &mut dyn ServerHost,
    dimension: Option<&str>,
) -> Vec<(u32, EntityRef, RobotState, Option<[f64; 3]>)> {
    let entries: Vec<(u32, EntityRef, String)> = robots()
        .lock()
        .map(|table| {
            table
                .values()
                .filter(|hot| dimension.is_none_or(|wanted| hot.dimension == wanted))
                .map(|hot| (hot.entity.id(), hot.entity, hot.dimension.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for (id, entity, dimension) in entries {
        if let Some(hot) = take_hot(id) {
            let mut hot = hot;
            if take_touched(entity) {
                hot.state = load_saved(host, entity);
                hot.wearables = wearables_meta(&*host, &hot.state);
                hot.dirty = false;
            }
            let pos = hot
                .entity
                .position(&*host)
                .map(|pos| [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]]);
            let _ = dimension;
            out.push((id, hot.entity, hot.state.clone(), pos));
            if hot.dirty {
                save_state(host, hot.entity, &hot.state);
                hot.dirty = false;
            }
            put_hot(hot);
        } else {
            let _ = entity;
        }
    }
    out
}

/// Charges (or checks) a robot's battery with BCCE's `receivePower` arithmetic. The returned
/// value is the accepted microMJ, matching `MjHandler::insert`. When `execute` is false nothing
/// is written and the answer is what would be accepted.
pub fn charge_robot(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    micro: i64,
    execute: bool,
) -> i64 {
    if micro <= 0 || !is_robot(&*host, entity) {
        return 0;
    }
    if !execute {
        return state_of(host, entity)
            .map(|mut state| state.battery.accept_micro(micro, false))
            .unwrap_or(0);
    }
    with_state(host, entity, |state| {
        let accepted = state.battery.accept_micro(micro, true);
        if accepted > 0 && state.ticks_charging <= 25 {
            state.ticks_charging += 5;
        }
        accepted
    })
}

pub fn find_entity(host: &mut dyn ServerHost, id: i64) -> Option<EntityRef> {
    if let Ok(table) = robots().lock() {
        for (entity_id, hot) in table.iter() {
            if hot.state.robot_id == id {
                return Some(hot.entity);
            }
        }
        for (entity_id, hot) in table.iter() {
            if i64::from(*entity_id) == id {
                return Some(hot.entity);
            }
        }
    }
    let entity = u32::try_from(id).ok().and_then(|id| host.entity(id))?;
    is_robot(&*host, entity).then_some(entity)
}

pub fn entity_by_robot_id(host: &mut dyn ServerHost, robot_id: i64) -> Option<EntityRef> {
    if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
        return None;
    }
    robots().lock().ok().and_then(|table| {
        table.values().find(|hot| hot.state.robot_id == robot_id).map(|hot| hot.entity)
    })
}

/// The robot id a station currently holds, if the station is registered for this dimension.
pub fn station_holder(host: &mut dyn ServerHost, dimension: &str, key: StationKey) -> Option<i64> {
    let book = book_snapshot_in(host, dimension);
    let station = book.station(key)?;
    (station.robot_id > 0 && station.robot_id != NULL_ROBOT_ID).then_some(station.robot_id)
}

/// The loaded robot docked at `key` (`DockingStationPipe.getStation().robotTaking()` plus the
/// `getDockingStation() == station` check).
pub fn docked_robot(
    host: &mut dyn ServerHost,
    dimension: &str,
    key: StationKey,
) -> Option<(EntityRef, RobotState)> {
    let robot_id = station_holder(host, dimension, key)?;
    let entity = loaded_in(dimension, robot_id)?;
    let state = state_of_in(host, dimension, entity)?;
    (state.current_station == Some(key)).then_some((entity, state))
}

pub fn station_state_in(
    host: &mut dyn ServerHost,
    dimension: &str,
    key: StationKey,
) -> StationState {
    if let Ok(books) = BOOKS.lock() && let Some(book) = books.get(dimension) {
        return book.station_state(key);
    }
    load_book_in(host, dimension).station_state(key)
}

pub fn ensure_station_in(host: &mut dyn ServerHost, dimension: &str, key: StationKey) {
    if BOOKS.lock().ok().is_some_and(|books| books.get(dimension).is_some_and(|book| book.stations.contains_key(&key))) {
        return;
    }
    with_book_in(host, dimension, |book| book.register_station(key));
}

/// `removeStation`: drops every station claim at `key`, clears the robot's references and returns
/// the robot id and whether it was the main station.
pub fn remove_station_in(
    host: &mut dyn ServerHost,
    dimension: &str,
    key: StationKey,
) -> Option<(i64, bool)> {
    let removed = with_book_in(host, dimension, |book| book.remove_station(key));
    if let Some((robot_id, _)) = removed
        && robot_id > 0
        && robot_id != NULL_ROBOT_ID
        && let Some(entity) = entity_by_robot_id(host, robot_id)
    {
        with_state_in(host, dimension, entity, |state| {
            if state.current_station == Some(key) {
                state.current_station = None;
                state.target = None;
                state.stalled_ticks = 0;
            }
            if state.linked_station == Some(key) {
                state.linked_station = None;
            }
            state.last_main_station = Some(key);
        });
    }
    removed
}

pub fn with_state<R>(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    edit: impl FnOnce(&mut RobotState) -> R,
) -> R {
    let dimension = host.dimension().to_owned();
    with_state_in(host, &dimension, entity, edit)
}

pub fn with_state_in<R>(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
    edit: impl FnOnce(&mut RobotState) -> R,
) -> R {
    let mut hot = match take_hot(entity.id()) {
        Some(hot) => hot,
        None => load_live(host, entity, dimension),
    };
    if take_touched(entity) {
        hot.state = load_saved(host, entity);
        hot.wearables = wearables_meta(&*host, &hot.state);
        hot.dirty = false;
    }
    hot.parked = 0;
    let before_view = view_of(&hot.state);
    let prior_home = hot.state.linked_station;
    let answer = edit(&mut hot.state);
    if prior_home.is_some() && (prior_home != hot.state.linked_station
        || before_view.board_index != view_of(&hot.state).board_index)
    {
        super::driver::forget(host, dimension, entity.id());
        if let Some(key)=hot.state.charger.take() {
            with_book_in(host,dimension,|b|b.release_dock(key,hot.state.robot_id));
            if hot.state.current_station==Some(key) { hot.state.current_station=None; }
        }
        if hot.state.job.work.is_some() || hot.state.job.returning {
            hot.state.target = None;
            hot.state.item_active = false;
        }
        hot.state.job = super::ai::Job { area: hot.state.job.area, ..Default::default() };
    }
    hot.wearables = wearables_meta(&*host, &hot.state);
    if view_of(&hot.state) != before_view {
        sync_view(host, &mut hot);
    }
    save_state(host, hot.entity, &hot.state);
    hot.dirty = false;
    put_hot(hot);
    answer
}

pub fn state_of(host: &mut dyn ServerHost, entity: EntityRef) -> Option<RobotState> {
    let dimension = host.dimension().to_owned();
    state_of_in(host, &dimension, entity)
}

pub fn state_of_in(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
) -> Option<RobotState> {
    if let Some(hot) = take_hot(entity.id()) {
        let mut hot = hot;
        if take_touched(entity) {
            hot.state = load_saved(host, entity);
            hot.wearables = wearables_meta(&*host, &hot.state);
            hot.dirty = false;
        }
        let state = hot.state.clone();
        put_hot(hot);
        return Some(state);
    }
    let hot = load_live(host, entity, dimension);
    let state = hot.state.clone();
    put_hot(hot);
    Some(state)
}

/// `bc robot move`: sets the straight-line target (the robot's box centre) and speed. The debug
/// move wakes the robot, as BCCE's main AI does when given a job; it never charges energy itself
/// (the AI pays per tick through `getEnergyCost`, package 27).
pub fn set_target(host: &mut dyn ServerHost, entity: EntityRef, target: [f64; 3], speed: f64) -> bool {
    if !target.iter().all(|value| value.is_finite()) || !speed.is_finite() || speed <= 0.0 {
        return false;
    }
    with_state(host, entity, |state| {
        state.target = Some(target);
        state.speed = speed;
        state.stalled_ticks = 0;
        state.asleep = false;
    });
    true
}

pub fn clear_target(host: &mut dyn ServerHost, entity: EntityRef) {
    with_state(host, entity, |state| {
        state.target = None;
        state.stalled_ticks = 0;
    });
}

pub fn set_battery(host: &mut dyn ServerHost, entity: EntityRef, units: i64) {
    with_state(host, entity, |state| state.battery.set_stored(units));
}

pub fn set_asleep(host: &mut dyn ServerHost, entity: EntityRef, asleep: bool) {
    with_state(host, entity, |state| state.asleep = asleep);
}

/// BCCE `EntityRobot.stationPosition`: the centre of the station's face.
pub fn station_center(key: StationKey) -> Option<[f64; 3]> {
    let side = key.side()?;
    let normal = crate::util::NORMAL[usize::from(side)];
    Some([
        f64::from(key.pos[0]) + 0.5 + f64::from(normal[0]) * 0.5,
        f64::from(key.pos[1]) + 0.5 + f64::from(normal[1]) * 0.5,
        f64::from(key.pos[2]) + 0.5 + f64::from(normal[2]) * 0.5,
    ])
}

/// BCCE `alignToStation`: horizontal faces aim two blocks out from the pipe; vertical faces turn
/// the yaw to the nearest quarter turn plus 180 degrees and keep the pitch.
fn station_aim(key: StationKey, center: [f64; 3], aim_yaw: f32, aim_pitch: f32) -> (f32, f32) {
    let Some(side) = key.side() else { return (aim_yaw, aim_pitch) };
    let normal = crate::util::NORMAL[usize::from(side)];
    if normal[1] == 0 {
        let target = [
            f64::from(key.pos[0] + normal[0] * 2),
            f64::from(key.pos[1]),
            f64::from(key.pos[2] + normal[2] * 2),
        ];
        let dx = target[0] - center[0].floor();
        let dy = target[1] - center[1].floor();
        let dz = target[2] - center[2].floor();
        let yaw = if dx != 0.0 || dz != 0.0 {
            (dz.atan2(dx).to_degrees() + 180.0) as f32
        } else {
            aim_yaw
        };
        let pitch = (-dy.atan2(dx.hypot(dz)).to_degrees()) as f32;
        (yaw, pitch)
    } else {
        ((aim_yaw / 90.0).floor() * 90.0 + 180.0, aim_pitch)
    }
}

/// Places the robot at `key`'s face centre, clears its movement and points it as BCCE's `dock`
/// does. Only the state/pose change; the book claim is made by the caller.
pub fn snap_to_station_in(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
    key: StationKey,
) -> bool {
    let Some(center) = station_center(key) else { return false };
    let (aim_yaw, aim_pitch) = match state_of_in(host, dimension, entity) {
        Some(state) => station_aim(key, center, state.aim_yaw, state.aim_pitch),
        None => station_aim(key, center, 0.0, 0.0),
    };
    let feet = [center[0], center[1] - ROBOT_HALF_SIZE, center[2]];
    with_state_in(host, dimension, entity, |state| {
        state.aim_yaw = aim_yaw;
        state.aim_pitch = aim_pitch;
        state.target = None;
        state.stalled_ticks = 0;
        state.current_station = Some(key);
    });
    let _ = entity.set_no_gravity(host, true);
    let _ = entity.set_no_physics(host, true);
    let _ = entity.teleport_to(host, feet, None);
    let _ = entity.set_rotation(host, aim_yaw, aim_pitch);
    let _ = entity.set_head_yaw(host, aim_yaw);
    true
}

/// `DockingStation.takeAsMain` + `robot.setMainStation` + `dock`.
pub fn take_station_as_main(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
    key: StationKey,
) -> bool {
    let Some(state) = state_of_in(host, dimension, entity) else { return false };
    let robot_id = state.robot_id;
    if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
        return false;
    }
    let taken = with_book_in(host, dimension, |book| {
        book.register_station(key);
        book.take_as_main(key, robot_id)
    });
    if !taken {
        return false;
    }
    let previous = state.linked_station;
    with_state_in(host, dimension, entity, |state| {
        if let Some(previous) = previous
            && previous != key
            && state.current_station == Some(previous)
        {
            state.current_station = None;
        }
        state.linked_station = Some(key);
        state.last_main_station = Some(key);
        state.main_station_released_manually = false;
    });
    snap_to_station_in(host, dimension, entity, key);
    true
}

/// `DockingStation.take`: reserve a station without making it the robot's home; the robot is
/// not docked yet.
pub fn reserve_station_for(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
    key: StationKey,
) -> bool {
    let Some(state) = state_of_in(host, dimension, entity) else { return false };
    let robot_id = state.robot_id;
    if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
        return false;
    }
    with_book_in(host, dimension, |book| {
        book.register_station(key);
        book.take_reserved(key, robot_id)
    })
}

/// `releaseMainStationForPlayer`: the station frees, the robot remembers it as its last home and
/// undocks, and will not silently reclaim it.
pub fn release_main_for_player(
    host: &mut dyn ServerHost,
    dimension: &str,
    key: StationKey,
    robot_id: i64,
) -> bool {
    if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
        return false;
    }
    with_book_in(host, dimension, |book| {
        book.register_station(key);
        book.release_main_for_player(key, robot_id);
        true
    });
    if let Some(entity) = entity_by_robot_id(host, robot_id) {
        with_state_in(host, dimension, entity, |state| {
            if state.current_station == Some(key) {
                state.current_station = None;
                state.target = None;
                state.stalled_ticks = 0;
            }
            if state.linked_station == Some(key) {
                state.linked_station = None;
            }
            state.last_main_station = Some(key);
            state.main_station_released_manually = true;
        });
    }
    true
}

/// The power the station asks for (`RobotStationPluggable.getPowerRequested`), in microMJ.
pub fn station_requested_micro(host: &mut dyn ServerHost, dimension: &str, key: StationKey) -> i64 {
    docked_robot(host, dimension, key)
        .map(|(_, state)| state.battery.requested_micro().min(crate::config::get().robot_charge))
        .unwrap_or(0)
}

/// The station's readable battery (`getStored`, `getCapacity`), in microMJ.
pub fn station_battery_micro(host: &mut dyn ServerHost, dimension: &str, key: StationKey) -> (i64, i64) {
    match docked_robot(host, dimension, key) {
        Some((_, state)) => (
            super::core::robot_energy_to_micro_mj(state.battery.stored),
            super::core::robot_energy_to_micro_mj(state.battery.capacity),
        ),
        None => (0, super::core::robot_energy_to_micro_mj(crate::config::get().robot_capacity)),
    }
}

/// `RobotStationPluggable.receivePower` on the robot side, returning accepted microMJ. The state
/// attachment is the truth; the hot table is reloaded on the next tick, so a transaction that
/// rolls back leaves no half-written robot.
pub fn charge_from_station(
    host: &mut dyn ServerHost,
    dimension: &str,
    key: StationKey,
    micro: i64,
) -> Option<i64> {
    if micro <= 0 {
        return Some(0);
    }
    let (entity, _) = docked_robot(host, dimension, key)?;
    let mut state = read_state(host, entity);
    if state.current_station != Some(key) {
        return Some(0);
    }
    let request = state.battery.requested_micro().min(crate::config::get().robot_charge);
    if request <= 0 {
        return Some(0);
    }
    let accepted = state.battery.accept_micro(micro.min(request), true);
    if accepted > 0 {
        if state.ticks_charging <= 25 {
            state.ticks_charging += 5;
        }
        write_state(host, entity, &state);
        publish_view(host, entity, &state);
        mark_touched(entity);
    }
    Some(accepted)
}

/// Spawns a robot whose box centre is the block `pos`'s centre (`pos + [0.5, 0.5, 0.5]`).
pub fn spawn(host: &mut dyn ServerHost, pos: [i32; 3], board: &str, energy: i64, awake: bool) -> Option<u32> {
    let dimension = host.dimension().to_owned();
    let center = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let id = summon_centered(host, &dimension, center)?;
    let entity = host.entity(id)?;
    with_state(host, entity, |state| {
        state.board_id = board_by_key(board).id.to_owned();
        state.battery.set_stored(energy);
        state.asleep = !awake;
        state.target = None;
        state.speed = crate::config::get().robot_speed;
    });
    Some(id)
}

/// Summons a robot at a box centre (feet are 0.25 below it). The join hook assigns the robot id
/// and saves the default state; the caller then sets the full state.
pub fn summon_centered(
    host: &mut dyn ServerHost,
    dimension: &str,
    center: [f64; 3],
) -> Option<u32> {
    let feet = [center[0], center[1] - ROBOT_HALF_SIZE, center[2]];
    host.summon(dimension, KIND, feet, Compound::new())
}

pub fn clear_all(host: &mut dyn ServerHost) {
    PARKED_CACHE.set(None);
    let ids: Vec<u32> = robots()
        .lock()
        .map(|table| table.keys().copied().collect())
        .unwrap_or_default();
    for id in ids {
        if let Some(entity) = host.entity(id) {
            let _ = entity.discard(host);
        }
    }
    if let Ok(mut table) = robots().lock() {
        table.clear();
    }
}

// ---------------------------------------------------------------------------------------
// Hooks
// ---------------------------------------------------------------------------------------

fn remember_hostile(dimension: &str, entity: u32, kind: Hostile) {
    if let Ok(mut map) = HOSTILE.lock() {
        map.insert((dimension.to_owned(), entity), kind);
    }
}

fn forget_hostile(dimension: &str, entity: u32) {
    if let Ok(mut map) = HOSTILE.lock() {
        map.remove(&(dimension.to_owned(), entity));
    }
}

pub fn joined(host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) {
    if event.kind != KIND {
        if event.kind == "minecraft:falling_block" {
            remember_hostile(event.dimension, event.entity, Hostile::FallingBlock);
        } else if host.entity_type_is_enemy(event.kind) {
            remember_hostile(event.dimension, event.entity, Hostile::Enemy);
        }
        return;
    }
    let Some(entity) = host.entity(event.entity) else { return };
    let _ = entity.set_no_gravity(host, true);
    let _ = entity.set_no_physics(host, true);
    let _ = entity.set_silent(host, true);
    if let Some(mob) = host.mob(entity) {
        let _ = mob.set_persistence_required(host);
        let _ = mob.set_no_ai(host, true);
    }
    let dimension = event.dimension.to_owned();
    let mut state = load_saved(host, entity);
    ensure_robot_id(host, &dimension, &mut state);
    // BCCE keeps `linkedStationIndex`/`dockingStationIndex` across a dimension change and resolves
    // them through the current level's registry. Keep the saved coordinates here too: in another
    // dimension they resolve to no station (runtime lookups use the current book), and on
    // returning to the original level the main/docked station is found again.
    let _ = entity.set_rotation(host, state.aim_yaw, state.aim_pitch);
    let mut hot = LiveRobot {
        entity,
        dimension,
        state,
        view: None,
        wearables: Vec::new(),
        nbt_seen: Some(bbce_nbt(host, entity)),
        parked: 0,
        visibility: ParkedVisibility::Pending,
        dirty: false,
    };
    hot.wearables = wearables_meta(&*host, &hot.state);
    save_state(host, hot.entity, &hot.state);
    sync_view(host, &mut hot);
    put_hot(hot);
}

pub fn left(host: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>) {
    if event.kind != KIND {
        forget_hostile(event.dimension, event.entity);
        return;
    }
    forget_hostile(event.dimension, event.entity);
    let dimension = event.dimension.to_owned();
    if let Some(mut hot) = take_hot(event.entity) {
        let robot_id = hot.state.robot_id;
        let docked = hot.state.current_station;
        if let Some(key) = docked { super::station::refresh(&dimension, key.pos); }
        let was_loaded = robot_id > 0
            && robot_id != NULL_ROBOT_ID
            && book_snapshot_in(host, &dimension).loaded.contains(&robot_id);
        if was_loaded {
            with_book_in(host, &dimension, |book| book.unload_robot(robot_id, docked));
        }
        if hot.dirty {
            save_state(host, hot.entity, &hot.state);
            hot.dirty = false;
        }
    }
}

pub fn level_unloaded(dimension: &str) {
    PARKED_CACHE.set(None);
    let mut gone = Vec::new();
    if let Ok(mut table) = robots().lock() {
        gone.extend(table.values().filter(|hot| hot.dimension == dimension).map(|hot| hot.entity.id()));
        table.retain(|_, hot| hot.dimension != dimension);
    }
    if let Ok(mut convert) = CONVERT.lock() {
        for id in gone {
            convert.remove(&id);
        }
    }
    if let Ok(mut map) = HOSTILE.lock() {
        map.retain(|(dim, _), _| dim != dimension);
    }
    forget_book(dimension);
}

/// 只有已知的整组都进入停靠休眠时，才让宿主跳过整批 Pre。
/// 表为空仍走原来的实体发现路径（tick_pre 可以补入尚无热状态的实体）。
pub fn all_parked() -> bool {
    if let Some(answer)=PARKED_CACHE.get() {return answer}
    let table = robots().lock().unwrap();
    let answer=!table.is_empty() && table.values().all(|hot| hot.parked > 0);
    PARKED_CACHE.set(Some(answer));
    answer
}

thread_local! {
    static PARKED_CACHE: Cell<Option<bool>> = const {Cell::new(None)};
}

/// 原版容器的正常事务提交只登记唤醒，不在通知里递归抽取。兼顾双箱远半边。
pub struct ToolSupply;
#[mod_api::horizon_part]
impl BlockPart for ToolSupply {
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        let p = [event.pos.x,event.pos.y,event.pos.z];
        let dim = host.dimension();
        for r in robots().lock().unwrap().values_mut() {
            if r.parked > 0 && r.dimension == dim
                && r.state.current_station.is_some_and(|k| super::ai::distance(k.pos,p)<=2)
            {
                r.parked=1;
            }
        }
    }
}

#[derive(Clone, Copy)]
enum ParkedVisibility {
    Pending,
    Sleeping(i32),
    Checked,
}

/// 静默写槽不触发 contents_changed。保持 40 刻的兜底复查，空库存不进 tick_robot。
pub fn parked_tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str, now:i64) {
    let sleeping = all_parked();
    let mut verify = Vec::new();
    let due: Vec<_> = robots().lock().unwrap().values_mut().filter_map(|hot| {
        if hot.parked == 0 || hot.dimension != dimension { return None; }
        // 整组休眠期间，首次原生更新会消费 effects_dirty。以实体年龄的
        // 实际变化为准，区块暂停、其它实体唤醒时不推断它已经 tick。
        if sleeping && hot.view.is_some_and(|view| view.docked) {
            match hot.visibility {
                ParkedVisibility::Pending => {
                    if let Some(age) = hot.entity.tick_count(&*host) {
                        hot.visibility = ParkedVisibility::Sleeping(age);
                    }
                }
                ParkedVisibility::Sleeping(age) => {
                    if hot.entity.tick_count(&*host).is_some_and(|now| now != age) {
                        verify.push(hot.entity);
                        hot.visibility = ParkedVisibility::Checked;
                    }
                }
                ParkedVisibility::Checked => {}
            }
        }
        hot.parked -= 1;
        if hot.parked != 0 {return None}
        Some((hot.entity, hot.state.current_station?, board_by_id(&hot.state.board_id).key))
    }).collect();
    for entity in verify {
        if entity.is_invisible(&*host) == Some(false) {
            let _ = entity.set_invisible(host, true);
        }
    }
    if due.is_empty() {return}
    PARKED_CACHE.set(None);
    for (entity, key, board) in due {
        let Some(center) = station_center(key) else { continue };
        if level.entity_ticking(&*host, center.map(|v| v.floor() as i32)) != Some(true) {
            continue;
        }
        if super::logistics::signal(dimension,now,key.pos,super::logistics::GOTO).is_some() {
            let _ = tick_robot(host,dimension,entity.id());
            continue;
        }
        if !super::processor::permitted(dimension,entity.id(),now) { continue }
        // 提取会触发库存通知，调用期间不持有热表锁。
        let item = super::driver::equip(dimension,now,host,level,key.pos,board,None);
        let mut table=robots().lock().unwrap();
        let Some(hot)=table.get_mut(&entity.id()) else {continue};
        if let Some(item)=item {
            hot.state.item_in_use=Some(item);
            hot.dirty=true;
            drop(table);
            let _ = tick_robot(host,dimension,entity.id());
        } else {
            hot.parked=40;
        }
    }
}

pub fn tick_pre(host: &mut dyn ServerHost, event: &mut EntityTickPreEvent<'_>) -> Flow {
    if event.kind != KIND {
        return Flow::Continue;
    }
    event.cancelled = true;
    if robots().lock().unwrap().get(&event.entity).is_some_and(|hot| hot.parked > 0 && hot.dimension == event.dimension) {
        return Flow::Cancel;
    }
    tick_robot(host, event.dimension, event.entity)
}

fn tick_robot(host: &mut dyn ServerHost, dimension: &str, id: u32) -> Flow {
    super::profile::mark(host,"begin");
    let Some(entity) = host.entity(id) else {
        return Flow::Cancel;
    };
    let dimension = dimension.to_owned();
    let mut hot = match take_hot(id) {
        Some(hot) => hot,
        None => load_live(host, entity, &dimension),
    };
    if crate::config::get().robot_trace {
        crate::util::log(host, format_args!("[BCCE/Robot] id={} board={} battery={} asleep={} station={:?}",
            hot.state.robot_id, hot.state.board_id, hot.state.battery.stored, hot.state.asleep, hot.state.linked_station));
    }
    if let Some(living) = host.living(entity)
        && living.health(&*host).is_some_and(|health| health <= 0.0)
    {
        // The vanilla mob tick would run tickDeath and remove the body after its death
        // animation. Our tick is cancelled, and BCCE's robot is discarded as soon as it dies,
        // so discard here. `living_drops` already released the registry claims when `/kill`
        // landed the fatal blow.
        let _ = entity.discard(host);
        take_touched(entity);
        drop(hot);
        return Flow::Cancel;
    }
    if take_touched(entity) {
        hot.state = load_saved(host, entity);
        hot.wearables = wearables_meta(&*host, &hot.state);
        hot.dirty = false;
    }
    if take_convert(id) {
        let state = hot.state.clone();
        convert_to_items(host, &dimension, entity, &state);
        drop(hot);
        return Flow::Cancel;
    }

    let mut energy_only = !hot.dirty && in_flight(&hot.state) && hot.state.ticks_charging == 0;
    let lost = hot.state.battery.tick_loss();
    if lost != 0 {
        hot.dirty = true;
    }
    if hot.state.ticks_charging > 0 {
        hot.state.ticks_charging -= 1;
        hot.dirty = true;
    }

    super::profile::mark(host,"prepare");
    let effect = if hot.state.linked_station.is_some_and(|key| station_is_bound(host,&dimension,key,hot.state.robot_id)) {
        super::driver::tick(host,&dimension,entity,&mut hot.state,&mut hot.dirty,&mut hot.parked)
    } else { None };
    super::profile::mark(host,"ai");
    let docked_here = hot
        .state
        .current_station
        .filter(|key| station_is_bound(host, &dimension, *key, hot.state.robot_id));
    if let Some(key) = docked_here
        && let Some(center) = station_center(key)
    {
        let feet = [center[0], center[1] - ROBOT_HALF_SIZE, center[2]];
        let off = entity
            .position(&*host)
            .is_some_and(|pos| (0..3).any(|axis| (pos[axis] - feet[axis]).abs() > 1.0e-6));
        if off {
            let _ = entity.teleport_to(host, feet, None);
        }
    }

    if !hot.state.asleep
        && hot.state.current_station.is_none()
        && let Some(target) = hot.state.target
    {
        if let Some(pos) = entity.position(&*host) {
            let center = [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]];
            let delta: [f64; 3] = std::array::from_fn(|axis| target[axis] - center[axis]);
            let distance = delta.iter().map(|value| value * value).sum::<f64>().sqrt();
            let speed = if hot.state.speed > 0.0 { hot.state.speed } else { crate::config::get().robot_speed };
            let arrived;
            let next_center;
            if distance <= 0.05 {
                next_center = target;
                arrived = true;
            } else {
                let step = step_toward(center, target, speed);
                next_center = step.pos;
                arrived = step.arrived;
            }
            let dx = delta[0];
            let dy = delta[1];
            let dz = delta[2];
            let mut aim_yaw = hot.state.aim_yaw;
            let mut aim_pitch = hot.state.aim_pitch;
            if dx != 0.0 || dz != 0.0 {
                aim_yaw = (dz.atan2(dx).to_degrees() + 180.0) as f32;
            }
            let horizontal = dx.hypot(dz);
            if horizontal != 0.0 || dy != 0.0 {
                aim_pitch = (-dy.atan2(horizontal).to_degrees()) as f32;
            }
            let aim_changed = (hot.state.aim_yaw - aim_yaw).abs() > 1.0e-4
                || (hot.state.aim_pitch - aim_pitch).abs() > 1.0e-4;
            if aim_changed {
                energy_only = false;
                hot.state.aim_yaw = aim_yaw;
                hot.state.aim_pitch = aim_pitch;
                hot.dirty = true;
            }
            let feet = [next_center[0], next_center[1] - ROBOT_HALF_SIZE, next_center[2]];
            if (center[0] - next_center[0]).abs() > 1.0e-9
                || (center[1] - next_center[1]).abs() > 1.0e-9
                || (center[2] - next_center[2]).abs() > 1.0e-9
            {
                let _ = entity.teleport_to(host, feet, None);
            }
            if aim_changed {
                let _ = entity.set_rotation(host, aim_yaw, aim_pitch);
                let _ = entity.set_head_yaw(host, aim_yaw);
            }
            if arrived {
                hot.state.target = None;
                hot.state.stalled_ticks = 0;
                hot.dirty = true;
            }
        }
    }

    super::profile::mark(host,"move");
    sync_view(host, &mut hot);
    if hot.dirty {
        if energy_only && in_flight(&hot.state) {
            super::profile::mark(host,"energy_begin");
            let _ = FLIGHT_ENERGY.set(host.attachments(), Holder::Entity(id), hot.state.battery.stored);
        } else {
            super::profile::mark(host,"save_begin");
            save_state(host, hot.entity, &hot.state);
        }
        hot.dirty = false;
    }
    super::profile::mark(host,"sync");
    put_hot(hot);
    if let Some(effect) = effect { super::driver::apply(host,&dimension,entity,effect); }
    super::profile::mark(host,"end");
    Flow::Cancel
}

pub fn size(host: &dyn Host, event: &mut EntitySizeEvent<'_>) {
    if is_robot(host, event.entity) {
        event.size.copy_from_slice(&SIZE);
    }
}

pub fn despawn(event: &mut MobDespawnEvent<'_>) {
    if event.kind == KIND {
        *event.result = Despawn::Deny;
    }
}

fn take_convert(entity: u32) -> bool {
    CONVERT.lock().ok().is_some_and(|mut queue| queue.remove(&entity))
}

fn convert_to_items(host: &mut dyn ServerHost, dimension: &str, entity: EntityRef, state: &RobotState) {
    let center = entity
        .position(&*host)
        .map(|pos| [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]])
        .unwrap_or([0.0; 3]);
    for stack in drops_for_state(host, dimension, state) {
        drop_at(host, dimension, center, stack);
    }
    let _ = entity.discard(host);
    take_touched(entity);
}

/// `Hooks::living_incoming_damage`: BCCE `EntityRobot.hurt`. Refuses sources with no causing
/// entity, falling blocks, enemies and a docked robot; bills the hit to the battery after the
/// wearables' armor reduction, or converts the robot to its drops when the battery cannot pay.
/// An absorbed hit reaches the engine as zero damage with no invulnerability ticks, so the hit
/// counts (hurt animation and `/damage`'s success) without touching the 1-point mob health; a
/// conversion that needs the server host (spawning drops, discarding) is queued for the next tick.
/// `/kill`'s `generic_kill` has no causing entity and is let through so `living_drops` runs.
pub fn living_incoming_damage(
    level: &mut dyn LevelRandomHost,
    event: &mut LivingIncomingDamageEvent<'_>,
) -> Flow {
    if event.kind != KIND || event.cancelled {
        return Flow::Continue;
    }
    if event.source.damage_type == "minecraft:generic_kill" {
        return Flow::Continue;
    }
    let Ok(entity_id) = u32::try_from(event.entity) else { return Flow::Continue };
    let Some(mut hot) = take_hot(entity_id) else { return Flow::Continue };
    if hot.state.current_station.is_some() {
        put_hot(hot);
        return Flow::Cancel;
    }
    let causing = event.source.causing;
    let damage_type = event.source.damage_type;
    let falling = matches!(
        damage_type,
        "minecraft:falling_block" | "minecraft:falling_anvil" | "minecraft:falling_stalactite"
    );
    let hostile = causing > 0
        && HOSTILE
            .lock()
            .ok()
            .is_some_and(|map| map.contains_key(&(hot.dimension.clone(), causing as u32)));
    if causing == 0 || falling || hostile {
        put_hot(hot);
        return Flow::Cancel;
    }
    let amount = event.container.new_damage();
    let energy = damage_units(amount, hot.wearables.iter().copied());
    if hot.state.battery.survives_hit(energy) {
        hot.state.battery.stored -= energy;
        // The hook only gets the level's attachment store, not a Host, so change the saved
        // compound's battery in place; the next tick re-saves the whole state from the hot table.
        patch_saved_battery(level, entity_id, &hot.state);
        let view = view_of(&hot.state);
        let _ = VIEW.set(level.attachments(), Holder::Entity(entity_id), view.encode());
        hot.view = Some(view);
        hot.dirty = true;
        put_hot(hot);
    } else {
        if let Ok(mut queue) = CONVERT.lock() {
            queue.insert(entity_id);
        }
        put_hot(hot);
    }
    event.container.set_new_damage(0.0);
    event.container.set_post_attack_invulnerability_ticks(0);
    Flow::Continue
}

fn patch_saved_battery(level: &mut dyn LevelRandomHost, entity: u32, state: &RobotState) {
    let store = level.attachments();
    if in_flight(state) {
        let _ = FLIGHT_ENERGY.set(store, Holder::Entity(entity), state.battery.stored);
        return;
    }
    if let Ok(Some(mut data)) = STATE.get_existing(store, Holder::Entity(entity)) {
        let mut battery = Compound::new();
        battery.insert("stored".into(), Tag::Long(state.battery.stored));
        battery.insert("capacity".into(), Tag::Long(state.battery.capacity));
        data.insert("battery".into(), Tag::Compound(battery));
        data.insert("chargeRemainder".into(), Tag::Long(state.battery.charge_remainder));
        let _ = STATE.set(store, Holder::Entity(entity), data);
    }
}

pub(super) fn can_manage(state: &RobotState, host: &dyn Host, player: PlayerRef) -> bool {
    if state.owner_id.is_empty() || state.owner_id == super::item::uuid_string(player.uuid()) {
        return true;
    }
    player.permission_level(host).unwrap_or(0) >= 2
}

fn drops_for_state(host: &mut dyn ServerHost, dimension: &str, state: &RobotState) -> Vec<ItemStack> {
    let token = if state.robot_id > 0 && state.robot_id != NULL_ROBOT_ID {
        with_book_in(host, dimension, |book| {
            let token = book.reserve_identity(
                state.robot_id,
                &state.owner_id,
                &state.owner_name,
                state.robot_id as u64,
            );
            book.kill_robot(state.robot_id);
            token
        })
    } else {
        with_book_in(host, dimension, |book| book.kill_robot(state.robot_id));
        String::new()
    };
    let mut drops = Vec::new();
    if let Some(stack) = super::item::packed_stack(host, state, Some(token)) {
        drops.push(stack);
    }
    if let Some(stack) = &state.item_in_use {
        drops.push(stack.clone());
    }
    for stack in state.cargo.iter().flatten() {
        drops.push(stack.clone());
    }
    for stack in &state.wearables {
        drops.push(stack.clone());
    }
    drops
}

fn dismantle_robot(host: &mut dyn ServerHost, dimension: &str, entity: EntityRef) {
    let Some(state) = state_of_in(host, dimension, entity) else { return };
    let center = entity
        .position(&*host)
        .map(|pos| [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]])
        .unwrap_or([0.0; 3]);
    if let Some(last) = state.wearables.last().cloned() {
        with_state_in(host, dimension, entity, |state| {
            state.wearables.pop();
        });
        drop_at(host, dimension, center, last);
        return;
    }
    if let Some(held) = state.item_in_use.clone() {
        with_state_in(host, dimension, entity, |state| {
            state.item_in_use = None;
        });
        drop_at(host, dimension, center, held);
        return;
    }
    // BCCE's `convertToItems` drops the packed robot plus its cargo and wearables separately.
    // The work package requires that taking a robot back with shift+wrench and placing it again
    // restores its inventory, so the packed item carries the robot state here. `/kill` keeps
    // BCCE's separate drops (`living_drops`).
    let token = if state.robot_id > 0 && state.robot_id != NULL_ROBOT_ID {
        with_book_in(host, dimension, |book| {
            let token = book.reserve_identity(
                state.robot_id,
                &state.owner_id,
                &state.owner_name,
                state.robot_id as u64,
            );
            book.kill_robot(state.robot_id);
            token
        })
    } else {
        with_book_in(host, dimension, |book| book.kill_robot(state.robot_id));
        String::new()
    };
    if let Some(stack) = super::item::packed_stack_with_state(host, &state, Some(token)) {
        drop_at(host, dimension, center, stack);
    }
    let _ = entity.discard(host);
    let _ = take_hot(entity.id());
    let _ = take_touched(entity);
}

fn drop_at(host: &mut dyn ServerHost, dimension: &str, center: [f64; 3], stack: ItemStack) {
    if let Some(level) = host.level(dimension) {
        let _ = level.spawn_item(host, center[0], center[1], center[2], stack, 10);
    }
}

pub fn is_wearable(host: &dyn Host, stack: &ItemStack) -> bool {
    armor_defense(host, stack).is_some()
}

pub fn interact(host: HostSide<'_>, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
    if event.kind != KIND {
        return None;
    }
    let stack = event.stack?;
    if stack.count() == 0 {
        return None;
    }
    match host {
        HostSide::Client(client) => {
            let player = client.local_player()?;
            if player.entity().is_shift_key_down(&*client) == Some(true)
                && (crate::core::wrench::is_wrench(&*client, stack) || stack.item().id(&*client)==super::processor::CONTROL)
            {
                Some(InteractionResult::Success)
            } else if is_wearable(&*client, stack) {
                Some(InteractionResult::Success)
            } else {
                None
            }
        }
        HostSide::Server(server) => {
            let player = server.players().acting_player()?;
            let entity = u32::try_from(event.entity).ok().and_then(|id| server.entity(id))?;
            if player.entity().is_shift_key_down(&*server) == Some(true)
                && stack.item().id(&*server)==super::processor::CONTROL {
                let state = state_of_in(server, event.dimension, entity)?;
                if !can_manage(&state, &*server, player) { return Some(InteractionResult::Fail); }
                return Some(super::processor::link(server, stack, super::processor::Link::Robot(state.robot_id)));
            }
            if player.entity().is_shift_key_down(&*server) == Some(true)
                && crate::core::wrench::is_wrench(&*server, stack)
            {
                let state = state_of_in(server, event.dimension, entity)?;
                if !can_manage(&state, &*server, player) {
                    return Some(InteractionResult::Fail);
                }
                dismantle_robot(server, event.dimension, entity);
                return Some(InteractionResult::SuccessServer);
            }
            if !is_wearable(&*server, stack) {
                return None;
            }
            let entity = u32::try_from(event.entity).ok().and_then(|id| server.entity(id))?;
            let state = state_of_in(server, event.dimension, entity)?;
            if state.wearables.len() >= MAX_WEARABLES {
                return None;
            }
            let mut one = stack.clone();
            let _ = one.set_count(1);
            let left = if stack.count() > 1 {
                let mut rest = stack.clone();
                let _ = rest.set_count(stack.count() - 1);
                Some(rest)
            } else {
                None
            };
            let living = server.living(player.entity())?;
            if living.set_hand_item(server, event.hand, left).is_ok() {
                with_state_in(server, event.dimension, entity, |state| {
                    state.wearables.push(one);
                });
                Some(InteractionResult::SuccessServer)
            } else {
                None
            }
        }
    }
}

/// `Hooks::living_drops`: a robot's real death (`/kill`) drops the packed robot item and its
/// cargo, held item and wearables, then releases every registry claim.
pub fn living_drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    if event.kind != KIND {
        return;
    }
    let dimension = host.dimension().to_owned();
    let Some(entity) = host.entity(event.entity) else { return };
    let Some(state) = state_of_in(host, &dimension, entity) else { return };
    let drops = drops_for_state(host, &dimension, &state);
    let center = entity
        .position(&*host)
        .map(|pos| [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]])
        .unwrap_or([0.0; 3]);
    event.drops.clear();
    for stack in drops {
        event.drops.push(ItemDrop::new(stack, center, [0.0; 3], 10));
    }
    let _ = take_hot(entity.id());
    let _ = take_touched(entity);
}

pub fn flush(host: &mut dyn ServerHost) {
    let dimension = host.dimension().to_owned();
    flush_in(host, &dimension);
}

pub fn flush_in(host: &mut dyn ServerHost, dimension: &str) {
    let ids: Vec<u32> = robots()
        .lock()
        .map(|table| table.values().filter(|hot| hot.dirty).map(|hot| hot.entity.id()).collect())
        .unwrap_or_default();
    for id in ids {
        if let Some(mut hot) = take_hot(id) {
            save_state(host, hot.entity, &hot.state);
            hot.dirty = false;
            put_hot(hot);
        }
    }
    flush_book(host, dimension);
}

pub fn reset() {
    PARKED_CACHE.set(None);
    if let Ok(mut table) = robots().lock() {
        table.clear();
    }
    if let Ok(mut books) = BOOKS.lock() {
        books.clear();
    }
    if let Ok(mut touched) = TOUCHED.lock() {
        touched.clear();
    }
    if let Ok(mut map) = HOSTILE.lock() {
        map.clear();
    }
    if let Ok(mut convert) = CONVERT.lock() {
        convert.clear();
    }
}

/// 门查询不复制整本注册表，也不在持锁时进入宿主。
pub fn station_owner(dimension: &str, key: StationKey) -> Option<(i64, bool)> {
    let books = BOOKS.lock().ok()?;
    let station = books.get(dimension)?.station(key)?;
    Some((station.robot_id, station.is_main))
}

pub fn loaded_in(dimension: &str, robot_id: i64) -> Option<EntityRef> {
    robots().lock().ok()?.values()
        .find(|r| r.dimension == dimension && r.state.robot_id == robot_id)
        .map(|r| r.entity)
}

/// 处理器只取链接实体的编号与忙闲位，不复制物品、可穿戴物与整份机器人状态。
pub fn linked_jobs(dimension: &str, ids: &[i64]) -> Vec<(u32, bool)> {
    let Ok(table) = robots().lock() else { return Vec::new() };
    ids.iter().filter_map(|id| {
        let hot = table.values().find(|r| r.dimension == dimension && r.state.robot_id == *id)?;
        Some((hot.entity.id(), hot.state.job.work.is_some() || hot.state.job.returning))
    }).collect()
}


pub fn vacant_stations(dimension: &str) -> Vec<StationKey> {
    let books = BOOKS.lock().unwrap();
    let Some(book) = books.get(dimension) else {return Vec::new()};
    book.stations.iter().filter_map(|(&k,s)| (s.robot_id == NULL_ROBOT_ID).then_some(k)).collect()
}

// 仅在站点外观队列消费时读取，不复制物品、任务或站点表。
pub fn docked_view(dimension: &str, key: StationKey) -> Option<RobotView> {
    let table = robots().lock().ok()?;
    table.values().find_map(|r| {
        if r.dimension != dimension || r.state.current_station != Some(key) {return None}
        r.view.filter(|v| v.docked && v.dock_pos == key.pos && v.dock_side == key.side)
    })
}
