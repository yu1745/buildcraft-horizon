//! The server's side of every menu, and the one rule every machine with slots stands on.
//!
//! Horizon decides how many container slots a menu has when it opens it: the length of the block
//! entity's item list at that moment (`lan/menu.rs`, `shown`, read in
//! `open_block_menu_with_opener`). A list that was reloaded from NBT is only as long as its last
//! occupied slot (`save.rs`, `decode_mod_block_entity`, drops the empty tail), so an empty machine
//! has none, and a menu opened then has no container slots: every packet about "slot 0" is then
//! the player's first hotbar slot. That is why R0's fuel slot looked empty while the server held
//! the coal: `open_menu` wrote the `Opens` counter with `merge_data` just before opening.
//!
//! The list is padded again only by a tick that answers `Changed` (`block_entity_tick_reply.rs`,
//! `api_block_entity_tick`), and the mod cannot see from inside a tick that the list is short (the
//! host pads its view first). So a machine with slots keeps to three rules, all of them here:
//!
//! 1. A menu is opened with [`open`], and nothing reloads the block entity in the same callback
//!    before it (no `merge_data`, `replace_data` or `/data merge block`): the host opens the menu
//!    after the interaction's hook returns, so a reload anywhere in that callback comes first.
//! 2. [`on_load`] is called from the block entity's `block_entity_on_load` and [`reloaded`] after
//!    every NBT reload the mod itself does on a container: both mark the machine, and its next
//!    tick answers `Changed` through [`grown`].
//! 3. [`grown`] ends every tick of a machine with slots.
//!
//! The client learns which opening of a menu is on screen from [`session`]: the token the server
//! hands out in `menu_extra_data` when the menu opens. The server remembers who opened which
//! machine for as long as the menu is open ([`opening`]), which is what lets it take a message
//! from a menu's text field for that machine.
//! Horizon tells a mod neither when a block menu opens nor when it closes (`player_container_open`
//! and `menu_closed` are for the menus a server mod opens to its LAN guests, `native_menus.rs`),
//! so "still open" is checked when a message is taken: [`open_for`].
//!
//! The menus and their controls are in `frame.rs`.

use std::collections::BTreeSet;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::util::Pos;

/// The blocks whose menu is ours: answered by [`extra_data`], checked by [`open_for`].
static MENUS: LazyLock<Mutex<Vec<&'static str>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// How many openings are kept: one for each player who may still have a menu open.
const KEEP_OPENINGS: usize = 64;

/// Registers that `block` opens a menu of ours: its openings are named by [`extra_data`]. From
/// `Hooks::register`.
pub fn declare(block: &'static str) {
    let mut menus = MENUS.lock().unwrap();
    if !menus.contains(&block) {
        menus.push(block);
    }
}

fn ours(block: &str) -> bool {
    MENUS.lock().unwrap().iter().any(|known| *known == block)
}

/// Containers whose item list may be short: by level and position, until their next tick.
static SHORT: LazyLock<Mutex<BTreeSet<(String, Pos)>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));

/// The opening of a menu on a client, as the server named it: four bytes from [`extra_data`], or
/// the count of the mod screens opened since the level came up when the server names none.
pub type Session = Vec<u8>;

/// A menu the server opened: which opening, for whom, where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    pub token: i32,
    pub player: u128,
    pub pos: Pos,
    /// The block whose menu it is.
    pub block: &'static str,
}

/// The openings whose menus may still be open, oldest first: one for each player who opened one
/// of our menus and has not opened another since.
static OPENINGS: LazyLock<Mutex<Vec<Opening>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// The opening a token names, while its menu may be open.
pub fn opening(token: i32) -> Option<Opening> {
    OPENINGS.lock().unwrap().iter().copied().find(|opening| opening.token == token)
}

/// How far from a block a player may be and still have its menu open: the block interaction range
/// and four blocks more, as the game's own rule for a block menu reads (`menu_still_valid`).
fn reach(creative: bool) -> f64 {
    if creative { 9.0 } else { 8.5 }
}

/// Whether a message in the menu of opening `token` is taken, and for which machine: the opening
/// is `player`'s latest, its block is still one of ours, `player` still has its menu open (the
/// game's count of the players whose open menu holds that block entity) and stands near enough
/// to. Horizon does not tell a mod when a block menu closes, so this is asked for every message.
/// The machine's level and position.
pub fn open_for(host: &dyn ServerHost, player: PlayerRef, token: i32) -> Option<(LevelRef, Pos)> {
    let opening = opening(token)?;
    let latest = {
        let openings = OPENINGS.lock().unwrap();
        // Nobody has two menus at once: an opening older than another of its player is gone.
        !openings.iter().any(|known| known.player == opening.player && known.token != token)
    };
    if opening.player != player.uuid() || !latest {
        return None;
    }
    let level = player.level(host)?;
    if level.block(host, opening.pos) != host.block_key(opening.block) {
        return None;
    }
    let eye = player.entity().eye_position(host)?;
    let allowed = reach(player.is_creative(host) == Some(true));
    let near = eye.iter().zip(opening.pos).all(|(here, block)| (here - (f64::from(block) + 0.5)).abs() <= allowed);
    let viewers = host.block_entity(level, opening.pos)?.viewers(host);
    (near && viewers.is_none_or(|viewers| viewers.contains(&player))).then_some((level, opening.pos))
}

/// `Hooks::menu_extra_data`: the name of this opening, for our blocks only.
pub fn extra_data(host: &dyn ServerHost, event: &mut MenuExtraDataEvent<'_>) -> Option<Vec<u8>> {
    if !ours(event.block) {
        return None;
    }
    let token = {
        let mut counter = TOKEN.lock().unwrap();
        *counter = counter.wrapping_add(1);
        *counter
    };
    let _ = host;
    // Who opened which machine: a message naming this opening (a text field's text) is taken
    // for that player and that machine only, and only while they still have its menu open
    // ([`open_for`]). This opening replaces the player's last one.
    let block = *MENUS.lock().unwrap().iter().find(|known| **known == event.block)?;
    let mut openings = OPENINGS.lock().unwrap();
    openings.retain(|opening| opening.player != event.player);
    if openings.len() >= KEEP_OPENINGS {
        openings.remove(0);
    }
    openings.push(Opening { token: token as i32, player: event.player, pos: event.pos, block });
    Some(token.to_le_bytes().to_vec())
}

/// The last token handed out.
static TOKEN: LazyLock<Mutex<u32>> = LazyLock::new(|| Mutex::new(0));

/// How many mod screens opened since the level came up: the client's own count of openings, for
/// a server that names none (`screen_extra_data` is empty).
static OPENED: LazyLock<Mutex<(bool, u32)>> = LazyLock::new(|| Mutex::new((false, 0)));

/// A client tick: a mod screen that appeared is another opening.
pub fn tick(host: &dyn ClientHost) {
    let shown = host.screen_pos().is_some();
    let mut opened = OPENED.lock().unwrap();
    if shown && !opened.0 {
        opened.1 = opened.1.wrapping_add(1);
    }
    opened.0 = shown;
}

/// A new level came up: no screen is open and no menu is remembered open.
pub fn reset() {
    *OPENED.lock().unwrap() = (false, 0);
    OPENINGS.lock().unwrap().clear();
}

/// Which opening of a menu is on screen: `None` with no mod screen open.
pub fn session(host: &dyn ClientHost) -> Option<Session> {
    if let Some(extra) = host.screen_extra_data()
        && !extra.is_empty()
    {
        return Some(extra);
    }
    let opened = OPENED.lock().unwrap();
    (host.screen_pos().is_some()).then(|| opened.1.to_le_bytes().to_vec())
}

/// Opens the block's menu (`BlockEntityRef::open_menu`). The host opens it once the interaction's
/// hook has returned; nothing before this in the same callback may reload the block entity from
/// NBT, or an empty container opens with no slots (the module's notes).
pub fn open(host: &mut dyn ServerHost, click: &BlockClick<'_>, level: LevelRef) -> Option<InteractionResult> {
    let player = host.player(click.player)?;
    let entity = host.block_entity(level, click.pos)?;
    (player.open_menu(host, entity) == Ok(true)).then_some(InteractionResult::Success)
}

/// `BlockEntityPart::block_entity_on_load`, for a machine with slots: its item list arrived
/// trimmed to its last occupied slot.
pub fn on_load(side: HostSide<'_>, event: &BlockEntityOnLoadEvent) {
    let HostSide::Server(host) = side else { return };
    let (Some(level), Some(pos)) = (event.entity.level(host), event.entity.position(host)) else { return };
    if let Some(name) = level.dimension().id(&*host) {
        SHORT.lock().unwrap().insert((name.to_owned(), pos));
    }
}

/// After `merge_data`, `replace_data` or `/data merge block` on a machine with slots, by the mod
/// itself: its item list is trimmed again. Call it with the menu closed: a menu opened in the
/// same callback sees the short list.
pub fn reloaded(host: &dyn ServerHost, level: LevelRef, pos: Pos) {
    if let Some(name) = level.dimension().id(host) {
        SHORT.lock().unwrap().insert((name.to_owned(), pos));
    }
}

/// Ends the `block_entity_tick` of a machine with slots: a tick after a reload answers `Changed`,
/// and the host pads the item list to the container's slot count again.
pub fn grown(host: &dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
    let marked = SHORT.lock().unwrap().remove(&(host.dimension().to_owned(), event.pos));
    if marked {
        *event.reply = BlockEntityTickReply::Changed;
    }
}
