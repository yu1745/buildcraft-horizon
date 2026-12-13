//! The MJ dynamo's menu (`GuiDynamoMJ`): BCCE's 176 by 177 panel, the FE battery on its right,
//! four gear slots under the two gear icons, and the owner's, power and help ledgers.
//!
//! `ContainerDynamoMJ` adds the player's 36 slots at y 95 (the host draws them: they are not in
//! `slots`) and the four upgrade slots at (44, 44) stepped 18. The panel texture already draws
//! every slot frame, the battery's empty frame and the separator between the gear icons.

use mod_api::*;

use crate::energy::dynamo_block::{GOLD_GEAR, IRON_GEAR};
use crate::gui::frame::{Menu as Frame, Tip, Ui, ENGINE_POWER_KEY};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::util;

/// The dynamo's menu, once.
pub static SCREEN: Dynamo = Dynamo;

pub struct Dynamo;

const PANEL: &str = "buildcraftenergy:gui/mj_dynamo_gui";
pub const SIZE: [f32; 2] = [176.0, 177.0];
/// `ContainerDynamoMJ`: four upgrade slots at 44 + 18 i, y 44.
pub const UPGRADE_SLOTS: [(f32, f32); 4] = [(44.0, 44.0), (62.0, 44.0), (80.0, 44.0), (98.0, 44.0)];
/// The gear icons `addGearIcon` draws above them.
const IRON_ICON: Rect = Rect::new(60.0, 22.0, 16.0, 16.0);
const GOLD_ICON: Rect = Rect::new(83.0, 22.0, 16.0, 16.0);
/// `RECT_FE_BATTERY`: the battery's help and tooltip; the fill is inside it.
const BATTERY: Rect = Rect::new(138.0, 17.0, 8.0, 62.0);
const BATTERY_FILL: Rect = Rect::new(139.0, 18.0, 6.0, 60.0);
/// `RECT_UPGRADES` and `RECT_UPGRADE_TYPES`.
const UPGRADES: Rect = Rect::new(42.0, 42.0, 74.0, 20.0);
const UPGRADE_TYPES: Rect = Rect::new(42.0, 20.0, 74.0, 20.0);
/// `GuiDynamoMJ.drawBackgroundLayer`'s `OVERLAY` at (39, 18), 80 by 23, at 65% alpha.
const OVERLAY: Rect = Rect::new(39.0, 18.0, 80.0, 23.0);
/// The data slot layout, from `dynamo_block::menu_data`.
pub const D_MJ: usize = 0;
pub const D_RATE: usize = 3;
pub const D_FE: usize = 6;
pub const D_FE_MAX: usize = 7;
pub const D_FE_RATE: usize = 8;
pub const D_HEAT: usize = 9;
pub const D_STAGE: usize = 10;
pub const D_PUMPING: usize = 11;
pub const D_POWERED: usize = 12;
pub const D_OUTPUT: usize = 13;
pub const D_GEARS: usize = 14;
pub const D_OWNER_FLAG: usize = 15;
pub const D_OWNER: usize = 16;
pub const DATA_SLOTS: usize = 24;

const KEYS: [&str; 14] = [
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
    "container.inventory",
    "block.buildcraftenergy.mj_dynamo",
    "item.buildcraftcore.gears.gear_iron",
    "item.buildcraftcore.gears.gear_gold",
];

/// What the menu reads back from its data slots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    pub mj: i64,
    pub rate: i64,
    pub fe: i64,
    pub fe_max: i64,
    pub fe_rate: i64,
    pub heat: f64,
    pub stage: usize,
    pub pumping: bool,
    pub powered: bool,
    pub output: i64,
    pub gears: i64,
    pub owner_name: String,
}

impl Menu {
    pub fn read(data: &[i32]) -> Option<Self> {
        if data.len() < DATA_SLOTS {
            return None;
        }
        Some(Self {
            mj: util::long_of(data, D_MJ),
            rate: util::long_of(data, D_RATE),
            fe: i64::from(data[D_FE]),
            fe_max: i64::from(data[D_FE_MAX]),
            fe_rate: i64::from(data[D_FE_RATE]),
            heat: f64::from(data[D_HEAT]) / 100.0,
            stage: data[D_STAGE].clamp(0, 4) as usize,
            pumping: data[D_PUMPING] != 0,
            powered: data[D_POWERED] != 0,
            output: i64::from(data[D_OUTPUT]),
            gears: i64::from(data[D_GEARS]),
            owner_name: crate::energy::unpack_name(&data[D_OWNER..D_OWNER + 8]),
        })
    }
}

impl Frame for Dynamo {
    fn name(&self) -> &'static str {
        crate::energy::dynamo_block::MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    /// The four upgrade slots; the player's 36 are the host's.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        UPGRADE_SLOTS.iter().map(|(x, y)| Some([*x, *y])).collect()
    }

    /// `drawBackgroundLayer`: the panel, the battery fill and the 65% overlay.
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        let menu = Menu::read(ui.data()).unwrap_or_default();
        if menu.fe > 0 && menu.fe_max > 0 {
            let amount = (menu.fe as f32 / menu.fe_max as f32).clamp(0.0, 1.0);
            // BCCE rounds the fill's height to the GUI scale (2 here).
            let height = ((BATTERY_FILL.h * amount) * 2.0).round() / 2.0;
            if height > 0.0 {
                ui.sprite(
                    Rect::new(BATTERY_FILL.x, BATTERY_FILL.y + BATTERY_FILL.h - height, BATTERY_FILL.w, height),
                    PANEL,
                    [176.0, 0.0, BATTERY_FILL.w, height],
                );
            }
        }
        ui.sprite_tinted(OVERLAY, PANEL, [OVERLAY.x, OVERLAY.y, OVERLAY.w, OVERLAY.h], Some(0xa6_ff_ff_ff));
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let t = ui.translations(&KEYS);
        let menu = Menu::read(ui.data()).unwrap_or_default();
        // `drawForegroundLayer`: the title centred at y 6 and "Inventory" at (8, 81), both the
        // ordinary dark grey with no shadow.
        let title = t.get("block.buildcraftenergy.mj_dynamo");
        let width = ui.text_width(&title);
        ui.text([(SIZE[0] - width) / 2.0, 6.0], &title, 0xff_40_40_40, false);
        ui.text([8.0, 81.0], &t.get("container.inventory"), 0xff_40_40_40, false);
        if let Some(iron) = IRON_GEAR.get().copied() {
            ui.preview(IRON_ICON, Some(ItemStack::of(iron)));
            ui.tip(UPGRADE_TYPES, Tip::text(upgrade_tip(&t)));
        }
        if let Some(gold) = GOLD_GEAR.get().copied() {
            ui.preview(GOLD_ICON, Some(ItemStack::of(gold)));
        }
        ui.help(Help::new(UPGRADES, 0xff_ff_ff_ff, "buildcraft.help.fe_engine.upgrades.title", "buildcraft.help.fe_engine.upgrades.desc"));
        let conversion = format!(
            "{} → {}",
            util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", &util::mj_number(menu.rate)),
            util::filled(Some(t.get("buildcraft.fe.flow.short")), "buildcraft.fe.flow.short", &menu.fe_rate.to_string()),
        );
        ui.help(Help::pre_translated(
            BATTERY,
            0xff_ff_ff_ff,
            t.get("buildcraft.help.mj_dynamo.fe_battery.title"),
            vec![t.get("buildcraft.help.mj_dynamo.fe_battery.desc"), conversion],
        ));
        ui.tip(
            BATTERY,
            Tip::text(format!(
                "{} / {}",
                util::filled(Some(t.get("buildcraft.fe.static.short")), "buildcraft.fe.static.short", &menu.fe.to_string()),
                util::filled(Some(t.get("buildcraft.fe.static.short")), "buildcraft.fe.static.short", &menu.fe_max.to_string()),
            )),
        );
        ui.ledger(Ledger::ownership(&menu.owner_name, &|key| t.get(key)));
        let rows = [
            (
                "gui.currentOutput",
                util::filled(Some(t.get("buildcraft.fe.flow.short")), "buildcraft.fe.flow.short", &menu.output.to_string()),
            ),
            (
                "gui.stored",
                util::filled(Some(t.get("buildcraft.mj.static.long")), "buildcraft.mj.static.long", &util::mj_number(menu.mj)),
            ),
            ("gui.heat", util::heat_number(menu.heat)),
        ];
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(menu.stage, menu.pumping), &|key| t.get(key), &rows));
        ui.help_ledger();
    }
}

/// `RECT_UPGRADE_TYPES`'s tooltip: "Compatible Upgrades:" then each gear and the FE a tick it adds.
fn upgrade_tip(t: &crate::gui::frame::Translations) -> String {
    let iron = util::filled(
        Some(t.get("buildcraft.fe.flow.short")),
        "buildcraft.fe.flow.short",
        "20",
    );
    let gold = util::filled(
        Some(t.get("buildcraft.fe.flow.short")),
        "buildcraft.fe.flow.short",
        "30",
    );
    format!(
        "{} {} = +{} · {} = +{}",
        t.get("buildcraft.gui.fe_engine.upgrade_types"),
        t.get("item.buildcraftcore.gears.gear_iron"),
        iron,
        t.get("item.buildcraftcore.gears.gear_gold"),
        gold,
    )
}

