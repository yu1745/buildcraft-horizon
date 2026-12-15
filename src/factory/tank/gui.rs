//! `GuiTank` and `ContainerTank`: BCCE's 176×181 tank panel, the fluid column in the 16×64 gauge,
//! its help entry and owner ledger, and the cursor transfer a click inside the gauge performs.

use mod_api::*;

use crate::factory::tank::{self, BLOCK, FLUID_SLOTS, MENU, OWNER_SLOTS};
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
        let Some(player) = host.player(event.context.player) else { return false };
        let Some(held) = event.carried.clone() else { return false };
        match transfer(host, player, event.context.pos, &held) {
            Some(left) => {
                *event.carried = left;
                true
            }
            None => false,
        }
    }
}

/// `ContainerTank.quickMoveStack`: a shift-clicked container is tried against the tank, and any
/// other item stays where it is (the tank has no item slot to move it to).
pub fn quick_move(host: &mut dyn ServerHost, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
    let Some(player) = host.players().acting_player() else { return Flow::Cancel };
    if let Some(left) = transfer(host, player, event.pos, event.stack) {
        match left {
            Some(left) => *event.stack = left,
            // The hook has no way to say "nothing is left", so the slot is emptied as the tick ends.
            None => {
                if let Some(slot) = inventory_slot(event.slot, event.container_slots) {
                    tank::empty_slot(player.uuid(), slot, event.stack.clone());
                }
            }
        }
    }
    Flow::Cancel
}

/// The player's inventory slot behind menu slot `slot`: 27 main slots, then the hotbar.
fn inventory_slot(slot: usize, container_slots: usize) -> Option<u32> {
    let slot = slot.checked_sub(container_slots)?;
    match slot {
        0..27 => u32::try_from(slot + 9).ok(),
        27..36 => u32::try_from(slot - 27).ok(),
        _ => None,
    }
}

/// `Tank.transferStackToTank` with one item of `held` against the tank at `pos` alone, followed by
/// `balanceTankFluids`: what is in the cursor or the slot afterwards, or `None` when nothing
/// moved. A container that comes off a larger stack goes to the player's inventory. In creative
/// the stack stays as it is and a tank is never drained.
fn transfer(host: &mut dyn ServerHost, player: PlayerRef, pos: util::Pos, held: &ItemStack) -> Option<Option<ItemStack>> {
    let creative = player.is_creative(&*host).unwrap_or(false);
    let mut one = held.clone();
    one.set_count(1).ok()?;
    let poured = pour(host, pos, &one, creative);
    let (container, fluid, sound) = match poured {
        Some((container, fluid)) => (container, fluid, "minecraft:item.bucket.empty"),
        None if creative => return None,
        None => {
            let (container, fluid) = draw(host, pos, &one)?;
            (container, fluid, "minecraft:item.bucket.fill")
        }
    };
    let sound = if fluid == "minecraft:lava" { format!("{sound}_lava") } else { sound.to_owned() };
    let dimension = host.dimension().to_owned();
    if let (Some(level), Some(at)) = (host.level(&dimension), player.entity().position(&*host)) {
        level.play_sound(host, &sound, at, SoundSource::Blocks, 1.0, 1.0);
    }
    tank::balance(&dimension, pos);
    tank::touch(&dimension, pos);
    if creative {
        return Some(Some(held.clone()));
    }
    match held.clone().shrink(1) {
        None => Some(container),
        Some(rest) => {
            if let Some(container) = container {
                let _ = player.give_stack(host, container);
            }
            Some(Some(rest))
        }
    }
}

/// `one` emptied into the tank: what is left of it, and the fluid. All of what the container gives
/// for the room there is must go in.
fn pour(host: &mut dyn ServerHost, pos: util::Pos, one: &ItemStack, creative: bool) -> Option<(Option<ItemStack>, String)> {
    let space = u64::from(crate::config::get().tank_capacity).saturating_sub(tank::local_amount(host, pos));
    if space == 0 {
        return None;
    }
    host.transaction(|host, tx| -> Result<_, ()> {
        let place = host.scratch_slots(tx, one.clone()).map_err(|_| ())?.ok_or(())?;
        let items = place.capability(host, &ITEM_FLUIDS).ok_or(())?;
        let resource = items.resource(host, 0).ok_or(())?;
        let want = u32::try_from(u64::from(items.amount(host, 0)).min(space)).unwrap_or(u32::MAX);
        let went = u64::from(items.extract(host, tx, 0, &resource, want));
        let fluid = store::fluid_of(host, &resource).ok_or(())?;
        let id = fluid.0.clone();
        let stack = store::GameStack { fluid, components: store::components_of(&resource), amount: went };
        let filled = if went == 0 { 0 } else { tank::fill_local(host, pos, &stack, went) };
        if filled == 0 || (!creative && filled != went) {
            return Err(());
        }
        let (first, second) = host.scratch_take_slots(tx, &place).ok_or(())?;
        Ok((first.or(second), id))
    })
    .ok()
}

/// `one` filled from the tank: the filled container, and the fluid.
fn draw(host: &mut dyn ServerHost, pos: util::Pos, one: &ItemStack) -> Option<(Option<ItemStack>, String)> {
    let stack = tank::local_fluid(host, pos)?;
    let want = u32::try_from(tank::local_amount(host, pos)).unwrap_or(u32::MAX);
    if want == 0 {
        return None;
    }
    host.transaction(|host, tx| -> Result<_, ()> {
        let place = host.scratch_slots(tx, one.clone()).map_err(|_| ())?.ok_or(())?;
        let items = place.capability(host, &ITEM_FLUIDS).ok_or(())?;
        let resource = store::resource_of(host, &store::GameStack { amount: 1, ..stack.clone() }).ok_or(())?;
        let filled = u64::from(items.insert(host, tx, 0, &resource, want));
        if filled == 0 || tank::drain_local(host, pos, &stack, filled) != filled {
            return Err(());
        }
        let (first, second) = host.scratch_take_slots(tx, &place).ok_or(())?;
        Ok((first.or(second), stack.fluid.0.clone()))
    })
    .ok()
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
    // The slot takes and gives nothing, neither by hand nor through a side: a hopper finds no items
    // to move here.
    let rules = crate::gui::menu::Rules { fixed: &[0], ..Default::default() };
    crate::gui::menu::declare(BLOCK, MENU, rules);
    let mut container = rules.container(1, MENU);
    container.faces = Default::default();
    r.block_container(&block, container);
    Ok(())
}
