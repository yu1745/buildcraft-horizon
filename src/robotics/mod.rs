//! Work package 26: the robot entity, its rendering, inventory/energy/fluid state, movement and
//! docking stations. The host-independent rules live in [`core`]; everything that names a Horizon
//! type is in the sibling modules.

mod charging;
mod fishing;
mod living;
pub mod logistics;
pub mod processor;
pub mod requests;
pub mod statements;
pub mod ai;
pub mod driver;
pub mod profile;
pub mod abilities;
pub mod commands;
pub mod core;
pub mod entity;
pub mod item;
pub mod render;
pub mod station;

use mod_api::*;

use self::core::{
    Battery, StationKey, StationState, BOARDS, CARGO_SLOTS, MAX_WEARABLES, NULL_ROBOT_ID,
    ROBOT_HALF_SIZE,
};

/// What WP27's AI reads between ticks: the robot's current box centre (when the host's active
/// level is the robot's level), the destination and whether the last move reached it.
#[derive(Clone, Debug)]
pub struct MovementState {
    pub pos: Option<[f64; 3]>,
    pub target: Option<[f64; 3]>,
    pub speed: f64,
    pub arrived: bool,
}

/// One station in the dimension's registry book, as WP28's planner finds it.
#[derive(Clone, Debug)]
pub struct StationInfo {
    pub dimension: String,
    pub key: StationKey,
    pub state: StationState,
    pub robot_id: i64,
    pub is_main: bool,
    pub manually_released: bool,
}

/// One loaded robot, as WP28's requesters find it.
#[derive(Clone, Debug)]
pub struct RobotInfo {
    pub entity: EntityRef,
    pub robot_id: i64,
    pub dimension: String,
    pub pos: Option<[f64; 3]>,
    pub board_id: String,
    pub energy: i64,
    pub capacity: i64,
    pub asleep: bool,
    pub item_active: bool,
    pub docked: Option<StationKey>,
    pub target: Option<[f64; 3]>,
    pub speed: f64,
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let key = r.entity_type_key(entity::KIND);
    entity::set_key(key);
    item::register(r);
    processor::register(r)?;
    statements::register();
    for block in ["minecraft:barrel", "minecraft:chest", "minecraft:trapped_chest"] {
        let key = r.block_key(block);
        r.block_part(key, entity::ToolSupply);
    }
    if let Some(robot_item) = item::robot_item_key() {
        r.item_part(robot_item, item::RobotItemPart);
    }
    r.entity_capability_before_game(&ENTITY_ITEMS, entity::KIND, |_, entity, ()| {
        Some(Box::new(abilities::RobotItems { entity }))
    });
    r.entity_capability(&ENTITY_FLUIDS, entity::KIND, |_, entity, _| {
        Some(Box::new(abilities::RobotFluids { entity }))
    });
    r.entity_capability(&ENTITY_ENERGY, entity::KIND, |_, entity, _| {
        Some(Box::new(abilities::RobotEnergy { entity }))
    });
    r.entity_capability(&abilities::ROBOT_MJ, entity::KIND, |_, entity, ()| {
        Some(Box::new(abilities::RobotMj { entity }))
    });
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Public API for WP27 (AI, boards, scheduling) and WP28 (zones, requesters, lists)
// ---------------------------------------------------------------------------------------

/// A robot's state (attachment truth copied out). `None` for anything that is not a live robot.
pub fn robot_state(host: &mut dyn ServerHost, entity: EntityRef) -> Option<entity::RobotState> {
    if !entity::is_robot(&*host, entity) {
        return None;
    }
    entity::state_of(host, entity)
}

/// Edits a robot's state under the state lock: the attachment, hot table and synced view are all
/// written before this returns. `None` when `entity` is not a live robot.
pub fn with_robot<R>(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    edit: impl FnOnce(&mut entity::RobotState) -> R,
) -> Option<R> {
    if !entity::is_robot(&*host, entity) {
        return None;
    }
    Some(entity::with_state(host, entity, edit))
}

/// Replaces a robot's whole state with `state` (normally one changed through `with_robot`).
pub fn commit_robot(host: &mut dyn ServerHost, entity: EntityRef, state: &entity::RobotState) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::with_state(host, entity, |current| *current = state.clone());
    true
}

/// Sets a straight-line movement destination (the box centre) and speed. The robot wakes; energy
/// is not charged here (BCCE's AI pays through `getEnergyCost`, package 27). A docked robot does
/// not move: call [`undock_robot`] first.
pub fn move_to(host: &mut dyn ServerHost, entity: EntityRef, target: [f64; 3], speed: f64) -> bool {
    entity::is_robot(&*host, entity) && entity::set_target(host, entity, target, speed)
}

/// The AI-facing name of [`move_to`].
pub fn set_destination(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    target: [f64; 3],
    speed: f64,
) -> bool {
    move_to(host, entity, target, speed)
}

/// Clears the current destination.
pub fn stop_robot(host: &mut dyn ServerHost, entity: EntityRef) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::clear_target(host, entity);
    true
}

/// The current position (box centre), destination and arrival flag. Arrival clears the target in
/// `entity_tick_pre`, so `arrived` is true once `target` is `None`.
pub fn movement_state(host: &mut dyn ServerHost, entity: EntityRef) -> Option<MovementState> {
    let state = robot_state(host, entity)?;
    let pos = entity
        .position(&*host)
        .map(|pos| [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]]);
    Some(MovementState {
        pos,
        target: state.target,
        speed: state.speed,
        arrived: state.target.is_none(),
    })
}

/// The four cargo slots, by slot index.
pub fn cargo(host: &mut dyn ServerHost, entity: EntityRef) -> Option<[Option<ItemStack>; CARGO_SLOTS]> {
    robot_state(host, entity).map(|state| state.cargo)
}

/// Puts up to `amount` of `stack` through the robot's `ENTITY_ITEMS` capability (`insert_any`,
/// merging into compatible slots before empty ones). Returns how many were accepted.
pub fn insert_cargo(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    stack: &ItemStack,
    amount: u32,
) -> u32 {
    if !entity::is_robot(&*host, entity) || amount == 0 {
        return 0;
    }
    let Some(cap) = entity.capability(host, &ENTITY_ITEMS, ()) else { return 0 };
    let resource = ItemResource::of(stack);
    host.transaction(|host, tx| Ok::<u32, ()>(cap.insert_any(host, tx, &resource, amount)))
        .unwrap_or(0)
}

/// Takes up to `amount` from cargo slot `slot` through the robot's `ENTITY_ITEMS` capability.
pub fn extract_cargo(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    slot: usize,
    amount: u32,
) -> Option<ItemStack> {
    if !entity::is_robot(&*host, entity) || amount == 0 {
        return None;
    }
    let cap = entity.capability(host, &ENTITY_ITEMS, ())?;
    let resource = cap.resource(host, slot)?;
    let want = amount.min(cap.amount(host, slot));
    let moved = host
        .transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, slot, &resource, want)))
        .unwrap_or(0);
    resource.to_stack(moved)
}

/// Sets (or clears) the robot's held item (`itemInUse`), saved and synced for 27; RenderRobot
/// never draws it.
pub fn set_held_item(host: &mut dyn ServerHost, entity: EntityRef, stack: Option<ItemStack>) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::with_state(host, entity, |state| state.item_in_use = stack);
    true
}

/// The robot's held item (`itemInUse`).
pub fn held_item(host: &mut dyn ServerHost, entity: EntityRef) -> Option<ItemStack> {
    robot_state(host, entity).and_then(|state| state.item_in_use)
}

/// Sets the `itemActive` flag (27's tool/weapon activation; not rendered by RenderRobot).
pub fn set_weapon_active(host: &mut dyn ServerHost, entity: EntityRef, active: bool) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::with_state(host, entity, |state| state.item_active = active);
    true
}

/// The robot's wearables (up to `MAX_WEARABLES`, armor or robot overlay items).
pub fn wearables(host: &mut dyn ServerHost, entity: EntityRef) -> Vec<ItemStack> {
    robot_state(host, entity).map(|state| state.wearables).unwrap_or_default()
}

/// Sets or removes one wearable slot. Only armor is accepted (BCCE's `IRobotOverlayItem` has no
/// test item in this pack). A slot at `len` appends; `None` removes it.
pub fn set_wearable(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    index: usize,
    stack: Option<ItemStack>,
) -> bool {
    if !entity::is_robot(&*host, entity) || index >= MAX_WEARABLES {
        return false;
    }
    if let Some(stack) = &stack
        && !entity::is_wearable(&*host, stack)
    {
        return false;
    }
    entity::with_state(host, entity, |state| match stack {
        Some(stack) if index < state.wearables.len() => {
            state.wearables[index] = stack;
            true
        }
        Some(stack) if index == state.wearables.len() && state.wearables.len() < MAX_WEARABLES => {
            state.wearables.push(stack);
            true
        }
        None if index < state.wearables.len() => {
            state.wearables.remove(index);
            true
        }
        _ => false,
    })
}

/// The robot's battery (stored, capacity, charge remainder).
pub fn robot_battery(host: &mut dyn ServerHost, entity: EntityRef) -> Option<Battery> {
    robot_state(host, entity).map(|state| state.battery)
}

/// Charges the robot with BCCE's `receivePower`: returns the accepted microMJ. `execute = false`
/// reports what would be accepted without writing.
pub fn charge_robot(host: &mut dyn ServerHost, entity: EntityRef, micro: i64, execute: bool) -> i64 {
    entity::charge_robot(host, entity, micro, execute)
}

/// Sets the sleep flag (`AIRobotSleep` / `AIRobotShutdown`); RenderRobot hides overlays while set.
pub fn set_asleep(host: &mut dyn ServerHost, entity: EntityRef, asleep: bool) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::set_asleep(host, entity, asleep);
    true
}

/// Changes the board by key or id and refreshes the synced view (texture choice).
pub fn set_robot_board(host: &mut dyn ServerHost, entity: EntityRef, board: &str) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    let Some(board) = BOARDS.iter().find(|candidate| candidate.id == board || candidate.key == board)
    else {
        return false;
    };
    let id = board.id.to_owned();
    entity::with_state(host, entity, |state| state.board_id = id);
    true
}

fn station_info(dimension: &str, station: &core::Station) -> StationInfo {
    StationInfo {
        dimension: dimension.to_owned(),
        key: station.key,
        state: station.state(true),
        robot_id: station.robot_id,
        is_main: station.is_main,
        manually_released: station.manually_released_id != NULL_ROBOT_ID,
    }
}

/// The station registered at `pos`'s `side` face in `dimension`, if any.
pub fn station_at(
    host: &mut dyn ServerHost,
    dimension: &str,
    pos: [i32; 3],
    side: u8,
) -> Option<StationInfo> {
    if side > 5 {
        return None;
    }
    let key = StationKey::new(pos, Some(side));
    let book = entity::book_snapshot_in(host, dimension);
    book.station(key).map(|station| station_info(dimension, station))
}

/// The render/claim state of the station at `pos`'s `side` face.
pub fn station_state(host: &mut dyn ServerHost, dimension: &str, pos: [i32; 3], side: u8) -> StationState {
    if side > 5 {
        return StationState::None;
    }
    entity::station_state_in(host, dimension, StationKey::new(pos, Some(side)))
}

/// Every station in `dimension`'s registry book.
pub fn stations_in(host: &mut dyn ServerHost, dimension: &str) -> Vec<StationInfo> {
    entity::book_snapshot_in(host, dimension)
        .stations
        .values()
        .map(|station| station_info(dimension, station))
        .collect()
}

/// The stations in chunk `(cx, cz)` of `dimension` (filtered over the registry book; `cx`/`cz`
/// are chunk coordinates, not block coordinates).
pub fn stations_in_chunk(
    host: &mut dyn ServerHost,
    dimension: &str,
    cx: i32,
    cz: i32,
) -> Vec<StationInfo> {
    stations_in(host, dimension)
        .into_iter()
        .filter(|station| (station.key.pos[0] >> 4) == cx && (station.key.pos[2] >> 4) == cz)
        .collect()
}

/// Makes the station at `pos`/`side` the robot's main home and docks the robot there.
pub fn take_station_as_main(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
    pos: [i32; 3],
    side: u8,
) -> bool {
    if side > 5 || !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::take_station_as_main(host, dimension, entity, StationKey::new(pos, Some(side)))
}

/// Temporarily reserves the station for the robot (not a main/home claim).
pub fn reserve_station(
    host: &mut dyn ServerHost,
    dimension: &str,
    entity: EntityRef,
    pos: [i32; 3],
    side: u8,
) -> bool {
    if side > 5 || !entity::is_robot(&*host, entity) {
        return false;
    }
    entity::reserve_station_for(host, dimension, entity, StationKey::new(pos, Some(side)))
}

/// Releases a non-main claim owned by `robot_id`; a main/home claim is only freed by
/// [`force_release_station`].
pub fn release_station(
    host: &mut dyn ServerHost,
    dimension: &str,
    pos: [i32; 3],
    side: u8,
    robot_id: i64,
) -> bool {
    if side > 5 {
        return false;
    }
    let key = StationKey::new(pos, Some(side));
    let released = entity::with_book_in(host, dimension, |book| book.release_dock(key, robot_id));
    if released
        && let Some(entity) = entity::entity_by_robot_id(host, robot_id)
    {
        entity::with_state_in(host, dimension, entity, |state| {
            if state.current_station == Some(key) {
                state.current_station = None;
                state.target = None;
                state.stalled_ticks = 0;
            }
        });
    }
    released
}

/// Frees the station even if it is a main/home claim, as a player's shift+wrench does. Returns
/// the robot id that owned it (`NULL_ROBOT_ID` when free). The robot remembers the coordinates
/// as its last main station and will not silently reclaim it.
pub fn force_release_station(
    host: &mut dyn ServerHost,
    dimension: &str,
    pos: [i32; 3],
    side: u8,
) -> i64 {
    if side > 5 {
        return NULL_ROBOT_ID;
    }
    let key = StationKey::new(pos, Some(side));
    let released = entity::with_book_in(host, dimension, |book| book.force_release(key));
    if released > 0 && released != NULL_ROBOT_ID
        && let Some(entity) = entity::entity_by_robot_id(host, released)
    {
        entity::with_state_in(host, dimension, entity, |state| {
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
    released
}

/// Clears the robot's current dock; a non-main claim is released, a main station stays home.
pub fn undock_robot(host: &mut dyn ServerHost, dimension: &str, entity: EntityRef) -> bool {
    if !entity::is_robot(&*host, entity) {
        return false;
    }
    let Some(state) = entity::state_of_in(host, dimension, entity) else { return false };
    let Some(key) = state.current_station else { return false };
    let robot_id = state.robot_id;
    entity::with_book_in(host, dimension, |book| {
        book.release_dock(key, robot_id);
    });
    entity::with_state_in(host, dimension, entity, |state| {
        state.current_station = None;
        state.target = None;
        state.stalled_ticks = 0;
    });
    true
}

/// The loaded entity for a robot id, if that robot is in the level.
pub fn robot_by_id(host: &mut dyn ServerHost, robot_id: i64) -> Option<EntityRef> {
    entity::entity_by_robot_id(host, robot_id)
}

/// Every loaded robot in `dimension`, with the fields 28's requester needs.
pub fn robots_in(host: &mut dyn ServerHost, dimension: &str) -> Vec<RobotInfo> {
    entity::robots_snapshot_in(host, dimension)
        .into_iter()
        .map(|(entity, state, pos)| RobotInfo {
            entity,
            robot_id: state.robot_id,
            dimension: dimension.to_owned(),
            pos,
            board_id: state.board_id.clone(),
            energy: state.battery.stored,
            capacity: state.battery.capacity,
            asleep: state.asleep,
            item_active: state.item_active,
            docked: state.current_station,
            target: state.target,
            speed: state.speed,
        })
        .collect()
}

pub fn tick_listened(event: &mut EntityTickListenedEvent) {
    // 即使全体停靠也要取消原生生物 tick，避免 effects_dirty 在首次更新时
    // 按药水状态覆盖共享隐身位。停站的 Pre 只取消，不进入 AI。
    event.listened = true;
}

pub fn tick_pre(host: &mut dyn ServerHost, event: &mut EntityTickPreEvent<'_>) -> Flow {
    entity::tick_pre(host, event)
}

pub fn joined(host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow {
    entity::joined(host, event);
    Flow::Continue
}

pub fn left(host: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>) {
    if event.kind == entity::KIND { driver::forget(host, event.dimension, event.entity); }
    entity::left(host, event);
}

pub fn size(host: &dyn Host, event: &mut EntitySizeEvent<'_>) {
    entity::size(host, event);
}

pub fn despawn(event: &mut MobDespawnEvent<'_>) {
    entity::despawn(event);
}

pub fn interact(host: HostSide<'_>, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
    entity::interact(host, event)
}

pub fn level_save(host: &mut dyn ServerHost, dimension: &str) {
    entity::flush_in(host, dimension);
}

pub fn server_stopping(host: &mut dyn ServerHost) {
    entity::flush(host);
}

pub fn server_stopped() {
    logistics::reset(None);
    processor::clear(None);
    driver::clear(None);
    entity::reset();
    station::reset();
}

pub fn level_unloaded(dimension: &str) {
    logistics::reset(Some(dimension));
    processor::clear(Some(dimension));
    driver::clear(Some(dimension));
    entity::level_unloaded(dimension);
    station::reset();
}

pub fn client_tick(host: &mut dyn ClientHost) {
    render::client_tick(host);
}

pub fn client_reset() {
    render::reset();
}

pub fn block_changed(name: &str, pos: [i32; 3], is_pipe: bool) {
    driver::block_changed(name,pos);
    station::block_changed(name, pos, is_pipe);
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    station::tick_level(host, level, name);
    if name=="minecraft:overworld" { profile::mark(host,"station"); }
    if let Some(tick) = level.game_time(&*host) {
        entity::parked_tick(host, level, name, tick as i64);
        entity::poll_external_nbt(host, name, tick as i64);
    }
}

pub fn level_loaded(host: &mut dyn ServerHost, dimension: &str, now: i64) {
    entity::level_loaded(host, dimension, now);
}

pub fn drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    entity::living_drops(host, event);
}

pub fn register_model_properties(event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>) {
    item::register_model_properties(event);
    event.properties.push("buildcraftrobotics:board".into());
}

pub fn model_property(event: &mut ItemModelRangePropertyEvent<'_>) {
    item::model_property(event);
    if event.property == "buildcraftrobotics:board" {
        let custom = crate::core::data::custom_data(event.stack);
        if let Some(Tag::String(id)) = custom.get(&"id".into()) {
            event.value = core::board_by_id(&id.to_string_lossy()).color_value();
        }
    }
}

pub fn creative_tab_contents(host: &mut dyn ClientHost, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    item::creative_tab_contents(host, event);
}

pub fn living_incoming_damage(
    level: &mut dyn LevelRandomHost,
    event: &mut LivingIncomingDamageEvent<'_>,
) -> Flow {
    entity::living_incoming_damage(level, event)
}

pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = *event.click;
    let Some(stack) = click.stack else { return Flow::Continue };
    let wrench = match &host {
        HostSide::Client(client) => crate::core::wrench::is_wrench(&**client, stack),
        HostSide::Server(server) => crate::core::wrench::is_wrench(&**server, stack),
    };
    if !wrench {
        return Flow::Continue;
    }
    let name = click.dimension.key().id();
    let is_pipe = match &host {
        HostSide::Client(client) => client
            .level(name)
            .and_then(|level| level.block_state(&**client, click.pos))
            .is_some_and(|state| state.block() == crate::transport::block_key()),
        HostSide::Server(server) => server
            .level(name)
            .and_then(|level| level.block_state(&**server, click.pos))
            .is_some_and(|state| state.block() == crate::transport::block_key()),
    };
    if is_pipe {
        *event.use_block = TriState::True;
    }
    Flow::Continue
}

/// 规划器提交闭区间。改区后作废上次搜索前沿和旧租约，飞行中的机器人先返航。
pub fn set_work_area(host: &mut dyn ServerHost, entity: EntityRef, area: Option<[[i32;3];2]>) -> bool {
    if area.is_some_and(|[lo,hi]| (0..3).any(|i| lo[i]>hi[i] || lo[i].abs_diff(hi[i])>=256)) {
        return false;
    }
    let Some(state)=robot_state(host,entity) else{return false};
    if state.job.area==area{return true}
    let dim = host.dimension().to_owned();
    driver::forget(host,&dim,entity.id());
    with_robot(host,entity,|s|{
        s.job=ai::Job{area,returning:s.current_station.is_none() && s.linked_station.is_some(),..Default::default()};
        s.target=None;
        s.item_active=false;
    }).is_some()
}
