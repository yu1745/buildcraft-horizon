//! Work package 04: the statement system (`lib/statement`, `lib/internal/statement`,
//! `lib/gui/statement`, `core/statements`). `core` is the host-independent registry, wrappers,
//! parameters, saved form and the trigger/action formulas; `host` gives them the game; `manager`
//! evaluates the gates a level has registered; `menu` is the operator-only test menu; `commands`
//! drives all of it from `/bc statement …`; `wire` carries a statement edit from the menu client
//! to the server.
//!
//! `docs/wp04.md` has the BCCE statement table, how package 12 makes a gate a statement
//! container, and how packages 16 and 24 make a machine support `Machine Control` and
//! `Has Work`.

pub mod commands;
pub mod core;
pub mod gates;
pub mod host;
pub mod machines;
pub mod manager;
pub mod menu;
pub mod wire;

use mod_api::*;

use core::ControlMode;

/// `TilesAPI.CAP_CONTROLLABLE`: a machine the Machine Control action can turn on, off or loop.
pub const CONTROLLABLE: CapabilityKey<dyn Controllable> = CapabilityKey::new("buildcraftlib:controllable");
/// `TilesAPI.CAP_HAS_WORK`: a machine that says whether it is doing work.
pub const HAS_WORK: CapabilityKey<dyn Work> = CapabilityKey::new("buildcraftlib:has_work");

/// BCCE's `IControllable`.
pub trait Controllable: Send + Sync {
    fn mode(&self, host: &mut dyn ServerHost) -> Option<ControlMode>;
    fn accepts(&self, mode: ControlMode) -> bool;
    fn set_mode(&self, host: &mut dyn ServerHost, mode: ControlMode) -> bool;
}

/// BCCE's `IHasWork`.
pub trait Work: Send + Sync {
    fn has_work(&self, host: &mut dyn ServerHost) -> bool;
}

/// Registers the core statements and the debug menu. From `Hooks::register`, after `core` and
/// `gui` have registered their blocks.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    core::register_core();
    host::set_engine_block(r.block_key("buildcraftcore:engine"));
    machines::register(r)?;
    menu::register(r)?;
    wire::register(r)?;
    Ok(())
}

/// `Hooks::level_tick_post`: every gate registered in this level resolves once.
pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    manager::level_tick_post(host, level, name);
}

/// `Hooks::server_stopped`: the manager forgets its gates.
pub fn stopped() {
    manager::reset();
    menu::reset();
}

/// `Hooks::level_unload`: the level's gates go with it.
pub fn unloaded(name: &str) {
    manager::unloaded(name);
}
