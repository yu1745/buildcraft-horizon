//! A ghost slot's stack: shown in a menu ([`crate::gui::frame::Ui::ghost`]), stored in the block
//! entity's NBT, never moved. BCCE keeps a phantom slot's item in a `WidgetPhantomSlot`; a click
//! on it sets the slot to a copy of what the cursor holds (one of it for the right button),
//! Shift clears it, the middle button copies it to the cursor in creative
//! (`WidgetPhantomSlot.tryMouseClick`).
//!
//! The stacks are a compound under one key of the entity's compound: `nbt[key]["<slot>"]` is the
//! item's own tag; a slot with no entry is empty. Not a list with gaps: an NBT list cannot hold an
//! empty element, and a list of nothing made the game refuse to save the chunk.

use mod_api::*;

use crate::gui::widget::{Click, Id};

/// The stack of slot `slot`, or none.
pub fn load(host: &dyn ServerHost, nbt: &Compound, key: &str, slot: usize) -> Option<ItemStack> {
    match nbt.get(&key.into())? {
        Tag::Compound(slots) => match slots.get(&slot.to_string().as_str().into())? {
            Tag::Compound(tag) => ItemStack::from_nbt(host, tag),
            _ => None,
        },
        _ => None,
    }
}

/// Puts `stack` (or nothing) in slot `slot`; the other slots are kept.
pub fn store(host: &dyn ServerHost, nbt: &mut Compound, key: &str, slot: usize, stack: Option<&ItemStack>) {
    let entry = nbt.entry(key.into()).or_insert_with(|| Tag::Compound(Compound::new()));
    let Tag::Compound(slots) = entry else { return };
    match stack.and_then(|stack| stack.to_nbt(host)) {
        Some(tag) => {
            slots.insert(slot.to_string().as_str().into(), Tag::Compound(tag));
        }
        None => {
            slots.remove(&slot.to_string().as_str().into());
        }
    }
}

/// How many of the held stack a ghost slot takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// A copy of what the cursor holds: all of it by the left button, one by the right
    /// (`WidgetPhantomSlot.tryMouseClick`).
    Held,
    /// One, never more: an `IPhantomSlot` whose `canAdjustCount` is false.
    One,
    /// As [`Count::Held`] at first; a press with the same item again adds to the slot, to the
    /// item's stack limit (`BCMenuUtil.handlePhantomSlotClick`).
    Adjustable,
}

/// A press on a ghost slot. `slot` is what it holds, `carried` the player's cursor, `max` the
/// most a stack of its item can be. The middle button copies the slot to an empty cursor in
/// creative, Shift clears the slot, and so does an empty cursor. Whether the slot changed.
pub fn click(slot: &mut Option<ItemStack>, carried: &mut Option<ItemStack>, click: Click, creative: bool, count: Count, max: impl Fn(ItemKey) -> u32) -> bool {
    let before = slot.clone();
    if click.middle {
        // The pick-item button: a copy of the slot's stack to an empty cursor.
        if creative && slot.is_some() && carried.is_none() {
            *carried = slot.clone();
        }
    } else if click.shift {
        *slot = None;
    } else if let Some(held) = carried {
        let taken = if click.right { 1 } else { held.count() };
        if slot.as_ref().is_some_and(|shown| shown.is_stackable_with(held)) {
            if count == Count::Adjustable
                && let Some(shown) = slot.as_mut()
            {
                let _ = shown.set_count(shown.count().saturating_add(taken).min(max(shown.item())));
            }
        } else {
            let mut copy = held.clone();
            let wanted = if count == Count::One { 1 } else { taken };
            let _ = copy.set_count(wanted.min(max(copy.item())).max(1));
            *slot = Some(copy);
        }
    } else {
        *slot = None;
    }
    *slot != before
}

/// `Menu::press` for the ghost slots numbered `first` to `first + count - 1`, kept under `key`
/// of the block entity ([`load`], [`store`]): whether the one pressed changed ([`click`]);
/// `None` when `id` is none of them.
#[allow(clippy::too_many_arguments)]
pub fn press(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, press: Click, first: Id, count: usize, key: &str, of: Count) -> Option<bool> {
    let index = usize::from(id.0.checked_sub(first.0).filter(|index| *index < count as u16)?);
    let mut held = load(host, &event.entity.nbt, key, index);
    let creative = host.player(event.context.player).is_some_and(|player| player.is_creative(&*host) == Some(true));
    let changed = click(&mut held, event.carried, press, creative, of, |item| host.max_stack_size(item).unwrap_or(64));
    store(host, &mut event.entity.nbt, key, index, held.as_ref());
    Some(changed)
}

/// Writes what the `count` slots under `key` hold into the menu's data slots
/// ([`crate::gui::items::publish`]).
pub fn publish(host: &dyn ServerHost, nbt: &Compound, key: &str, count: usize, data: &mut Vec<i32>) {
    for slot in 0..count {
        crate::gui::items::publish(host, load(host, nbt, key, slot).as_ref(), data);
    }
}
