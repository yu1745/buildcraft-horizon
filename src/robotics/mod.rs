//! Work package 26: the robot entity, its rendering, inventory/energy/fluid state, movement and
//! docking stations. The host-independent rules live in [`core`]; everything that names a Horizon
//! type is in the sibling modules.

pub mod commands;
pub mod core;
pub mod entity;
pub mod render;

use mod_api::*;

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let key = r.entity_type_key(entity::KIND);
    entity::set_key(key);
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

pub fn level_save(host: &mut dyn ServerHost) {
    entity::flush(host);
}

pub fn server_stopping(host: &mut dyn ServerHost) {
    entity::flush(host);
}

pub fn server_stopped() {
    entity::reset();
}

pub fn level_unloaded(dimension: &str) {
    entity::level_unloaded(dimension);
}

pub fn client_tick(host: &mut dyn ClientHost) {
    render::client_tick(host);
}

pub fn client_reset() {
    render::reset();
}
