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

use crate::gui::widget::Click;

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

/// A press on a ghost slot. `slot` is what it holds, `carried` the player's cursor; `max` is the
/// most a stack of its item can be. Whether the slot changed.
pub fn click(slot: &mut Option<ItemStack>, carried: &mut Option<ItemStack>, click: Click, creative: bool, max: impl Fn(ItemKey) -> u32) -> bool {
    let before = slot.clone();
    if click.middle {
        // The pick-item button: a copy of the slot's stack to an empty cursor.
        if creative && slot.is_some() && carried.is_none() {
            *carried = slot.clone();
        }
    } else if click.shift {
        *slot = None;
    } else if let Some(held) = carried {
        let mut copy = held.clone();
        let count = if click.right { 1 } else { copy.count() };
        let _ = copy.set_count(count.min(max(copy.item())));
        *slot = Some(copy);
    } else {
        *slot = None;
    }
    *slot != before
}

/// Writes what the `count` slots hold into the menu's data slots: for each, the item's place in
/// the item registry's order (0 for none) and its count.
pub fn publish(host: &dyn ServerHost, nbt: &Compound, key: &str, count: usize, data: &mut Vec<i32>) {
    for slot in 0..count {
        match load(host, nbt, key, slot) {
            Some(stack) => {
                data.push(i32::from(crate::gui::items::server_index(host, stack.item()).unwrap_or(0)));
                data.push(stack.count().min(i32::MAX as u32) as i32);
            }
            None => data.extend([0, 0]),
        }
    }
}
