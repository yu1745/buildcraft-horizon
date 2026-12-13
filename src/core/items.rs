//! The items work package 01 owns: BCCE's `BCCoreItems` minus the ones another package ports.
//!
//! The wrench, the five gears, the paintbrush and its sixteen colours, the map location, the
//! redstone controlling module and the fragile fluid shard. Their models, textures, declarations
//! and names come from `tools/import-wp01`; this module keeps their ids and, once the mod
//! registers, their keys.

use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

/// `BCCoreItems.WRENCH`.
pub const WRENCH: &str = "buildcraftcore:wrench";
/// `BCCoreItems.GEAR_*`, in BCCE's registration order.
pub const GEARS: [&str; 5] = [
    "buildcraftcore:gears/gear_wood",
    "buildcraftcore:gears/gear_stone",
    "buildcraftcore:gears/gear_iron",
    "buildcraftcore:gears/gear_gold",
    "buildcraftcore:gears/gear_diamond",
];
/// `BCCoreItems.PAINT_BRUSH`: the clean brush.
pub const BRUSH_CLEAN: &str = "buildcraftcore:paintbrush/clean";
/// `DyeColor.values()`, the order `ItemByEnum.creatItems` registers the coloured brushes in.
pub const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray",
    "cyan", "purple", "blue", "brown", "green", "red", "black",
];
/// `BCCoreItems.MAP_LOCATION`.
pub const MAP_LOCATION: &str = "buildcraftcore:map_location";
/// `BCCoreItems.FRAGILE_FLUID_SHARD`.
pub const FRAGILE_FLUID_SHARD: &str = "buildcraftcore:fragile_fluid_shard";
/// `BCCoreItems.REDSTONE_CONTROL_MODULE`: the item only; installing it is work package 04's.
pub const REDSTONE_CONTROL_MODULE: &str = "buildcraftcore:redstone_control_module";

/// The wrench's key, set when the mod registers.
pub static WRENCH_KEY: OnceLock<ItemKey> = OnceLock::new();
/// The clean brush's key.
pub static BRUSH_CLEAN_KEY: OnceLock<ItemKey> = OnceLock::new();
/// The coloured brushes' keys, by `DYES`' index.
pub static BRUSH_KEYS: LazyLock<Mutex<Vec<ItemKey>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// The map location's key.
pub static MAP_KEY: OnceLock<ItemKey> = OnceLock::new();
/// The fragile fluid shard's key.
pub static FRAGILE_KEY: OnceLock<ItemKey> = OnceLock::new();

/// The key of the coloured brush for `dye` (`DYES`' index), once registered.
pub fn brush_key(dye: usize) -> Option<ItemKey> {
    BRUSH_KEYS.lock().ok()?.get(dye).copied()
}

/// `DYES`' index of a brush item's key, or `None` for the clean brush and for anything else.
pub fn dye_of(host: &dyn Host, item: ItemKey) -> Option<usize> {
    let key = item.id(host);
    DYES.iter().position(|dye| format!("buildcraftcore:paintbrush/{dye}") == key)
}

/// Whether `item` is the clean brush.
pub fn is_clean_brush(host: &dyn Host, item: ItemKey) -> bool {
    item.id(host) == BRUSH_CLEAN
}

/// Whether `item` is any paintbrush, clean or coloured.
pub fn is_brush(host: &dyn Host, item: ItemKey) -> bool {
    is_clean_brush(host, item) || dye_of(host, item).is_some()
}

/// Sets every key. Called from `register`.
pub fn register(r: &mut dyn Registrar) {
    let _ = WRENCH_KEY.set(r.item_key(WRENCH));
    let _ = BRUSH_CLEAN_KEY.set(r.item_key(BRUSH_CLEAN));
    let _ = MAP_KEY.set(r.item_key(MAP_LOCATION));
    let _ = FRAGILE_KEY.set(r.item_key(FRAGILE_FLUID_SHARD));
    let _ = r.item_key(REDSTONE_CONTROL_MODULE);
    for gear in GEARS {
        let _ = r.item_key(gear);
    }
    let mut brushes = BRUSH_KEYS.lock().unwrap();
    brushes.clear();
    brushes.extend(DYES.iter().map(|dye| r.item_key(&format!("buildcraftcore:paintbrush/{dye}"))));
}
