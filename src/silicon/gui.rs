//! `GuiAssemblyTable` on the GUI framework: the panel, input and recipe display grids, progress
//! bar, page arrows, help entries and the table's power ledger.

use mod_api::*;

use crate::gui::data;
use crate::gui::frame::{Fill, Menu, Ui, TABLE_POWER_KEY};
use crate::gui::help::Help;
use crate::gui::items;
use crate::gui::ledger::{Ledger, ICONS};
use crate::gui::pos::Rect;
use crate::gui::widget::{Click, Id};
use crate::util;

use super::{
    D_AVG, D_ENTRIES, D_OWNER, D_PAGE, D_PAGES, D_POWER, D_TARGET, OWNER_SLOTS, PAGE_SIZE,
    TABLE_MENU,
};

pub static SCREEN: AssemblyMenu = AssemblyMenu;
pub struct AssemblyMenu;

const PANEL: &str = "buildcraftsilicon:gui/assembly_table";
const SIZE: [f32; 2] = [176.0, 220.0];
const INVENTORY_Y: f32 = 123.0;
const INK: u32 = 0xff_40_40_40;
const PREV: Id = Id(1);
const NEXT: Id = Id(2);
const PREV_RECT: Rect = Rect::new(119.0, 109.0, 16.0, 12.0);
const NEXT_RECT: Rect = Rect::new(157.0, 109.0, 15.0, 12.0);
const PROGRESS: Rect = Rect::new(86.0, 36.0, 4.0, 70.0);
const KEYS: [&str; 11] = [
    "block.buildcraftsilicon.assembly_table",
    "gui.ledger.ownership",
    "gui.ledger.ownership.none",
    "gui.power",
    "gui.assemblyCurrentRequired",
    "gui.stored",
    "gui.assemblyRate",
    "buildcraft.mj.flow.short",
    "buildcraft.mj.static.long",
    "buildcraft.help.assembly.ingredients.title",
    "buildcraft.help.assembly.ingredients.desc",
];

fn long_at(data: &[i32], at: usize) -> i64 {
    if data.len() >= at + 3 { util::long_of(data, at) } else { 0 }
}

fn slot_rect(slot: usize) -> Rect {
    Rect::at(116.0 + 18.0 * (slot % 3) as f32, 36.0 + 18.0 * (slot / 3) as f32)
}

impl Menu for AssemblyMenu {
    fn name(&self) -> &'static str {
        TABLE_MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn inventory_y(&self) -> f32 {
        INVENTORY_Y
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        (0..12)
            .map(|slot| Some([8.0 + 18.0 * (slot % 3) as f32, 36.0 + 18.0 * (slot / 3) as f32]))
            .collect()
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        let target = long_at(ui.data(), D_TARGET);
        if target != 0 {
            let power = long_at(ui.data(), D_POWER);
            let amount = (power as f32 / target as f32).clamp(0.0, 1.0);
            ui.gauge(PROGRESS, PANEL, [176.0, 48.0, 4.0, 70.0], amount, Fill::Up);
        }
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&KEYS);
        let data = ui.data();
        let page = data.get(D_PAGE).copied().unwrap_or(0).max(0) as usize;
        let pages = data.get(D_PAGES).copied().unwrap_or(1).max(1) as usize;

        for slot in 0..PAGE_SIZE {
            let at = D_ENTRIES + slot * 3;
            let state = data.get(at + 2).copied().unwrap_or(0);
            let rect = slot_rect(slot);
            let icon = match state {
                1 => Some([176.0, 0.0, 16.0, 16.0]),
                2 => Some([176.0, 16.0, 16.0, 16.0]),
                3 => Some([176.0, 32.0, 16.0, 16.0]),
                _ => None,
            };
            if let Some(src) = icon {
                ui.sprite(Rect::new(rect.x, rect.y, 16.0, 16.0), PANEL, src);
            }
            if let Some(stack) = items::read(ui.host(), data.get(at..at + 2)) {
                let id = Id(3 + (page as u16).saturating_mul(PAGE_SIZE as u16) + slot as u16);
                ui.clickable_preview(id, rect, Some(stack));
            }
        }

        let title = t.get("block.buildcraftsilicon.assembly_table");
        let title_x = 8.0 + ((SIZE[0] - ui.text_width(&title)) / 2.0).floor();
        ui.text([title_x, 14.0], &title, INK, false);
        if pages > 1 {
            ui.text([136.0, 110.0], &format!("< {}/{} >", page + 1, pages), INK, false);
            ui.hotspot(PREV, PREV_RECT);
            ui.hotspot(NEXT, NEXT_RECT);
        }

        ui.help(Help::new(
            Rect::new(7.0, 35.0, 54.0, 72.0),
            0x88_cc_88,
            "buildcraft.help.assembly.ingredients.title",
            "buildcraft.help.assembly.ingredients.desc",
        ));
        ui.help(Help::new(
            Rect::new(115.0, 35.0, 54.0, 72.0),
            0x66_aa_ff,
            "buildcraft.help.assembly.recipes.title",
            "buildcraft.help.assembly.recipes.desc",
        ));
        ui.help(Help::new(
            PROGRESS,
            0xdd_cc_55,
            "buildcraft.help.silicon.progress.title",
            "buildcraft.help.silicon.progress.desc",
        ));

        let owner = data::unpack_text(data, D_OWNER, OWNER_SLOTS);
        ui.ledger(Ledger::ownership(&owner, &|key| t.get(key)));

        let power = long_at(data, D_POWER);
        let target = long_at(data, D_TARGET);
        let average = long_at(data, D_AVG);
        let rows = [
            (
                "gui.assemblyCurrentRequired",
                util::filled(
                    Some(t.get("buildcraft.mj.static.long")),
                    "buildcraft.mj.static.long",
                    &util::mj_number(target),
                ),
            ),
            (
                "gui.stored",
                util::filled(
                    Some(t.get("buildcraft.mj.static.long")),
                    "buildcraft.mj.static.long",
                    &util::mj_number(power),
                ),
            ),
            (
                "gui.assemblyRate",
                util::filled(
                    Some(t.get("buildcraft.mj.flow.short")),
                    "buildcraft.mj.flow.short",
                    &util::mj_number(average),
                ),
            ),
        ];
        let icon = format!("{ICONS}{}", if average > 0 { "engine_active" } else { "engine_inactive" });
        ui.ledger(Ledger::power(TABLE_POWER_KEY, &icon, &|key| t.get(key), &rows));
        ui.help_ledger();
    }

    fn press(
        &self,
        host: &mut dyn ServerHost,
        event: &mut MenuButtonEvent<'_>,
        id: Id,
        click: Click,
    ) -> bool {
        super::menu_press(host, event, id, click)
    }
}
