//! The builders' items: blank/used blueprints and templates, and the single-block schematic.

use std::sync::OnceLock;

use mod_api::*;

use crate::core::data;
use crate::util::Pos;

use super::architect;
use super::nbt_convert;
use super::rules;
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
        if player.is_secondary_use_active(&*host) != Some(true) {
            return Some(InteractionResult::Pass);
        }
        let slot = crate::core::hand_slot(&*host, &player, event.hand)?;
        let clean = ItemStack::of(SINGLE_KEY.get().copied()?);
        let _ = player.set_inventory_slot(host, slot, Some(clean));
        Some(InteractionResult::Success)
    }

    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Pass) };
        let player = host.player(event.player)?;
        let level = player.level(&*host)?;
        let slot = crate::core::hand_slot(&*host, &player, event.hand)?;
        if player.is_secondary_use_active(&*host) == Some(true) {
            let clean = ItemStack::of(SINGLE_KEY.get().copied()?);
            let _ = player.set_inventory_slot(host, slot, Some(clean));
            return Some(InteractionResult::Success);
        }
        if schematic_blob(event.stack).is_none() {
            let block = architect::scan_block(host, level, event.pos)?;
            if block.is_air() {
                return Some(InteractionResult::Fail);
            }
            Some(record(host, &player, slot, event.stack, &block))
        } else {
            let block = schematic_blob(event.stack).and_then(|bytes| snap::decode_block(&bytes))?;
            let state = level.block_state(&*host, event.pos)?;
            let replaceable = host.block_states().replaceable(state).unwrap_or(false);
            let at: Pos = if replaceable {
                event.pos
            } else {
                [
                    event.pos[0] + event.face[0],
                    event.pos[1] + event.face[1],
                    event.pos[2] + event.face[2],
                ]
            };
            if level.block_state(&*host, at).is_some_and(|state| !host.block_states().replaceable(state).unwrap_or(false)) {
                return Some(InteractionResult::Fail);
            }
            // The block itself is mandatory; the deferred contents are not (BCCE fills as much
            // as the player has).
            let required = {
                let tag = block.tile_nbt.as_deref().and_then(nbt_convert::decode);
                let matching = rules::matching(&block.state, tag.as_ref());
                let resolver = rules::Resolver { host: &*host };
                schematic::block_required_items(&matching, &block, tag.as_ref(), &resolver)
            };
            if !player.is_creative(&*host).unwrap_or(false) && !pay(host, &player, &required) {
                return Some(InteractionResult::Fail);
            }
            let Some(_) = architect::place_one(host, level, at, &block) else {
                return Some(InteractionResult::Fail);
            };
            Some(InteractionResult::Success)
        }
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

/// Takes the required items from the player's inventory; false (and nothing taken) if any is
/// short.
fn pay(host: &mut dyn ServerHost, player: &PlayerRef, required: &[super::snapshot::rules::Stack]) -> bool {
    let Some(slots) = player.inventory_slots(&*host) else { return false };
    let mut counts: Vec<(String, i32)> = Vec::new();
    for stack in &slots {
        let id = stack.1.item().id(&*host).to_owned();
        match counts.iter_mut().find(|(known, _)| *known == id) {
            Some((_, count)) => *count += stack.1.count() as i32,
            None => counts.push((id, stack.1.count() as i32)),
        }
    }
    for wanted in required {
        if counts.iter().find(|(id, _)| *id == wanted.item).map_or(0, |(_, count)| *count) < wanted.count {
            return false;
        }
    }
    let mut taken: Vec<(String, i32)> = required.iter().map(|stack| (stack.item.clone(), stack.count)).collect();
    for (slot, stack) in slots {
        let id = stack.item().id(&*host).to_owned();
        let Some(entry) = taken.iter_mut().find(|(known, left)| *known == id && *left > 0) else { continue };
        let remove = entry.1.min(stack.count() as i32).max(0);
        if remove == 0 {
            continue;
        }
        let rest = stack.shrink(remove as u32);
        let _ = player.set_inventory_slot(host, slot, rest);
        entry.1 -= remove;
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
