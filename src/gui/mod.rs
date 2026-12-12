//! BuildCraft's GUI parts: the ledgers beside a menu, and the Stirling engine's menu.
//!
//! A menu draws in `screen_draw` with `own_background` and `own_labels`: its panel texture, its
//! own sprites and text. What changes between frames (how far a ledger is open) is client state,
//! stepped in `client_tick_post`; what a menu shows (the engine's numbers) arrives in its data
//! slots. `ARCHITECTURE.md` lists the controls still to port.

pub mod engine;
pub mod ledger;
pub mod menu;

use std::sync::{LazyLock, Mutex};

use mod_api::*;

/// Vanilla's `Screen.renderBackground` before a menu's own drawing: the world behind blurred, and
/// the dark translucent menu background over it.
pub fn menu_background(draw: &mut dyn DrawContext) {
    let [width, height] = draw.size();
    draw.blur_behind();
    draw.draw_menu_background([0.0, 0.0, width, height], true);
    // `GuiBC8.drawMenuOverlay`: BuildCraft's menus dim the world once more.
    draw.fill_gradient([0.0, 0.0, width, height], 0xc0_10_10_10, 0xd0_10_10_10);
}

/// The translation of `key`, or the key where the language has none (`Component.translatable`).
pub fn translated(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// A client tick: every menu's ledgers slide, and a menu that appeared is another opening.
pub fn tick(host: &dyn ClientHost) {
    menu::tick(host);
    engine::tick();
}

/// A new level came up: no menu is open and no ledger remembers a click.
pub fn reset() {
    menu::reset();
    engine::reset();
}

/// Ledgers' open or closed, as the player left them (`GuiConfigManager`'s booleans, which outlive
/// a menu): by name.
static OPEN: LazyLock<Mutex<Vec<(&'static str, bool)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

pub fn was_open(name: &'static str) -> bool {
    OPEN.lock().unwrap().iter().find(|(known, _)| *known == name).map_or(false, |(_, open)| *open)
}

pub fn remember(name: &'static str, open: bool) {
    let mut known = OPEN.lock().unwrap();
    match known.iter_mut().find(|(saved, _)| *saved == name) {
        Some(saved) => saved.1 = open,
        None => known.push((name, open)),
    }
}
