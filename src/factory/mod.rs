//! The factory machines: the tank, the distiller and the heat exchanger.
//!
//! BCCE's factory package holds the three machines of work packages 14 and 17. Their pure rules
//! stay out of Horizon's types (`tank::column`, `distiller::logic`, `heat_exchange::logic`,
//! `recipe`), and this module routes the game hooks to each machine's host layer.

pub mod distiller;
pub mod heat_exchange;
pub(crate) mod hot;
pub mod model;
pub mod recipe;
pub mod recipe_host;
pub mod tank;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use crate::util::Pos;

use mod_api::*;

static VISUAL_TOKEN: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct Animations {
    submitted: BTreeMap<Pos, BlockState>,
    ready: BTreeSet<Pos>,
}

static ANIMATIONS: LazyLock<Mutex<Animations>> = LazyLock::new(|| Mutex::new(Animations::default()));

fn track(pos: Pos, state: BlockState) -> bool {
    let mut animations = ANIMATIONS.lock().unwrap();
    animations.submitted.insert(pos, state);
    animations.ready.contains(&pos)
}

fn settled(pos: Pos) {
    let mut animations = ANIMATIONS.lock().unwrap();
    animations.submitted.remove(&pos);
    animations.ready.remove(&pos);
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let submitted = {
        let mut animations = ANIMATIONS.lock().unwrap();
        animations.ready.clear();
        std::mem::take(&mut animations.submitted)
    };
    for (pos, state) in submitted {
        if state.block() == distiller::block() {
            distiller::render::client_tick(host, pos, state);
        } else {
            heat_exchange::render::client_tick(host, pos, state);
        }
        ANIMATIONS.lock().unwrap().ready.insert(pos);
    }
    distiller::render::animate(host);
}

pub fn client_chunk_unloaded(chunk: [i32; 2]) {
    let outside = |pos: &Pos| [pos[0] >> 4, pos[2] >> 4] != chunk;
    let mut animations = ANIMATIONS.lock().unwrap();
    animations.submitted.retain(|pos, _| outside(pos));
    animations.ready.retain(outside);
    distiller::render::forget_chunk(chunk);
    heat_exchange::render::forget_chunk(chunk);
}

/// State attachments (`VISIBLE`, `TOLD`) do not advance the client's `ModBlockEntity` revision, so
/// a block entity that rendered with `draw.keep()` would never redraw when they change. Merging a
/// changing token into the block entity's saved NBT sends its update tag and advances that revision.
pub(crate) fn bump_visual(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let mut data = Compound::new();
    let key = crate::fluid::store::told(host, pos).map_or(0, |stored| stored.visual_key());
    let revision = (VISUAL_TOKEN.fetch_add(1, Ordering::Relaxed) << 32) | u64::from(key);
    crate::util::put(&mut data, "BcVisual", Tag::Long(revision as i64));
    let _ = entity.merge_data(host, data);
    if heat_exchange::is_start(host, level, pos) {
        heat_exchange::size_items(host, entity);
    }
}

/// From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    tank::register(r)?;
    distiller::register(r)?;
    heat_exchange::register(r)
}

pub fn recipes_reloaded() {
    recipe_host::reset();
    distiller::wake_all();
    heat_exchange::wake_all();
}

/// `Hooks::level_tick_post`: the tanks whose neighbours, contents or comparators changed, and
/// the loaded distillers and heat exchangers.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    hot::settle(host, dimension, false);
    tank::tick(host, level, dimension);
    distiller::tick(host, level, dimension);
    heat_exchange::tick(host, level, dimension);
    if level.game_time(host).is_some_and(|time| time % 20 == 0) {
        hot::settle(host, dimension, true);
    }
}

/// `Hooks::block_changed`: a machine may have appeared, gone or lost its support.
pub fn block_changed(dimension: &str, pos: [i32; 3], old: BlockState, new: BlockState) {
    if old.block() != new.block() && (old.block() == distiller::block() || old.block() == heat_exchange::block()) {
        hot::changed(dimension, pos);
    }
    tank::block_changed(dimension, pos, old, new);
    distiller::block_changed(dimension, pos, old, new);
    heat_exchange::block_changed(dimension, pos, old, new);
}

/// `Hooks::chunk_unload`: forget machines in a chunk that is no longer loaded.
pub fn chunk_unloaded(dimension: &str, chunk: [i32; 2]) {
    hot::forget(Some(dimension), Some(chunk));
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
    hot::forget(dimension, None);
    tank::unloaded(dimension);
    distiller::unloaded(dimension);
    heat_exchange::unloaded(dimension);
    if dimension.is_none() {
        recipe_host::reset();
    }
}

/// `Hooks::client_level_load`, `Hooks::client_level_unload`: no machine cache of the old level.
pub fn client_level() {
    *ANIMATIONS.lock().unwrap() = Animations::default();
    distiller::render::reset();
    heat_exchange::client_level();
}
pub mod pump;

pub mod workbench;
pub mod machine_recipe;
pub mod chute;
