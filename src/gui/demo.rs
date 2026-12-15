//! A menu with one of every control the framework has, to try them on the real client. It is
//! for debugging only: its block `buildcraftlib:gui_demo` is in no creative tab and has no
//! recipe; `/give buildcraftlib:gui_demo` or `setblock … buildcraftlib:gui_demo` makes one.
//!
//! The controls, from the top:
//!
//! | where | what | server side |
//! | --- | --- | --- |
//! | row 1 | a container slot; an output slot (takes nothing); a fixed slot (neither takes nor gives); three ghost slots whose count adjusts; a record slot (a container slot the host hides); a preview of the first ghost | NBT `Ghost`; container slot 3 |
//! | row 2 | `Sheet::Large` | NBT `Press` |
//! | row 3 | `Sheet::Small`, and a list with a thumb that shows the share of the list that is visible | `Small` |
//! | row 4 | `Sheet::Half`, a toggle (`Quarter`), a radio pair (`Eighth`) | `Half`, `Toggle`, `Radio` |
//! | row 5 | `Left`/`Right` arrows (a page number), the `Lock` toggle, an image button (`GuiList`'s), `Tiny`, the game's own button, a button the client answers itself (it asks the guide for a page) | `Page`, `Lock`, `Image`, `Tiny`, `Vanilla` |
//! | row 6 | a gauge, an arrow, a tank, a text field, two scrolling lists with a fixed thumb each | `Name` (Enter in the field) |
//!
//! Three ledgers: the owner's, a power ledger fed by the LARGE button's count, and help (the LARGE
//! button has a help entry). The gauge and the arrow move by the block entity's tick counter.

use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::gui::frame::{Menu, Ui, ENGINE_POWER_KEY};
use crate::gui::ghost;
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::gui::scroll::{Scroll, Thumb};
use crate::gui::widget::{Click, Id, Look, Sheet, SHEET};
use crate::util;

/// The block and its menu type.
pub const BLOCK: &str = "buildcraftlib:gui_demo";
pub const MENU: &str = "buildcraftlib:gui_demo";

/// The demo's menu, once.
pub static SCREEN: Demo = Demo;

pub struct Demo;

const PANEL: &str = "buildcraftlib:gui/gui_demo";
const SIZE: [f32; 2] = [268.0, 236.0];
const INK: u32 = 0xff_40_40_40;
const ROW: f32 = 118.0;
const KEYS: [&str; 5] = ["gui.ledger.ownership", "gui.ledger.ownership.none", "gui.power", "gui.currentOutput", "gui.heat"];

/// The controls' numbers: each one of a kind its own.
const LARGE: Id = Id(1);
const SMALL: Id = Id(2);
const HALF: Id = Id(3);
const TOGGLE: Id = Id(4);
const RADIO: [Id; 2] = [Id(5), Id(6)];
const LEFT: Id = Id(7);
const RIGHT: Id = Id(8);
const LOCK: Id = Id(9);
const IMAGE: Id = Id(10);
const TINY: Id = Id(11);
const VANILLA: Id = Id(12);
const NAME: Id = Id(13);
const LISTS: [Id; 3] = [Id(14), Id(15), Id(16)];
/// The ghost slots, numbered in a row: `ghost::press` takes them by their first number.
const GHOSTS: [Id; 3] = [Id(20), Id(21), Id(22)];
const RECORD: Id = Id(23);
/// A button the client answers itself: it asks the guide for this menu's own page.
const GUIDE: Id = Id(24);
/// The page the demo asks the guide for. The demo answers it itself, to show the hand-over; the
/// guide itself (work package 29) registers the real opener.
const GUIDE_PAGE: &str = "buildcraftlib:gui_demo";
const GUIDE_RECT: Rect = Rect::new(216.0, 98.0, 50.0, 15.0);
static GUIDE_ANSWERED: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));

/// The menu's container slots, by number.
const RECORD_SLOT: usize = 3;

/// Where the controls are, from the panel's top left.
const LARGE_RECT: Rect = Rect::new(8.0, 36.0, 200.0, 20.0);
const TIP_RECT: Rect = Rect::new(152.0, 98.0, 56.0, 18.0);
const GHOST_RECT: Rect = Rect::new(68.0, 15.0, 16.0, 16.0);
const RECORD_RECT: Rect = Rect::at(128.0, 14.0);
const PREVIEW_RECT: Rect = Rect::at(152.0, 14.0);
const GAUGE: Rect = Rect::new(8.0, ROW, 8.0, 32.0);
const ARROW: Rect = Rect::new(20.0, 126.0, 24.0, 16.0);
const TANK: Rect = Rect::new(48.0, ROW, 20.0, 32.0);
const FIELD: Rect = Rect::new(72.0, ROW, 80.0, 16.0);
const LISTS_AT: [Rect; 3] = [Rect::new(156.0, ROW, 26.0, 32.0), Rect::new(194.0, ROW, 26.0, 32.0), Rect::new(216.0, 60.0, 28.0, 36.0)];
const TRACKS: [Rect; 3] = [Rect::new(184.0, ROW, 6.0, 32.0), Rect::new(222.0, ROW, 6.0, 32.0), Rect::new(248.0, 60.0, 6.0, 36.0)];
/// A scrollbar with a thumb of a fixed height for a list 32 high (`GuiRobotProcessor`: 12 high).
const LIST_SCROLL: Scroll = Scroll::new(12, 3, 20.0, 12.0);
const LIST_ROWS: usize = 12;
const VISIBLE_ROWS: usize = 3;
/// One whose thumb is the share of the list that is shown (`GuiElectronicLibrary`): 40 rows, 3
/// of them in a window 36 high.
const SHARE_ROWS: usize = 40;
const SHARE_SHOWN: usize = 3;
/// Each list's rows and how many of them a window shows.
const WINDOWS: [(usize, usize); 3] = [(LIST_ROWS, VISIBLE_ROWS), (LIST_ROWS, VISIBLE_ROWS), (SHARE_ROWS, SHARE_SHOWN)];

/// The menu's data slots: what each one carries.
const D_PRESS: usize = 0;
const D_SMALL: usize = 1;
const D_HALF: usize = 2;
const D_TOGGLE: usize = 3;
const D_RADIO: usize = 4;
const D_PAGE: usize = 5;
const D_LOCK: usize = 6;
const D_IMAGE: usize = 7;
const D_VANILLA: usize = 9;
const D_GHOST: usize = 10;
const D_NAME: usize = 16;
const NAME_SLOTS: usize = 8;
const D_GAUGE: usize = 24;
const D_ARROW: usize = 25;
const D_TANK: usize = 26;
const D_RECORD: usize = 27;

impl Menu for Demo {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    /// The container slot, the output slot and the fixed slot; the record slot is the menu's own.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([8.0, 14.0]), Some([28.0, 14.0]), Some([48.0, 14.0]), None]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        // The panel's texture has no slot frames of its own: the host's three, the record slot's
        // and the preview's, and the player's.
        ui.host_slots();
        ui.slot(RECORD_RECT, 0xff_8b_8b_8b);
        ui.slot(PREVIEW_RECT, 0xff_8b_8b_8b);
        ui.inventory();
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&KEYS);
        let data = ui.data();
        let value = |at: usize| data.get(at).copied().unwrap_or(0);
        ui.text([8.0, 4.0], "wp03: every control of the GUI framework", INK, false);
        // Row 1.
        ui.tip(Rect::at(8.0, 14.0), "A container slot: the host draws it, the block entity stores it.");
        ui.tip(Rect::at(28.0, 14.0), "An output slot: nothing goes in by hand.");
        ui.tip(Rect::at(48.0, 14.0), "A fixed slot: nothing goes in and nothing comes out by hand.");
        for (index, id) in GHOSTS.iter().enumerate() {
            ui.ghost_at(*id, GHOST_RECT.offset(20.0 * index as f32, 0.0), D_GHOST + 2 * index);
        }
        ui.tip(GHOST_RECT, "A ghost slot: a copy of what you hold. Left: all, right: one, again with the same item: more, Shift: clear.");
        ui.ghost_at(RECORD, RECORD_RECT, D_RECORD);
        ui.tip(RECORD_RECT, "A record slot: one of what you hold is kept in the machine's own slot 3.");
        ui.preview_at(PREVIEW_RECT, D_GHOST);
        ui.tip(PREVIEW_RECT, "A preview: the first ghost slot, only shown.");
        ui.text([174.0, 19.0], "preview", INK, false);
        // Row 2 to 4.
        ui.button(LARGE, LARGE_RECT, Sheet::Large, button(format!("LARGE: {}", value(D_PRESS))));
        ui.tip(LARGE_RECT, "A LARGE sheet button. Left +1, right -1, Shift x10.");
        ui.help(Help::new(LARGE_RECT, 0xff_ff_ff_1f, "buildcraft.help.stone_engine.flame.title", "buildcraft.help.stone_engine.flame"));
        ui.button(SMALL, Rect::new(8.0, 60.0, 200.0, 15.0), Sheet::Small, button(format!("SMALL: {}", value(D_SMALL))));
        let share = ui.scroll(LISTS[2], TRACKS[2], LISTS_AT[2], Scroll::proportional(SHARE_ROWS as i32, SHARE_SHOWN as i32, LISTS_AT[2].h, 12.0), Thumb::Plain);
        draw_list(ui, 2, share);
        ui.button(HALF, Rect::new(8.0, 79.0, 100.0, 15.0), Sheet::Half, button(format!("HALF: {}", value(D_HALF))));
        ui.button(TOGGLE, Rect::new(112.0, 79.0, 50.0, 15.0), Sheet::Quarter, button("Toggle").active(value(D_TOGGLE) != 0));
        for (index, id) in RADIO.iter().enumerate() {
            ui.button(*id, Rect::new(166.0 + 28.0 * index as f32, 79.0, 25.0, 15.0), Sheet::Eighth, button(["On", "Off"][index]).active(value(D_RADIO) == index as i32));
        }
        // Row 5.
        ui.button(LEFT, Rect::new(8.0, 98.0, 10.0, 16.0), Sheet::Left, button(""));
        ui.button(RIGHT, Rect::new(20.0, 98.0, 10.0, 16.0), Sheet::Right, button(""));
        ui.text([34.0, 102.0], &format!("{}/10", value(D_PAGE).clamp(0, 9) + 1), INK, false);
        ui.button(LOCK, Rect::new(58.0, 98.0, 16.0, 16.0), Sheet::Lock, button("").active(value(D_LOCK) != 0));
        ui.button(
            IMAGE,
            Rect::new(80.0, 100.0, 11.0, 11.0),
            Look::Image { sheet: "buildcraftcore:gui/list_new", frame: [176.0, 16.0], icon: [176.0, 28.0], size: 11.0 },
            button("").active(value(D_IMAGE) != 0),
        );
        ui.button(TINY, Rect::new(99.0, 101.0, 10.0, 10.0), Sheet::Tiny, button(""));
        ui.button(VANILLA, Rect::new(116.0, 98.0, 32.0, 20.0), Look::Vanilla, button(format!("{}", value(D_VANILLA))));
        let answered = *GUIDE_ANSWERED.lock().unwrap();
        ui.button(GUIDE, GUIDE_RECT, Sheet::Quarter, button(if answered { "Guide ok" } else { "Guide" }));
        ui.tip(GUIDE_RECT, "A button the client answers itself: it asks the guide for a page, and the guide answers on the next tick.");
        ui.tip(TIP_RECT, "Only a tooltip lives here: rest the pointer on this text.");
        ui.text([TIP_RECT.x, TIP_RECT.y + 5.0], "tooltip", INK, false);
        // Row 6.
        ui.gauge(GAUGE, PANEL, [272.0, 0.0, 8.0, 32.0], value(D_GAUGE) as f32 / 200.0, crate::gui::frame::Fill::Up);
        ui.gauge(ARROW, PANEL, [272.0, 42.0, 24.0, 16.0], value(D_ARROW) as f32 / 1000.0, crate::gui::frame::Fill::Right);
        ui.tank(TANK, Some("minecraft:water"), value(D_TANK) as f32 / 1000.0);
        ui.tip(TANK, "A tank: 620 mB of water.");
        let _ = ui.field(NAME, FIELD, NAME_SLOTS);
        ui.text([FIELD.x, FIELD.y + 18.0], &format!("> {}", crate::gui::data::unpack_text(data, D_NAME, NAME_SLOTS)), INK, false);
        ui.tip(FIELD, "Type a name, press Enter: it is stored in the block entity.");
        for index in 0..2 {
            let scroll = ui.scroll(LISTS[index], TRACKS[index], LISTS_AT[index], LIST_SCROLL, if index == 0 { Thumb::Plain } else { THUMB_SPRITE });
            draw_list(ui, index, scroll);
        }
        ui.tip(LISTS_AT[0], "A list of 12 rows, 3 shown: turn the wheel over it or drag the thumb.");
        ui.tip(LISTS_AT[2], "40 rows, 3 shown: the thumb is the share of the list that is shown.");
        // The ledgers.
        ui.ledger(Ledger::ownership("", &|key| t.get(key)));
        let rows = [
            ("gui.currentOutput", format!("{} MJ/t", util::mj_number(i64::from(value(D_PRESS)).max(0) * 1_000_000))),
            ("gui.heat", util::heat_number(20.0 + f64::from(value(D_PRESS).clamp(0, 200)))),
        ];
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(1, true), &|key| t.get(key), &rows));
        ui.help_ledger();
    }

    /// The guide button never reaches the server.
    fn press_client(&self, id: Id) -> bool {
        if id != GUIDE {
            return false;
        }
        // Asks for the page; whether any guide would answer is the guide's to say.
        let _ = crate::gui::guide::show(GUIDE_PAGE);
        true
    }
    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, click: Click) -> bool {
        // The ghost slots and the record slot are the framework's; the rest changes a number.
        if let Some(changed) = ghost::press(host, event, id, click, GHOSTS[0], GHOSTS.len(), "Ghost", ghost::Count::Adjustable) {
            return changed;
        }
        if id == RECORD {
            return crate::gui::frame::record(event, RECORD_SLOT, click);
        }
        // Left is one on, right one back; Shift makes it ten.
        let step = if click.shift { 10 } else { 1 } * if click.right { -1 } else { 1 };
        let count = |nbt: &Compound, key: &str| util::int(nbt, key) as i64;
        let nbt = &mut event.entity.nbt;
        match id.0 {
            1..=3 => {
                let key = ["Press", "Small", "Half"][usize::from(id.0 - 1)];
                let next = (count(nbt, key) + step).clamp(0, 99_999);
                util::put(nbt, key, Tag::Int(next as i32));
            }
            4 | 9 | 10 => {
                let key = match id.0 {
                    4 => "Toggle",
                    9 => "Lock",
                    _ => "Image",
                };
                let next = i32::from(util::byte(nbt, key) == 0);
                util::put(nbt, key, Tag::Byte(next as i8));
            }
            5 | 6 => util::put(nbt, "Radio", Tag::Byte(i8::from(id.0 == 6))),
            7 | 8 => {
                let next = (count(nbt, "Page") + if id.0 == 7 { -1 } else { 1 }).rem_euclid(10);
                util::put(nbt, "Page", Tag::Int(next as i32));
            }
            11 => util::put(nbt, "Tiny", Tag::Int(count(nbt, "Tiny") as i32 + 1)),
            12 => util::put(nbt, "Vanilla", Tag::Int(count(nbt, "Vanilla") as i32 + 1)),
            // Nothing else is a button of the server's: the guide button is answered on the client.
            _ => return false,
        }
        true
    }
    fn typed(&self, host: &mut dyn ServerHost, entity: &mut ModBlockEntityView<'_>, id: Id, text: &str) -> bool {
        let _ = host;
        if id != NAME {
            return false;
        }
        util::put(&mut entity.nbt, "Name", Tag::String(text.trim().into()));
        true
    }
}

/// A list's window: the rows `scroll` has turned to, cut to the list's rectangle.
fn draw_list(ui: &mut Ui<'_>, list: usize, scroll: i32) {
    let (rows, shown) = WINDOWS[list];
    let rect = LISTS_AT[list];
    let line_height = rect.h / shown as f32;
    ui.clip(rect, |ui| {
        for (row, line) in (0..shown).map(|row| row + scroll as usize).filter(|row| *row < rows).zip(0..) {
            ui.text([rect.x + 2.0, rect.y + 2.0 + line_height * line as f32], &format!("{}{:02}", ["a", "b", "c"][list], row), INK, false);
        }
    });
}

/// A sprite thumb: the TINY button's two states off the button sheet stand in for BCCE's own.
const THUMB_SPRITE: Thumb = Thumb::Sprite { sheet: SHEET, enabled: [236.0, 48.0, 10.0, 10.0], disabled: [226.0, 48.0, 10.0, 10.0], size: 8.0 };

fn button(text: impl Into<String>) -> crate::gui::frame::Button {
    crate::gui::frame::Button::new(text)
}

/// What the menu shows, from the entity's compound and its record slot.
fn data(host: &dyn ServerHost, nbt: &Compound, record: Option<&ItemStack>, ticks: i64, out: &mut Vec<i32>) {
    let int = |key: &str| util::int(nbt, key);
    let byte = |key: &str| i32::from(util::byte(nbt, key));
    out.extend([int("Press"), int("Small"), int("Half"), byte("Toggle"), byte("Radio"), int("Page"), byte("Lock"), byte("Image"), int("Tiny"), int("Vanilla")]);
    ghost::publish(host, nbt, "Ghost", GHOSTS.len(), out);
    crate::gui::data::pack_text(&util::text(nbt, "Name").unwrap_or_default(), NAME_SLOTS, out);
    out.push((ticks.rem_euclid(200)) as i32);
    out.push((ticks.rem_euclid(40) * 25) as i32);
    out.push(620);
    crate::gui::items::publish(host, record, out);
}

/// Registers the debug block, its block entity and its menu. From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let rules = crate::gui::menu::Rules { outputs: &[1], fixed: &[2], filters: &[] };
    crate::gui::menu::declare(BLOCK, MENU, rules);
    let entity = r.block_entity_type("gui_demo").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, DemoPart).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, DemoBlock);
    r.block_container(&block, rules.container(4, MENU));
    crate::gui::guide::register(|_, page| {
        let mine = page == GUIDE_PAGE;
        if mine {
            *GUIDE_ANSWERED.lock().unwrap() = true;
        }
        mine
    });
    Ok(())
}

/// A new level came up on the client: the guide has answered nothing yet.
pub fn reset() {
    *GUIDE_ANSWERED.lock().unwrap() = false;
}

/// The demo's block entity: its tick feeds the menu, and the menu's hooks.
pub struct DemoPart;

#[mod_api::horizon_part]
impl BlockPart for DemoPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for DemoPart {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        crate::gui::menu::on_load(side, event);
    }

    /// Everything may go in: the filter slots take any item.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        let _ = event;
        Some(true)
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let ticks = util::long(&event.entity.nbt, "Ticks").wrapping_add(1);
        util::put(&mut event.entity.nbt, "Ticks", Tag::Long(ticks));
        crate::gui::text::drain(host, event, &SCREEN);
        let mut shown = Vec::with_capacity(32);
        data(host, &event.entity.nbt, event.entity.items.get(RECORD_SLOT).and_then(|stack| stack.as_ref()), ticks, &mut shown);
        if shown != event.entity.data {
            event.entity.data = shown;
            *event.reply = BlockEntityTickReply::Changed;
        }
        crate::gui::menu::grown(host, event);
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &SCREEN);
    }
}

/// How the demo is opened: with anything in hand, as the engine is.
pub struct DemoBlock;

#[mod_api::horizon_part]
impl BlockPart for DemoBlock {
    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        crate::gui::menu::open(host, event.click, level)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        host.player(event.click.player)?.level(host)?;
        // A block item held against it still places: the answer does not use the click up.
        Some(InteractionResult::TryWithEmptyHand)
    }
}
