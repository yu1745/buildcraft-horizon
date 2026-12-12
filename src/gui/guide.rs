//! The guide book belongs to work package 29. What a menu needs of it is here: a way to ask for a
//! page. BCCE's guide is opened by the guide book item alone (`ItemGuide.use` →
//! `ClientHooks.openGuide`): no ledger or button of a menu opens it, so nothing calls this yet.
//!
//! A menu's hooks are given the client host shared, and opening a screen needs it mutable: a
//! request is kept and answered on the next client tick.

use std::sync::{LazyLock, Mutex};

use mod_api::*;

/// How a guide shows `page` (a page's type and path, as the guide's registry names them).
pub type Opener = fn(&mut dyn ClientHost, &str) -> bool;

/// The openers registered, the first to take a page wins.
static OPENERS: LazyLock<Mutex<Vec<Opener>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// Pages asked for and not yet shown.
static WANTED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Registers how the guide opens a page. From `Hooks::register`.
pub fn register(opener: Opener) {
    OPENERS.lock().unwrap().push(opener);
}

/// Asks for the guide's `page`. False when no guide is registered (package 29 is not in).
pub fn show(page: &str) -> bool {
    let mut wanted = WANTED.lock().unwrap();
    if wanted.len() < 4 {
        wanted.push(page.to_owned());
    }
    !OPENERS.lock().unwrap().is_empty()
}

/// `client_tick_post`: the pages asked for are opened.
pub fn flush(host: &mut dyn ClientHost) {
    let pages = std::mem::take(&mut *WANTED.lock().unwrap());
    for page in pages {
        if OPENERS.lock().unwrap().iter().any(|opener| opener(host, &page)) {
            break;
        }
    }
}
