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
fn client_pipe(ui: &Ui<'_>) -> Option<(Pos, std::sync::Arc<State>)> {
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

    /// The content menu needs one container slot (the menu format has no zero-slot menu). It sits
    /// at the panel's corner, draws no frame (`own_background`) and stays empty: the menu draws
    /// its own ghost slots.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([0.0, 0.0])]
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
        vec![Some([0.0, 0.0])]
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
        }
        if state.mode.round_robin() {
            let x = if state.valid { 18.0 * state.current.max(0) as f32 } else { 0.0 };
            let v = if state.valid { 0.0 } else { 20.0 };
            ui.sprite(Rect::at(6.0 + x, 16.0), WOOD_PANEL, [176.0, v, 20.0, 20.0]);
        }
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
        vec![Some([0.0, 0.0])]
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
                Some(dye) => format!("buildcraftcore:items/paintbrush/{}", crate::core::items::DYES[dye as usize]),
                None => EMZULI_PANEL.to_owned(),
            };
            let src = if state.slot_colours[slot].is_some() { [0.0, 0.0, 16.0, 16.0] } else { [176.0, 40.0, 16.0, 16.0] };
            ui.sprite(Rect::at(x + 2.0, y + 2.0), &icon, src);
        }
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
    let window = player.open_mod_menu(host, key, title, extra, Some(click.pos), MenuReplace::CloseFirst).ok()??;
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
        DIAMOND => Some(&DIAMOND_MENU),
        DIAMOND_WOOD => Some(&WOOD_MENU),
        EMZULI => Some(&EMZULI_MENU),
        _ => None,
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

/// `container_mouse_input_pre`: a press on a pipe menu's ghost slot, mode button or paint button
/// is sent to the server as that control's number; the game's slot handling never sees it.
pub fn mouse_input(host: &mut dyn ClientHost, event: &mut ContainerMouseInputPreEvent) -> Flow {
    let Some(id) = event.menu.kind(&*host).flatten().and_then(|kind| menu_for(&kind)) else { return Flow::Continue };
    let ContainerMouseInput::Button { button, pressed } = event.input else { return Flow::Continue };
    if !pressed || button > 2 {
        return Flow::Continue;
    }
    let cursor = host.cursor();
    let Some(origin) = origin_of(id.name()) else { return Flow::Continue };
    let at = [cursor[0] - origin[0], cursor[1] - origin[1]];
    let Some(button_id) = frame::click(&*host, at, button == 1, id) else { return Flow::Continue };
    if button_id > 0 {
        // A pipe menu has no block entity the game's menu button path finds; the press goes to
        // the server with the pipe's position instead.
        if let Some(click) = MenuPress::from_session(&*host, button_id) {
            if let Some(token) = CLICK.get() {
                let _ = token.send(&mut *host, &click);
            }
        } else {
            let _ = event.menu.click_button(&mut *host, button_id);
        }
    }
    Flow::Cancel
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
    /// never consumes it, as BCCE's `SlotPhantom` does.
    pub item: Option<String>,
    pub count: i32,
}

impl MenuPress {
    fn from_session(host: &dyn ClientHost, button: i32) -> Option<Self> {
        let extra = host.screen_extra_data()?;
        if extra.len() < 13 {
            return None;
        }
        let (item, count) = cursor().map_or((None, 0), |(item, count)| (Some(item), count));
        Some(Self {
            x: i32::from_le_bytes(extra[1..5].try_into().ok()?),
            y: i32::from_le_bytes(extra[5..9].try_into().ok()?),
            z: i32::from_le_bytes(extra[9..13].try_into().ok()?),
            button,
            item,
            count,
        })
    }
}

static CLICK: OnceLock<ToServer<MenuPress>> = OnceLock::new();
/// A press on a pipe menu, taken in the read-only screen hook and sent with the next client tick's
/// mutable host.
static PENDING: LazyLock<Mutex<Option<MenuPress>>> = LazyLock::new(|| Mutex::new(None));
/// The client's cursor stack, as the last container click left it: the item id and count.
static CURSOR: LazyLock<Mutex<Option<(String, i32)>>> = LazyLock::new(|| Mutex::new(None));

fn cursor() -> Option<(String, i32)> {
    CURSOR.lock().unwrap().clone()
}

/// `container_click_sent`: the cursor stack after each prediction. A pipe menu's phantom slots
/// do not change the cursor (they take a copy), so the last value is what a press meets.
pub fn click_sent(_: &dyn ClientHost, event: &mut ContainerClickSentEvent<'_>) {
    let carried = event.click.carried.as_ref().and_then(|stack| stack.item.clone().map(|item| (item, stack.count)));
    *CURSOR.lock().unwrap() = carried;
}

/// No screen is open any more: the game gave the cursor stack back to the inventory.
pub fn reset_cursor() {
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
    let Some(encoded) = frame::click(host, at, button == 1, id) else { return false };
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
/// pipe of that kind, and only within the menu's reach. The cursor stack is the server's own.
pub fn press_payload(host: &mut dyn ServerHost, player: PlayerRef, press: &MenuPress) {
    let pos = [press.x, press.y, press.z];
    let button = press.button;
    let Some(level) = player.level(&*host) else { return };
    let Some(state_block) = level.block_state(&*host, pos) else { return };
    if state_block.block() != super::block_key() { return; }
    let kind = sim::material(super::kind_of_state(&*host, state_block));
    let wanted = match sim::MATERIALS[kind as usize].router {
        sim::Router::Diamond => DIAMOND,
        sim::Router::WoodDiamond => DIAMOND_WOOD,
        sim::Router::Emzuli => EMZULI,
        _ => return,
    };
    let opened = OPENED.lock().unwrap().iter().find(|open| open.player == player.uuid()).map(|open| (open.menu, open.pos));
    if opened != Some((wanted, pos)) {
        return;
    }
    if let (Some(eye), Some(centre)) = (player.entity().eye_position(&*host), Some([f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]))
        && eye.iter().zip(centre).any(|(here, there)| (here - there).abs() > 8.5)
    {
        return;
    }
    let Some((id, click)) = crate::gui::widget::decode(button) else { return };
    let now = level.game_time(&*host).unwrap_or(0);
    if already_pressed(player.uuid(), button, now) {
        return;
    }
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some(mut nbt) = entity.data(&*host) else { return };
    let mut current = behaviour::read(&*host, &nbt, kind);
    let mut carried = press.item.as_deref().and_then(|item| {
        let item = Identifier::parse_namespaced(item)?;
        let key = host.item_key(&item)?;
        ItemStack::new(key, u32::try_from(press.count.max(1)).ok()?)
    });
    let changed = apply(host, player.uuid(), kind, &mut current, id, click, &mut carried);
    if !changed {
        return;
    }
    current.valid = current.filters.iter().any(Option::is_some);
    // The saved compound, changed and put back: a cleared filter is a removed key, which
    // `merge_data` cannot express.
    behaviour::write(&*host, &mut nbt, &current);
    if entity.replace_data(host, nbt).is_ok() {
        if let Some(name) = level.dimension().id(&*host) {
            super::set_behaviour(&name, pos, &current);
        }
        host.block_entity_sync(pos);
        note_pressed(player.uuid(), button, now);
    }
}

/// A pipe menu's press, from its block entity (`menu_button`): ghost filters, the diamond wooden
/// pipe's mode and an emzuli preset's paint. The block entity's NBT is the truth and is written
/// here; the level's table follows, and the client is synced at the next tick.
pub fn press(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, level: LevelRef) -> bool {
    let Some((id, click)) = crate::gui::widget::decode(event.context.id) else { return false };
    let Some(state_block) = level.block_state(&*host, [event.context.pos[0], event.context.pos[1], event.context.pos[2]]) else { return false };
    let kind = sim::material(super::kind_of_state(&*host, state_block));
    let now = level.game_time(&*host).unwrap_or(0);
    if already_pressed(event.context.player, event.context.id, now) {
        return true;
    }
    let mut current = behaviour::read(&*host, &event.entity.nbt, kind);
    let changed = apply(host, event.context.player, kind, &mut current, id, click, event.carried);
    if !changed {
        return false;
    }
    current.valid = current.filters.iter().any(Option::is_some);
    behaviour::write(&*host, &mut event.entity.nbt, &current);
    let name = level.dimension().id(&*host).unwrap_or_default().to_owned();
    super::set_behaviour(&name, [event.context.pos[0], event.context.pos[1], event.context.pos[2]], &current);
    behaviour::sync_later(&name, [event.context.pos[0], event.context.pos[1], event.context.pos[2]]);
    note_pressed(event.context.player, event.context.id, now);
    true
}

/// The press itself, from a decoded control: which menu's slot or button it names, and what it
/// changes in the pipe's state.
fn apply(host: &mut dyn ServerHost, player: u128, kind: u8, current: &mut State, id: Id, click: Click, carried: &mut Option<ItemStack>) -> bool {
    let router = sim::MATERIALS[kind as usize].router;
    let mut changed = false;
    match router {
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
                changed |= ghost_press(host, player, carried, &mut filters[slot as usize], click, crate::gui::ghost::Count::Adjustable);
                current.filters = filters;
                if changed {
                    current.current = slot as i8;
                    current.valid = true;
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
                if changed {
                    current.current = slot as i8;
                }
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

/// The presses already applied this tick, so a menu button that both the mod hook and the block
/// entity hook see is applied once.
static PRESSED: LazyLock<Mutex<Vec<(u128, i32, i64)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn already_pressed(player: u128, id: i32, now: i64) -> bool {
    let mut pressed = PRESSED.lock().unwrap();
    pressed.retain(|(_, _, at)| *at >= now - 2);
    pressed.iter().any(|(who, control, at)| *who == player && *control == id && *at == now)
}

fn note_pressed(player: u128, id: i32, now: i64) {
    PRESSED.lock().unwrap().push((player, id, now));
}

/// `Hooks::menu_button`: a pipe menu opened without a block reaches its block entity only through
/// the position the server named when it opened. That entity is read and written here; the pipe
/// part's own hook sees the same press and skips it through [`PRESSED`].
pub fn hook_button(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) -> bool {
    let Some(player) = host.player(event.context.player) else { return false };
    let Some(level) = player.level(&*host) else { return false };
    let pos = [event.context.pos[0], event.context.pos[1], event.context.pos[2]];
    let Some(state_block) = level.block_state(&*host, pos) else { return false };
    if state_block.block() != super::block_key() {
        return false;
    }
    let kind = sim::material(super::kind_of_state(&*host, state_block));
    let Some((id, click)) = crate::gui::widget::decode(event.context.id) else { return false };
    let now = level.game_time(&*host).unwrap_or(0);
    if already_pressed(event.context.player, event.context.id, now) {
        return true;
    }
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let Some(mut nbt) = entity.data(&*host) else { return false };
    let mut current = behaviour::read(&*host, &nbt, kind);
    let changed = apply(host, event.context.player, kind, &mut current, id, click, event.carried);
    if !changed {
        return false;
    }
    current.valid = current.filters.iter().any(Option::is_some);
    behaviour::write(&*host, &mut nbt, &current);
    if entity.replace_data(host, nbt).is_err() {
        return false;
    }
    if let Some(name) = level.dimension().id(&*host) {
        super::set_behaviour(&name, pos, &current);
        host.block_entity_sync(pos);
    }
    note_pressed(event.context.player, event.context.id, now);
    true
}

/// Registers the three pipe menus: one `MenuPart` each, so a menu opened without a block finds
/// its panel.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    r.menu_part(DIAMOND, ScreenPart { menu: &DIAMOND_MENU });
    r.menu_part(DIAMOND_WOOD, ScreenPart { menu: &WOOD_MENU });
    r.menu_part(EMZULI, ScreenPart { menu: &EMZULI_MENU });
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = CLICK.set(payloads.play_to_server_typed(PayloadId("buildcrafttransport:pipe_menu".to_owned()), network_click));
    Ok(())
}
