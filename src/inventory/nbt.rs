//! An item stack as it is saved or as it goes over the network: BCCE's `ItemStackUtil`
//! (`saveOptional`, `parseOptional`) on Horizon's `ItemStack`. A stack keeps every component it
//! has and any data a mod put on it, for `ItemStack::to_nbt` writes the whole component patch
//! and `from_nbt` reads it back; nothing here looks at what a component means.
//!
//! `src/transport` used to hold these two functions (`stack_tag`, `read_stack`) and the network
//! form in `wire.rs`; work package 02 moved them here and the transport calls these.

use mod_api::*;

/// `stack` as a tag (`ItemStack.to_nbt`); an empty compound where the game refuses the stack.
pub fn stack_tag(host: &dyn Host, stack: &ItemStack) -> Tag {
    Tag::Compound(stack.to_nbt(host).unwrap_or_default())
}

/// The stack a tag holds (`ItemStack.from_nbt`); none for anything but a compound.
pub fn read_stack(host: &dyn Host, tag: Option<&Tag>) -> Option<ItemStack> {
    ItemStack::from_nbt(host, match tag? {
        Tag::Compound(value) => value,
        _ => return None,
    })
}

/// `stack` in the network form of its NBT (`Tag::to_network_bytes`), whatever its components:
/// Horizon's payload codec takes no `ItemStack`.
pub fn stack_bytes(host: &dyn Host, stack: &ItemStack) -> Option<Vec<u8>> {
    match stack_tag(host, stack) {
        Tag::Compound(nbt) => Tag::Compound(nbt).to_network_bytes().ok(),
        _ => None,
    }
}

/// The stack `bytes` hold (`Tag::from_network_bytes`, then `ItemStack::from_nbt`); none unless
/// `bytes` are exactly one tag, up to a mebibyte.
pub fn stack_of_bytes(host: &dyn Host, bytes: &[u8]) -> Option<ItemStack> {
    let (tag, used) = Tag::from_network_bytes(bytes, Some(1 << 20)).ok()?;
    (used == bytes.len()).then(|| read_stack(host, Some(&tag))).flatten()
}

/// Puts `stack` into `nbt` under `key`.
pub fn put_stack(host: &dyn Host, nbt: &mut Compound, key: &str, stack: &ItemStack) {
    nbt.insert(key.into(), stack_tag(host, stack));
}

/// The stack `nbt` holds under `key`.
pub fn get_stack(host: &dyn Host, nbt: &Compound, key: &str) -> Option<ItemStack> {
    read_stack(host, nbt.get(&key.into()))
}
