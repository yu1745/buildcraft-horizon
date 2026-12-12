//! A menu with one of every control the framework has, to try them on the real client. It is
//! for debugging only: its block `buildcraftlib:gui_demo` is in no creative tab and has no
//! recipe; `/give buildcraftlib:gui_demo` or `setblock … buildcraftlib:gui_demo` makes one.
//!
//! The controls, from the top:
//!
//! | where | what | server side |
//! | --- | --- | --- |
//! | row 1 | a container slot, three ghost slots, two filter slots (container slots with a coloured ground) | the ghost slots in NBT `Ghost` |
//! | row 2 | `Sheet::Large` | NBT `Press` |
//! | row 3 | `Sheet::Small` | `Small` |
//! | row 4 | `Sheet::Half`, a toggle (`Quarter`), a radio pair (`Eighth`) | `Half`, `Toggle`, `Radio` |
//! | row 5 | `Left`/`Right` arrows (a page number), the `Lock` toggle, an image button (`GuiList`'s), `Tiny`, the game's own button | `Page`, `Lock`, `Image`, `Tiny`, `Vanilla` |
//! | row 6 | a gauge, an arrow, a tank, a text field, two scrolling lists with a scrollbar each | `Name` (Enter in the field) |
//!
//! Three ledgers: the owner's, a power ledger fed by the LARGE button's count, and help (the LARGE
//! button has a help entry). The gauge and the arrow move by the block entity's tick counter.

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
const SIZE: [f32; 2] = [240.0, 236.0];
const INK: u32 = 0xff_40_40_40;
const ROW: f32 = 118.0;
const KEYS: [&str; 5] = ["gui.ledger.ownership", "gui.ledger.ownership.none", "gui.power", "gui.currentOutput", "gui.heat"];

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
const LIST_A: Id = Id(14);
const LIST_B: Id = Id(15);
const GHOSTS: [Id; 3] = [Id(20), Id(21), Id(22)];

/// Where the controls are, from the panel's top left.
const LARGE_RECT: Rect = Rect::new(8.0, 36.0, 200.0, 20.0);
const TIP_RECT: Rect = Rect::new(152.0, 98.0, 80.0, 18.0);
const GHOST_RECT: Rect = Rect::new(32.0, 15.0, 16.0, 16.0);
const GAUGE: Rect = Rect::new(8.0, ROW, 8.0, 32.0);
const ARROW: Rect = Rect::new(20.0, 126.0, 24.0, 16.0);
const TANK: Rect = Rect::new(48.0, ROW, 20.0, 32.0);
const FIELD: Rect = Rect::new(72.0, ROW, 80.0, 16.0);
const LISTS: [Rect; 2] = [Rect::new(156.0, ROW, 26.0, 32.0), Rect::new(190.0, ROW, 26.0, 32.0)];
const TRACKS: [Rect; 2] = [Rect::new(184.0, ROW, 6.0, 32.0), Rect::new(218.0, ROW, 6.0, 32.0)];
/// A scrollbar's thumb and travel for a list 32 high (`GuiRobotProcessor`: a 12 high thumb).
const LIST_SCROLL: Scroll = Scroll::new(12, 3, 20.0, 12.0);
const LIST_ROWS: usize = 12;
const VISIBLE_ROWS: usize = 3;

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

impl Menu for Demo {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    /// The container slot and the two filter slots.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([8.0, 14.0]), Some([88.0, 14.0]), Some([106.0, 14.0])]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.background();
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        // A plain slot, and two filter slots: a container slot over a coloured ground.
        ui.slot(Rect::at(8.0, 14.0), 0xff_8b_8b_8b);
        ui.slot(Rect::at(88.0, 14.0), 0xff_aa_40_40);
        ui.slot(Rect::at(106.0, 14.0), 0xff_40_40_aa);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&KEYS);
        let data = ui.data();
        let value = |at: usize| data.get(at).copied().unwrap_or(0);
        ui.text([8.0, 4.0], "wp03: every control of the GUI framework", INK, false);
        for (index, id) in GHOSTS.iter().enumerate() {
            ui.ghost_at(*id, GHOST_RECT.offset(20.0 * index as f32, 0.0), D_GHOST + 2 * index);
        }
        // Row 2 to 4.
        ui.button(LARGE, LARGE_RECT, Sheet::Large, button(format!("LARGE: {}", value(D_PRESS))));
        ui.tip(LARGE_RECT, "A LARGE sheet button. Left +1, right -1, Shift x10.");
        ui.help(Help::new(LARGE_RECT, 0xff_ff_ff_1f, "buildcraft.help.stone_engine.flame.title", "buildcraft.help.stone_engine.flame"));
        ui.button(SMALL, Rect::new(8.0, 60.0, 200.0, 15.0), Sheet::Small, button(format!("SMALL: {}", value(D_SMALL))));
        ui.button(HALF, Rect::new(8.0, 79.0, 100.0, 15.0), Sheet::Half, button(format!("HALF: {}", value(D_HALF))));
        ui.button(TOGGLE, Rect::new(112.0, 79.0, 50.0, 15.0), Sheet::Quarter, button("Toggle").active(value(D_TOGGLE) != 0));
        for (index, id) in RADIO.iter().enumerate() {
            ui.button(*id, Rect::new(166.0 + 28.0 * index as f32, 79.0, 25.0, 15.0), Sheet::Eighth, button(["On", "Off"][index]).active(value(D_RADIO) == index as i32));
        }
        // Row 5.
        ui.button(LEFT, Rect::new(8.0, 98.0, 10.0, 16.0), Sheet::Left, button(""));
        ui.button(RIGHT, Rect::new(20.0, 98.0, 10.0, 16.0), Sheet::Right, button(""));
        ui.text([34.0, 102.0], &format!("{}/9", value(D_PAGE).clamp(0, 9) + 1), INK, false);
        ui.button(LOCK, Rect::new(58.0, 98.0, 16.0, 16.0), Sheet::Lock, button("").active(value(D_LOCK) != 0));
        ui.button(
            IMAGE,
            Rect::new(80.0, 100.0, 11.0, 11.0),
            Look::Image { sheet: "buildcraftcore:gui/list_new", frame: [176.0, 16.0], icon: [176.0, 28.0], size: 11.0 },
            button("").active(value(D_IMAGE) != 0),
        );
        ui.button(TINY, Rect::new(99.0, 101.0, 10.0, 10.0), Sheet::Tiny, button(""));
        ui.button(VANILLA, Rect::new(116.0, 98.0, 32.0, 20.0), Look::Vanilla, button(format!("{}", value(D_VANILLA))));
        ui.tip(TIP_RECT, "Only a tooltip lives here: rest the pointer on this text.");
        ui.text([TIP_RECT.x, TIP_RECT.y + 5.0], "tooltip", INK, false);
        // Row 6.
        ui.gauge(GAUGE, PANEL, [240.0, 0.0, 8.0, 32.0], value(D_GAUGE) as f32 / 200.0, crate::gui::frame::Fill::Up);
        ui.gauge(ARROW, PANEL, [0.0, 236.0, 24.0, 16.0], value(D_ARROW) as f32 / 1000.0, crate::gui::frame::Fill::Right);
        ui.tank(TANK, Some("minecraft:water"), value(D_TANK) as f32 / 1000.0);
        ui.tip(TANK, "A tank: 620 mB of water.");
        let _ = ui.field(NAME, FIELD, NAME_SLOTS);
        ui.text([FIELD.x, FIELD.y + 18.0], &format!("> {}", crate::gui::frame::unpack_text(data, D_NAME, NAME_SLOTS)), INK, false);
        ui.tip(FIELD, "Type a name, press Enter: it is stored in the block entity.");
        for (index, id) in [LIST_A, LIST_B].iter().enumerate() {
            let scroll = ui.scroll(*id, TRACKS[index], LISTS[index], LIST_SCROLL, if index == 0 { Thumb::Plain } else { THUMB_SPRITE });
            let top = ROW;
            ui.clip(LISTS[index], |ui| {
                for (row, line) in (0..VISIBLE_ROWS).map(|row| row + scroll as usize).filter(|row| *row < LIST_ROWS).zip(0..) {
                    ui.text([LISTS[index].x + 2.0, top + 2.0 + 10.0 * line as f32], &format!("{}{:02}", ["a", "b"][index], row), INK, false);
                }
            });
        }
        ui.tip(LISTS[0], "A list of 12 rows, 3 shown: turn the wheel over it or drag the thumb.");
        // The ledgers.
        ui.ledger(Ledger::ownership("", &|key| t.get(key)));
        let rows = [
            ("gui.currentOutput", format!("{} MJ/t", util::mj_number(i64::from(value(D_PRESS)).max(0) * 1_000_000))),
            ("gui.heat", util::heat_number(20.0 + f64::from(value(D_PRESS).clamp(0, 200)))),
        ];
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(1, true), &|key| t.get(key), &rows));
        ui.help_ledger();
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, click: Click) -> bool {
        // Left is one on, right one back; Shift makes it ten.
        let step = if click.shift { 10 } else { 1 } * if click.right { -1 } else { 1 };
        let count = |nbt: &Compound, key: &str| util::int(nbt, key) as i64;
        // A ghost slot is the framework's: the others change a number of the entity's.
        if (20..=22).contains(&id.0) {
            let slot = usize::from(id.0 - 20);
            let mut held = ghost::load(host, &event.entity.nbt, "Ghost", slot);
            let creative = host.player(event.context.player).is_some_and(|player| player.is_creative(&*host) == Some(true));
            let changed = ghost::click(&mut held, event.carried, click, creative, |item| host.max_stack_size(item).unwrap_or(64));
            ghost::store(host, &mut event.entity.nbt, "Ghost", slot, held.as_ref());
            return changed;
        }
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

/// A sprite thumb: the TINY button's two states off the button sheet stand in for BCCE's own.
const THUMB_SPRITE: Thumb = Thumb::Sprite { sheet: SHEET, enabled: [236.0, 48.0, 10.0, 10.0], disabled: [226.0, 48.0, 10.0, 10.0], size: 8.0 };

fn button(text: impl Into<String>) -> crate::gui::frame::Button {
    crate::gui::frame::Button::new(text)
}

/// What the menu shows, from the entity's compound.
fn data(host: &dyn ServerHost, nbt: &Compound, ticks: i64, out: &mut Vec<i32>) {
    let int = |key: &str| util::int(nbt, key);
    let byte = |key: &str| i32::from(util::byte(nbt, key));
    out.extend([int("Press"), int("Small"), int("Half"), byte("Toggle"), byte("Radio"), int("Page"), byte("Lock"), byte("Image"), int("Tiny"), int("Vanilla")]);
    ghost::publish(host, nbt, "Ghost", GHOSTS.len(), out);
    crate::gui::frame::pack_text(&util::text(nbt, "Name").unwrap_or_default(), NAME_SLOTS, out);
    out.push((ticks.rem_euclid(200)) as i32);
    out.push((ticks.rem_euclid(40) * 25) as i32);
    out.push(620);
}

/// Registers the debug block, its block entity, its menu and the text payload. From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    crate::gui::menu::declare(BLOCK);
    let entity = r.block_entity_type("gui_demo").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, DemoPart).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, DemoBlock);
    r.block_container(&block, ModContainer { slots: 3, menu: Some(MENU.to_owned()), ..Default::default() });
    Ok(())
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
        data(host, &event.entity.nbt, ticks, &mut shown);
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
