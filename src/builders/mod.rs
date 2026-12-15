//! Work package 20: snapshots, the architect table and the electronic library.

pub mod architect;
pub mod architect_gui;
pub mod builder;
pub mod builder_gui;
pub mod client_snapshots;
pub mod ghost;
pub mod items;
pub mod library;
pub mod library_gui;
pub mod nbt_convert;
pub mod place;
pub mod robot;
pub mod rules;
pub mod scan_visual;
pub mod snapshot;
pub mod storage;
pub mod surface;
pub mod task;

use mod_api::*;

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    items::register(r)?;
    architect::register(r)?;
    library::register(r)?;
    builder::register(r)?;
    client_snapshots::register_payloads(r);
    scan_visual::register_payloads(r);
    Ok(())
}

pub fn level_loaded(host: &mut dyn ServerHost, dimension: &str) {
    storage::load(host, dimension);
    builder::level_loaded(dimension);
}

pub fn tick(host: &mut dyn ServerHost) {
    storage::tick(host);
    builder::world_tick(host);
}

pub fn client_tick(host: &mut dyn ClientHost) {
    client_snapshots::client_tick(host);
    scan_visual::client_tick();
    ghost::client_tick(host);
}

pub fn flush(host: &mut dyn ServerHost) {
    storage::flush(host);
}

/// A schematic item answers the click itself: the client claims it, so a chest's menu never
/// opens under it, and the server's `on_item_use_first` sees the one use.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    match host {
        HostSide::Client(client) => {
            if matches!(builder::redstone_module_click(HostSide::Client(client), event), Flow::Cancel) {
                return Flow::Cancel;
            }
            let Some(stack) = event.click.stack else { return Flow::Continue };
            if !items::is_schematic(stack) {
                return Flow::Continue;
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::True;
            event.cancelled = true;
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
        HostSide::Server(server) => {
            if matches!(builder::redstone_module_click(HostSide::Server(server), event), Flow::Cancel) {
                return Flow::Cancel;
            }
            let Some(stack) = event.click.stack else { return Flow::Continue };
            if !items::is_schematic(stack) {
                return Flow::Continue;
            }
            *event.use_block = TriState::False;
            *event.use_item = TriState::True;
            Flow::Continue
        }
    }
}

pub fn reset() {
    architect::reset();
    library::reset();
    client_snapshots::reset();
    scan_visual::reset();
    storage::reset();
    builder::reset();
    ghost::reset();
    builder_gui::client_reset();
}
pub mod quarry;
pub mod filler;
pub mod replacer;
