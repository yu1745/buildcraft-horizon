//! The host side of the inventories: Horizon's `ItemStack` as the pure modules' `Stack`, the
//! block entity's own slots as a `Handler`, and the capabilities a machine answers. See
//! `docs/wp02.md` for how a machine uses them.

use std::hash::{DefaultHasher, Hash, Hasher};

use mod_api::*;

use crate::inventory::stack::Stack;

impl Stack for ItemStack {
    fn count(&self) -> u32 {
        ItemStack::count(self)
    }

    fn with_count(&self, count: u32) -> Option<Self> {
        let mut stack = self.clone();
        stack.set_count(count).ok()?;
        (count > 0).then_some(stack)
    }

    fn same_item(&self, other: &Self) -> bool {
        self.is_stackable_with(other)
    }

    /// `ItemResource` hashes by the item, its damage and its component patch, the count apart:
    /// the same hash the game's own stores key their kinds by.
    fn identity_hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        ItemResource::of(self).hash(&mut hasher);
        hasher.finish()
    }
}
