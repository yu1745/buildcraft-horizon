//! A menu for the debug fluid tank: the framework's tank control (`gui::frame::Ui::tank`, the
//! `GuiUtil.drawFluid` the GUI packages share) drawing what the machine really holds. It is only
//! ever opened on `buildcraftlib:fluid_tank`, with an empty hand.
//!
//! The panel is the debug menu's own texture (`buildcraftlib:gui/gui_demo`), used read-only: no
//! file under `src/gui/` is changed. The tank's fluid and amount come from two data slots the
//! block entity writes each tick: amount in millibuckets, then the fluid (an index into
//! `table::FLUIDS`, or -1 for water).

use mod_api::*;

use crate::fluid::{debug, store, table};
use crate::gui::frame::{Menu, Ui};
use crate::gui::pos::Rect;
use crate::util::Pos;

pub const MENU: &str = "buildcraftlib:fluid_tank_menu";
const PANEL: &str = "buildcraftlib:gui/gui_demo";
const SIZE: [f32; 2] = [268.0, 236.0];
const TANK: Rect = Rect::new(20.0, 20.0, 20.0, 48.0);
const INK: u32 = 0xff_40_40_40;

pub static SCREEN: TankScreen = TankScreen;

pub struct TankScreen;

impl Menu for TankScreen {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    /// One host slot, hidden: the menu shows the tank itself (`None` draws no slot).
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![None]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let data = ui.data();
        let amount = data.first().copied().unwrap_or(0).max(0) as f32;
        let fluid = match data.get(1).copied().unwrap_or(-1) {
            -1 => Some("minecraft:water".to_owned()),
            index => table::FLUIDS.get(index as usize).map(|fluid| fluid.id()),
        };
        let name = fluid.as_deref().map(table::name_key_of);
        let translated = name.as_deref().map(|key| ui.tr(key));
        ui.tank(TANK, fluid.as_deref(), amount / debug::CAPACITY as f32);
        let line = match &translated {
            Some(name) => format!("{name}: {amount:.0} mB"),
            None => format!("(no fluid): {amount:.0} mB"),
        };
        ui.tip(TANK, crate::gui::frame::Tip::text(line.clone()));
        ui.text([TANK.x, TANK.y + TANK.h + 6.0], &line, INK, false);
    }
}

/// The tank's menu: the block entity's tick feeds it, and the tank block opens it.
pub struct TankBlock;

#[mod_api::horizon_part]
impl BlockPart for TankBlock {
    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        crate::gui::menu::open(host, event.click, level)
    }

}

/// The block key, resolved once when registering.
static BLOCK: std::sync::OnceLock<BlockKey> = std::sync::OnceLock::new();

pub fn host_block_key() -> BlockKey {
    *BLOCK.get().expect("registered")
}

/// The menu's data: the first tank's amount, and the fluid as `table::FLUIDS`' index (-1 water).
pub fn tick(host: &mut dyn ServerHost, pos: Pos, event: &mut BlockEntityTickEvent<'_>) {
    *event.reply = BlockEntityTickReply::Unchanged;
    let name = host.dimension();
    let Some(level) = host.level(&name) else { return };
    let Some(spec) = store::here(host, level, pos) else { return };
    if spec.tanks.is_empty() {
        return;
    }
    let contents = store::contents(host, pos, spec);
    let (fluid, amount) = &contents[0];
    let index = match fluid {
        Some(id) if id.0 == "minecraft:water" => -1,
        Some(id) => table::FLUIDS.iter().position(|fluid| fluid.id() == id.0).map_or(-2, |at| at as i32),
        None => -2,
    };
    let data = vec![i32::try_from(*amount).unwrap_or(i32::MAX).max(0), index];
    if data != event.entity.data {
        event.entity.data = data;
        *event.reply = BlockEntityTickReply::Changed;
    }
}

/// Declares the tank's menu and its block part: no slots, two data slots.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(debug::TANK);
    let _ = BLOCK.set(block);
    let rules = crate::gui::menu::Rules::default();
    crate::gui::menu::declare(debug::TANK, MENU, rules);
    r.block_container(&block, rules.container(1, MENU));
    r.block_part(block, TankBlock);
    Ok(())
}
