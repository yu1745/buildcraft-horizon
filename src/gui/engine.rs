//! The Stirling engine's menu (`GuiEngineStone_BC8`), on the framework of `frame.rs`: BCCE's panel
//! texture, the flame over the fuel slot, and three ledgers: the owner's tab and the power ledger
//! on the right, help on the left. There is no title: BCCE's menus label nothing.
//!
//! This is the smallest complete menu on the framework, and the one `docs/wp03.md` explains.
//! It has no button and no ghost slot, so it answers no press.

use mod_api::*;

use crate::gui::frame::{Menu, Ui, ENGINE_POWER_KEY};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::util;

/// One Horizon screen serves all five engine types (the hook is keyed by block, not by menu), so
/// the screen is a dispatcher: the data slot 12 names the type, and the panel beneath it is the
/// Stirling, combustion or FE menu.
pub static SCREEN: Dispatcher = Dispatcher;

pub struct Dispatcher;

/// `TileEngineCreative`/`_BC8`'s type as `energy::kind_index`.
fn engine_type(data: &[i32]) -> i32 {
    data.get(12).copied().unwrap_or(1)
}

impl Menu for Dispatcher {
    fn name(&self) -> &'static str {
        crate::energy::MENU
    }

    fn size(&self) -> [f32; 2] {
        [176.0, 177.0]
    }

    /// The Stirling engine's own panel is 176 by 166 (`GuiEngineStone_BC8`); the combustion and
    /// FE engines are 176 by 177. The screen's box is the taller one, so the Stirling panel is
    /// drawn six pixels down from its top: the baseline has it at (232, 97) against (232, 91).
    fn panel(&self, data: &[i32]) -> [f32; 2] {
        match engine_type(data) {
            2 | 4 => [176.0, 177.0],
            _ => [176.0, 166.0],
        }
    }

    fn shift(&self, data: &[i32]) -> [f32; 2] {
        match engine_type(data) {
            2 | 4 => [0.0, 0.0],
            _ => [0.0, 6.0],
        }
    }

    /// Slot 0 is the Stirling fuel slot; slots 1..4 are the FE upgrades. The host lays the
    /// screen out from the 177-high box, so the Stirling slot sits six pixels lower here to land
    /// where its shifted panel draws it; the FE slots sit where the 177-high panel does.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([80.0, 47.0]), Some([62.0, 44.0]), Some([80.0, 44.0]), Some([98.0, 44.0]), Some([116.0, 44.0])]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        match engine_type(ui.data()) {
            2 => crate::gui::engine_iron::IRON.background(ui),
            4 => crate::gui::engine_fe::FE.background(ui),
            _ => Stone.background(ui),
        }
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        match engine_type(ui.data()) {
            2 => crate::gui::engine_iron::IRON.controls(ui),
            4 => crate::gui::engine_fe::FE.controls(ui),
            _ => Stone.controls(ui),
        }
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: crate::gui::widget::Id, click: crate::gui::widget::Click) -> bool {
        match engine_type(&event.entity.data) {
            2 => crate::gui::engine_iron::IRON.press(host, event, id, click),
            4 => crate::gui::engine_fe::FE.press(host, event, id, click),
            _ => false,
        }
    }
}

pub struct Stone;

const PANEL: &str = "buildcraftenergy:gui/steam_engine_gui";
const PANEL_SIZE: [f32; 2] = [176.0, 166.0];
/// `GuiEngineStone_BC8`: the fuel slot (`Slot` at 80, 41), the flame above it (`flameRect`), and
/// its two help entries (`ElementHelpInfo`): the flame's rectangle grown by two, and the slot's.
const FUEL_SLOT: Rect = Rect::new(78.0, 39.0, 20.0, 20.0);
const FLAME: Rect = Rect::new(81.0, 25.0, 14.0, 14.0);
const FLAME_HELP: Rect = Rect::new(79.0, 23.0, 18.0, 18.0);
const FLAME_HELP_COLOUR: u32 = 0xff_ff_ff_1f;
const FUEL_HELP_COLOUR: u32 = 0xff_aa_33_33;
const KEYS: [&str; 8] = [
    "gui.ledger.ownership",
    "gui.ledger.ownership.none",
    "gui.power",
    "gui.currentOutput",
    "gui.stored",
    "gui.heat",
    "buildcraft.mj.flow.short",
    "buildcraft.mj.static.long",
];

impl Menu for Stone {
    fn name(&self) -> &'static str {
        crate::energy::MENU
    }

    fn size(&self) -> [f32; 2] {
        PANEL_SIZE
    }

    /// The fuel slot (`ContainerEngineStone`'s one).
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([80.0, 41.0])]
    }

    /// `renderBg`: the panel and the flame (`drawBackgroundLayer`). The world behind it is dimmed
    /// once the menu opens (`gui::background`), not here.
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, PANEL_SIZE[0], PANEL_SIZE[1]), PANEL, [0.0, 0.0, PANEL_SIZE[0], PANEL_SIZE[1]]);
        // `deltaFuelLeft`, 0 to 100, is the flame's height; its bottom two rows lie over the slot's
        // rim. Nothing burning shows the smoke the panel texture paints there.
        let left = crate::energy::Menu::read(ui.data()).map_or(0, |menu| menu.fuel_left);
        if left > 0 {
            let height = ((left as f32 / 100.0) * FLAME.h).ceil().max(1.0);
            ui.sprite(
                Rect::new(FLAME.x, FLAME.y + FLAME.h - height, FLAME.w, height + 2.0),
                PANEL,
                [176.0, FLAME.h - height, FLAME.w, height + 2.0],
            );
        }
    }

    /// `GuiBC8.standardLedgerInit` (the owner's tab, help) and the engine's own power ledger.
    fn controls(&self, ui: &mut Ui<'_>) {
        // The ledgers are listed from the first frame, whatever the data: a ledger is sized once,
        // when the menu first lists it (`LedgerEngine` measures in its constructor), and the
        // engine on the client is still empty then, so the power ledger is sized to "0 Minecraft
        // Joules" and a longer value is cut, as in BCCE.
        let menu = crate::energy::Menu::read(ui.data()).unwrap_or_else(|| crate::energy::Menu {
            power: 0,
            output: 0,
            heat: 0.0,
            stage: 0,
            pumping: false,
            fuel_left: 0,
            owner_name: String::new(),
        });
        let t = ui.translations(&KEYS);
        ui.help(Help::new(FLAME_HELP, FLAME_HELP_COLOUR, "buildcraft.help.stone_engine.flame.title", "buildcraft.help.stone_engine.flame"));
        ui.help(Help::new(FUEL_SLOT, FUEL_HELP_COLOUR, "buildcraft.help.stone_engine.fuel.title", "buildcraft.help.stone_engine.fuel"));
        ui.ledger(Ledger::ownership(&menu.owner_name, &|key| t.get(key)));
        let rows = [
            ("gui.currentOutput", util::filled(Some(t.get("buildcraft.mj.flow.short")), "buildcraft.mj.flow.short", &util::mj_number(menu.output))),
            ("gui.stored", util::filled(Some(t.get("buildcraft.mj.static.long")), "buildcraft.mj.static.long", &util::mj_number(menu.power))),
            ("gui.heat", util::heat_number(menu.heat)),
        ];
        let rows = if crate::config::get().hide_power { &rows[2..] } else { &rows[..] };
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(menu.stage, menu.pumping), &|key| t.get(key), rows));
        ui.help_ledger();
    }
}
