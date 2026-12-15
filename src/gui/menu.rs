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

/// What a menu does with its own slots, by their number from 0 (`Menu::slots`'s order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Slots that take nothing from the cursor (`SlotOutput`): what a machine makes goes in
    /// them, and stays until taken.
    pub outputs: &'static [usize],
    /// Slots that neither take a stack nor give up the one they show (`SlotDisplay`): what a
    /// machine is making, a recipe's result.
    pub fixed: &'static [usize],
    /// Items a slot refuses (`ItemHandler.canPlaceItem`): BCCE's item filters (only snapshots
    /// in an architect table, a used one in the download slot, a blank one in the upload slot).
    pub filters: &'static [(usize, fn(&ItemStack) -> bool)],
}

impl Rules {
    /// The container of a menu with `slots` slots on these rules (`Registrar::block_container`):
    /// every side reaches every slot; hoppers and the `ITEMS` capability fill the slots that take
    /// and drain the ones that give. A machine with sides of its own edits `faces` after.
    pub fn container(&self, slots: usize, menu: &'static str) -> ModContainer {
        ModContainer {
            slots,
            faces: [(); 6].map(|_| (0..slots).collect()),
            inputs: (0..slots).filter(|slot| self.takes(*slot)).collect(),
            outputs: (0..slots).filter(|slot| self.gives(*slot)).collect(),
            menu: Some(menu.to_owned()),
        }
    }

    fn takes(&self, slot: usize) -> bool {
        !self.outputs.contains(&slot) && !self.fixed.contains(&slot)
    }

    fn gives(&self, slot: usize) -> bool {
        !self.fixed.contains(&slot)
    }

    fn any(&self) -> bool {
        !self.outputs.is_empty() || !self.fixed.is_empty() || !self.filters.is_empty()
    }

    fn accepts(&self, slot: usize, stack: &ItemStack) -> bool {
        self.filters.iter().all(|(filtered, accepts)| *filtered != slot || accepts(stack))
    }
}

/// A block whose menu is ours, and what that menu does with its slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Declared {
    block: &'static str,
    menu: &'static str,
    rules: Rules,
}

/// Every menu declared: answered by [`extra_data`], checked by [`open_for`], their slot rules
/// answered by [`SlotRules`].
static MENUS: LazyLock<Mutex<Vec<Declared>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// Menus whose `SlotRules` part is already registered: `register` is called again after every
/// package declared its menus, so a menu must not get two parts.
static REGISTERED: LazyLock<Mutex<BTreeSet<&'static str>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));

fn declared(find: impl Fn(&Declared) -> bool) -> Option<Declared> {
    MENUS.lock().unwrap().iter().copied().find(find)
}

/// How many openings are kept: one for each player who may still have a menu open.
const KEEP_OPENINGS: usize = 64;

/// Registers that `block` opens the menu type `menu` of ours: its openings are named by
/// [`extra_data`], and [`SlotRules`] answers for the slots `rules` names. From `Hooks::register`.
pub fn declare(block: &'static str, menu: &'static str, rules: Rules) {
    let mut menus = MENUS.lock().unwrap();
    match menus.iter_mut().find(|known| known.block == block && known.menu == menu) {
        Some(known) => known.rules = rules,
        None => menus.push(Declared { block, menu, rules }),
    }
}

/// Containers whose item list may be short: by level and position, until their next tick.
static SHORT: LazyLock<Mutex<BTreeSet<(String, Pos)>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));
/// The openings whose menus may still be open, oldest first: one for each player who opened one
/// of our menus and has not opened another since.
static OPENINGS: LazyLock<Mutex<Vec<Opening>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// How many mod screens opened since the level came up: the client's own count of openings, for
/// a server that names none (`screen_extra_data` is empty).
static OPENED: LazyLock<Mutex<(bool, u32)>> = LazyLock::new(|| Mutex::new((false, 0)));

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
    /// The menu's type.
    pub menu: &'static str,
}

/// The opening a token names, while its menu may be open.
pub fn opening(token: i32) -> Option<Opening> {
    OPENINGS.lock().unwrap().iter().copied().find(|opening| opening.token == token)
}

/// Every machine a player may still have a menu open on, for one pass over a level's machines.
pub fn open_positions() -> BTreeSet<Pos> {
    OPENINGS.lock().unwrap().iter().map(|opening| opening.pos).collect()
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
    // Nobody has two menus at once: an opening older than another of its player is gone.
    let latest = !OPENINGS.lock().unwrap().iter().any(|known| known.player == opening.player && known.token != token);
    if opening.player != player.uuid() || !latest {
        return None;
    }
    let level = player.level(host)?;
    if level.block(host, opening.pos) != host.block_key(opening.block) || !declared(|known| known.block == opening.block && known.menu == opening.menu).is_some() {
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
    let declared = declared(|known| known.block == event.block && known.menu == event.menu)?;
    let token = {
        let mut counter = TOKEN.lock().unwrap();
        *counter = counter.wrapping_add(1);
        *counter
    };
    let _ = host;
    // Who opened which machine: a message naming this opening (a text field's text) is taken
    // for that player and that machine only, and only while they still have its menu open
    // ([`open_for`]). This opening replaces the player's last one.
    let block = declared.block;
    let mut openings = OPENINGS.lock().unwrap();
    openings.retain(|opening| opening.player != event.player);
    if openings.len() >= KEEP_OPENINGS {
        openings.remove(0);
    }
    openings.push(Opening { token: token as i32, player: event.player, pos: event.pos, block, menu: declared.menu });
    // The opening's name, then the machine's position: a menu that keeps its state in the block
    // entity (a pipe's filters, an emzuli's paints) needs to know which machine this screen is for,
    // and `screen`/`screen_draw` are told the block's id but not its position. The first four
    // bytes stay the token `open_for` and the text fields' messages name.
    let mut data = token.to_le_bytes().to_vec();
    for value in event.pos {
        data.extend_from_slice(&value.to_le_bytes());
    }
    Some(data)
}

/// The last token handed out.
static TOKEN: LazyLock<Mutex<u32>> = LazyLock::new(|| Mutex::new(0));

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
    let opened = OPENED.lock().unwrap().1;
    (host.screen_pos().is_some()).then(|| opened.to_le_bytes().to_vec())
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

pub fn grown_if_pending(host: &dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
    if !SHORT.lock().unwrap().is_empty() {
        grown(host, event);
    }
}

/// The rules of the menus declared with any ([`declare`]): attached to each by [`super::register`].
pub struct SlotRules;

#[mod_api::horizon_part]
impl MenuPart for SlotRules {
    fn menu_slot_rules(&self, _: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main
            && let Some(rules) = rules(event.menu)
            && (!rules.takes(event.slot) || !rules.accepts(event.slot, event.stack))
        {
            event.may_place = false;
        }
    }

    fn menu_slot_pickup(&self, _: &dyn Host, event: &mut MenuSlotPickupEvent<'_>) {
        if event.container == MenuContainer::Main
            && let Some(rules) = rules(event.menu)
            && !rules.gives(event.slot)
        {
            event.may_pickup = false;
        }
    }
}

fn rules(menu: &str) -> Option<Rules> {
    declared(|known| known.menu == menu).map(|known| known.rules)
}

/// `Hooks::register`: every declared menu with slot rules gets [`SlotRules`].
pub fn register(r: &mut dyn Registrar) {
    let menus: Vec<&'static str> = MENUS.lock().unwrap().iter().filter(|known| known.rules.any()).map(|known| known.menu).collect();
    for menu in menus {
        if !REGISTERED.lock().unwrap().insert(menu) {
            continue;
        }
        r.menu_part(menu, SlotRules);
    }
}
