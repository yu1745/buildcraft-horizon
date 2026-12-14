//! The FE engine's panel (`GuiEngineFE`): BCCE's 176 by 177 texture, the FE battery at (30, 17),
//! four upgrade slots at 62 + 18 i (host drawn), the two gear icons and the ledgers.

use mod_api::*;

use crate::energy::dynamo_block::{GOLD_GEAR, IRON_GEAR};
use crate::gui::frame::{Menu, Tip, Ui, ENGINE_POWER_KEY};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::gui::widget::{Click, Id};
use crate::util;

pub static FE: Fe = Fe;
pub struct Fe;

const PANEL: &str = "buildcraftenergy:gui/fe_engine_gui";
const SIZE: [f32; 2] = [176.0, 177.0];
const FE_BATTERY: Rect = Rect::new(30.0, 17.0, 8.0, 62.0);
const FE_FILL: Rect = Rect::new(31.0, 18.0, 6.0, 60.0);
const UPGRADES: Rect = Rect::new(60.0, 42.0, 74.0, 20.0);
const UPGRADE_TYPES: Rect = Rect::new(60.0, 20.0, 74.0, 20.0);
const IRON_ICON: Rect = Rect::new(78.0, 22.0, 16.0, 16.0);
const GOLD_ICON: Rect = Rect::new(101.0, 22.0, 16.0, 16.0);
const OVERLAY: Rect = Rect::new(57.0, 18.0, 80.0, 23.0);

const D_FE: usize = 28;
const D_FE_MAX: usize = 29;
const D_FE_RATE: usize = 30;
const D_MJ: usize = 31;

const KEYS: [&str; 18] = [
    "block.buildcraftcore.engine_fe",
    "container.inventory",
    "gui.ledger.ownership",
    "gui.ledger.ownership.none",
    "gui.power",
    "gui.currentOutput",
    "gui.stored",
    "gui.heat",
    "buildcraft.mj.flow.short",
    "buildcraft.mj.static.long",
    "buildcraft.fe.flow.short",
    "buildcraft.fe.static.short",
    "buildcraft.gui.fe_engine.upgrade_types",
    "buildcraft.help.fe_engine.upgrades.title",
    "buildcraft.help.fe_engine.upgrades.desc",
    "buildcraft.help.mj_dynamo.fe_battery.title",
    "buildcraft.help.fe_engine.fe_battery.desc",
    "item.buildcraftcore.gears.gear_iron",
];

fn data(data: &[i32], at: usize) -> i32 {
    data.get(at).copied().unwrap_or(0)
}

impl Menu for Fe {
    fn name(&self) -> &'static str {
        crate::energy::MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        let fe = data(ui.data(), D_FE).clamp(0, 10_000);
        if fe > 0 {
            let height = ((FE_FILL.h * fe as f32 / 10_000.0) * 2.0).round() / 2.0;
            if height > 0.0 {
                ui.sprite(
                    Rect::new(FE_FILL.x, FE_FILL.y + FE_FILL.h - height, FE_FILL.w, height),
                    PANEL,
                    [176.0, 0.0, FE_FILL.w, height],
                );
            }
        }
        ui.sprite_tinted(OVERLAY, PANEL, [OVERLAY.x, OVERLAY.y, OVERLAY.w, OVERLAY.h], Some(0xa6_ff_ff_ff));
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&KEYS);
        let menu = crate::energy::Menu::read(ui.data()).unwrap_or_else(|| crate::energy::Menu {
            power: 0,
            output: 0,
            heat: 0.0,
            stage: 0,
            pumping: false,
            fuel_left: 0,
            owner_name: String::new(),
        });
        let title = t.get("block.buildcraftcore.engine_fe");
        let width = ui.text_width(&title);
        ui.text([(SIZE[0] - width) / 2.0, 6.0], &title, 0xff_40_40_40, false);
        ui.text([8.0, 81.0], &t.get("container.inventory"), 0xff_40_40_40, false);
        if let Some(iron) = IRON_GEAR.get().copied() {
            ui.preview(IRON_ICON, Some(ItemStack::of(iron)));
        }
        if let Some(gold) = GOLD_GEAR.get().copied() {
            ui.preview(GOLD_ICON, Some(ItemStack::of(gold)));
        }
        ui.tip(UPGRADE_TYPES, Tip::text(upgrade_tip(&t)));
        ui.help(Help::new(UPGRADES, 0xff_ff_ff_ff, "buildcraft.help.fe_engine.upgrades.title", "buildcraft.help.fe_engine.upgrades.desc"));
        let fe = data(ui.data(), D_FE).clamp(0, 10_000);
        let rate = data(ui.data(), D_FE_RATE).max(0);
        let mj = util::long_of(ui.data(), D_MJ);
        let conversion = format!(
            "{} → {}",
            util::filled(Some(t.get("buildcraft.fe.flow.short")), "buildcraft.fe.flow.short", &rate.to_string()),
            util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", &util::mj_number(mj)),
        );
        ui.help(Help::pre_translated(
            FE_BATTERY,
            0xff_ff_ff_ff,
            t.get("buildcraft.help.mj_dynamo.fe_battery.title"),
            vec![t.get("buildcraft.help.fe_engine.fe_battery.desc"), conversion],
        ));
        ui.tip(
            FE_BATTERY,
            Tip::text(format!(
                "{} / {}",
                util::filled(Some(t.get("buildcraft.fe.static.short")), "buildcraft.fe.static.short", &fe.to_string()),
                util::filled(Some(t.get("buildcraft.fe.static.short")), "buildcraft.fe.static.short", &data(ui.data(), D_FE_MAX).max(0).to_string()),
            )),
        );
        ui.ledger(Ledger::ownership(&menu.owner_name, &|key| t.get(key)));
        let rows = [
            ("gui.currentOutput", util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", &util::mj_number(menu.output))),
            ("gui.stored", util::filled(Some(t.get("buildcraft.mj.static.long")), "buildcraft.mj.static.long", &util::mj_number(menu.power))),
            ("gui.heat", util::heat_number(menu.heat)),
        ];
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(menu.stage, menu.pumping), &|key| t.get(key), &rows));
        ui.help_ledger();
    }

    fn press(&self, _: &mut dyn ServerHost, _: &mut MenuButtonEvent<'_>, _: Id, _: Click) -> bool {
        false
    }
}

fn upgrade_tip(t: &crate::gui::frame::Translations) -> String {
    let iron = util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", "2");
    let gold = util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", "3");
    format!(
        "{}\n{} = +{}\n{} = +{}",
        t.get("buildcraft.gui.fe_engine.upgrade_types"),
        t.get("item.buildcraftcore.gears.gear_iron"),
        iron,
        "Gold Gear",
        gold,
    )
}
