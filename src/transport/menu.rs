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
                Rect::at(x, y),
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
    let _ = player.open_mod_menu(host, key, title, extra, Some(click.pos), MenuReplace::CloseFirst).ok()?;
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
        let _ = event.menu.click_button(&mut *host, button_id);
    }
    Flow::Cancel
}

/// A pipe menu's press, from its block entity (`menu_button`): ghost filters, the diamond wooden
/// pipe's mode and an emzuli preset's paint. The block entity's NBT is the truth and is written
/// here; the level's table follows, and the client is synced at the next tick.
pub fn press(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, level: LevelRef) -> bool {
    let Some((id, click)) = crate::gui::widget::decode(event.context.id) else { return false };
    let Some(state_block) = level.block_state(&*host, [event.context.pos[0], event.context.pos[1], event.context.pos[2]]) else { return false };
    let kind = sim::material(super::kind_of_state(&*host, state_block));
    let router = sim::MATERIALS[kind as usize].router;
    let mut current = behaviour::read(&*host, &event.entity.nbt, kind);
    let mut changed = false;
    match router {
        sim::Router::Diamond => {
            if let Some(slot) = id.0.checked_sub(DIAMOND_FIRST).filter(|slot| *slot < 54) {
                let mut filters = current.filters.clone();
                changed |= ghost_press(host, event, &mut filters[slot as usize], click, false);
                current.filters = filters;
            }
        }
        sim::Router::WoodDiamond => {
            if let Some(slot) = id.0.checked_sub(WOOD_FIRST).filter(|slot| *slot < 9) {
                let mut filters = current.filters.clone();
                changed |= ghost_press(host, event, &mut filters[slot as usize], click, false);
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
                changed |= ghost_press(host, event, &mut filters[slot as usize], click, false);
                current.filters = filters;
                if changed {
                    current.current = slot as i8;
                }
            } else if let Some(slot) = id.0.checked_sub(EMZULI_PAINT_FIRST).filter(|slot| *slot < 4) {
                let slot = slot as usize;
                let old = current.slot_colours[slot];
                current.slot_colours[slot] = if click.shift {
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
    if !changed {
        return false;
    }
    current.valid = current.filters.iter().any(Option::is_some);
    behaviour::write(&*host, &mut event.entity.nbt, &current);
    let name = level.dimension().id(&*host).unwrap_or_default().to_owned();
    super::set_behaviour(&name, [event.context.pos[0], event.context.pos[1], event.context.pos[2]], &current);
    behaviour::sync_later(&name, [event.context.pos[0], event.context.pos[1], event.context.pos[2]]);
    true
}

fn ghost_press(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, slot: &mut Option<ItemStack>, click: Click, one: bool) -> bool {
    let creative = host.player(event.context.player).is_some_and(|player| player.is_creative(&*host) == Some(true));
    let count = if one { crate::gui::ghost::Count::One } else { crate::gui::ghost::Count::Held };
    crate::gui::ghost::click(slot, event.carried, click, creative, count, |item| host.max_stack_size(item).unwrap_or(64))
}

/// Registers the three pipe menus: one `MenuPart` each, so a menu opened without a block finds
/// its panel.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    r.menu_part(DIAMOND, ScreenPart { menu: &DIAMOND_MENU });
    r.menu_part(DIAMOND_WOOD, ScreenPart { menu: &WOOD_MENU });
    r.menu_part(EMZULI, ScreenPart { menu: &EMZULI_MENU });
    Ok(())
}
