//! Placing a schematic cell, with the parts WP20's initial `place_one` lacked: support checks,
//! two-cell structures, safe block-entity write-back, a transactional rollback and deferred
//! container contents. The builder and the single-block schematic item both use this module.

use std::collections::BTreeMap;

use mod_api::*;

use crate::util::Pos;

use super::nbt_convert;
use super::snapshot::nbt::Nbt;
use super::snapshot::rules;
use super::snapshot::schematic::{self, BlockKind, SchematicBlock};

pub fn can_excavate(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let Some(state) = level.block_state(host, pos) else { return false };
    let Some(name) = host.block_state_string(state) else { return false };
    let (id, _) = rules::split_state(&name);
    !is_air_name(&name) && !schematic::is_privileged(&id)
        && !matches!(id.as_str(), "minecraft:water" | "minecraft:lava")
        && host.fluid_key(&id).is_none()
}

pub fn excavate(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Vec<ItemStack>> {
    if !level.is_loaded(&*host, pos) || !can_excavate(&*host, level, pos) {
        return None;
    }
    let pickaxe = ItemStack::of(host.item_key(&Identifier::parse("minecraft:diamond_pickaxe").ok()?)?);
    level.destroy_block(host, pos, true, Some(&pickaxe), true).ok().flatten()
}

/// What a cell looked like before a placement, kept only while a transaction may still roll back.
pub struct Before {
    pub pos: Pos,
    pub state: Option<BlockState>,
    pub nbt: Option<Compound>,
}

fn capture(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Before {
    let state = level.block_state(host, pos);
    let nbt = host.block_entity(level, pos).and_then(|entity| entity.data(host));
    Before { pos, state, nbt }
}

fn restore(host: &mut dyn ServerHost, level: LevelRef, before: &Before) {
    if let Some(state) = before.state {
        let flags = BlockUpdateFlags::NEIGHBORS
            | BlockUpdateFlags::CLIENTS
            | BlockUpdateFlags::KNOWN_SHAPE
            | BlockUpdateFlags::SUPPRESS_DROPS;
        let _ = level.set_block(host, before.pos, state, flags);
        if let Some(data) = &before.nbt
            && let Some(entity) = host.block_entity(level, before.pos)
        {
            let _ = entity.replace_data(host, data.clone());
        }
    } else if let Some(air) = host.block_key("minecraft:air").and_then(|key| host.block_state_default(key))
    {
        let flags = BlockUpdateFlags::NEIGHBORS
            | BlockUpdateFlags::CLIENTS
            | BlockUpdateFlags::KNOWN_SHAPE
            | BlockUpdateFlags::SUPPRESS_DROPS;
        let _ = level.set_block(host, before.pos, air, flags);
    }
}

/// Resolve a `/setblock` state string. `None` when the block or any property is unknown here.
pub fn resolve_state(host: &dyn Host, state: &str) -> Option<BlockState> {
    let (id, properties) = rules::split_state(state);
    let key = host.block_key(&id)?;
    let constraints: Vec<StateConstraint> = properties
        .into_iter()
        .map(|(name, value)| StateConstraint::new(name, value))
        .collect();
    host.block_states().of(key, &constraints).ok().map(Into::into)
}

fn state_string(host: &dyn Host, state: BlockState) -> Option<String> {
    host.block_state_string(state)
}

fn is_air_name(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

fn block_is_empty(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level
        .block_state(host, pos)
        .and_then(|state| state_string(host, state))
        .is_some_and(|name| is_air_name(&name))
}

fn modified_state(state: &str, change: &str, value: &str) -> String {
    let (id, mut properties) = rules::split_state(state);
    properties.insert(change.to_owned(), value.to_owned());
    let mut out = id;
    if !properties.is_empty() {
        out.push('[');
        for (index, (key, val)) in properties.into_iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&key);
            out.push('=');
            out.push_str(&val);
        }
        out.push(']');
    }
    out
}

fn second_half_state(state: &str) -> Option<String> {
    let (id, properties) = rules::split_state(state);
    if id.ends_with("_bed") && properties.get("part").is_some_and(|part| part == "foot") {
        return Some(modified_state(state, "part", "head"));
    }
    if schematic::second_half(state) == Some([0, 1, 0]) {
        return Some(modified_state(state, "half", "upper"));
    }
    None
}

fn facing_offset(facing: &str) -> [i32; 3] {
    match facing {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        "down" => [0, -1, 0],
        "up" => [0, 1, 0],
        _ => [0, -1, 0],
    }
}

fn opposite_facing(facing: &str) -> &'static str {
    match facing {
        "north" => "south",
        "south" => "north",
        "west" => "east",
        "east" => "west",
        "up" => "down",
        "down" => "up",
        _ => "down",
    }
}

fn needs_ground(id: &str) -> bool {
    id.ends_with("_sapling")
        || id.ends_with("_tulip")
        || id.ends_with("_crop")
        || id.ends_with("_stem")
        || id.ends_with("_bush")
        || id.ends_with("_vines")
        || id == "minecraft:short_grass"
        || id == "minecraft:grass"
        || id == "minecraft:fern"
        || id == "minecraft:large_fern"
        || id == "minecraft:dead_bush"
        || id == "minecraft:sugar_cane"
        || id == "minecraft:cactus"
        || id == "minecraft:rail"
        || id.ends_with("_rail")
        || id == "minecraft:redstone_wire"
        || id == "minecraft:repeater"
        || id == "minecraft:comparator"
        || id == "minecraft:torch"
        || id == "minecraft:redstone_torch"
        || id == "minecraft:soul_torch"
        || id.ends_with("_sign")
        || id == "minecraft:standing_sign"
        || id.ends_with("_pressure_plate")
}

fn needs_wall(id: &str) -> bool {
    id.ends_with("_wall_sign")
        || id == "minecraft:wall_sign"
        || id.ends_with("_wall_torch")
        || id == "minecraft:wall_torch"
        || id.ends_with("_wall_banner")
        || id.ends_with("_button")
        || id == "minecraft:lever"
        || id.ends_with("_wall")
}

/// A conservative `BlockState.canSurvive` for the blocks that need one. Horizon's mod API has no
/// `canSurvive` query (only the worldgen survival hooks), so the builder checks the common
/// support shapes here and then verifies the state after placing it; a block the host drops is
/// rolled back.
pub fn can_survive(host: &dyn Host, level: LevelRef, pos: Pos, state: &str) -> bool {
    let (id, properties) = rules::split_state(state);
    if is_air_name(&id) || id == "minecraft:water" || id == "minecraft:lava" {
        return true;
    }
    if needs_wall(&id) {
        let facing = properties.get("facing").map(String::as_str).unwrap_or("north");
        if matches!(facing, "north" | "south" | "east" | "west") {
            let step = facing_offset(opposite_facing(facing));
            let support = [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]];
            if block_is_empty(host, level, support) {
                return false;
            }
        }
    }
    if (needs_ground(&id) && !needs_wall(&id))
        || schematic::second_half(state) == Some([0, 1, 0])
    {
        let below = [pos[0], pos[1] - 1, pos[2]];
        if block_is_empty(host, level, below) {
            return false;
        }
    }
    if id.ends_with("_bed") {
        let below = [pos[0], pos[1] - 1, pos[2]];
        if block_is_empty(host, level, below) {
            return false;
        }
        if let Some(step) = schematic::second_half(state) {
            let other_below = [pos[0] + step[0], pos[1] - 1, pos[2] + step[2]];
            if block_is_empty(host, level, other_below) {
                return false;
            }
        }
    }
    true
}

/// Whether a schematic cell may occupy `pos`: empty for blueprint blocks, empty/replaceable for
/// templates, and its support present.
pub fn can_build(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    block: &SchematicBlock,
    template: bool,
) -> bool {
    let Some(world) = level.block_state(&*host, pos) else {
        return false;
    };
    let world_name = host.block_state_string(world).unwrap_or_default();
    let mut empty = is_air_name(&world_name);
    if !empty && block.kind == BlockKind::Fluid {
        // `SchematicBlockFluid.canBuild`: a flowing block of the same fluid is replaced; a
        // source already there still counts as not empty for a flowing blueprint cell.
        let (world_id, properties) = rules::split_state(&world_name);
        if world_id == block.block_id() && properties.get("level").is_some_and(|level| level != "0")
            && !block.is_flowing
        {
            empty = true;
        } else if world_id == block.block_id() && block.is_flowing {
            empty = true;
        }
    }
    if !empty {
        if template {
            if !host.block_states().replaceable(world).unwrap_or(false) {
                return false;
            }
        } else {
            // A replaceable block such as grass is excavated first for a blueprint
            // (`SchematicBlockDefault.canBuild` requires `isEmptyBlock`).
            return false;
        }
    }
    if block.kind == BlockKind::Default {
        if let Some(step) = schematic::second_half(&block.state) {
            let other = [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]];
            if !block_is_empty(&*host, level, other) {
                let want = second_half_state(&block.state).and_then(|state| resolve_state(&*host, &state));
                let want_string = want.and_then(|state| host.block_state_string(state));
                let got = level
                    .block_state(&*host, other)
                    .and_then(|state| host.block_state_string(state));
                if got != want_string {
                    return false;
                }
            }
        }
        if !can_survive(&*host, level, pos, &block.state) {
            return false;
        }
    }
    true
}

fn strip_state_ignored(mut properties: BTreeMap<String, String>, ignored: &[String]) {
    for name in ignored {
        properties.remove(name);
    }
}

/// BCCE `SchematicBlockDefault.isBuilt`: the expected state, ignoring the rule's ignored
/// properties and a double chest's temporary `type`, and stable user-authored block-entity data.
pub fn is_built(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, block: &SchematicBlock) -> bool {
    if block.kind == BlockKind::Air {
        return level
            .block_state(&*host, pos)
            .and_then(|state| host.block_state_string(state))
            .is_some_and(|name| is_air_name(&name));
    }
    if block.kind == BlockKind::Fluid {
        let Some(state) = level.block_state(&*host, pos) else { return false };
        let Some(name) = host.block_state_string(state) else { return false };
        if block.is_flowing {
            return name.starts_with(&format!("{}[", block.block_id()))
                || name == block.block_id();
        }
        return name == block.state;
    }
    let expected = block.state.clone();
    let Some(actual) = level.block_state(&*host, pos).and_then(|state| host.block_state_string(state)) else {
        return false;
    };
    let (want_id, mut want_props) = rules::split_state(&expected);
    let (got_id, mut got_props) = rules::split_state(&actual);
    if want_id != got_id {
        return false;
    }
    strip_state_ignored(want_props.clone(), &block.ignored_properties);
    strip_state_ignored(got_props.clone(), &block.ignored_properties);
    let _ = (&mut want_props, &mut got_props);
    let mut want_props = {
        let (_, map) = rules::split_state(&expected);
        strip_state_ignored(map.clone(), &block.ignored_properties);
        map
    };
    let mut got_props = {
        let (_, map) = rules::split_state(&actual);
        strip_state_ignored(map.clone(), &block.ignored_properties);
        map
    };
    if want_id.ends_with("chest") {
        want_props.remove("type");
        got_props.remove("type");
    }
    if want_props != got_props {
        return false;
    }
    if block.tile_nbt.is_some() {
        let Some(expected_nbt) = block_declared_nbt(block) else {
            return true;
        };
        let Some(actual_data) = host.block_entity(level, pos).and_then(|entity| entity.data(&*host)) else {
            return false;
        };
        let actual_nbt = nbt_convert::tag_to_nbt(&Tag::Compound(actual_data));
        for key in [
            "front_text",
            "back_text",
            "Text1",
            "Text2",
            "Text3",
            "Text4",
            "CustomName",
            "Patterns",
            "patterns",
            "author",
        ] {
            let had = expected_nbt.as_compound().and_then(|map| map.get(key));
            let got = actual_nbt.as_compound().and_then(|map| map.get(key));
            if had.is_some() && had != got {
                return false;
            }
        }
    }
    true
}

fn block_declared_nbt(block: &SchematicBlock) -> Option<Nbt> {
    let mut tag = nbt_convert::decode(block.tile_nbt.as_deref()?)?;
    schematic::strip_block_entity(&block.place_block, &mut tag);
    Some(tag)
}

fn write_block_entity(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    block: &SchematicBlock,
) -> bool {
    let Some(bytes) = &block.tile_nbt else { return true };
    let Some(mut tag) = nbt_convert::decode(bytes) else {
        return false;
    };
    if let Nbt::Compound(compound) = &mut tag {
        compound.insert("x".into(), Nbt::Int(pos[0]));
        compound.insert("y".into(), Nbt::Int(pos[1]));
        compound.insert("z".into(), Nbt::Int(pos[2]));
    }
    schematic::strip_block_entity(&block.place_block, &mut tag);
    let Some(entity) = host.block_entity(level, pos) else {
        return false;
    };
    let Some(data) = nbt_convert::nbt_to_compound(&tag) else {
        return false;
    };
    match entity.replace_data(host, data) {
        Ok(_) => true,
        Err(_) => false,
    }
}

fn place_raw(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    block: &SchematicBlock,
    silent: bool,
) -> bool {
    if block.kind == BlockKind::Air {
        return true;
    }
    let Some(state) = resolve_state(&*host, &block.state) else {
        return false;
    };
    let flags = if silent {
        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE | BlockUpdateFlags::SUPPRESS_DROPS
    } else {
        BlockUpdateFlags::NEIGHBORS
            | BlockUpdateFlags::CLIENTS
            | BlockUpdateFlags::SUPPRESS_DROPS
    };
    if level.set_block(&mut *host, pos, state, flags).ok() != Some(true) {
        return false;
    }
    let Some(actual) = level.block_state(&*host, pos) else { return false };
    let Some(actual_name) = host.block_state_string(actual) else { return false };
    if !is_air_name(&block.block_id()) && actual_name != block.state && block.kind == BlockKind::Fluid {
        return false;
    }
    if block.tile_nbt.is_some() && !write_block_entity(host, level, pos, block) {
        let _ = restore_air(host, level, pos);
        return false;
    }
    true
}

fn restore_air(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    let Some(air) = host
        .block_key("minecraft:air")
        .and_then(|key| host.block_state_default(key))
    else {
        return false;
    };
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::KNOWN_SHAPE
        | BlockUpdateFlags::SUPPRESS_DROPS;
    level.set_block(host, pos, air, flags).ok() == Some(true)
}

fn place_two_halves(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    block: &SchematicBlock,
) -> bool {
    let Some(step) = schematic::second_half(&block.state) else {
        return false;
    };
    let second_pos = [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]];
    if !level.is_loaded(&*host, second_pos) || !block_is_empty(&*host, level, pos) {
        return false;
    }
    let Some(second_state) = second_half_state(&block.state) else {
        return false;
    };
    let Some(second_block) = second_schematic(block, second_state) else {
        return false;
    };
    let prior = capture(host, level, second_pos);
    let need_second = prior
        .state
        .and_then(|state| host.block_state_string(state))
        .is_none_or(|name| name != second_block.state);
    if need_second
        && prior
            .state
            .and_then(|state| host.block_state_string(state))
            .is_some_and(|name| !is_air_name(&name))
    {
        return false;
    }
    if !place_raw(host, level, pos, block, true) {
        return false;
    }
    let mut complete = false;
    if can_survive(&*host, level, second_pos, &second_block.state)
        && (!need_second || place_raw(host, level, second_pos, &second_block, true))
        && is_built(host, level, pos, block)
        && is_built(host, level, second_pos, &second_block)
    {
        // Both halves exist: let the host settle neighbours/connections.
        let primary_state = resolve_state(&*host, &block.state);
        let second_state = resolve_state(&*host, &second_block.state);
        let _ = primary_state.map(|state| {
            let _ = level.set_block(
                &mut *host,
                pos,
                state,
                BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
            );
            let _ = level.set_block(
                &mut *host,
                second_pos,
                second_state.unwrap_or(state),
                BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
            );
        });
        complete = is_built(host, level, pos, block)
            && is_built(host, level, second_pos, &second_block);
    }
    if !complete {
        if need_second {
            restore(host, level, &prior);
        }
        let _ = restore_air(host, level, pos);
    }
    complete
}

fn second_schematic(block: &SchematicBlock, state: String) -> Option<SchematicBlock> {
    let mut out = block.clone();
    out.state = state;
    out.tile_nbt = None;
    out.deferred.clear();
    Some(out)
}

/// Place one schematic block, verify it remains as expected and roll back both halves on failure.
/// The caller checks materials and consumes them after this returns true.
pub fn place_transaction(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    block: &SchematicBlock,
) -> bool {
    if block.kind == BlockKind::Air {
        return true;
    }
    if block.kind == BlockKind::Fluid || block.kind == BlockKind::Default {
        // `canBuild` has already checked the destination; this repeats the survival rule in
        // case the world changed between queueing and commit.
        if !can_survive(&*host, level, pos, &block.state) {
            return false;
        }
    }
    if schematic::second_half(&block.state).is_some() {
        return place_two_halves(host, level, pos, block);
    }
    let before = capture(host, level, pos);
    let placed = place_raw(host, level, pos, block, false) && is_built(host, level, pos, block);
    if !placed {
        restore(host, level, &before);
        false
    } else {
        true
    }
}

/// WP20's `architect::place_one` now shares the complete placement path. It does not charge
/// materials (the callers do) and returns the primary block state.
pub fn place_one(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    block: &SchematicBlock,
) -> Option<BlockState> {
    if block.kind == BlockKind::Air {
        return None;
    }
    let state = resolve_state(&*host, &block.state)?;
    if !place_transaction(host, level, pos, block) {
        return None;
    }
    Some(state)
}

/// Put a deferred item back into a block's exact saved slot. Returns how many were inserted.
pub fn insert_deferred_count(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    entry: &schematic::DeferredStack,
    amount: u32,
) -> u32 {
    if amount == 0 || entry.slot < 0 {
        return 0;
    }
    let Some(Tag::Compound(mut wanted_tag)) = nbt_convert::decode(&entry.nbt).map(|nbt| nbt_convert::nbt_to_tag(&nbt)) else {
        return 0;
    };
    wanted_tag.insert("count".into(), Tag::Int(amount.min(i32::MAX as u32) as i32));
    wanted_tag.remove(&"Slot".into());
    let Some(wanted) = crate::inventory::nbt::read_stack(&*host, Some(&Tag::Compound(wanted_tag.clone()))) else {
        return 0;
    };
    let Some(entity) = host.block_entity(level, pos) else {
        return 0;
    };
    let mut data = entity.data(&*host).unwrap_or_default();
    let mut items = match data.get(&"Items".into()) {
        Some(Tag::List(list)) => list.clone(),
        _ => Vec::new(),
    };
    let slot = entry.slot as i32;
    let slot_matches = |tag: &Tag| match tag {
        Tag::Compound(compound) => matches!(
            compound.get(&"Slot".into()),
            Some(Tag::Byte(value)) if i32::from(*value) == slot
        ),
        _ => false,
    };
    let existing = items
        .iter()
        .find(|tag| slot_matches(tag))
        .and_then(|tag| crate::inventory::nbt::read_stack(&*host, Some(tag)));
    let mut current = existing.unwrap_or_else(|| wanted.clone());
    if !matches!(current.item(), _ if current.item() == wanted.item()) {
        return 0;
    }
    if current.count() > 0
        && crate::inventory::nbt::stack_tag(&*host, &current).to_network_bytes().ok()
            != crate::inventory::nbt::stack_tag(&*host, &wanted).to_network_bytes().ok()
    {
        return 0;
    }
    let current_count = if items.iter().any(&slot_matches) { current.count() } else { 0 };
    let max = host.max_stack_size(wanted.item()).unwrap_or(64).max(1);
    let accept = amount.min(max.saturating_sub(current_count));
    if accept == 0 {
        return 0;
    }
    let _ = current.set_count(current_count + accept);
    let Tag::Compound(mut item_tag) = crate::inventory::nbt::stack_tag(&*host, &current) else {
        return 0;
    };
    item_tag.insert("Slot".into(), Tag::Byte(slot as i8));
    items.retain(|tag| !slot_matches(tag));
    items.push(Tag::Compound(item_tag));
    data.insert("Items".into(), Tag::List(items));
    if entity.replace_data(host, data).is_err() {
        return 0;
    }
    accept
}

/// How many of a deferred entry are still missing from the block entity at `pos`.
pub fn missing_deferred_count(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    entry: &schematic::DeferredStack,
) -> u32 {
    let Some(Tag::List(items)) = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(&*host))
        .and_then(|data| data.get(&"Items".into()).cloned())
    else {
        return decode_entry_count(&entry.nbt).unwrap_or(0);
    };
    let Some(wanted) = decode_entry(&*host, &entry.nbt) else {
        return 0;
    };
    let slot = entry.slot;
    let present = items.iter().find_map(|tag| match tag {
        Tag::Compound(compound)
            if matches!(
                compound.get(&"Slot".into()),
                Some(Tag::Byte(value)) if i32::from(*value) == slot
            ) =>
        {
            crate::inventory::nbt::read_stack(&*host, Some(tag))
        }
        _ => None,
    });
    let count = present.as_ref().map_or(0, ItemStack::count);
    if present.is_some_and(|stack| {
        crate::inventory::nbt::stack_tag(&*host, &stack).to_network_bytes().ok()
            == crate::inventory::nbt::stack_tag(&*host, &wanted).to_network_bytes().ok()
    }) {
        wanted.count().saturating_sub(count)
    } else {
        wanted.count()
    }
}

fn decode_entry_count(bytes: &[u8]) -> Option<u32> {
    let tag = nbt_convert::decode(bytes)?;
    let compound = tag.as_compound()?;
    compound
        .get("count")
        .or_else(|| compound.get("Count"))
        .and_then(Nbt::as_i64)
        .and_then(|count| u32::try_from(count).ok())
}

fn decode_entry(host: &dyn Host, bytes: &[u8]) -> Option<ItemStack> {
    let tag = nbt_convert::decode(bytes)?;
    crate::inventory::nbt::read_stack(host, Some(&nbt_convert::nbt_to_tag(&tag)))
}

/// BCCE's rule for a secondary half: the block is correct (it is written by its primary half),
/// but no item is charged for it.
pub fn is_secondary_half(state: &str) -> bool {
    schematic::is_secondary_half(state)
}
