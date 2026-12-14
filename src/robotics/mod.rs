//! Work package 26: the robot entity, its rendering, inventory/energy/fluid state, movement and
//! docking stations. The host-independent rules live in [`core`]; everything that names a Horizon
//! type is in the sibling modules.

pub mod abilities;
pub mod commands;
pub mod core;
pub mod entity;
pub mod item;
pub mod render;
pub mod station;

use mod_api::*;

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let key = r.entity_type_key(entity::KIND);
    entity::set_key(key);
    item::register(r);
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

pub fn tick_listened(event: &mut EntityTickListenedEvent) {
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
    entity::reset();
    station::reset();
}

pub fn level_unloaded(dimension: &str) {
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
    station::block_changed(name, pos, is_pipe);
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    station::tick_level(host, level, name);
    entity::poll_external_nbt(host, name);
}

pub fn level_loaded(host: &mut dyn ServerHost, dimension: &str, now: i64) {
    entity::level_loaded(host, dimension, now);
}

pub fn drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    entity::living_drops(host, event);
}

pub fn register_model_properties(event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>) {
    item::register_model_properties(event);
}

pub fn model_property(event: &mut ItemModelRangePropertyEvent<'_>) {
    item::model_property(event);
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
