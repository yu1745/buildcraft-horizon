//! The fluid commons of `docs/wp05.md`: BCCE's fluids as data (`table`), the tank and its
//! manager (`tank`), a machine's tanks as an attachment behind a fluid handler (`store`), the
//! client's smoother (`smoothing`), the faces of a fluid box and the client's drawing of them
//! (`geom`, `render`), fluid on items and the drops of a broken one (`items`, `drops`), moving
//! fluid between handlers and a container in a hand against a machine (`util`), the world fluids
//! with their blocks and buckets (`declare`), and the blocks the acceptance script drives it all
//! with (`debug`).
//!
//! Work package 02's `inventory::filter` and `inventory::fluid` are the filter and the compat
//! registry: nothing here writes a filter of its own. Machines of later work packages (10, 14, 15,
//! 17, 18) declare their tanks with `store::declare` and open them by face; `docs/wp05.md` §6
//! shows how.

pub mod boat;
pub mod commands;
pub mod debug;
pub mod declare;
pub mod drops;
pub mod geom;
pub mod gui;
pub mod items;
pub mod render;
pub mod smoothing;
pub mod store;
pub mod table;
pub mod tank;
pub mod util;

use mod_api::*;

/// Everything the fluid commons registers: the world fluids and their blocks, the fluid handler of
/// an item, the debug blocks, the client's report payload, and the fluid component of an item.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    store::reset(None);
    render::reset();
    declare::declare(r);
    declare::register_blocks(r);
    items::register(r);
    render::register_payloads(r);
    debug::register(r)?;
    gui::register(r)
}

/// The item component a container keeps its fluid in (`items::CONTENT`), registered before any
/// content loads.
pub fn component_types(event: &mut ComponentTypesEvent<'_>) {
    event.types.push(items::component_id().to_owned());
}

/// A level of ours ticks: the machines whose tanks moved tell their clients, at most
/// `store::MAX_SYNCS` of them a tick and each in its own slot of `smoothing::DEFAULT_UPDATE_RATE`.
pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef) {
    store::tick(host, level);
}

/// A client tick: once a second, if it changed, the client tells the server what it drew, for the acceptance
/// script's log. The client's own WASM has no log.
pub fn client_tick_post(host: &mut dyn ClientHost) {
    render::report(host);
}

/// A level goes away: nothing is known of its machines any more.
pub fn level_unload(level: &str) {
    store::reset(Some(level));
}

/// The server stops: no machine is due a message.
pub fn stopped() {
    store::reset(None);
}

/// The client's own state of a new (or left) level.
pub fn client_level() {
    render::reset();
}
