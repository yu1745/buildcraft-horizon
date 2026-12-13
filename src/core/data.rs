//! Reading and writing a stack's own data the way BCCE keeps it: in the component the game saves
//! as `minecraft:custom_data`. BCCE writes `ItemStackUtil.getCustomData` there, so its keys
//! (`kind`, `x`, `path`, `fluid`, …) are what other packages and old wording expect.

use mod_api::*;

/// The stack's custom data, or an empty compound: BCCE's `ItemStackUtil.getCustomData`.
pub fn custom_data(stack: &ItemStack) -> Compound {
    match component(stack, "minecraft:custom_data") {
        Some(Tag::Compound(tag)) => tag,
        _ => Compound::new(),
    }
}

/// Component `id` of the stack's patch, as it is saved.
pub fn component(stack: &ItemStack, id: &str) -> Option<Tag> {
    let patch = stack.components()?.as_nbt();
    patch.get(&id.into()).cloned()
}

/// A copy of the stack (one item) with its custom data replaced by `tag`; the stack's own
/// `minecraft:max_stack_size` override is `max_stack` when given, removed otherwise.
pub fn stack_with_data(
    host: &dyn Host,
    stack: &ItemStack,
    tag: Compound,
    max_stack: Option<u32>,
) -> Option<ItemStack> {
    stack_with_optional_data(host, stack, Some(tag), max_stack)
}

/// [`stack_with_data`] with `None` taking the custom data away, as BCCE's
/// `setCustomData(stack, null)` does when nothing is left to keep.
pub fn stack_with_optional_data(
    host: &dyn Host,
    stack: &ItemStack,
    tag: Option<Compound>,
    max_stack: Option<u32>,
) -> Option<ItemStack> {
    let custom = ComponentId::new("minecraft:custom_data")?;
    let mut resource = ItemResource::of(stack);
    // A write that would say what the stack already says is skipped: an empty compound, or a
    // removal marker for a limit the stack never overrode, would only make two alike stacks stop
    // stacking.
    match tag {
        Some(tag) if !tag.is_empty() => {
            resource = resource.with_component(host, &custom, Tag::Compound(tag)).ok()?;
        }
        _ if component(stack, "minecraft:custom_data").is_some() => {
            resource = resource.without_component(host, &custom);
        }
        _ => {}
    }
    let max = ComponentId::new("minecraft:max_stack_size")?;
    let current = component(stack, "minecraft:max_stack_size");
    match max_stack {
        Some(limit) if current != Some(Tag::Int(limit as i32)) => {
            resource = resource.with_component(host, &max, Tag::Int(limit as i32)).ok()?;
        }
        None if current.is_some() => resource = resource.without_component(host, &max),
        _ => {}
    }
    resource.to_stack(1)
}

/// A byte of a compound (`getByte`).
pub fn byte(tag: &Compound, key: &str) -> i8 {
    match tag.get(&key.into()) {
        Some(Tag::Byte(value)) => *value,
        _ => 0,
    }
}

/// An int of a compound (`getInt`).
pub fn int(tag: &Compound, key: &str) -> i32 {
    match tag.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

/// A compound of a compound (`getCompound`).
pub fn compound(tag: &Compound, key: &str) -> Option<Compound> {
    match tag.get(&key.into()) {
        Some(Tag::Compound(inner)) => Some(inner.clone()),
        _ => None,
    }
}
