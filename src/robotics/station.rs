//! `RobotStationPluggable`: BCCE's docking station as a WP08 pipe pluggable.
//!
//! The station's identity, claims and bindings live in the dimension's station book
//! (`buildcraftrobotics:robots`), never in plug data. Plug data carries only the client-facing
//! derived robot appearance and the state byte (`none=0, available=1, reserved=2, linked=3`) which drives the model choice.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use super::core::{
    board_by_id, RobotView, StationKey, StationState, MAX_CHARGE_MICRO_PER_TICK, NULL_ROBOT_ID,
};
use super::entity;
use super::item;
use crate::energy::MjHandler;
use crate::transport::plug::{self, geom, Pipe, Pluggable};
use crate::util::Pos;

pub const ID: &str = "buildcraftrobotics:robot_station";
pub const ITEM: &str = "buildcraftrobotics:robot_station";

pub const MODEL_AVAILABLE: &str = "buildcraftrobotics:pluggables/robot_station";
pub const MODEL_RESERVED: &str = "buildcraftrobotics:pluggables/robot_station_reserved";
pub const MODEL_LINKED: &str = "buildcraftrobotics:pluggables/robot_station_linked";
const MODELS: &[&str] = &[MODEL_AVAILABLE, MODEL_RESERVED, MODEL_LINKED];

pub struct RobotStation {
    item: OnceLock<ItemKey>,
}

pub static ROBOT_STATION: RobotStation = RobotStation { item: OnceLock::new() };

fn state_byte(state: StationState) -> i8 {
    match state {
        StationState::None => 0,
        StationState::Available => 1,
        StationState::Reserved => 2,
        StationState::Linked => 3,
    }
}

pub fn state_of(data: &Compound) -> i8 {
    match data.get(&"state".into()) {
        Some(Tag::Byte(value)) => *value,
        Some(Tag::Int(value)) => *value as i8,
        _ => 0,
    }
}

fn set_state(data: &mut Compound, state: i8) {
    if state_of(data) != state {
        data.insert("state".into(), Tag::Byte(state));
    }
}

fn key_for(pos: Pos, side: usize) -> StationKey {
    StationKey::new(pos, Some(side as u8))
}

fn can_manage_robot(host: &mut dyn ServerHost, state: &entity::RobotState, player: PlayerRef) -> bool {
    if state.owner_id.is_empty() || state.owner_id == item::uuid_string(player.uuid()) {
        return true;
    }
    player.permission_level(&*host).unwrap_or(0) >= 2
}

/// Which station state number corresponds to the book's state for this key.
fn current_state(host: &mut dyn ServerHost, dimension: &str, key: StationKey) -> StationState {
    entity::station_state_in(host, dimension, key)
}

impl Pluggable for RobotStation {
    fn id(&self) -> &'static str {
        ID
    }

    fn item(&self) -> Option<ItemKey> {
        self.item.get().copied()
    }

    /// BCCE's `BOXES`: 4..12 across, 2..4.016 out from the face (Horizon's texel box is integral,
    /// so 4.016 rounds down to 4).
    fn bounding_box(&self, side: usize) -> geom::Box16 {
        geom::side_box(side, [4; 3], [12; 3], 2, 4)
    }

    fn blocking(&self) -> bool {
        true
    }

    fn ticking(&self) -> bool {
        false
    }

    fn models(&self) -> &'static [&'static str] {
        MODELS
    }

    fn create(&self) -> Compound {
        let mut data = Compound::new();
        data.insert("state".into(), Tag::Byte(1));
        data
    }

    fn draw(&self, draw: &mut dyn BlockEntityDrawContext, host: &dyn ClientHost, side: usize, data: &Compound) {
        let model = match state_of(data) {
            1 => MODEL_AVAILABLE,
            2 => MODEL_RESERVED,
            3 => MODEL_LINKED,
            _ => return,
        };
        crate::transport::plug::render::draw_model(draw, host, model, side);
        super::render::parked(draw, side, data);
    }

    fn tick(&self, pipe: &mut Pipe<'_>, data: &mut Compound) {
        let pos = pipe.pos();
        let side = pipe.side();
        let level = pipe.level();
        let host = pipe.host();
        let Some(name) = level.dimension().id(&*host) else { return };
        let key = key_for(pos, side);
        entity::ensure_station_in(host, &name, key);
        let state = current_state(host, &name, key);
        set_state(data, state_byte(state));
    }

    fn removed(&self, pipe: &mut Pipe<'_>, _data: &Compound) {
        let pos = pipe.pos();
        let side = pipe.side();
        let level = pipe.level();
        let host = pipe.host();
        let Some(name) = level.dimension().id(&*host) else { return };
        let key = key_for(pos, side);
        let _ = entity::remove_station_in(host, &name, key);
    }

    fn activate(&self, pipe: &mut Pipe<'_>, data: &mut Compound, player: PlayerRef) -> bool {
        let pos = pipe.pos();
        let side = pipe.side();
        let level = pipe.level();
        let host = pipe.host();
        let Some(name) = level.dimension().id(&*host) else { return false };
        let key = key_for(pos, side);
        let main_stack = ItemPlace::PlayerHand { player: player.uuid(), hand: Hand::Main }.stack(host);
        let off_stack = ItemPlace::PlayerHand { player: player.uuid(), hand: Hand::Off }.stack(host);
        let sneaking = player.is_secondary_use_active(&*host) == Some(true);
        if sneaking {
            let wrench = |stack: &Option<ItemStack>| {
                stack.as_ref().is_some_and(|stack| crate::core::wrench::is_wrench(&*host, stack))
            };
            if wrench(&main_stack) || wrench(&off_stack) {
                let book = entity::book_snapshot_in(host, &name);
                let Some(station) = book.station(key) else { return false };
                if !station.is_main {
                    return false;
                }
                let released = station.robot_id;
                let allowed = match entity::entity_by_robot_id(host, released) {
                    Some(entity) => entity::state_of_in(host, &name, entity)
                        .is_some_and(|state| can_manage_robot(host, &state, player)),
                    None => player.permission_level(&*host).unwrap_or(0) >= 2,
                };
                if !allowed {
                    return true;
                }
                let _ = entity::release_main_for_player(host, &name, key, released);
                set_state(data, state_byte(StationState::Available));
                return true;
            }
        }
        let chosen = match (main_stack, off_stack) {
            (Some(stack), _) if item::is_robot_item(&*host, &stack) => Some((Hand::Main, stack)),
            (_, Some(stack)) if item::is_robot_item(&*host, &stack) => Some((Hand::Off, stack)),
            _ => None,
        };
        let Some((hand, stack)) = chosen else { return false };
        if item::place_on_station(host, &name, key, player, hand, &stack) {
            let state = current_state(host, &name, key);
            set_state(data, state_byte(state));
        }
        true
    }

    fn mj(&self, at: BlockSide) -> Option<Box<dyn MjHandler>> {
        Some(Box::new(RobotStationMj { at }))
    }

    fn register(&self, registrar: &mut dyn Registrar) {
        let _ = self.item.set(registrar.item_key(ITEM));
    }
}

fn at_key(at: BlockSide) -> StationKey {
    StationKey::new(at.pos, at.side.map(|side| side as u8))
}

struct RobotStationMj {
    at: BlockSide,
}

impl MjHandler for RobotStationMj {
    fn requested(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        entity::station_requested_micro(host, &name, at_key(self.at))
    }


    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        entity::station_battery_micro(host, &name, at_key(self.at)).0
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else {
            return super::core::robot_energy_to_micro_mj(super::core::DEFAULT_CAPACITY);
        };
        entity::station_battery_micro(host, &name, at_key(self.at)).1
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, micro: i64) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let _ = MAX_CHARGE_MICRO_PER_TICK;
        entity::charge_from_station(host, &name, at_key(self.at), micro).unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------
// Pipe removal
// ---------------------------------------------------------------------------------------

/// Pipes that stopped being pipes. BCCE's `RobotStationPluggable.onRemove` removes the station
/// immediately; a chunk unloading does not report a block change, so a station in an unloaded
/// chunk is never put here.
static PENDING: LazyLock<Mutex<BTreeMap<(String, Pos), ()>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// `Hooks::block_changed`: a pipe appeared or disappeared at `pos`.
pub fn block_changed(name: &str, pos: Pos, is_pipe: bool) {
    let Ok(mut pending) = PENDING.lock() else { return };
    if is_pipe {
        pending.remove(&(name.to_owned(), pos));
    } else {
        pending.insert((name.to_owned(), pos), ());
    }
}

/// Called once per level tick: removes stations whose pipes are gone (at most one tick after the
/// block change, as BCCE does in the removal's side effects).
pub fn tick_level(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    refresh_views(host, level, name);
    // Every non-pipe block change in the level lands in `PENDING`; only the few that hit a
    // registered station matter. Take them out in one pass, read the station book once, and
    // drop the rest, so a builder or an explosion changing thousands of blocks costs one lookup
    // each instead of a copy of the book each.
    let entries: Vec<Pos> = match PENDING.lock() {
        Ok(mut pending) => {
            let mine: Vec<Pos> = pending.keys().filter(|(dim, _)| dim == name).map(|(_, pos)| *pos).collect();
            for pos in &mine {
                pending.remove(&(name.to_owned(), *pos));
            }
            mine
        }
        Err(_) => return,
    };
    if entries.is_empty() {
        return;
    }
    let book = entity::book_snapshot_in(host, name);
    let mut later = Vec::new();
    for pos in entries {
        let keys: Vec<StationKey> = book.stations.keys().filter(|key| key.pos == pos).copied().collect();
        if keys.is_empty() || plug::fittings(name, pos).is_some() {
            continue;
        }
        if !level.is_loaded(&*host, pos) {
            later.push(pos);
            continue;
        }
        for key in keys {
            let _ = entity::remove_station_in(host, name, key);
        }
    }
    if !later.is_empty()
        && let Ok(mut pending) = PENDING.lock()
    {
        for pos in later {
            pending.insert((name.to_owned(), pos), ());
        }
    }
}

// 登记表和插件只在变化时通知。取出队列后再读管道，避免持锁反向进入。
static VIEWS: LazyLock<Mutex<BTreeMap<String, std::collections::BTreeSet<Pos>>>> =
    LazyLock::new(Default::default);

pub fn refresh(name: &str, pos: Pos) {
    VIEWS.lock().unwrap().entry(name.to_owned()).or_default().insert(pos);
}

fn refresh_views(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let Some(queue) = VIEWS.lock().unwrap().remove(name) else { return };
    for pos in queue {
        let Some(mut f) = plug::fittings(name, pos) else { continue };
        let mut changed = false;
        for (side, part) in f.plugs.iter_mut().enumerate() {
            let Some(part) = part.as_mut().filter(|part| part.def.id() == ID) else { continue };
            let key = key_for(pos, side);
            entity::ensure_station_in(host, name, key);
            let value = state_byte(current_state(host, name, key));
            let appearance = entity::docked_view(name, key).map(|view| {
                let look = view.look();
                Tag::IntArray(vec![i32::from(view.board_index), view.aim_yaw.to_bits() as i32,
                    if look.overlays { i32::from(look.red) } else { -1 }])
            });
            if part.data.get(&"robotLook".into()) != appearance.as_ref() {
                let data = std::sync::Arc::make_mut(&mut part.data);
                if let Some(tag) = appearance {
                    data.insert("robotLook".into(), tag);
                } else {
                    data.remove(&"robotLook".into());
                }
                changed = true;
            }
            if state_of(&part.data) != value {
                set_state(std::sync::Arc::make_mut(&mut part.data), value);
                changed = true;
            }
        }
        if changed {
            plug::store(name, pos, &f);
            plug::write_one(host, level, name, pos);
        }
    }
}

pub fn reset() {
    VIEWS.lock().unwrap().clear();
    if let Ok(mut pending) = PENDING.lock() {
        pending.clear();
    }
}

/// The station item's block can only be placed on a pipe; no extra item part is needed beyond
/// WP08's pluggable placement path. Kept here for the public registration name.
pub fn station_item_name() -> &'static str {
    "item.buildcraftrobotics.robot_station"
}

#[allow(dead_code)]
fn _keep_types(_view: RobotView, _board: &super::core::Board) {
    let _ = board_by_id("");
    let _ = NULL_ROBOT_ID;
}
