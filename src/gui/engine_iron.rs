//! The combustion engine's panel (`GuiEngineIron_BC8`): BCCE's 176 by 177 texture, three tanks at
//! 26/80/134, 18 (16 by 60), their help regions, and the owner/power ledgers.

use mod_api::*;

use crate::energy::tank_gui;
use crate::fluid::table;
use crate::gui::frame::{Menu, Tip, Ui, ENGINE_POWER_KEY};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::gui::widget::{Click, Id};
use crate::util;

pub static IRON: Iron = Iron;
pub struct Iron;

const PANEL: &str = "buildcraftenergy:gui/combustion_engine_gui";
const SIZE: [f32; 2] = [176.0, 177.0];
/// `GuiEngineIron_BC8`: three `GuiRectangle(…, 18, 16, 60)` tanks and the 16 by 60 overlay at
/// (176, 0) in the panel texture.
const TANKS: [Rect; 3] = [Rect::new(26.0, 18.0, 16.0, 60.0), Rect::new(80.0, 18.0, 16.0, 60.0), Rect::new(134.0, 18.0, 16.0, 60.0)];
const OVERLAY: [f32; 4] = [176.0, 0.0, 16.0, 60.0];
const HELP_COLOURS: [u32; 3] = [0xff_cc_88_44, 0xff_55_bb_dd, 0xff_77_77_77];
const HELP_KEYS: [(&str, &str); 3] = [
    ("buildcraft.help.engine.fuel_tank.title", "buildcraft.help.engine.fuel_tank.desc"),
    ("buildcraft.help.engine.coolant_tank.title", "buildcraft.help.engine.coolant_tank.desc"),
    ("buildcraft.help.engine.residue_tank.title", "buildcraft.help.engine.residue_tank.desc"),
];
/// Menu-control numbers for the three tank widgets (`WidgetFluidTank`'s click).
const TANK_IDS: [Id; 3] = [Id(1), Id(2), Id(3)];

const D_FUEL: usize = 28;
const D_COOLANT: usize = 29;
const D_RESIDUE: usize = 30;
const D_ID: usize = 31;

const KEYS: [&str; 12] = [
    "block.buildcraftcore.engine_iron",
    "container.inventory",
    "gui.ledger.ownership",
    "gui.ledger.ownership.none",
    "gui.power",
    "gui.currentOutput",
    "gui.stored",
    "gui.heat",
    "buildcraft.mj.flow.short",
    "buildcraft.mj.static.long",
    "buildcraft.help.engine.fuel_tank.title",
    "buildcraft.help.engine.coolant_tank.desc",
];

fn tanks(data: &[i32]) -> [(i32, String); 3] {
    let amount = [D_FUEL, D_COOLANT, D_RESIDUE]
        .map(|at| data.get(at).copied().unwrap_or(0).clamp(0, 10_000));
    [0, 1, 2].map(|index| {
        let id = crate::gui::data::unpack_text(data, D_ID + index * 8, 8);
        (amount[index], id)
    })
}

impl Menu for Iron {
    fn name(&self) -> &'static str {
        crate::energy::MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        for ((amount, id), rect) in tanks(ui.data()).into_iter().zip(TANKS) {
            ui.tank(rect, (!id.is_empty()).then_some(id.as_str()), amount as f32 / 10_000.0);
            ui.sprite(rect, PANEL, OVERLAY);
        }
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
        for (((amount, id), rect), index) in tanks(ui.data()).into_iter().zip(TANKS).zip(0..3) {
            ui.ghost(TANK_IDS[index], rect, None);
            let (title_key, desc_key) = HELP_KEYS[index];
            ui.help(Help::new(rect, HELP_COLOURS[index], title_key, desc_key));
            let name = if id.is_empty() { String::new() } else { ui.tr(&table::name_key_of(&id)) };
            let text = if name.is_empty() { format!("{amount} mB") } else { format!("{name}: {amount} mB") };
            ui.tip(rect, Tip::text(text));
        }
        ui.ledger(Ledger::ownership(&menu.owner_name, &|key| t.get(key)));
        let rows = [
            ("gui.currentOutput", util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", &util::mj_number(menu.output))),
            ("gui.stored", util::filled(Some(t.get("buildcraft.mj.static.long")), "buildcraft.mj.static.long", &util::mj_number(menu.power))),
            ("gui.heat", util::heat_number(menu.heat)),
        ];
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(menu.stage, menu.pumping), &|key| t.get(key), &rows));
        ui.help_ledger();
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, _: Click) -> bool {
        let Some(index) = TANK_IDS.iter().position(|known| *known == id) else { return false };
        let pos = event.context.pos;
        let creative = host.player(event.context.player).and_then(|player| player.is_creative(&*host)) == Some(true);
        tank_gui::click(host, pos, index, event.carried, creative)
    }
}
