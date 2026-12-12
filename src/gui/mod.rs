//! BuildCraft's menus: a framework every menu is written on (`frame.rs`, `ledger.rs`,
//! `help.rs`, `scroll.rs`, `widget.rs`, `ghost.rs`, `text.rs`), the menus themselves
//! (`engine.rs`, and `demo.rs`, a debug menu with one of every control), and the server's side
//! of opening them (`menu.rs`). `docs/wp03.md` has "how to write a new menu";
//! `ARCHITECTURE.md` 3.11 the rules.

pub mod demo;
pub mod engine;
pub mod frame;
pub mod ghost;
pub mod guide;
pub mod help;
pub mod items;
pub mod ledger;
pub mod menu;
pub mod pos;
pub mod scroll;
pub mod text;
pub mod widget;

use std::sync::{LazyLock, Mutex};

use mod_api::*;

pub use frame::{click, press, screen, tooltip};

/// Vanilla's `Screen.renderBackground` before a menu's own drawing: the world behind blurred, and
/// the dark translucent menu background over it.
pub fn menu_background(draw: &mut dyn DrawContext) {
    let [width, height] = draw.size();
    draw.blur_behind();
    draw.draw_menu_background([0.0, 0.0, width, height], true);
    // `GuiBC8.drawMenuOverlay`: BuildCraft's menus dim the world once more.
    draw.fill_gradient([0.0, 0.0, width, height], 0xc0_10_10_10, 0xd0_10_10_10);
}

/// A client tick: the ledgers slide, a menu that appeared is another opening, and what a menu
/// asked of the server or the guide goes out.
pub fn tick(host: &mut dyn ClientHost) {
    menu::tick(host);
    frame::tick();
    text::flush(host);
    guide::flush(host);
}

/// A new level came up on the client: no menu is open, no ledger remembers a click.
pub fn reset() {
    menu::reset();
    frame::reset();
    text::reset();
    items::reset();
}

/// The server stopped: no menu is remembered open.
pub fn stopped() {
    menu::reset();
}

/// Registers the GUI's own payload and its debug block. From `Hooks::register`, after the others.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    text::register(&mut payloads);
    demo::register(r)?;
    menu::register(r);
    Ok(())
}

// The hooks of `Hooks` every menu shares. Each is one line in `lib.rs`, and each answers for
// the menu on screen only: with none open they take nothing.

/// `screen_mouse_button_pressed_pre`: whether the press was taken.
pub fn mouse_pressed(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32, modifiers: u32) -> bool {
    frame::input::pressed(host, screen.mouse, button, modifiers)
}

/// `screen_mouse_button_released_pre`.
pub fn mouse_released(_: &dyn ClientHost, _: &ScreenView<'_>, button: i32, _: u32) -> bool {
    frame::input::released(button)
}

/// `screen_mouse_dragged_pre`.
pub fn mouse_dragged(_: &dyn ClientHost, screen: &ScreenView<'_>, button: i32, _: [f32; 2], _: u32) -> bool {
    frame::input::dragged(screen.mouse, button)
}

/// `screen_mouse_scrolled_pre`.
pub fn scrolled(_: &dyn ClientHost, screen: &ScreenView<'_>, scroll: [f64; 2], _: u32) -> bool {
    frame::input::scrolled(screen.mouse, scroll)
}

/// `screen_key_pressed_pre`.
pub fn key(host: &dyn ClientHost, _: &ScreenView<'_>, name: &str, _: bool, modifiers: u32) -> bool {
    frame::input::key(host, name, modifiers)
}

/// `screen_char_typed_pre`.
pub fn character(host: &dyn ClientHost, _: &ScreenView<'_>, c: char, _: u32) -> bool {
    frame::input::character(host, c)
}

/// `screen_render_foreground`: what is drawn over the host's slot items.
pub fn foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, _: &ScreenView<'_>) {
    frame::overlay(host, draw);
}

/// `screen_closing`.
pub fn closing() {
    frame::input::closing();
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
