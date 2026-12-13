//! The paintbrush: BCCE's `ItemPaintbrush_BC8`.
//!
//! The clean brush (`buildcraftcore:paintbrush/clean`) has no colour; the sixteen
//! `buildcraftcore:paintbrush/<dye>` brushes have theirs in their item id, so the stack needs no
//! data to say which colour it paints (`items::dye_of`). A click paints through `paint` and then
//! costs one point of the brush's own wear: the coloured brushes are damageable (64, as BCCE's
//! declaration says) and a worn-out brush is replaced in the slot by the clean brush, keeping the
//! stack's own data. The clean brush is not damageable, so it never wears out — which is what
//! BCCE's `stack.isEmpty()` → new clean brush does.
//!
//! The client answers `Success` for every click (BCCE predicts nothing and swings anyway) and the
//! server answers `SuccessServer` or `Fail`; a block that cannot take the colour fails, so BCCE's
//! `FAIL` keeps the block's own use from running.

use mod_api::*;

use super::paint::{self, Outcome};
use super::{data, items};

/// BCCE's `ItemPaintbrush_BC8.type`: the dye it paints, or `None` for the clean brush.
pub fn dye(host: &dyn Host, stack: &ItemStack) -> Option<usize> {
    items::dye_of(host, stack.item())
}

/// The stack that replaces `stack` after one point of wear: the same brush a point lower, or the
/// clean brush once a coloured one is used up, with the old stack's data. `None` for a brush with
/// no durability at all — the clean brush — which BCCE's `hurtAndBreak` can never empty.
///
/// The limit is the item's own (`host.max_damage`, its declared `minecraft:max_damage`): a fresh
/// stack's patch does not carry it, so the stack's own `damage` and the item's default are read
/// separately.
pub fn worn(host: &dyn Host, stack: &ItemStack) -> Option<ItemStack> {
    let max = host.max_damage(stack.item())?;
    let damage = stack.damage() + 1;
    if damage >= max {
        let clean = ItemStack::of(items::BRUSH_CLEAN_KEY.get().copied()?);
        return data::stack_with_data(host, &clean, data::custom_data(stack), None);
    }
    let mut next = stack.clone();
    next.set_damage(damage);
    Some(next)
}

/// The brush's part: one right click, one colour, one point of wear.
pub struct Brush;

#[mod_api::horizon_part]
impl ItemPart for Brush {
    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            // BCCE's client half: it cannot write, and it swings for every click.
            HostSide::Client(_) => Some(InteractionResult::Success),
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let level = player.level(host)?;
                let at = host
                    .entity(event.player_entity_id.max(0) as u32)
                    .and_then(|entity| entity.position(&*host))
                    .unwrap_or([f64::from(event.pos[0]) + 0.5, f64::from(event.pos[1]) + 0.5, f64::from(event.pos[2]) + 0.5]);
                let colour = dye(&*host, event.stack);
                let outcome = paint::paint(host, level, event.pos, colour, &player, at);
                if outcome != Outcome::Painted {
                    return Some(InteractionResult::Fail);
                }
                paint::play_change_colour(host, level, event.pos, colour);
                if let Some(next) = worn(&*host, event.stack)
                    && let Some(slot) = super::hand_slot(&*host, &player, event.hand)
                {
                    let _ = player.set_inventory_slot(host, slot, Some(next));
                }
                Some(InteractionResult::SuccessServer)
            }
        }
    }
}
