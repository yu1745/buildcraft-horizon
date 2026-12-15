//! Work package 01: materials and basic items.
//!
//! The items live in `items` (ids and keys); the wrench's turn, the vanilla blocks it can turn and
//! the engines it turns live in `rotate`; the paintbrush in `brush` (its wear) and `paint` (the
//! colour a block takes); the map location and the fragile fluid shard in their own files; `laser`
//! draws the beams that packages 19, 22 and 24 use. `docs/wp01.md` says how to add an item, how
//! the wrench answers a machine, and what a laser asks for.

pub mod brush;
pub mod data;
pub mod fragile;
pub mod items;
pub mod laser;
pub mod laser_test;
pub mod map_location;
pub mod marker;
pub mod paint;
pub mod rotate;
pub mod wrench;

use mod_api::*;

/// The map location's item model property: BCCE's `buildcraftcore:map_type` predicate.
pub const MAP_PROPERTY: &str = "buildcraftcore:map_type";

/// Registers this package's item keys and parts. From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    items::register(r);
    laser_test::register(r)?;
    if let Some(key) = items::FRAGILE_KEY.get() {
        r.item_part(*key, fragile::Shard);
    }
    if let Some(key) = items::MAP_KEY.get() {
        r.item_part(*key, map_location::MapPart);
    }
    if let Some(key) = items::WRENCH_KEY.get() {
        r.item_part(*key, wrench::Wrench);
    }
    if let Some(key) = items::BRUSH_CLEAN_KEY.get().copied() {
        r.item_part(key, brush::Brush);
    }
    for dye in 0..items::DYES.len() {
        if let Some(key) = items::brush_key(dye) {
            r.item_part(key, brush::Brush);
        }
    }
    marker::register(r)?;
    Ok(())
}

/// `Hooks::register_range_select_item_model_property`: the numeric properties this package's item
/// models dispatch on.
pub fn register_model_properties(event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>) {
    event.properties.push(MAP_PROPERTY.into());
}

/// `Hooks::item_model_range_property`: BCCE's `(8 - meta) / 8` for a recorded map location.
pub fn model_property(event: &mut ItemModelRangePropertyEvent<'_>) {
    if event.property == MAP_PROPERTY {
        event.value = map_location::kind(event.stack).picture_value();
    }
}

/// `Hooks::right_click_block`: a brush asks for the clicks that a bed, a sign, a shulker box or a
/// banner would take itself (`paint::override_block_use`).
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    paint::override_block_use(host, event)
}

/// The inventory slot a click's hand writes back to: the hotbar slot the player holds, or the off
/// hand's 40 (`Inventory`'s numbers, as `player_inventory_slots` gives them).
pub fn hand_slot(host: &dyn Host, player: &PlayerRef, hand: Hand) -> Option<u32> {
    match hand {
        Hand::Main => Some(player.selected_slot(host)? as u32),
        Hand::Off => Some(40),
    }
}
pub mod list;
