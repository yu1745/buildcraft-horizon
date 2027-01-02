//! The Stirling engine's menu (`GuiEngineStone_BC8`), on the framework of `frame.rs`: the machine panel, the flame over the fuel slot, and three ledgers: the owner's tab and the power ledger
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
    /// FE engines are 176 by 177. The host lays the player's rows out once for all of them, from
    /// the taller box, so the Stirling panel hangs from the box's bottom: both have their rows 82
    /// above it. That puts it 5 pixels under BCCE's place, and its slots under its own frames.
    fn panel(&self, data: &[i32]) -> [f32; 2] {
        match engine_type(data) {
            2 | 4 => [176.0, 177.0],
            _ => [176.0, 166.0],
        }
    }

    fn shift(&self, data: &[i32]) -> [f32; 2] {
        match engine_type(data) {
            2 | 4 => [0.0, 0.0],
            _ => [0.0, self.size()[1] - PANEL_SIZE[1]],
        }
    }

    /// Slot 0 is the Stirling fuel slot; slots 1..4 are the FE upgrades. The host lays the
    /// screen out from the 177-high box, so the Stirling slot sits eleven pixels lower here to land
    /// where its shifted panel draws it; the FE slots sit where the 177-high panel does.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([80.0, 52.0]), Some([62.0, 44.0]), Some([80.0, 44.0]), Some([98.0, 44.0]), Some([116.0, 44.0])]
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

const PANEL_SIZE: [f32; 2] = [176.0, 166.0];
/// `GuiEngineStone_BC8`: the fuel slot (`Slot` at 80, 41), the flame above it (`flameRect`), and
/// its two help entries (`ElementHelpInfo`): the flame's rectangle grown by two, and the slot's.
const FUEL_SLOT: Rect = Rect::new(78.0, 39.0, 20.0, 20.0);
const FLAME: Rect = Rect::new(81.0, 25.0, 14.0, 14.0);
const FLAME_HELP: Rect = Rect::new(79.0, 23.0, 18.0, 18.0);
const FLAME_HELP_COLOUR: u32 = 0xff_ff_ff_1f;
const FUEL_HELP_COLOUR: u32 = 0xff_aa_33_33;
const KEYS: [&str; 12] = [
    "buildcraft.fe.flow.short",
    "buildcraft.fe.static.long",
    "buildcraft.fe.flow.seconds.short",
    "buildcraft.mj.flow.seconds.short",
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
        ui.machine_panel(PANEL_SIZE[0], PANEL_SIZE[1], self.inventory_y());
        ui.slot(Rect::at(79.0, 40.0), 0xff_8b_8b_8b);
        let left = crate::energy::Menu::read(ui.data()).map_or(0, |menu| menu.fuel_left);
        if left > 0 {
            let height = ((left as f32 / 100.0) * FLAME.h).ceil().clamp(1.0, FLAME.h);
            let top = FLAME.h - height;
            ui.sprite(
                Rect::new(FLAME.x, FLAME.y + top, FLAME.w, height),
                "container/smoker/lit_progress",
                [0.0, top, FLAME.w, height],
            );
        } else {
            for x in [83.0, 87.0, 91.0] {
                ui.fill(Rect::new(x, 32.0, 1.0, 6.0), 0xff_7f_91_96);
                ui.fill(Rect::new(x + 1.0, 28.0, 1.0, 4.0), 0xff_9f_ad_b0);
                ui.fill(Rect::new(x, 25.0, 1.0, 3.0), 0xff_b3_be_c1);
            }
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
            ("gui.currentOutput", t.energy(menu.output, true)),
            ("gui.stored", t.energy(menu.power, false)),
            ("gui.heat", util::heat_number(menu.heat)),
        ];
        let rows = if crate::config::get().hide_power { &rows[2..] } else { &rows[..] };
        ui.ledger(Ledger::power(ENGINE_POWER_KEY, &Ledger::engine_icon(menu.stage, menu.pumping), &|key| t.get(key), rows));
        ui.help_ledger();
    }
}
