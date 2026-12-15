//! The item pipes' menus: a diamond pipe's six sides of filters, a diamond wooden pipe's list and
//! four modes, an emzuli pipe's four coloured presets, and the filtered buffer's filters and
//! slots. The pipe menus are content menus opened without a block (`open_mod_menu` with the pipe
//! as their position): the pipe block keeps one block state whatever its kind, so BCCE's three
//! menu types cannot be one block container. They are laid out by a `MenuPart` per type, drawn in
//! the global screen hooks, and their buttons come back to the pipe's block entity as
//! `menu_button`.
//!
//! The filtered buffer is an ordinary block container, so its menu uses the block path of
//! `gui::frame`.

use std::sync::{LazyLock, Mutex};
use std::sync::OnceLock;

use mod_api::*;

use crate::gui::frame::{self, Button, Menu, Ui};
use crate::gui::help::Help;
use crate::gui::pos::Rect;
use crate::gui::widget::{Click, Id, Look};
use crate::transport::behaviour::{self, State};
use crate::transport::sim::{self, FilterMode};
use crate::util::Pos;

pub const DIAMOND: &str = "buildcrafttransport:pipe_diamond";
pub const DIAMOND_WOOD: &str = "buildcrafttransport:pipe_diamond_wood";
pub const EMZULI: &str = "buildcrafttransport:pipe_emzuli";
pub const FILTERED: &str = "buildcrafttransport:filtered_buffer";

/// Widget numbers: the ranges each menu's controls live in, so one press handler can tell them
/// apart from the block entity alone.
pub const DIAMOND_FIRST: u16 = 0x100;
pub const WOOD_FIRST: u16 = 0x200;
pub const WOOD_MODE_FIRST: u16 = 0x220;
pub const EMZULI_FIRST: u16 = 0x300;
pub const EMZULI_PAINT_FIRST: u16 = 0x320;
pub const FILTERED_FIRST: u16 = 0x400;

/// The panel of each menu, its texture and its title, from BCCE's `GuiDiamondPipe`,
/// `GuiDiamondWoodPipe` and `GuiEmzuliPipe_BC8`.
const DIAMOND_PANEL: &str = "buildcrafttransport:gui/filter";
const WOOD_PANEL: &str = "buildcrafttransport:gui/pipe_emerald";
const WOOD_BUTTONS: &str = "buildcrafttransport:gui/pipe_emerald_button";
const EMZULI_PANEL: &str = "buildcrafttransport:gui/pipe_emzuli";
const FILTERED_PANEL: &str = "buildcrafttransport:gui/filtered_buffer";

pub static DIAMOND_MENU: Diamond = Diamond;
pub static WOOD_MENU: Wood = Wood;
pub static EMZULI_MENU: Emzuli = Emzuli;
pub static FILTERED_MENU: Filtered = Filtered;

/// The pipe's state as the client last got it, and the position the menu names: the session is
/// the pipe's id byte followed by its three coordinates.
pub(crate) fn client_pipe(ui: &Ui<'_>) -> Option<(Pos, std::sync::Arc<State>)> {
    let session = ui.session();
    if session.len() < 13 {
        return None;
    }
    let pos = [
        i32::from_le_bytes(session[1..5].try_into().ok()?),
        i32::from_le_bytes(session[5..9].try_into().ok()?),
        i32::from_le_bytes(session[9..13].try_into().ok()?),
    ];
    let state = behaviour::client_state(pos)?;
    (state.kind == session[0]).then_some((pos, state))
}

fn empty_state(kind: u8) -> State {
    State::new(kind)
}

/// What a pipe menu shows when its state has not arrived: nothing in its filter slots.
fn pipe_state(ui: &Ui<'_>, fallback: u8) -> State {
    client_pipe(ui).map_or_else(|| empty_state(fallback), |(_, state)| (*state).clone())
}

fn title(ui: &mut Ui<'_>, text: &str, x: f32, y: f32, centered: bool) {
    let width = ui.text_width(text);
    let x = if centered { (ui.size()[0] - width) / 2.0 } else { x };
    ui.text([x, y], text, 0xff_40_40_40, false);
}

/// Where the one container slot of a menu opened without a block goes: the format has no zero-slot
/// menu and refuses a hidden slot there, so it sits where no cursor reaches it.
const OUT_OF_REACH: Option<[f32; 2]> = Some([-10_000.0, -10_000.0]);

pub struct Diamond;

impl Menu for Diamond {
    fn name(&self) -> &'static str {
        DIAMOND
    }

    fn size(&self) -> [f32; 2] {
        [175.0, 225.0]
    }

    fn inventory_y(&self) -> f32 {
        // `ContainerDiamondPipe.addFullPlayerInventory(140)`.
        140.0
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![OUT_OF_REACH]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, 175.0, 225.0), DIAMOND_PANEL, [0.0, 0.0, 175.0, 225.0]);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&["gui.pipes.emerald.title", "gui.inventory"]);
        title(ui, &t.get("gui.pipes.emerald.title"), 8.0, 6.0, false);
        title(ui, &t.get("gui.inventory"), 8.0, 128.0, false);
        let state = pipe_state(ui, sim::DIAMOND_ITEM);
        for slot in 0..54 {
            let x = 8.0 + 18.0 * (slot % 9) as f32;
            let y = 18.0 + 18.0 * (slot / 9) as f32;
            ui.ghost(Id(DIAMOND_FIRST + slot as u16), Rect::at(x, y), state.filters.get(slot).cloned().flatten());
        }
        // `GuiHelpUtil.addSlots(mainGui, 8, 18, 9, 6, …)`.
        ui.help(Help::new(
            Rect::new(8.0, 18.0, 9.0 * 18.0, 6.0 * 18.0),
            0x66_AA_FF,
            "buildcraft.help.pipe.diamond.filters.title",
            "buildcraft.help.pipe.diamond.filters.desc",
        ));
        ui.help_ledger();
    }
}

pub struct Wood;

impl Menu for Wood {
    fn name(&self) -> &'static str {
        DIAMOND_WOOD
    }

    fn size(&self) -> [f32; 2] {
        [175.0, 161.0]
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![OUT_OF_REACH]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, 175.0, 161.0), WOOD_PANEL, [0.0, 0.0, 175.0, 161.0]);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&["gui.pipes.emerald.title", "gui.inventory"]);
        title(ui, &t.get("gui.pipes.emerald.title"), 0.0, 6.0, true);
        title(ui, &t.get("gui.inventory"), 8.0, 68.0, false);
        let state = pipe_state(ui, sim::DIAMOND_WOOD_ITEM);
        for slot in 0..9 {
            ui.ghost(Id(WOOD_FIRST + slot as u16), Rect::at(8.0 + 18.0 * slot as f32, 18.0), state.filters.get(slot).cloned().flatten());
        }
        let icons = [19.0, 37.0, 55.0, 73.0];
        for (mode, icon) in icons.into_iter().enumerate() {
            let id = Id(WOOD_MODE_FIRST + mode as u16);
            let rect = Rect::at(7.0 + 18.0 * mode as f32, 41.0);
            ui.button(
                id,
                rect,
                Look::Image { sheet: WOOD_BUTTONS, frame: [0.0, 0.0], icon: [icon, 19.0], size: 18.0 },
                Button::new("").active(state.mode.index() as usize == mode),
            );
            ui.tip(rect, crate::gui::frame::Tip::key(["tip.PipeItemsEmerald.whitelist", "tip.PipeItemsEmerald.blacklist", "tip.PipeItemsEmerald.roundrobin", "tip.PipeItemsEmerald.blocking"][mode]));
        }
        if state.mode.round_robin() {
            let x = if state.valid { 18.0 * state.current.max(0) as f32 } else { 0.0 };
            let v = if state.valid { 0.0 } else { 20.0 };
            ui.sprite(Rect::at(6.0 + x, 16.0), WOOD_PANEL, [176.0, v, 20.0, 20.0]);
        }
        // `GuiHelpUtil.addSlots(…9, 1…); addRoot(…7, 41, 72, 18…)`.
        ui.help(Help::new(
            Rect::new(8.0, 18.0, 9.0 * 18.0, 18.0),
            0x66_AA_FF,
            "buildcraft.help.pipe.emerald.filters.title",
            "buildcraft.help.pipe.emerald.filters.desc",
        ));
        ui.help(Help::new(
            Rect::new(7.0, 41.0, 72.0, 18.0),
            0x88_CC_88,
            "buildcraft.help.pipe.emerald.mode.title",
            "buildcraft.help.pipe.emerald.mode.desc",
        ));
        ui.help_ledger();
    }
}

pub struct Emzuli;

impl Menu for Emzuli {
    fn name(&self) -> &'static str {
        EMZULI
    }

    fn size(&self) -> [f32; 2] {
        [176.0, 166.0]
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![OUT_OF_REACH]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, 176.0, 166.0), EMZULI_PANEL, [0.0, 0.0, 176.0, 166.0]);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&["gui.pipes.emzuli.title", "gui.inventory"]);
        title(ui, &t.get("gui.pipes.emzuli.title"), 0.0, 6.0, true);
        title(ui, &t.get("gui.inventory"), 8.0, 73.0, false);
        let state = pipe_state(ui, sim::EMZULI_ITEM);
        for (slot, [x, y]) in [[25.0, 21.0], [25.0, 49.0], [134.0, 21.0], [134.0, 49.0]].into_iter().enumerate() {
            ui.ghost(Id(EMZULI_FIRST + slot as u16), Rect::at(x, y), state.filters.get(slot).cloned().flatten());
        }
        for (slot, [x, y]) in [[49.0, 19.0], [49.0, 47.0], [106.0, 19.0], [106.0, 47.0]].into_iter().enumerate() {
            let id = Id(EMZULI_PAINT_FIRST + slot as u16);
            ui.button(
                id,
                // `GuiButtonDrawable` is 20 by 20 (`GuiRectangle(20, 20)`), not a slot's 18.
                Rect::new(x, y, 20.0, 20.0),
                Look::Sprite {
                    sheet: EMZULI_PANEL,
                    normal: [176.0, 0.0, 20.0, 20.0],
                    active: Some([176.0, 20.0, 20.0, 20.0]),
                },
                Button::new("").active(state.slot_colours[slot].is_some()),
            );
            let icon = match state.slot_colours[slot] {
                Some(dye) => format!("buildcraftcore:gui/items/paintbrush/{}", crate::core::items::DYES[dye as usize]),
                None => EMZULI_PANEL.to_owned(),
            };
            let src = if state.slot_colours[slot].is_some() { [0.0, 0.0, 16.0, 16.0] } else { [176.0, 40.0, 16.0, 16.0] };
            // `ICON_NO_PAINT` and the paintbrush are 16 by 16, drawn at the button's (`px + 2,
            // py + 2`): a 20 by 20 button, not a slot's 18.
            ui.sprite(Rect::new(x + 2.0, y + 2.0, 16.0, 16.0), &icon, src);
            let tip = match state.slot_colours[slot] {
                Some(dye) => crate::gui::frame::Tip::Text(
                    ui.translations(&["gui.pipes.emzuli.paint"])
                        .get("gui.pipes.emzuli.paint")
                        .replace("%s", crate::core::items::DYES[dye as usize]),
                ),
                None => crate::gui::frame::Tip::key("gui.pipes.emzuli.nopaint"),
            };
            ui.tip(Rect::new(x, y, 20.0, 20.0), tip);
        }
        // The active-preset markers: the current one is `TRIGGER_TRUE`, the others `LOCK`, at
        // `GuiEmzuliPipe_BC8.drawBackgroundLayer`'s sides of the panel.
        for (slot, active) in (0..4).map(|slot| (slot, state.active & (1 << slot) != 0)) {
            if !active {
                continue;
            }
            let x = if slot < 2 { 4.0 } else { 155.0 };
            let y = if slot % 2 == 0 { 21.0 } else { 49.0 };
            let sheet = if state.current == slot as i8 { "buildcraftcore:gui/icons/trigger_true" } else { "buildcraftlib:gui/icons/lock" };
            ui.sprite(Rect::new(x, y, 16.0, 16.0), sheet, [0.0, 0.0, 16.0, 16.0]);
        }
        // `GuiHelpUtil.addSlot` on the four filters and `addRoot` on the two paint columns.
        for [x, y] in [[25.0, 21.0], [25.0, 49.0], [134.0, 21.0], [134.0, 49.0]] {
            ui.help(Help::new(
                Rect::at(x, y),
                0x66_AA_FF,
                "buildcraft.help.pipe.emzuli.filter.title",
                "buildcraft.help.pipe.emzuli.filter.desc",
            ));
        }
        for [x, y] in [[49.0, 19.0], [106.0, 19.0]] {
            ui.help(Help::new(
                Rect::new(x, y, 20.0, 48.0),
                0xCC_AA_FF,
                "buildcraft.help.pipe.emzuli.paint.title",
                "buildcraft.help.pipe.emzuli.paint.desc",
            ));
        }
        ui.help_ledger();
    }
}

/// The filtered buffer's menu: nine filter slots above nine storage slots. Its filter slots are
/// drawn and pressed by this menu (the host's container slots 0..9 are hidden); the storage slots
/// are the host's.
pub struct Filtered;

impl Menu for Filtered {
    fn name(&self) -> &'static str {
        FILTERED
    }

    fn size(&self) -> [f32; 2] {
        [176.0, 169.0]
    }

    fn inventory_y(&self) -> f32 {
        // `ContainerFilteredBuffer_BC8.addFullPlayerInventory(86)`.
        86.0
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        (0..18)
            .map(|slot| (slot >= 9).then(|| [8.0 + 18.0 * (slot - 9) as f32, 61.0]))
            .collect()
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, 176.0, 169.0), FILTERED_PANEL, [0.0, 0.0, 176.0, 169.0]);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&["block.buildcrafttransport.filtered_buffer"]);
        title(ui, &t.get("block.buildcrafttransport.filtered_buffer"), 0.0, 10.0, true);
        for slot in 0..9 {
            let rect = Rect::at(8.0 + 18.0 * slot as f32, 27.0);
            if ui.data().get(slot * 2).copied().unwrap_or(0) == 0 {
                ui.sprite(Rect::at(rect.x, rect.y), "buildcrafttransport:gui/empty_filtered_buffer_slot", [0.0, 0.0, 16.0, 16.0]);
            }
            ui.ghost_at(Id(FILTERED_FIRST + slot as u16), rect, slot * 2);
        }
        ui.help(Help::new(
            Rect::new(8.0, 27.0, 9.0 * 18.0, 18.0),
            0x66_AA_FF,
            "buildcraft.help.filtered_buffer.filters.title",
            "buildcraft.help.filtered_buffer.filters.desc",
        ));
        ui.help(Help::new(
            Rect::new(8.0, 61.0, 9.0 * 18.0, 18.0),
            0x88_CC_88,
            "buildcraft.help.filtered_buffer.inventory.title",
            "buildcraft.help.filtered_buffer.inventory.desc",
        ));
        ui.help_ledger();
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, click: Click) -> bool {
        let Some(slot) = id.0.checked_sub(FILTERED_FIRST).filter(|slot| *slot < 9) else { return false };
        let slot = slot as usize;
        let mut held = event.entity.items.get(slot).cloned().flatten();
        let creative = host.player(event.context.player).is_some_and(|player| player.is_creative(&*host) == Some(true));
        let changed = crate::gui::ghost::click(
            &mut held,
            event.carried,
            click,
            creative,
            crate::gui::ghost::Count::One,
            |item| host.max_stack_size(item).unwrap_or(64),
        );
        if changed {
            if event.entity.items.len() <= slot {
                event.entity.items.resize(18, None);
            }
            event.entity.items[slot] = held;
        }
        changed
    }
}

/// The `MenuPart` of a menu opened without a block: the same panel `gui::frame` lays out.
pub struct ScreenPart {
    menu: &'static dyn Menu,
}

#[mod_api::horizon_part]
impl MenuPart for ScreenPart {
    fn menu_screen(&self, _: &dyn ClientHost, event: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        if event.menu == crate::compat::screen::MENU {
            let mut screen = crate::gui::screen(self.menu);
            screen.inventory_x = 26.;
            return Some(screen);
        }
        (event.menu == self.menu.name()).then(|| crate::gui::screen(self.menu))
    }
}

fn menu_key(host: &dyn Host, id: &str) -> Option<MenuKey> {
    host.menu_keys().into_iter().find(|key| key.id(host) == id)
}

/// One pipe menu a player opened, as the server opened it: the window id, the menu type and the
/// pipe. `menu_closed` drops it. The engine has no server-side query for a blockless mod menu
/// (`PlayerRef::container_menu` refuses one), so a press is checked against this record, the pipe
/// still in the world and the player's reach.
struct Open {
    player: u128,
    window: i32,
    menu: &'static str,
    pos: Pos,
}

static OPENED: LazyLock<Mutex<Vec<Open>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// `menu_closed`: the pipe menu (or another menu that replaced it) is gone.
pub fn closed(_: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
    OPENED.lock().unwrap().retain(|open| !(open.player == event.uuid && open.window == event.window));
}

/// Opens the pipe's menu: the extra bytes are its kind and position, so the client can read the
/// state it was sent and tell which of the three panels to draw.
pub fn open(host: &mut dyn ServerHost, click: &BlockClick<'_>, level: LevelRef, id: &'static str, kind: u8) -> Option<InteractionResult> {
    let key = menu_key(&*host, id)?;
    let player = host.player(click.player)?;
    let mut extra = vec![kind];
    for value in click.pos {
        extra.extend_from_slice(&value.to_le_bytes());
    }
    let title = Text::literal("");
    let window = player.open_mod_menu(host, key, title, extra, Some(click.pos), MenuReplace::InPlace).ok()??;
    let mut opened = OPENED.lock().unwrap();
    opened.retain(|open| open.player != click.player);
    opened.push(Open { player: click.player, window, menu: id, pos: click.pos });
    let _ = level;
    Some(InteractionResult::Success)
}

/// The origin of each pipe menu as it last drew, so the press hook can turn the cursor into panel
/// coordinates.
static ORIGINS: LazyLock<Mutex<Vec<(&'static str, [f32; 2])>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn menu_for(id: &str) -> Option<&'static dyn Menu> {
    match id {
        crate::compat::screen::MENU => Some(&crate::compat::screen::PANEL),
        DIAMOND => Some(&DIAMOND_MENU),
        DIAMOND_WOOD => Some(&WOOD_MENU),
        EMZULI => Some(&EMZULI_MENU),
        _ => crate::silicon::gate::screen(id),
    }
}

fn remember_origin(id: &'static str, origin: [f32; 2]) {
    let mut origins = ORIGINS.lock().unwrap();
    match origins.iter_mut().find(|(known, _)| *known == id) {
        Some(known) => known.1 = origin,
        None => origins.push((id, origin)),
    }
}

fn origin_of(id: &str) -> Option<[f32; 2]> {
    ORIGINS.lock().unwrap().iter().find(|(known, _)| *known == id).map(|(_, origin)| *origin)
}

/// `screen_render_background` for a pipe menu opened without a block. The panel is drawn at the
/// origin the `MenuPart`'s screen centred it at; the host's player slot items follow over it.
pub fn render_background(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) -> bool {
    let Some(id) = screen.menu.and_then(menu_for) else { return false };
    let origin = [screen.rect[0], screen.rect[1]];
    remember_origin(id.name(), origin);
    frame::draw(host, draw, origin, &[], id);
    true
}

/// One press on a pipe menu's control, as the client sends it: the pipe it belongs to and the
/// control's number (the widget id and the press's flags).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct MenuPress {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub button: i32,
    /// The cursor stack the client had when it pressed, as an item id and a count: the pipe
    /// menus are opened without a block, so the server side has no menu handle to read it from
    /// (`container_menu` refuses a blockless mod menu). A phantom slot takes a copy of it and
    /// never consumes it, as BCCE's `SlotPhantom` does. `components` is the stack's component
    /// patch as item JSON: a named item, a list or a potion is not just its id and count.
    pub item: Option<String>,
    pub count: i32,
    pub components: String,
}

impl MenuPress {
    fn from_session(host: &dyn ClientHost, button: i32) -> Option<Self> {
        let extra = host.screen_extra_data()?;
        if extra.len() < 13 {
            return None;
        }
        let (item, count, components) = live_cursor(host)
            .or_else(cursor)
            .map_or((None, 0, String::new()), |(item, count, components)| (Some(item), count, components));
        Some(Self {
            x: i32::from_le_bytes(extra[1..5].try_into().ok()?),
            y: i32::from_le_bytes(extra[5..9].try_into().ok()?),
            z: i32::from_le_bytes(extra[9..13].try_into().ok()?),
            button,
            item,
            count,
            components,
        })
    }
}

/// The cursor stack of the client's open menu, components included. `container_menu` answers the
/// player's own inventory when no menu is open, so a stack can only come from a screen the player
/// actually has; a blockless mod menu may not resolve, in which case the last predicted click is
/// the fallback.
fn live_cursor(host: &dyn ClientHost) -> Option<(String, i32, String)> {
    // `screen_menu` is the live container screen's menu, blockless mod menus included; a
    // player's `container_menu` refuses a menu the player did not open through the game and
    // answers the inventory instead, which would lose the cursor. Keep it only as a fallback.
    let screen = host.screen_menu();
    let fallback = screen.is_none().then(|| host.local_player().and_then(|player| player.container_menu(host))).flatten();
    let menu = screen.or(fallback)?;
    let stack = menu.carried(host)??;
    let nbt = stack.to_nbt(host)?;
    let Tag::String(id) = nbt.get(&"id".into())? else { return None };
    let components = nbt
        .get(&"components".into())
        .filter(|tag| !matches!(tag, Tag::Compound(compound) if compound.is_empty()))
        .map(tag_json)
        .unwrap_or_default();
    Some((id.to_string_lossy(), i32::try_from(stack.count()).ok()?, components))
}

/// A component patch as the item JSON `recipe_result` reads (`NbtOps`-shaped). Numbers keep their
/// NBT type as JSON numbers; string and list values pass through.
fn tag_json(tag: &Tag) -> String {
    match tag {
        Tag::Byte(value) => value.to_string(),
        Tag::Short(value) => value.to_string(),
        Tag::Int(value) => value.to_string(),
        Tag::Long(value) => value.to_string(),
        Tag::Float(value) => f32::from_bits(*value).to_string(),
        Tag::Double(value) => f64::from_bits(*value).to_string(),
        Tag::String(value) => format!("{:?}", value.to_string_lossy()),
        Tag::ByteArray(values) => format!("[{}]", values.iter().map(u8::to_string).collect::<Vec<_>>().join(",")),
        Tag::IntArray(values) => format!("[{}]", values.iter().map(i32::to_string).collect::<Vec<_>>().join(",")),
        Tag::LongArray(values) => format!("[{}]", values.iter().map(i64::to_string).collect::<Vec<_>>().join(",")),
        Tag::List(values) => format!("[{}]", values.iter().map(tag_json).collect::<Vec<_>>().join(",")),
        Tag::Compound(values) => format!(
            "{{{}}}",
            values.iter().map(|(key, value)| format!("{:?}:{}", key.to_string_lossy(), tag_json(value))).collect::<Vec<_>>().join(",")
        ),
        Tag::End => "null".to_owned(),
    }
}

static CLICK: OnceLock<ToServer<MenuPress>> = OnceLock::new();
/// A press on a pipe menu, taken in the read-only screen hook and sent with the next client tick's
/// mutable host.
static PENDING: LazyLock<Mutex<Option<MenuPress>>> = LazyLock::new(|| Mutex::new(None));
/// The client's cursor stack, as the last container click left it: the item id, count and
/// component JSON. The live menu is read first; this is the fallback when the client has no
/// `MenuRef` for the open screen.
static CURSOR: LazyLock<Mutex<Option<(String, i32, String)>>> = LazyLock::new(|| Mutex::new(None));
/// The main inventory's stacks as the last client tick saw them: id, count and component JSON.
/// A click's predicted `carried` names only the id and count, so a pickup's stack is looked up
/// here before the click takes it out of its slot. An item on the cursor is never a new stack.
static INVENTORY: LazyLock<Mutex<Vec<(String, i32, String)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn cursor() -> Option<(String, i32, String)> {
    CURSOR.lock().unwrap().clone()
}

/// A stack as its item id, count and component patch (`to_nbt`'s `id` and `components`).
fn stack_summary(host: &dyn Host, stack: &ItemStack) -> Option<(String, i32, String)> {
    let nbt = stack.to_nbt(host)?;
    let Tag::String(id) = nbt.get(&"id".into())? else { return None };
    let components = nbt
        .get(&"components".into())
        .filter(|tag| !matches!(tag, Tag::Compound(compound) if compound.is_empty()))
        .map(tag_json)
        .unwrap_or_default();
    Some((id.to_string_lossy(), i32::try_from(stack.count()).ok()?, components))
}

/// `client_tick_post`: the inventory before this tick's clicks, for [`click_sent`] to read a
/// pickup's components from. The predicted `carried` snapshot leaves them out.
fn snapshot_inventory(host: &dyn ClientHost) {
    // Only a pipe menu reads it, and only such a menu brings extra data.
    if host.screen_extra_data().is_none() {
        INVENTORY.lock().unwrap().clear();
        return;
    }
    let stacks = host.local_player().and_then(|player| player.inventory(host)).unwrap_or_default();
    *INVENTORY.lock().unwrap() = stacks.iter().filter_map(|stack| stack_summary(host, stack)).collect();
}

/// `container_click_sent`: the cursor stack after each prediction. A pipe menu's phantom slots
/// do not change the cursor (they take a copy), so the last value is what a press meets.
pub fn click_sent(_: &dyn ClientHost, event: &mut ContainerClickSentEvent<'_>) {
    let carried = event.click.carried.as_ref().and_then(|stack| stack.item.clone().map(|item| (item, stack.count, String::new())));
    let carried = carried.map(|(item, count, _)| {
        // The prediction names no components: a stack the inventory held this tick does.
        let known = INVENTORY.lock().unwrap();
        let components = known
            .iter()
            .find(|(id, size, _)| id == &item && *size >= count)
            .map(|(_, _, components)| components.clone())
            .unwrap_or_default();
        (item, count, components)
    });
    *CURSOR.lock().unwrap() = carried;
}

/// No screen is open any more: the game gave the cursor stack back to the inventory.
pub fn reset_cursor() {
    crate::compat::screen::reset();
    *CURSOR.lock().unwrap() = None;
}

/// `screen_mouse_button_pressed_pre` for a pipe menu: the press hits the menu's own controls (its
/// ghost slots and buttons), and its control's number is sent to the server at the next tick.
pub fn screen_press(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    let Some(id) = screen.menu.and_then(menu_for) else { return false };
    if !(0..=2).contains(&button) {
        return false;
    }
    let Some(origin) = origin_of(id.name()) else { return false };
    let at = [screen.mouse[0] - origin[0], screen.mouse[1] - origin[1]];
    let local = (id.name() == crate::compat::screen::MENU).then(|| crate::compat::screen::click(at, button)).flatten();
    let Some(encoded) = local.or_else(|| frame::click(host, at, button == 1, id)) else { return false };
    if encoded == 0 {
        return true;
    }
    if let Some(press) = MenuPress::from_session(host, encoded) {
        *PENDING.lock().unwrap() = Some(press);
    }
    true
}

/// `client_tick_post`: the press a screen hook took goes to the server.
pub fn client_tick(host: &mut dyn ClientHost) {
    snapshot_inventory(host);
    let Some(press) = PENDING.lock().unwrap().take() else { return };
    if let Some(token) = CLICK.get() {
        let _ = token.send(host, &press);
    }
}

fn network_click(click: MenuPress, context: &mut dyn IPayloadContext) -> Result<(), String> {
    context.enqueue_work(std::sync::Arc::new(ClickWork(click))).map(|_| ()).map_err(|error| format!("{error:?}"))
}

struct ClickWork(MenuPress);

impl PayloadWork for ClickWork {
    fn run(&self, context: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = context.player().map_err(|error| format!("{error:?}"))?;
        let host = context.server_host().map_err(|error| format!("{error:?}"))?;
        press_payload(host, player, &self.0);
        Ok(())
    }
}

/// A press from the payload: only while the player has one of the pipe menus open, only on the
/// pipe of that kind, and only within the menu's reach. The cursor stack travels with the press,
/// because a menu opened without a block has no server-side `MenuRef` to read it from.
pub fn press_payload(host: &mut dyn ServerHost, player: PlayerRef, press: &MenuPress) {
    let pos = [press.x, press.y, press.z];
    let button = press.button;
    let Some(level) = player.level(&*host) else { return };
    let Some(state_block) = level.block_state(&*host, pos) else { return };
    if state_block.block() != super::block_key() { return; }
    let kind = sim::material(super::kind_of_state(&*host, state_block));
    let wanted = match sim::MATERIALS[kind as usize].router {
        sim::Router::Propolis => crate::compat::screen::MENU,
        sim::Router::Diamond => DIAMOND,
        sim::Router::WoodDiamond => DIAMOND_WOOD,
        sim::Router::Emzuli => EMZULI,
        _ => return,
    };
    let opened = OPENED.lock().unwrap().iter().find(|open| open.player == player.uuid()).map(|open| (open.menu, open.pos));
    if wanted == crate::compat::screen::MENU && !player.entity().eye_position(&*host).is_some_and(|eye| {
        eye.into_iter().zip(pos).map(|(a,b)| (a - f64::from(b) - 0.5).powi(2)).sum::<f64>() <= 64.
    }) { return; }
    if opened != Some((wanted, pos)) {
        return;
    }
    if let (Some(eye), Some(centre)) = (player.entity().eye_position(&*host), Some([f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]))
        && eye.iter().zip(centre).any(|(here, there)| (here - there).abs() > 8.5)
    {
        return;
    }
    let Some((id, click)) = crate::gui::widget::decode(button) else { return };
    let name = level.dimension().id(&*host).unwrap_or_default();
    let Some(mut current) = super::state_at(&name, pos).or_else(|| {
        let entity = host.block_entity(level, pos)?;
        let nbt = entity.data(&*host)?;
        Some(behaviour::read(&*host, &nbt, kind))
    }) else {
        return;
    };
    let mut carried = press.item.as_deref().and_then(|item| {
        let count = u32::try_from(press.count.max(1)).ok()?;
        if press.components.is_empty() {
            let item = Identifier::parse_namespaced(item)?;
            let key = host.item_key(&item)?;
            let max = host.max_stack_size(key).unwrap_or(64);
            ItemStack::new(key, count.min(max))
        } else {
            let json = format!(
                "{{\"id\":\"{item}\",\"count\":{},\"components\":{}}}",
                count.min(64),
                press.components
            );
            host.recipe_result(&json).ok().flatten().or_else(|| {
                let item = Identifier::parse_namespaced(item)?;
                let key = host.item_key(&item)?;
                ItemStack::new(key, count.min(host.max_stack_size(key).unwrap_or(64)))
            })
        }
    });
    let changed = apply(host, player.uuid(), kind, &mut current, id, click, &mut carried);
    if !changed {
        return;
    }
    current.valid = current.filters.iter().any(Option::is_some);
    if behaviour::store(host, level, pos, &current) {
        award_filter(host, level, pos, &current, id, None);
    }
}

fn award_filter(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], current: &State, id: Id, nbt: Option<&Compound>) {
    // PipeBehaviourDiamond.onFilterSlotChange 只看被改动的那一面，进度归放置者。
    if sim::MATERIALS[current.kind as usize].router == sim::Router::Diamond
        && let Some(slot) = id.0.checked_sub(DIAMOND_FIRST).filter(|slot| *slot < 54)
        && current.filters.chunks_exact(9).nth(slot as usize / 9)
            .is_some_and(|row| row.iter().flatten().count() >= 7)
        && let Some(saved) = nbt.cloned().or_else(|| host.block_entity(level, pos)?.data(&*host))
        && let Some(owner) = crate::util::text(&saved, "FilterOwner").and_then(|id| id.parse().ok())
        && let Some(player) = host.player(owner)
    {
        crate::energy::advance::grant_player(host, player, "buildcrafttransport:too_many_pipe_filters");
    }
}

/// A pipe menu's press, from its block entity (`menu_button`): ghost filters, the diamond wooden
/// pipe's mode and an emzuli preset's paint. The block entity's NBT is the truth and is written
/// here; the level's table follows, and the client is synced at the next tick.
pub fn press(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, level: LevelRef) -> bool {
    let Some((id, click)) = crate::gui::widget::decode(event.context.id) else { return false };
    let Some(state_block) = level.block_state(&*host, [event.context.pos[0], event.context.pos[1], event.context.pos[2]]) else { return false };
    let kind = sim::material(super::kind_of_state(&*host, state_block));
    let name = level.dimension().id(&*host).unwrap_or_default().to_owned();
    let pos = [event.context.pos[0], event.context.pos[1], event.context.pos[2]];
    let Some(mut current) = super::state_at(&name, pos).or_else(|| Some(behaviour::read(&*host, &event.entity.nbt, kind))) else {
        return false;
    };
    let changed = apply(host, event.context.player, kind, &mut current, id, click, event.carried);
    if !changed {
        return false;
    }
    current.valid = current.filters.iter().any(Option::is_some);
    behaviour::write(&*host, &mut event.entity.nbt, &current);
    award_filter(host, level, pos, &current, id, Some(&event.entity.nbt));
    super::set_behaviour(&name, pos, &current);
    behaviour::sync_later(&name, pos);
    true
}

/// The press itself, from a decoded control: which menu's slot or button it names, and what it
/// changes in the pipe's state.
fn apply(host: &mut dyn ServerHost, player: u128, kind: u8, current: &mut State, id: Id, click: Click, carried: &mut Option<ItemStack>) -> bool {
    let router = sim::MATERIALS[kind as usize].router;
    let mut changed = false;
    match router {
        sim::Router::Propolis => {
            if let Some(slot) = id.0.checked_sub(0x500).filter(|n| *n < 54 && *n % 9 < 6) {
                changed = ghost_press(host, player, carried, &mut current.filters[slot as usize], click, crate::gui::ghost::Count::One);
            } else if let Some(choice) = id.0.checked_sub(0x540).filter(|n| *n < 6 * sim::propolis::RULE_COUNT) {
                let rule = &mut current.rules[(choice / sim::propolis::RULE_COUNT) as usize];
                let next = (choice % sim::propolis::RULE_COUNT) as u8;
                changed = next != *rule;
                *rule = next;
            }
        }
        sim::Router::Diamond => {
            if let Some(slot) = id.0.checked_sub(DIAMOND_FIRST).filter(|slot| *slot < 54) {
                let mut filters = current.filters.clone();
                changed |= ghost_press(host, player, carried, &mut filters[slot as usize], click, crate::gui::ghost::Count::Adjustable);
                current.filters = filters;
            }
        }
        sim::Router::WoodDiamond => {
            if let Some(slot) = id.0.checked_sub(WOOD_FIRST).filter(|slot| *slot < 9) {
                let mut filters = current.filters.clone();
                let was_current = current.current == slot as i8;
                changed |= ghost_press(host, player, carried, &mut filters[slot as usize], click, crate::gui::ghost::Count::Adjustable);
                current.filters = filters;
                if changed {
                    // `PipeBehaviourWoodDiamond.onSlotChanged`: filling a slot moves the cursor
                    // only while no filter was valid; clearing the current slot advances it.
                    if current.filters[slot as usize].is_some() {
                        if !current.valid {
                            current.current = slot as i8;
                        }
                    } else if was_current {
                        advance_state_filter(current);
                    }
                }
            } else if let Some(mode) = id.0.checked_sub(WOOD_MODE_FIRST).filter(|mode| *mode < 4) {
                current.mode = FilterMode::from_index(mode as u8);
                changed = true;
            }
        }
        sim::Router::Emzuli => {
            if let Some(slot) = id.0.checked_sub(EMZULI_FIRST).filter(|slot| *slot < 4) {
                let mut filters = current.filters.clone();
                changed |= ghost_press(host, player, carried, &mut filters[slot as usize], click, crate::gui::ghost::Count::Adjustable);
                current.filters = filters;
            } else if let Some(slot) = id.0.checked_sub(EMZULI_PAINT_FIRST).filter(|slot| *slot < 4) {
                let slot = slot as usize;
                let old = current.slot_colours[slot];
                // `GuiEmzuliPipe_BC8`'s button: left `getNextOrNull`, right `getPrevOrNull`,
                // middle clears (`ColourUtil`; white is id 0, black 15).
                current.slot_colours[slot] = if click.middle {
                    None
                } else if click.right {
                    match old {
                        None => Some(15),
                        Some(0) => None,
                        Some(dye) => Some(dye - 1),
                    }
                } else {
                    match old {
                        None => Some(0),
                        Some(15) => None,
                        Some(dye) => Some(dye + 1),
                    }
                };
                changed = current.slot_colours[slot] != old;
            }
        }
        _ => return false,
    }
    changed
}

fn ghost_press(host: &mut dyn ServerHost, player: u128, carried: &mut Option<ItemStack>, slot: &mut Option<ItemStack>, click: Click, count: crate::gui::ghost::Count) -> bool {
    let creative = host.player(player).is_some_and(|player| player.is_creative(&*host) == Some(true));
    crate::gui::ghost::click(slot, carried, click, creative, count, |item| host.max_stack_size(item).unwrap_or(64))
}

/// `PipeBehaviourWoodDiamond.advanceFilter` on a menu's state: the next non-empty slot, from the
/// current one round. It does not move when every slot is empty.
fn advance_state_filter(state: &mut State) {
    let count = 9;
    let last = usize::try_from(state.current).unwrap_or(0) % count;
    let mut at = last;
    loop {
        at = (at + 1) % count;
        if state.filters[at].is_some() {
            state.current = at as i8;
            state.valid = true;
            return;
        }
        if at == last {
            state.valid = state.filters[at].is_some();
            return;
        }
    }
}

/// Registers the three pipe menus: one `MenuPart` each, so a menu opened without a block finds
/// its panel.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    r.menu_part(crate::compat::screen::MENU, ScreenPart::new(&crate::compat::screen::PANEL));
    r.menu_part(DIAMOND, ScreenPart { menu: &DIAMOND_MENU });
    r.menu_part(DIAMOND_WOOD, ScreenPart { menu: &WOOD_MENU });
    r.menu_part(EMZULI, ScreenPart { menu: &EMZULI_MENU });
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = CLICK.set(payloads.play_to_server_typed(PayloadId("buildcrafttransport:pipe_menu".to_owned()), network_click));
    Ok(())
}

impl ScreenPart {
    pub fn new(menu: &'static dyn Menu) -> Self { Self { menu } }
}

/// 门和钻石管均是无方块菜单。屏幕报告空光标时，取同一窗口的最后一次
/// ContainerClickSent 预测。只用于幽灵参数，关窗由 reset_cursor 清空。
pub(crate) fn gate_cursor(host: &dyn ClientHost) -> Option<ItemStack> {
    let (item, count, components) = cursor()?;
    let key = host.item_key(&Identifier::parse_namespaced(&item)?)?;
    let count = u32::try_from(count).ok()?.min(host.max_stack_size(key).unwrap_or(64));
    if components.is_empty() {
        ItemStack::new(key, count)
    } else {
        host.recipe_result(&format!(
            "{{\"id\":\"{item}\",\"count\":{count},\"components\":{components}}}"
        )).ok().flatten()
    }
}
