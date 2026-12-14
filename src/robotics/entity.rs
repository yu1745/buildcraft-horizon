//! The robot entity: a content-declared mob whose vanilla tick is cancelled and whose state lives
//! in the `buildcraftrobotics:robot` entity attachment (the saved truth), a per-entity table (the
//! tick's working copy), and the `buildcraftrobotics:robot_view` synced attachment (what the client
//! draws). Every state change is written to the attachment as it happens: the host saves entities
//! before `entity_leave_level`, `level_save` and `chunk_unload` fire, so none of those hooks can be
//! the only write point.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use super::core::{
    board_by_id, step_toward, Battery, RobotView, StationBook, StationKey, CARGO_SLOTS,
    DEFAULT_CAPACITY, MOVE_SPEED, NULL_ROBOT_ID, ROBOT_HALF_SIZE,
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
    pub cargo: [Option<ItemStack>; CARGO_SLOTS],
    pub wearables: Vec<ItemStack>,
    pub fluid: Option<FluidStack>,
    pub linked_station: Option<StationKey>,
    pub last_main_station: Option<StationKey>,
    pub current_station: Option<StationKey>,
    pub target: Option<[f64; 3]>,
    pub speed: f64,
    pub stalled_ticks: u32,
}

impl Default for RobotState {
    fn default() -> Self {
        Self {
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
            speed: MOVE_SPEED,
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
    state.board_id = text(data, "boardId").unwrap_or_default();
    state.robot_id = match data.get(&"robotId".into()) {
        Some(_) => long(data, "robotId"),
        None => NULL_ROBOT_ID,
    };
    if let Some(Tag::Compound(battery)) = data.get(&"battery".into()) {
        let capacity = long(battery, "capacity").max(0);
        let capacity = if capacity == 0 { DEFAULT_CAPACITY } else { capacity };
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
            if !(0..CARGO_SLOTS as i8).contains(&slot) {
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
        MOVE_SPEED
    };
    state.stalled_ticks = int(data, "bcStalled").max(0) as u32;
    state
}

pub static STATE: AttachmentType<Compound> = AttachmentType {
    namespace: MOD,
    name: STATE_NAME,
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |data| Ok(data.clone()), decode: |data| Ok(data.clone()) }),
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

fn load_book(host: &mut dyn ServerHost) -> StationBook {
    let bytes = BOOK.get_existing(host.attachments(), Holder::Level).ok().flatten().unwrap_or_default();
    StationBook::decode(&bytes).unwrap_or_default()
}

fn store_book(host: &mut dyn ServerHost, book: &StationBook) {
    let _ = BOOK.set(host.attachments(), Holder::Level, book.encode());
}

pub fn with_book<R>(host: &mut dyn ServerHost, edit: impl FnOnce(&mut StationBook) -> R) -> R {
    let mut book = load_book(host);
    let answer = edit(&mut book);
    store_book(host, &book);
    answer
}

pub fn book_snapshot(host: &mut dyn ServerHost) -> StationBook {
    load_book(host)
}

pub fn mark_touched(entity: EntityRef) {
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
    dirty: bool,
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
    let data = encode_state(&*host, state);
    let _ = STATE.set(host.attachments(), Holder::Entity(entity.id()), data);
}

fn load_saved(host: &mut dyn ServerHost, entity: EntityRef) -> RobotState {
    if let Some(data) = STATE.get_existing(host.attachments(), Holder::Entity(entity.id())).ok().flatten() {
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
    let view = view_of(&hot.state);
    if hot.view == Some(view) {
        return false;
    }
    hot.view = Some(view);
    let _ = VIEW.set(host.attachments(), Holder::Entity(hot.entity.id()), view.encode());
    true
}

fn put_hot(hot: LiveRobot) {
    if let Ok(mut table) = robots().lock() {
        table.insert(hot.entity.id(), hot);
    }
}

fn take_hot(entity: u32) -> Option<LiveRobot> {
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
        dirty: false,
    };
    sync_view(host, &mut hot);
    hot
}

fn ensure_robot_id(host: &mut dyn ServerHost, state: &mut RobotState) {
    if state.robot_id > 0 && state.robot_id != NULL_ROBOT_ID {
        let id = state.robot_id;
        let _ = with_book(host, |book| book.register_robot(id));
        return;
    }
    let id = with_book(host, |book| {
        let id = book.next_robot_id();
        book.register_robot(id);
        id
    });
    state.robot_id = id;
}

// ---------------------------------------------------------------------------------------
// Public access for 27/28 and the commands
// ---------------------------------------------------------------------------------------

pub fn robots_snapshot(host: &mut dyn ServerHost) -> Vec<(u32, EntityRef, RobotState, [f64; 3])> {
    let entries: Vec<(u32, EntityRef, String)> = robots()
        .lock()
        .map(|table| table.values().map(|hot| (hot.entity.id(), hot.entity, hot.dimension.clone())).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (id, entity, dimension) in entries {
        if let Some(hot) = take_hot(id) {
            let mut hot = hot;
            let pos = hot.entity.position(&*host).unwrap_or([0.0; 3]);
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

pub fn find_entity(host: &mut dyn ServerHost, id: i64) -> Option<EntityRef> {
    if let Ok(table) = robots().lock() {
        for (entity_id, hot) in table.iter() {
            if hot.state.robot_id == id || i64::from(*entity_id) == id {
                return Some(hot.entity);
            }
        }
    }
    let entity = u32::try_from(id).ok().and_then(|id| host.entity(id))?;
    is_robot(&*host, entity).then_some(entity)
}

pub fn with_state<R>(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    edit: impl FnOnce(&mut RobotState) -> R,
) -> R {
    let dimension = host.dimension().to_owned();
    let mut hot = match take_hot(entity.id()) {
        Some(hot) => hot,
        None => load_live(host, entity, &dimension),
    };
    if take_touched(entity) {
        hot.state = load_saved(host, entity);
        hot.dirty = false;
    }
    let before_view = view_of(&hot.state);
    let answer = edit(&mut hot.state);
    if view_of(&hot.state) != before_view {
        sync_view(host, &mut hot);
    }
    save_state(host, hot.entity, &hot.state);
    hot.dirty = false;
    put_hot(hot);
    answer
}

pub fn state_of(host: &mut dyn ServerHost, entity: EntityRef) -> Option<RobotState> {
    if let Some(hot) = take_hot(entity.id()) {
        let mut hot = hot;
        if take_touched(entity) {
            hot.state = load_saved(host, entity);
            hot.dirty = false;
        }
        let state = hot.state.clone();
        put_hot(hot);
        return Some(state);
    }
    let dimension = host.dimension().to_owned();
    let hot = load_live(host, entity, &dimension);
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

/// Spawns a robot whose box centre is the block `pos`'s centre (`pos + [0.5, 0.5, 0.5]`).
pub fn spawn(host: &mut dyn ServerHost, pos: [i32; 3], board: &str, energy: i64, awake: bool) -> Option<u32> {
    let dimension = host.dimension().to_owned();
    let center = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let feet = [center[0], center[1] - ROBOT_HALF_SIZE, center[2]];
    let id = host.summon(&dimension, KIND, feet, Compound::new())?;
    let entity = host.entity(id)?;
    with_state(host, entity, |state| {
        state.board_id = board_by_id(board).id.to_owned();
        state.battery.set_stored(energy);
        state.asleep = !awake;
        state.target = None;
        state.speed = MOVE_SPEED;
    });
    Some(id)
}

pub fn clear_all(host: &mut dyn ServerHost) {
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

pub fn joined(host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) {
    if event.kind != KIND {
        return;
    }
    let Some(entity) = host.entity(event.entity) else { return };
    let _ = entity.set_no_gravity(host, true);
    let _ = entity.set_no_physics(host, true);
    let _ = entity.set_targetable(host, false);
    let _ = entity.set_silent(host, true);
    if let Some(mob) = host.mob(entity) {
        let _ = mob.set_persistence_required(host);
        let _ = mob.set_no_ai(host, true);
    }
    let dimension = event.dimension.to_owned();
    let mut state = load_saved(host, entity);
    ensure_robot_id(host, &mut state);
    let _ = entity.set_rotation(host, state.aim_yaw, state.aim_pitch);
    let mut hot = LiveRobot {
        entity,
        dimension,
        state,
        view: None,
        dirty: false,
    };
    save_state(host, hot.entity, &hot.state);
    sync_view(host, &mut hot);
    put_hot(hot);
}

pub fn left(host: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>) {
    if event.kind != KIND {
        return;
    }
    if let Some(mut hot) = take_hot(event.entity) {
        if hot.dirty {
            save_state(host, hot.entity, &hot.state);
            hot.dirty = false;
        }
    }
}

pub fn level_unloaded(dimension: &str) {
    if let Ok(mut table) = robots().lock() {
        table.retain(|_, hot| hot.dimension != dimension);
    }
}

pub fn tick_pre(host: &mut dyn ServerHost, event: &mut EntityTickPreEvent<'_>) -> Flow {
    if event.kind != KIND {
        return Flow::Continue;
    }
    event.cancelled = true;
    let id = event.entity;
    let Some(entity) = host.entity(id) else {
        return Flow::Cancel;
    };
    let dimension = event.dimension.to_owned();
    let mut hot = match take_hot(id) {
        Some(hot) => hot,
        None => load_live(host, entity, &dimension),
    };
    if take_touched(entity) {
        hot.state = load_saved(host, entity);
        hot.dirty = false;
    }

    let lost = hot.state.battery.tick_loss();
    if lost != 0 {
        hot.dirty = true;
    }
    if hot.state.ticks_charging > 0 {
        hot.state.ticks_charging -= 1;
        hot.dirty = true;
    }

    if !hot.state.asleep
        && hot.state.current_station.is_none()
        && let Some(target) = hot.state.target
    {
        if let Some(pos) = entity.position(&*host) {
            let center = [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]];
            let delta: [f64; 3] = std::array::from_fn(|axis| target[axis] - center[axis]);
            let distance = delta.iter().map(|value| value * value).sum::<f64>().sqrt();
            let speed = hot.state.speed.max(MOVE_SPEED);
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

    sync_view(host, &mut hot);
    if hot.dirty {
        save_state(host, hot.entity, &hot.state);
        hot.dirty = false;
    }
    put_hot(hot);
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

pub fn interact(_host: HostSide<'_>, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
    (event.kind == KIND).then_some(InteractionResult::SuccessServer)
}

pub fn flush(host: &mut dyn ServerHost) {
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
}

pub fn reset() {
    if let Ok(mut table) = robots().lock() {
        table.clear();
    }
}
