//! Work package 14: the factory's tank (`buildcraftfactory:tank`).
//!
//! BCCE merges the tanks stacked on one another into one fluid handler: filling goes in from the
//! bottom, draining comes out of the top, and gases do the opposite. The rules live in
//! `tank::column` with no Horizon type in them; `tank` puts them on the block entity's attachment
//! through work package 05's `store`, and `tank::gui` is the menu.

pub mod tank;

use mod_api::*;

/// From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    tank::register(r)
}

/// `Hooks::level_tick_post`: the tanks whose neighbours, contents or comparators changed.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    tank::tick(host, level, dimension);
}

/// `Hooks::block_changed`: a tank may have appeared, gone or lost its support.
pub fn block_changed(dimension: &str, pos: [i32; 3], old: BlockState, new: BlockState) {
    tank::block_changed(dimension, pos, old, new);
}

/// `Hooks::right_click_block`: a fluid container against a tank, with BCCE's advancement.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    tank::right_click_block(host, event)
}

/// `Hooks::level_unload`, `Hooks::server_stopped`.
pub fn unloaded(dimension: Option<&str>) {
    tank::unloaded(dimension)
}
