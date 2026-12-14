//! Work package 20: snapshots, the architect table and the electronic library.

pub mod architect;
pub mod architect_gui;
pub mod items;
pub mod library;
pub mod library_gui;
pub mod nbt_convert;
pub mod rules;
pub mod snapshot;
pub mod storage;

use mod_api::*;

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    items::register(r)?;
    architect::register(r)?;
    library::register(r)?;
    Ok(())
}

pub fn level_loaded(host: &mut dyn ServerHost) {
    storage::load(host);
}

pub fn tick(host: &mut dyn ServerHost) {
    storage::tick(host);
}

pub fn flush(host: &mut dyn ServerHost) {
    storage::flush(host);
}

pub fn reset() {
    architect::reset();
    library::reset();
    storage::reset();
}
