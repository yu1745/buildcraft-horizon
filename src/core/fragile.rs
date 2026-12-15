//! The fragile fluid shard (`buildcraftcore:fragile_fluid_shard`): BCCE's
//! `ItemFragileFluidContainer`.
//!
//! The item itself is this package's; what a fluid *is* (its temperature, its still sprite, its
//! bucket) is work package 05's. So this file keeps the shard's own data in BCCE's shape and reads
//! it back, and leaves the fluid itself to 05:
//!
//! - the fluid is `custom_data.fluid`, a fluid stack as NeoForge saves it
//!   (`{ id: "minecraft:water", amount: 1000 }`, older saves: `FluidName`/`Amount`);
//! - `set_fluid` / `fluid` are the access pair another package uses to fill or empty a shard;
//! - the tooltip shows `amount / 500 mB` (`buildcraft.fluid.static.cap.milli.short`);
//! - the item model is `neoforge:fluid_container`, whose `contained_fluid` answer here resolves
//!   the saved fluid id through the game. Until 05 declares its fluids, an oil-filled shard draws
//!   Horizon's missing sprite through its mask — the same way a mod fluid without a look does.
//!
//! BCCE's `FluidDropProvider` (a broken fluid block leaving shards) has no Horizon hook; 18 (the
//! oil world) and 05 have to call `add_fluid_drops` themselves.

use mod_api::*;

use super::items;

/// BCCE's `MAX_FLUID_HELD`.
pub const MAX_FLUID_HELD: u32 = 500;
/// BCCE's `MAX_DROP_SHARDS`.
pub const MAX_DROP_SHARDS: usize = 64;

/// The fluid a shard holds: its id and amount, as BCCE saves it. `None` for an empty shard.
pub fn fluid(stack: &ItemStack) -> Option<(String, u32)> {
    let tag = super::data::custom_data(stack);
    let fluid = super::data::compound(&tag, "fluid")?;
    let id = match fluid.get(&"id".into()) {
        Some(Tag::String(value)) => value.to_string().ok(),
        _ => match fluid.get(&"FluidName".into()) {
            Some(Tag::String(value)) => value.to_string().ok(),
            _ => None,
        },
    }?;
    let amount = match fluid.get(&"amount".into()) {
        Some(Tag::Int(value)) => *value,
        _ => super::data::int(&fluid, "Amount"),
    };
    (amount > 0).then_some((id, amount as u32))
}

/// `ItemFragileFluidContainer.setFluid`: put `id` and `amount` in the stack's data. Returns the
/// changed stack, or `None` when the game refuses the component write.
pub fn set_fluid(host: &dyn Host, stack: &ItemStack, id: &str, amount: u32) -> Option<ItemStack> {
    let mut tag = super::data::custom_data(stack);
    let mut fluid = Compound::new();
    fluid.insert("id".into(), Tag::String(id.into()));
    fluid.insert("amount".into(), Tag::Int(amount as i32));
    tag.insert("fluid".into(), Tag::Compound(fluid));
    // BCCE's tank capacity (500, or the whole overflow amount) is not the stack limit: the item
    // stays stacksTo(1) as its declaration says, so no minecraft:max_stack_size override.
    super::data::stack_with_data(host, stack, tag, None)
}

/// BCCE's `addFluidDrops`: `amount` mB as shards of up to 500, the last one carrying the rest.
/// The caller adds them to whatever drops it is building.
pub fn add_fluid_drops(host: &dyn Host, id: &str, mut amount: u32, out: &mut Vec<ItemStack>) {
    if !crate::config::get().shards { return }
    let Some(item) = items::FRAGILE_KEY.get().copied() else { return };
    let empty = ItemStack::of(item);
    let mut emitted = 0;
    while amount >= MAX_FLUID_HELD && emitted < MAX_DROP_SHARDS - 1 {
        if let Some(full) = set_fluid(host, &empty, id, MAX_FLUID_HELD) {
            out.push(full);
        }
        amount -= MAX_FLUID_HELD;
        emitted += 1;
    }
    if amount > 0
        && let Some(rest) = set_fluid(host, &empty, id, amount)
    {
        out.push(rest);
    }
}

/// The shard's part: its tooltip and the fluid its model draws.
pub struct Shard;

#[mod_api::horizon_part]
impl ItemPart for Shard {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        if let Some((_, amount)) = fluid(event.stack) {
            event.lines.push((
                Text::translate("buildcraft.fluid.static.cap.milli.short",
                                vec![Text::literal(amount.to_string()),
                                     Text::literal(MAX_FLUID_HELD.to_string())]),
                u32::MAX,
            ));
        }
    }

    fn contained_fluid(&self, host: &dyn ClientHost, event: &mut ContainedFluidEvent<'_>) {
        let Some((id, _)) = fluid(event.stack) else { return };
        *event.fluid = host.fluid_key(&id);
    }
}
