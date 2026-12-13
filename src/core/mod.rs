//! Work package 01: materials and basic items.
//!
//! The items live in `items` (ids and keys); the wrench's turn, the vanilla blocks it can turn and
//! the engines it turns live in `rotate`; the paintbrush's painting in `brush` and `paint`; the
//! map location and the fragile fluid shard in their own files; `laser` draws the beams that
//! packages 19, 22 and 24 use. `docs/wp01.md` says how to add an item and how the wrench answers a
//! machine.

pub mod data;
pub mod fragile;
pub mod items;
pub mod map_location;
pub mod rotate;
pub mod wrench;

use mod_api::*;

/// The map location's item model property: BCCE's `buildcraftcore:map_type` predicate.
pub const MAP_PROPERTY: &str = "buildcraftcore:map_type";

/// Registers this package's item keys and parts. From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    items::register(r);
    if let Some(key) = items::FRAGILE_KEY.get() {
        r.item_part(*key, fragile::Shard);
    }
    if let Some(key) = items::MAP_KEY.get() {
        r.item_part(*key, map_location::MapPart);
    }
    if let Some(key) = items::WRENCH_KEY.get() {
        r.item_part(*key, wrench::Wrench);
    }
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
