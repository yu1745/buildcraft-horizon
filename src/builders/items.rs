//! The builders' items: blank/used blueprints and templates, and the single-block schematic.

use std::sync::OnceLock;

use mod_api::*;

use crate::core::data;
use crate::util::Pos;

use super::architect;
use super::nbt_convert;
use super::rules;
use super::snapshot::rules::Lookup as _;
use super::snapshot::schematic;
use super::snapshot::snap::{self, Header, Key};

pub use super::snapshot::snap::Kind;

pub const BLUEPRINT: &str = "buildcraftbuilders:blueprint";
pub const TEMPLATE: &str = "buildcraftbuilders:template";
pub const SCHEMATIC_SINGLE: &str = "buildcraftbuilders:schematic_single";
pub const USED_PROPERTY: &str = "buildcraftbuilders:used";

static BLUEPRINT_KEY: OnceLock<ItemKey> = OnceLock::new();
static TEMPLATE_KEY: OnceLock<ItemKey> = OnceLock::new();
static SINGLE_KEY: OnceLock<ItemKey> = OnceLock::new();

pub fn kind_of(_host: &dyn Host, stack: &ItemStack) -> Option<Kind> {
    let item = stack.item();
    if Some(item) == BLUEPRINT_KEY.get().copied() {
        Some(Kind::Blueprint)
    } else if Some(item) == TEMPLATE_KEY.get().copied() {
        Some(Kind::Template)
    } else {
        None
    }
}

/// Whether `stack` is a blueprint or template item (BCCE's `ItemSnapshot`), blank or used.
pub fn is_snapshot_item(stack: &ItemStack) -> bool {
    Some(stack.item()) == BLUEPRINT_KEY.get().copied() || Some(stack.item()) == TEMPLATE_KEY.get().copied()
}

/// A blueprint/template with a recorded key: only these fill a library's download slot.
pub fn is_used_snapshot(stack: &ItemStack) -> bool {
    is_snapshot_item(stack) && is_used(stack)
}

/// A blank blueprint/template: only these fill a library's upload slot.
pub fn is_blank_snapshot(stack: &ItemStack) -> bool {
    is_snapshot_item(stack) && !is_used(stack)
}

fn item_key(host: &dyn Host, kind: Kind) -> Option<ItemKey> {
    let key = match kind {
        Kind::Blueprint => BLUEPRINT_KEY.get().copied(),
        Kind::Template => TEMPLATE_KEY.get().copied(),
    };
    key.or_else(|| {
        let id = match kind {
            Kind::Blueprint => BLUEPRINT,
            Kind::Template => TEMPLATE,
        };
        Identifier::parse(id).ok().and_then(|id| host.item_key(&id))
    })
}

fn header_compound(header: &Header, hash: &[u8; 32]) -> Compound {
    let mut key = Compound::new();
    key.insert("hash".into(), Tag::ByteArray(hash.to_vec()));
    let mut tag = Compound::new();
    tag.insert("key".into(), Tag::Compound(key));
    let words = [
        (header.owner & 0xffff_ffff) as i32,
        ((header.owner >> 32) & 0xffff_ffff) as i32,
        ((header.owner >> 64) & 0xffff_ffff) as i32,
        ((header.owner >> 96) & 0xffff_ffff) as i32,
    ];
    tag.insert("owner".into(), Tag::IntArray(words.to_vec()));
    tag.insert("ownerName".into(), Tag::String(header.owner_name.as_str().into()));
    tag.insert("created".into(), Tag::Long(header.created));
    tag.insert("name".into(), Tag::String(header.name.as_str().into()));
    tag.insert("allowCreative".into(), Tag::Byte(i8::from(header.allow_creative)));
    tag.insert("canRotate".into(), Tag::Byte(i8::from(header.can_rotate)));
    tag.insert("canExcavate".into(), Tag::Byte(i8::from(header.can_excavate)));
    tag
}

fn parse_header(tag: &Compound) -> Option<Header> {
    let owner = match tag.get(&"owner".into()) {
        Some(Tag::IntArray(words)) if words.len() == 4 => {
            (words[0] as u32 as u128)
                | ((words[1] as u32 as u128) << 32)
                | ((words[2] as u32 as u128) << 64)
                | ((words[3] as u32 as u128) << 96)
        }
        Some(Tag::ByteArray(bytes)) if bytes.len() == 16 => u128::from_le_bytes(bytes.as_slice().try_into().ok()?),
        _ => 0,
    };
    let text = |key: &str| match tag.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string().unwrap_or_default(),
        _ => String::new(),
    };
    let flag = |key: &str, default: bool| match tag.get(&key.into()) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => default,
    };
    let created = match tag.get(&"created".into()) {
        Some(Tag::Long(value)) => *value,
        _ => 0,
    };
    Some(Header {
        owner,
        owner_name: text("ownerName"),
        created,
        name: text("name"),
        allow_creative: flag("allowCreative", true),
        can_rotate: flag("canRotate", true),
        can_excavate: flag("canExcavate", true),
    })
}

/// The used stack for a snapshot: only the content key and its header travel in the item.
pub fn used_stack(host: &dyn Host, kind: Kind, key: &Key, header: &Header) -> Option<ItemStack> {
    let item = item_key(host, kind)?;
    let mut custom = Compound::new();
    custom.insert("header".into(), Tag::Compound(header_compound(header, &key.hash)));
    data::stack_with_data(host, &ItemStack::of(item), custom, Some(1))
}

pub fn clean_stack(host: &dyn Host, kind: Kind) -> Option<ItemStack> {
    Some(ItemStack::of(item_key(host, kind)?))
}

/// Whether a blueprint/template/schematic has content recorded (`used`).
pub fn is_used(stack: &ItemStack) -> bool {
    let custom = data::custom_data(stack);
    custom.get(&"header".into()).is_some() || custom.get(&"schematic".into()).is_some()
}

/// Whether `stack` is the single-block schematic item (blank or recorded).
pub fn is_schematic(stack: &ItemStack) -> bool {
    Some(stack.item()) == SINGLE_KEY.get().copied()
}

/// `Hooks::register_range_select_item_model_property`.
pub fn register_model_properties(event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>) {
    event.properties.push(USED_PROPERTY.into());
}

/// `Hooks::item_model_range_property`.
pub fn model_property(event: &mut ItemModelRangePropertyEvent<'_>) {
    if event.property == USED_PROPERTY {
        event.value = if is_used(event.stack) { 1.0 } else { 0.0 };
    }
}

/// The kind and key of a used stack.
pub fn key_of(host: &dyn Host, stack: &ItemStack) -> Option<(Kind, Key)> {
    let kind = kind_of(host, stack)?;
    key_of_without_host(stack, kind)
}

fn key_of_without_host(stack: &ItemStack, kind: Kind) -> Option<(Kind, Key)> {
    let custom = data::custom_data(stack);
    let header = data::compound(&custom, "header")?;
    let hash = match header.get(&"key".into()).and_then(|tag| match tag {
        Tag::Compound(key) => key.get(&"hash".into()),
        _ => None,
    }) {
        Some(Tag::ByteArray(bytes)) if bytes.len() == 32 => {
            let mut hash = [0u8; 32];
            hash.copy_from_slice(bytes);
            hash
        }
        _ => return None,
    };
    Some((kind, Key { hash, header: parse_header(&header) }))
}

fn with_custom(stack: &ItemStack, mut custom: Compound, max_stack: Option<u32>, host: &dyn Host) -> Option<ItemStack> {
    let _ = &mut custom;
    data::stack_with_data(host, stack, custom, max_stack)
}

fn schematic_blob(stack: &ItemStack) -> Option<Vec<u8>> {
    let custom = data::custom_data(stack);
    match custom.get(&"schematic".into()) {
        Some(Tag::ByteArray(bytes)) => Some(bytes.clone()),
        _ => None,
    }
}

fn set_schematic(host: &dyn Host, stack: &ItemStack, block: &schematic::SchematicBlock) -> Option<ItemStack> {
    let mut custom = data::custom_data(stack);
    custom.insert("schematic".into(), Tag::ByteArray(snap::encode_block(block)));
    with_custom(stack, custom, Some(1), host)
}

pub struct SnapshotItem;

#[mod_api::horizon_part]
impl ItemPart for SnapshotItem {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        let kind = if Some(event.stack.item()) == BLUEPRINT_KEY.get().copied() {
            Some(Kind::Blueprint)
        } else if Some(event.stack.item()) == TEMPLATE_KEY.get().copied() {
            Some(Kind::Template)
        } else {
            None
        };
        let Some(kind) = kind else { return };
        let used = key_of_without_host(event.stack, kind);
        match used {
            Some((_, key)) => {
                let header = key.header.clone().unwrap_or_default();
                if header.name.is_empty() || header.name == "<unnamed>" {
                    event.lines.push((Text::translate("item.blueprint.unnamed", vec![]), u32::MAX));
                } else {
                    event.lines.push((Text::literal(header.name.clone()), u32::MAX));
                }
                if !header.owner_name.is_empty() {
                    event.lines.push((
                        Text::translate("item.blueprint.author", vec![Text::literal(header.owner_name.clone())]),
                        u32::MAX,
                    ));
                }
                event.lines.push((
                    Text::translate("item.buildcraftbuilders.snapshot.hash", vec![Text::literal(key.hex())]),
                    u32::MAX,
                ));
                event.lines.push((
                    Text::translate(
                        match kind {
                            Kind::Blueprint => "item.buildcraftbuilders.blueprint.used_hint",
                            Kind::Template => "item.buildcraftbuilders.template.used_hint",
                        },
                        vec![],
                    ),
                    u32::MAX,
                ));
            }
            None => {
                event.lines.push((Text::translate("item.blueprint.blank", vec![]), u32::MAX));
                event.lines.push((
                    Text::translate("item.buildcraftbuilders.snapshot.clean_hint", vec![]),
                    u32::MAX,
                ));
            }
        }
    }
}

/// The single-block schematic item.
pub struct SchematicSingle;

#[mod_api::horizon_part]
impl ItemPart for SchematicSingle {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        if let Some(bytes) = schematic_blob(event.stack) {
            match snap::decode_block(&bytes) {
                Some(block) => {
                    event.lines.push((Text::translate("item.buildcraftbuilders.schematic_single.used", vec![]), u32::MAX));
                    event.lines.push((Text::literal(block.state), u32::MAX));
                }
                None => event.lines.push((
                    Text::translate("item.buildcraftbuilders.schematic_single.invalid", vec![]),
                    u32::MAX,
                )),
            }
            event.lines.push((
                Text::translate("item.buildcraftbuilders.schematic_single.clear_hint", vec![]),
                u32::MAX,
            ));
        } else {
            event.lines.push((
                Text::translate("item.buildcraftbuilders.schematic_single.blank", vec![]),
                u32::MAX,
            ));
            event.lines.push((
                Text::translate("item.buildcraftbuilders.schematic_single.blank_hint", vec![]),
                u32::MAX,
            ));
        }
    }

    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Pass) };
        let player = host.player(event.player)?;
        let slot = crate::core::hand_slot(&*host, &player, event.hand)?;
        if player.is_secondary_use_active(&*host) != Some(true) && schematic_blob(event.stack).is_none() {
            // Horizon's block hit skips fluids (they have no outline), so the item finds the
            // first fluid along the player's look itself; this is the only way to record one.
            if let Some(block) = fluid_ahead(host, &player) {
                return Some(record(host, &player, slot, event.stack, &block));
            }
        }
        if player.is_secondary_use_active(&*host) != Some(true) {
            return Some(InteractionResult::Pass);
        }
        let clean = ItemStack::of(SINGLE_KEY.get().copied()?);
        let _ = player.set_inventory_slot(host, slot, Some(clean));
        Some(InteractionResult::Success)
    }

    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Pass) };
        single_use_on(host, event.player, event.stack, event.hand, event.pos, event.face)
    }

    /// BCCE's `onItemUseFirst`: the item gets the click before the block (a chest's menu would
    /// otherwise swallow it).
    fn on_item_use_first(&self, host: &mut dyn ServerHost, event: &mut OnItemUseFirstEvent<'_>) -> Option<InteractionResult> {
        single_use_on(host, event.click.player, event.stack, event.click.hand, event.click.pos, event.click.hit.face)
    }
}

fn single_use_on(
    host: &mut dyn ServerHost,
    player: u128,
    stack: &ItemStack,
    hand: Hand,
    pos: Pos,
    face: [i32; 3],
) -> Option<InteractionResult> {
    let player = host.player(player)?;
    let level = player.level(&*host)?;
    let slot = crate::core::hand_slot(&*host, &player, hand)?;
    if player.is_secondary_use_active(&*host) == Some(true) {
        let clean = ItemStack::of(SINGLE_KEY.get().copied()?);
        let _ = player.set_inventory_slot(host, slot, Some(clean));
        return Some(InteractionResult::Success);
    }
    if schematic_blob(stack).is_none() {
        if let Some(block) = fluid_ahead(host, &player) {
            return Some(record(host, &player, slot, stack, &block));
        }
        let block = architect::scan_block(host, level, pos)?;
        if block.is_air() {
            return Some(InteractionResult::Fail);
        }
        Some(record(host, &player, slot, stack, &block))
    } else {
        let block = schematic_blob(stack).and_then(|bytes| snap::decode_block(&bytes))?;
        let tag = block.tile_nbt.as_deref().and_then(nbt_convert::decode);
        let matching = rules::matching(&block.state, tag.as_ref());
        let resolver = rules::Resolver { host: &*host };
        let item_for_block = resolver.item_for_block(&block.place_block, &block.state);
        if block.kind == schematic::BlockKind::Default
            && let Err(reason) = schematic::validate_default(&block, &matching, item_for_block)
        {
            tell(host, &player, "item.buildcraftbuilders.schematic_single.invalid_with_reason", &reason);
            return Some(InteractionResult::Fail);
        }
        let state = level.block_state(&*host, pos)?;
        let replaceable = host.block_states().replaceable(state).unwrap_or(false);
        let at: Pos = if replaceable {
            pos
        } else {
            [pos[0] + face[0], pos[1] + face[1], pos[2] + face[2]]
        };
        if level.block_state(&*host, at).is_some_and(|state| !host.block_states().replaceable(state).unwrap_or(false)) {
            return Some(InteractionResult::Fail);
        }
        // Already the same block: BCCE neither places nor charges.
        if is_built(host, level, at, &block) {
            return Some(InteractionResult::Fail);
        }
        // BCCE refuses every fluid: the bucket is not something this item restores.
        let fluids = schematic::block_required_fluids(&matching, &block, tag.as_ref(), &resolver);
        if !fluids.is_empty() {
            tell(host, &player, "item.buildcraftbuilders.schematic_single.requires_fluids", "");
            return Some(InteractionResult::Fail);
        }
        // The block itself is mandatory; the deferred contents are not (BCCE fills as much
        // as the player has).
        let required = schematic::placement_items(&matching, &block, tag.as_ref(), &resolver);
        let required = merge(required);
        let creative = player.is_creative(&*host).unwrap_or(false);
        if !creative && !has_items(host, &player, &required) {
            tell(
                host,
                &player,
                "item.buildcraftbuilders.schematic_single.not_enough_items",
                &describe(&required),
            );
            return Some(InteractionResult::Fail);
        }
        let Some(_) = architect::place_one(host, level, at, &block) else {
            return Some(InteractionResult::Fail);
        };
        if !creative {
            pay(host, &player, &required);
        }
        fill_deferred(host, &player, level, at, &block);
        play_place(host, level, at);
        Some(InteractionResult::Success)
    }
}

/// The first fluid block along the player's look, up to five blocks, for the host hit that skips
/// fluids. A solid block ends the search: vanilla gives that click to `use_on` instead.
fn fluid_ahead(host: &mut dyn ServerHost, player: &PlayerRef) -> Option<schematic::SchematicBlock> {
    let level = player.level(&*host)?;
    let entity = player.entity();
    let eye = entity.eye_position(&*host)?;
    let [yaw, pitch] = entity.rotation(&*host)?;
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let direction = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    for step in 1..=50 {
        let distance = f64::from(step) * 0.1;
        let at = std::array::from_fn(|axis| (eye[axis] + direction[axis] * distance).floor() as i32);
        let Some(state) = level.block_state(&*host, at) else { continue };
        let Some(name) = host.block_state_string(state) else { continue };
        if architect::is_air_name(&name) {
            continue;
        }
        let (id, _) = super::snapshot::rules::split_state(&name);
        if architect::is_fluid_block(&*host, &id) {
            return architect::scan_block(host, level, at).filter(|block| !block.is_air());
        }
        return None;
    }
    None
}

fn tell(host: &mut dyn ServerHost, player: &PlayerRef, key: &str, detail: &str) {
    let line = Text::translate(key, vec![Text::literal(detail)]);
    let _ = player.tell(host, line);
}

fn describe(stacks: &[super::snapshot::rules::Stack]) -> String {
    stacks
        .iter()
        .map(|stack| format!("{} x{}", stack.item, stack.count))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Merge equal items before counting, as `StackUtil.mergeSameItems` does.
fn merge(stacks: Vec<super::snapshot::rules::Stack>) -> Vec<super::snapshot::rules::Stack> {
    let mut out = Vec::new();
    for stack in stacks {
        super::snapshot::rules::merge_stack_public(&mut out, stack);
    }
    out
}

/// A player stack's component signature: the same bytes the rules put in `Stack.data`.
fn stack_data(host: &dyn Host, stack: &ItemStack) -> Option<Vec<u8>> {
    let Tag::Compound(mut tag) = crate::inventory::nbt::stack_tag(host, stack) else { return None };
    tag.remove(&"Slot".into());
    if tag.contains_key(&"count".into()) {
        tag.insert("count".into(), Tag::Int(1));
    }
    if tag.contains_key(&"Count".into()) {
        tag.insert("Count".into(), Tag::Int(1));
    }
    Tag::Compound(tag).to_network_bytes().ok()
}

fn same_stack(host: &dyn Host, have: &ItemStack, wanted: &super::snapshot::rules::Stack) -> bool {
    if have.item().id(host) != wanted.item.as_str() {
        return false;
    }
    match &wanted.data {
        Some(data) => stack_data(host, have).as_deref() == Some(data.as_slice()),
        None => true,
    }
}

fn has_items(host: &dyn ServerHost, player: &PlayerRef, required: &[super::snapshot::rules::Stack]) -> bool {
    let Some(slots) = player.inventory_slots(&*host) else { return false };
    required.iter().all(|wanted| {
        slots.iter().filter(|(_, stack)| same_stack(&*host, stack, wanted)).map(|(_, stack)| stack.count() as i32).sum::<i32>()
            >= wanted.count
    })
}

fn is_built(host: &dyn ServerHost, level: LevelRef, at: Pos, block: &schematic::SchematicBlock) -> bool {
    let Some(state) = level.block_state(&*host, at) else { return false };
    let Some(name) = host.block_state_string(state) else { return false };
    let (want_id, mut want) = super::snapshot::rules::split_state(&block.state);
    let (got_id, mut got) = super::snapshot::rules::split_state(&name);
    if want_id != got_id {
        return false;
    }
    for ignored in &block.ignored_properties {
        want.remove(ignored);
        got.remove(ignored);
    }
    // A double chest temporarily reads single while its partner is built.
    if got_id.ends_with("chest") {
        want.remove("type");
        got.remove("type");
    }
    want == got
}

fn play_place(host: &mut dyn ServerHost, level: LevelRef, at: Pos) {
    let Some(state) = level.block_state(&*host, at) else { return };
    let Some(sound) = host.block_states().sound(state) else { return };
    let at = [f64::from(at[0]) + 0.5, f64::from(at[1]) + 0.5, f64::from(at[2]) + 0.5];
    level.play_sound(host, sound.place.as_ref(), at, SoundSource::Blocks, (sound.volume + 1.0) / 2.0, sound.pitch * 0.8);
}

/// `fillDeferredInventory`: after placement, put back as much of the container's contents as the
/// player still carries, into the exact slots they were scanned from.
fn fill_deferred(host: &mut dyn ServerHost, player: &PlayerRef, level: LevelRef, at: Pos, block: &schematic::SchematicBlock) {
    if block.deferred.is_empty() {
        return;
    }
    let Some(entity) = host.block_entity(level, at) else { return };
    let mut data = entity.data(&*host).unwrap_or_default();
    let mut items = match data.get(&"Items".into()) {
        Some(Tag::List(list)) => list.clone(),
        _ => Vec::new(),
    };
    let nbt_container = !items.is_empty() || data.contains_key(&"Items".into()) || block.deferred.iter().any(|entry| entry.slot >= 0);
    let mut pending: Vec<(u32, Tag)> = Vec::new();
    for entry in &block.deferred {
        if entry.slot < 0 {
            continue;
        }
        let Some(tag) = nbt_convert::decode(&entry.nbt) else { continue };
        let Some(wanted) = nbt_convert::nbt_to_compound(&tag)
            .and_then(|compound| crate::inventory::nbt::read_stack(&*host, Some(&Tag::Compound(compound))))
        else {
            continue;
        };
        let mut needed = wanted.count();
        if needed == 0 {
            continue;
        }
        let slot = entry.slot as u32;
        let existing = items.iter().find_map(|tag| match tag {
            Tag::Compound(tag)
                if matches!(tag.get(&"Slot".into()), Some(Tag::Byte(slot_byte)) if *slot_byte as u32 == slot) =>
            {
                crate::inventory::nbt::read_stack(&*host, Some(&Tag::Compound(tag.clone())))
            }
            _ => None,
        });
        if let Some(existing) = &existing
            && !(existing.item() == wanted.item() && stack_data(&*host, existing) == stack_data(&*host, &wanted))
        {
            continue;
        }
        let Some(slots) = player.inventory_slots(&*host) else { continue };
        for (index, stack) in slots {
            if needed == 0 {
                break;
            }
            if !(stack.item() == wanted.item() && stack_data(&*host, &stack) == stack_data(&*host, &wanted)) {
                continue;
            }
            let take = needed.min(stack.count());
            if take == 0 {
                continue;
            }
            let rest = stack.shrink(take);
            let _ = player.set_inventory_slot(host, index, rest);
            needed -= take;
        }
        let taken = wanted.count() - needed;
        if taken == 0 {
            continue;
        }
        let existing_count = existing.as_ref().map_or(0, |stack| stack.count());
        let mut placed = wanted.clone();
        let _ = placed.set_count(existing_count + taken);
        if nbt_container {
            pending.push((slot, crate::inventory::nbt::stack_tag(&*host, &placed)));
        } else {
            let _ = host.transaction(|host, tx| -> Result<(), ()> {
                entity.set_item_slot(host, tx, slot, Some(placed.clone())).map(|_| ()).map_err(|_| ())
            });
        }
    }
    if nbt_container && !pending.is_empty() {
        for (slot, tag) in pending {
            let Tag::Compound(mut tag) = tag else { continue };
            tag.insert("Slot".into(), Tag::Byte(slot as i8));
            items.retain(|known| !matches!(known,
                Tag::Compound(known) if matches!(known.get(&"Slot".into()), Some(Tag::Byte(slot_byte)) if *slot_byte as u32 == slot)
            ));
            items.push(Tag::Compound(tag));
        }
        data.insert("Items".into(), Tag::List(items));
        let _ = entity.replace_data(host, data);
    }
}

fn record(
    host: &mut dyn ServerHost,
    player: &PlayerRef,
    slot: u32,
    held: &ItemStack,
    block: &schematic::SchematicBlock,
) -> InteractionResult {
    let Some(recorded) = set_schematic(&*host, held, block) else { return InteractionResult::Fail };
    if held.count() > 1 {
        if let Some(rest) = held.clone().shrink(1) {
            let _ = player.set_inventory_slot(host, slot, Some(rest));
        }
        let _ = player.give_stack(host, recorded);
    } else {
        let _ = player.set_inventory_slot(host, slot, Some(recorded));
    }
    InteractionResult::Success
}

/// Takes the required items from the player's inventory, merged and by components; false (and
/// nothing taken) if any is short.
fn pay(host: &mut dyn ServerHost, player: &PlayerRef, required: &[super::snapshot::rules::Stack]) -> bool {
    if !has_items(host, player, required) {
        return false;
    }
    let Some(slots) = player.inventory_slots(&*host) else { return false };
    let mut left: Vec<super::snapshot::rules::Stack> = required.to_vec();
    for (slot, stack) in slots {
        let Some(entry) = left.iter_mut().find(|wanted| wanted.count > 0 && same_stack(&*host, &stack, wanted)) else {
            continue;
        };
        let remove = entry.count.min(stack.count() as i32).max(0) as u32;
        if remove == 0 {
            continue;
        }
        let rest = stack.shrink(remove);
        let _ = player.set_inventory_slot(host, slot, rest);
        entry.count -= remove as i32;
    }
    true
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let blueprint = r.item_key(BLUEPRINT);
    let template = r.item_key(TEMPLATE);
    let single = r.item_key(SCHEMATIC_SINGLE);
    let _ = BLUEPRINT_KEY.set(blueprint);
    let _ = TEMPLATE_KEY.set(template);
    let _ = SINGLE_KEY.set(single);
    r.item_part(blueprint, SnapshotItem);
    r.item_part(template, SnapshotItem);
    r.item_part(single, SchematicSingle);
    Ok(())
}
