//! `GuiTank` and `ContainerTank`: BCCE's 176×181 tank panel, the fluid column in the 16×64 gauge,
//! its help entry and owner ledger, and the cursor transfer a click inside the gauge performs.

use mod_api::*;

use crate::factory::tank::{self, BLOCK, CAPACITY, FLUID_SLOTS, MENU, OWNER_SLOTS};
use crate::fluid::{store, table};
use crate::gui::frame::{Menu, Tip, Ui};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::gui::widget::Id;
use crate::util;

const PANEL: &str = "buildcraftfactory:gui/tank";
const SIZE: [f32; 2] = [176.0, 181.0];
const TANK: Rect = Rect::new(80.0, 18.0, 16.0, 64.0);
const TANK_ID: Id = Id(1);
const INK: u32 = 0xff_40_40_40;
const HELP_COLOUR: u32 = 0xff_55_bb_dd;

const AMOUNT: usize = 0;
const CAPACITY_AT: usize = 3;
const FLUID_AT: usize = 6;
const OWNER_AT: usize = FLUID_AT + FLUID_SLOTS;

pub static SCREEN: TankMenu = TankMenu;

pub struct TankMenu;

impl Menu for TankMenu {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    /// One host slot, hidden: the game requires a menu to declare at least one, and BCCE's tank
    /// has no item slots of its own.
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![None]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        let title = ui.tr("block.buildcraftfactory.tank");
        let width = ui.text_width(&title);
        ui.text([(SIZE[0] - width) / 2.0, 6.0], &title, INK, false);
        ui.text([8.0, 85.0], &ui.tr("container.inventory"), INK, false);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let data = ui.data();
        // The first frame is drawn before the server's data slots arrive (the host syncs them on
        // the next tick); an empty or short list reads as zero, not an out-of-bounds panic.
        let amount = long_of(data, AMOUNT);
        let capacity = long_of(data, CAPACITY_AT);
        let fluid = crate::gui::data::unpack_text(data, FLUID_AT, FLUID_SLOTS);
        let owner = crate::gui::data::unpack_text(data, OWNER_AT, OWNER_SLOTS);
        let share = if capacity > 0 { (amount as f32 / capacity as f32).clamp(0.0, 1.0) } else { 0.0 };
        ui.tank(TANK, (!fluid.is_empty()).then_some(fluid.as_str()), share);
        // `TankComponent.postRender`: the gauge's markings, one row below the fluid's top.
        ui.sprite(Rect::new(TANK.x, TANK.y + 1.0, TANK.w, TANK.h), PANEL, [176.0, 0.0, TANK.w, TANK.h]);
        if !fluid.is_empty() {
            let name = ui.tr(&table::name_key_of(&fluid));
            ui.tip(TANK, Tip::text(name));
        }
        let amount_line = static_amount(amount, capacity, &|key| ui.tr(key));
        ui.tip(TANK, Tip::text(amount_line));
        ui.help(Help::new(
            TANK,
            HELP_COLOUR,
            "buildcraft.help.tank.slot.title",
            "buildcraft.help.tank.slot.desc",
        ));
        // An invisible ghost slot is the gauge's click target (the framework has no other
        // control that draws nothing); the server's `press` reads the cursor and transfers.
        ui.ghost(TANK_ID, TANK, None);
        ui.ledger(Ledger::ownership(&owner, &|key| ui.tr(key)));
        ui.help_ledger();
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, _: crate::gui::widget::Click) -> bool {
        if id != TANK_ID {
            return false;
        }
        let Some(menu) = host.menu(event.context.player, event.context.id) else { return false };
        let Some(player) = host.player(event.context.player) else { return false };
        let pos: util::Pos = event.context.pos;
        let before = tank::local_amount(host, pos);
        let creative = player.is_creative(&*host).unwrap_or(false);
        let place = if creative {
            ItemPlace::InfiniteMaterials { player: event.context.player, inner: Box::new(ItemPlace::PlayerCursor { menu }) }
        } else {
            ItemPlace::PlayerCursor { menu }
        };
        let space = u64::from(CAPACITY).saturating_sub(before);
        let mut changed = false;
        if space > 0
            && let Some(items) = place.capability(host, &ITEM_FLUIDS)
        {
            let moved = host
                .transaction(|host, tx| -> Result<u32, ()> {
                    let Some(resource) = items.resource(host, 0) else { return Err(()) };
                    let available = u64::from(items.amount(host, 0));
                    let want = u32::try_from(available.min(space)).unwrap_or(u32::MAX);
                    if want == 0 {
                        return Err(());
                    }
                    let went = items.extract(host, tx, 0, &resource, want);
                    if went == 0 {
                        return Err(());
                    }
                    let Some(fluid) = store::fluid_of(host, &resource) else { return Err(()) };
                    let stack = store::GameStack {
                        fluid,
                        components: store::components_of(&resource),
                        amount: u64::from(went),
                    };
                    if tank::fill_local(host, pos, &stack, u64::from(went)) == u64::from(went) {
                        Ok(went)
                    } else {
                        Err(())
                    }
                })
                .unwrap_or(0);
            changed = moved > 0;
        }
        if !changed && !creative {
            let held = tank::local_amount(host, pos);
            if held > 0
                && let Some(items) = place.capability(host, &ITEM_FLUIDS)
            {
                let stack = tank::local_fluid(host, pos);
                if let Some(stack) = stack
                    && let Some(resource) = store::resource_of(host, &store::GameStack { amount: 1, ..stack.clone() })
                {
                    let want = u32::try_from(held).unwrap_or(u32::MAX);
                    let moved = host
                        .transaction(|host, tx| -> Result<u32, ()> {
                            let filled = items.insert(host, tx, 0, &resource, want);
                            if filled == 0 {
                                return Err(());
                            }
                            if tank::drain_local(host, pos, &stack, u64::from(filled)) == u64::from(filled) {
                                Ok(filled)
                            } else {
                                Err(())
                            }
                        })
                        .unwrap_or(0);
                    changed = moved > 0;
                }
            }
        }
        if changed {
            let dimension = host.dimension().to_owned();
            tank::balance(&dimension, pos);
            tank::touch(&dimension, pos);
            if let Some(Some(carried)) = menu.carried(&*host) {
                *event.carried = Some(carried);
            } else {
                *event.carried = None;
            }
        }
        changed
    }
}

/// A long from the menu's slots, or 0 until all three have arrived.
fn long_of(data: &[i32], at: usize) -> i64 {
    if data.len() < at + 3 { 0 } else { util::long_of(data, at).max(0) }
}

/// `LocaleUtil.localizeFluidStaticAmount`: the empty form when there is nothing, otherwise
/// "`amount` of `capacity` millibuckets". BCCE groups thousands with a space.
fn static_amount(amount: i64, capacity: i64, tr: &dyn Fn(&str) -> String) -> String {
    let cap = group(capacity.max(0) as u64);
    if amount <= 0 {
        return tr("buildcraft.fluid.empty.milli.long").replacen("%s", &cap, 1);
    }
    let amount = group(amount as u64);
    tr("buildcraft.fluid.static.cap.milli.long")
        .replacen("%s", &amount, 1)
        .replacen("%s", &cap, 1)
}

fn group(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(' ');
        }
        out.push(character);
    }
    out
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let rules = crate::gui::menu::Rules::default();
    crate::gui::menu::declare(BLOCK, MENU, rules);
    r.block_container(&block, rules.container(1, MENU));
    Ok(())
}
