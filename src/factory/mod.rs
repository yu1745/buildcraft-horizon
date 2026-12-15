//! The factory machines: the tank, the distiller and the heat exchanger.
//!
//! BCCE's factory package holds the three machines of work packages 14 and 17. Their pure rules
//! stay out of Horizon's types (`tank::column`, `distiller::logic`, `heat_exchange::logic`,
//! `recipe`), and this module routes the game hooks to each machine's host layer.

pub mod distiller;
pub mod heat_exchange;
pub mod model;
pub mod recipe;
pub mod recipe_host;
pub mod tank;

use std::sync::atomic::{AtomicU64, Ordering};

use mod_api::*;

static VISUAL_TOKEN: AtomicU64 = AtomicU64::new(1);

/// State attachments (`VISIBLE`, `TOLD`) do not advance the client's `ModBlockEntity` revision, so
/// a block entity that rendered with `draw.keep()` would never redraw when they change. Merging a
/// changing token into the block entity's saved NBT sends its update tag and advances that revision.
pub(crate) fn bump_visual(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let mut data = Compound::new();
    crate::util::put(&mut data, "BcVisual", Tag::Long(VISUAL_TOKEN.fetch_add(1, Ordering::Relaxed) as i64));
    let _ = entity.merge_data(host, data);
}

/// From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    tank::register(r)?;
    distiller::register(r)?;
    heat_exchange::register(r)
}

/// `Hooks::level_tick_post`: the tanks whose neighbours, contents or comparators changed, and
/// the loaded distillers and heat exchangers.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    tank::tick(host, level, dimension);
    distiller::tick(host, level, dimension);
    heat_exchange::tick(host, level, dimension);
}

/// `Hooks::block_changed`: a machine may have appeared, gone or lost its support.
pub fn block_changed(dimension: &str, pos: [i32; 3], old: BlockState, new: BlockState) {
    tank::block_changed(dimension, pos, old, new);
    distiller::block_changed(dimension, pos, old, new);
    heat_exchange::block_changed(dimension, pos, old, new);
}

/// `Hooks::chunk_unload`: forget machines in a chunk that is no longer loaded.
pub fn chunk_unloaded(dimension: &str, chunk: [i32; 2]) {
    distiller::chunk_unloaded(dimension, chunk);
    heat_exchange::chunk_unloaded(dimension, chunk);
}

/// `Hooks::right_click_block`: a fluid container against a tank, distiller or heat exchanger,
/// and the heat exchanger's menu. The tank's own handler also awards its advancement.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    match host {
        HostSide::Client(client) => {
            if matches!(distiller::right_click_block(HostSide::Client(client), event), Flow::Cancel) {
                return Flow::Cancel;
            }
            if matches!(heat_exchange::right_click_block(HostSide::Client(client), event), Flow::Cancel) {
                return Flow::Cancel;
            }
            tank::right_click_block(HostSide::Client(client), event)
        }
        HostSide::Server(server) => {
            if matches!(distiller::right_click_block(HostSide::Server(&mut *server), event), Flow::Cancel) {
                return Flow::Cancel;
            }
            if matches!(heat_exchange::right_click_block(HostSide::Server(&mut *server), event), Flow::Cancel) {
                return Flow::Cancel;
            }
            tank::right_click_block(HostSide::Server(&mut *server), event)
        }
    }
}

/// `Hooks::level_unload`, `Hooks::server_stopped`.
pub fn unloaded(dimension: Option<&str>) {
    tank::unloaded(dimension);
    distiller::unloaded(dimension);
    heat_exchange::unloaded(dimension);
    if dimension.is_none() {
        recipe_host::reset();
    }
}

/// `Hooks::client_level_load`, `Hooks::client_level_unload`: no machine cache of the old level.
pub fn client_level() {
    distiller::render::reset();
    heat_exchange::client_level();
}
