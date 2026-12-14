//! Buckets and other fluid containers against the combustion engine's three tanks, for a menu
//! click (the cursor stack), a shift-click (the slot stack) and a right click on the block.
//! BCCE moves both through `Tank.transferStackToTank`; this is that map/fill/drain round with
//! the same creative and remainder rules.

use mod_api::*;

use crate::fluid::{items, store, table};
use crate::util::Pos;

use super::engine;

pub const FUEL: usize = 0;
pub const COOLANT: usize = 1;
pub const RESIDUE: usize = 2;

/// What one transfer leaves: the stack that takes the original's place (none when it was used
/// up), and what goes back to the player's inventory when the original held more than one.
pub struct Transfer {
    pub carried: Option<ItemStack>,
    pub extra: Option<ItemStack>,
}

fn capacity(_: usize) -> i32 {
    10_000
}

fn tank_allows(index: usize, fluid: &str) -> bool {
    match index {
        FUEL => engine::find_fuel(fluid).is_some(),
        COOLANT => engine::find_coolant(fluid).is_some(),
        RESIDUE => fluid == engine::RESIDUE,
        _ => false,
    }
}

/// What a container would give tank `index`: its fluid, how much of it moves, and what the
/// original stack becomes. `space` is what the tank has left (`Tank.map`'s argument).
fn emptied(host: &mut dyn ServerHost, index: usize, stack: &ItemStack, space: i32) -> Option<(String, i32, Option<ItemStack>)> {
    if let Some(content) = items::contents(stack) {
        if space <= 0 || !tank_allows(index, &content.fluid) {
            return None;
        }
        let moved = content.amount.min(space.max(0) as u32);
        if moved == 0 {
            return None;
        }
        let rest = if moved < content.amount {
            let left = items::Content { fluid: content.fluid.clone(), amount: content.amount - moved, components: content.components.clone() };
            items::with_content(stack, &left)
        } else {
            ItemStack::new(stack.item(), 1)
        }?;
        return Some((content.fluid, moved as i32, Some(rest)));
    }
    let id = stack.item().id(host);
    let fluid = id.strip_suffix("_bucket")?;
    // The bucket item handler only gives a whole bucket (`FluidBucketWrapper.drain`).
    if fluid.is_empty() || id == "minecraft:bucket" || space < 1000 || !tank_allows(index, fluid) {
        return None;
    }
    let empty = ItemStack::new(Identifier::parse("minecraft:bucket").ok().and_then(|id| host.item_key(&id))?, 1)?;
    Some((fluid.to_owned(), 1000, Some(empty)))
}

/// What an empty container becomes when tank `index` gives it `amount`: `Tank.transferStackToTank`'s
/// drain half. A bucket only fills whole.
fn filled(host: &mut dyn ServerHost, stack: &ItemStack, fluid: &str, amount: i32) -> Option<ItemStack> {
    let id = stack.item().id(host);
    if id == "minecraft:bucket" {
        if amount < 1000 {
            return None;
        }
        let bucket = table::FLUIDS.iter().find(|known| known.id() == fluid)?.bucket_item_id()?;
        let key = Identifier::parse(&bucket).ok().and_then(|id| host.item_key(&id))?;
        return ItemStack::new(key, 1);
    }
    if id == items::CANISTER {
        let amount = u32::try_from(amount.max(0)).ok()?.min(items::CANISTER_CAPACITY);
        return items::with_content(stack, &items::Content { fluid: fluid.to_owned(), amount, components: None });
    }
    None
}

/// BCCE's stack rule for a successful transfer: creative keeps the item, survival one item
/// gives the container back, and a larger stack loses one and sends the container to the
/// player's inventory.
fn kept(original: &ItemStack, rest: Option<ItemStack>, creative: bool) -> Transfer {
    if creative {
        return Transfer { carried: Some(original.clone()), extra: None };
    }
    match original.clone().shrink(1) {
        None => Transfer { carried: rest, extra: None },
        Some(left) => Transfer { carried: Some(left), extra: rest },
    }
}

/// Empties one container of `stack` into tank `index`; what the stack becomes.
pub fn into_tank(
    host: &mut dyn ServerHost,
    pos: Pos,
    index: usize,
    stack: &ItemStack,
    creative: bool,
) -> Option<Transfer> {
    if index == COOLANT
        && let Some((_, water)) = super::solid_coolant(&*host, stack)
        && super::add_solid_coolant(host, pos, water)
    {
        return Some(kept(stack, None, creative));
    }
    let held = store::read(host, pos, super::iron_spec(), |tanks| {
        let tank = tanks.get(index)?;
        Some(tank.amount().min(i32::MAX as u64) as i32)
    })??;
    let space = capacity(index) - held;
    let (fluid, amount, rest) = emptied(host, index, stack, space)?;
    let accepted = host.transaction(|host, _tx| {
        let mut accepted = 0;
        let _ = store::edit(host, pos, super::iron_spec(), |tanks| {
            let Some(tank) = tanks.get_mut(index) else { return };
            let stack = store::GameStack { fluid: store::FluidId(fluid.clone()), components: None, amount: amount.max(0) as u64 };
            accepted = tank.fill(&stack, false).min(amount.max(0) as u64) as i32;
        });
        if accepted == amount { Ok::<i32, ()>(accepted) } else { Err(()) }
    }).ok()?;
    let _ = accepted;
    Some(kept(stack, rest, creative))
}

/// Fills one empty container of `stack` from tank `index`; what the stack becomes.
pub fn from_tank(host: &mut dyn ServerHost, pos: Pos, index: usize, stack: &ItemStack, creative: bool) -> Option<Transfer> {
    // BCCE never drains a real tank into a creative player's copy.
    if creative || items::contents(stack).is_some() {
        return None;
    }
    let id = stack.item().id(host);
    if id != "minecraft:bucket" && id != items::CANISTER {
        return None;
    }
    let (fluid, amount) = store::read(host, pos, super::iron_spec(), |tanks| {
        let tank = tanks.get(index)?;
        let stack = tank.fluid()?;
        Some((stack.fluid.0.clone(), tank.amount().min(i32::MAX as u64) as i32))
    })??;
    let take = if id == "minecraft:bucket" { amount.min(1000) } else { amount.min(items::CANISTER_CAPACITY as i32) };
    if take <= 0 {
        return None;
    }
    let filled_stack = filled(host, stack, &fluid, take)?;
    host.transaction(|host, _tx| {
        let _ = store::edit(host, pos, super::iron_spec(), |tanks| {
            let Some(tank) = tanks.get_mut(index) else { return };
            let left = tank.amount().saturating_sub(take.max(0) as u64);
            let held = tank.fluid().cloned();
            tank.set_fluid(held.map(|mut stack| { stack.amount = left; stack }));
        });
        Ok::<(), ()>(())
    }).ok()?;
    Some(kept(stack, Some(filled_stack), creative))
}

fn give(host: &mut dyn ServerHost, pos: Pos, extra: ItemStack) {
    if let Some(player) = crate::gui::menu::player_at(pos).and_then(|uuid| host.player(uuid)) {
        let _ = player.give_stack(host, extra);
    }
}

/// A cursor stack against tank `index`: fill it, or fill the stack from it. Returns whether the
/// tank moved anything (a creative bucket that fills a tank leaves the cursor unchanged).
pub fn click(host: &mut dyn ServerHost, pos: Pos, index: usize, stack: &mut Option<ItemStack>, creative: bool) -> bool {
    let Some(carried) = stack.clone() else { return false };
    if let Some(moved) = into_tank(host, pos, index, &carried, creative) {
        *stack = moved.carried;
        if let Some(extra) = moved.extra {
            give(host, pos, extra);
        }
        super::wake(host.dimension(), pos, false);
        return true;
    }
    if let Some(moved) = from_tank(host, pos, index, &carried, creative) {
        *stack = moved.carried;
        if let Some(extra) = moved.extra {
            give(host, pos, extra);
        }
        super::wake(host.dimension(), pos, false);
        return true;
    }
    false
}

/// A right click with a fluid container on the engine block: `InternalFluidHandler.fill` tries the
/// fuel tank and then the coolant one, and draining gives the residue tank's fluid back. The
/// click is claimed whether anything moves (`FluidUtilBC.onTankActivated`).
pub fn interact(host: &mut dyn ServerHost, pos: Pos, stack: &ItemStack, player: PlayerRef) -> bool {
    let creative = player.is_creative(&*host) == Some(true);
    for index in [FUEL, COOLANT] {
        if let Some(moved) = into_tank(host, pos, index, stack, creative) {
            apply_hand(host, player, moved);
            return true;
        }
    }
    if let Some(moved) = from_tank(host, pos, RESIDUE, stack, creative) {
        apply_hand(host, player, moved);
        return true;
    }
    false
}

fn apply_hand(host: &mut dyn ServerHost, player: PlayerRef, moved: Transfer) {
    if let Some(extra) = moved.extra {
        let _ = player.give_stack(host, extra);
    }
    let Some(slot) = player.selected_slot(&*host) else { return };
    match moved.carried {
        Some(stack) => {
            let _ = player.update_inventory_slot(host, slot as u32, stack);
        }
        None => {
            let _ = player.set_inventory_slot(host, slot as u32, None);
        }
    }
}
