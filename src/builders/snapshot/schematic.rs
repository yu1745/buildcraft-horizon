//! BCCE's `SchematicBlockDefault`, `SchematicBlockAir`, `SchematicBlockFluid`,
//! `SchematicEntityDefault`, and the security filters they run through.

use std::collections::{BTreeMap, BTreeSet};

use super::nbt::Nbt;
use super::rules::{split_state, RequiredExtractor, Rule, Stack};
use super::rotate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Air,
    Default,
    Fluid,
}

/// One item a container held when scanned: its local slot, the side it was read through
/// (`-1` for none) and the item's network NBT.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeferredStack {
    pub slot: i32,
    pub side: i8,
    pub nbt: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicBlock {
    pub kind: BlockKind,
    /// The complete state, as `/setblock` takes it.
    pub state: String,
    pub is_flowing: bool,
    pub required_offsets: Vec<[i32; 3]>,
    pub ignored_properties: Vec<String>,
    /// The block entity's network NBT with copied inventories already removed.
    pub tile_nbt: Option<Vec<u8>>,
    pub deferred: Vec<DeferredStack>,
    pub tile_rotation: u8,
    /// The block actually placed (`placeBlock`); equal to the state's id normally.
    pub place_block: String,
    pub update_offsets: Vec<[i32; 3]>,
    pub replaceable: Vec<String>,
}

impl SchematicBlock {
    pub fn air() -> Self {
        Self {
            kind: BlockKind::Air,
            state: "minecraft:air".into(),
            is_flowing: false,
            required_offsets: Vec::new(),
            ignored_properties: Vec::new(),
            tile_nbt: None,
            deferred: Vec::new(),
            tile_rotation: 0,
            place_block: "minecraft:air".into(),
            update_offsets: Vec::new(),
            replaceable: Vec::new(),
        }
    }

    pub fn is_air(&self) -> bool {
        self.kind == BlockKind::Air
    }

    pub fn block_id(&self) -> String {
        split_state(&self.state).0
    }

    /// `SchematicBlockDefault.getRotated`: the palette entry turned; the deferred contents and
    /// the tile NBT keep their values, while every offset turns.
    pub fn rotated(&self, turns: u8) -> Self {
        let mut out = self.clone();
        if self.kind == BlockKind::Default {
            out.state = rotate::rotate_state(&self.state, turns);
        }
        out.required_offsets = self.required_offsets.iter().map(|pos| rotate::turn_pos(*pos, turns)).collect();
        out.update_offsets = self.update_offsets.iter().map(|pos| rotate::turn_pos(*pos, turns)).collect();
        out.tile_rotation = (self.tile_rotation + turns) % 4;
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicEntity {
    /// The entity type id (`minecraft:armor_stand`).
    pub kind: String,
    /// `Entity.save` in network NBT, with `Pos` still the world position at the scan.
    pub nbt: Vec<u8>,
    /// Position relative to the box's lower corner.
    pub pos: [f64; 3],
    pub hanging_pos: [i32; 3],
    /// `Direction` index in `Snapshot.facing` order.
    pub hanging_facing: u8,
    pub rotation: u8,
}

/// The hanging block and facing of a saved entity, as BCCE reads them from the entity itself:
/// `block_pos` (relative to the world) and the item frame's 3D `Facing` byte or the painting's
/// 2D `facing` byte. Non-hanging entities keep `fallback` and north, like
/// `SchematicEntityDefault.init`.
pub fn hanging_from_nbt(tag: &Nbt, fallback: [i32; 3]) -> ([i32; 3], u8) {
    let Some(compound) = tag.as_compound() else {
        return (fallback, 2);
    };
    let pos = match compound.get("block_pos") {
        Some(Nbt::IntArray(values)) if values.len() == 3 => [values[0], values[1], values[2]],
        _ => fallback,
    };
    // Direction.get3DDataValue: down 0, up 1, north 2, south 3, west 4, east 5.
    let facing = if let Some(value) = compound.get("Facing").and_then(Nbt::as_i64) {
        value.rem_euclid(6) as u8
    } else if let Some(value) = compound.get("facing").and_then(Nbt::as_i64) {
        // Direction.from2DDataValue: south 0, west 1, north 2, east 3.
        const TWO_D: [u8; 4] = [3, 4, 2, 5];
        TWO_D[value.rem_euclid(4) as usize]
    } else {
        2
    };
    (pos, facing)
}

impl SchematicEntity {
    pub fn rotated(&self, size: [i32; 3], turns: u8) -> Self {
        let mut out = self.clone();
        // BCCE's `RotationUtil.rotateVec3` is a unit-square turn; inside a box of `size` the
        // other side moves the point: (x,z) → (sizeZ−z, x) for a quarter turn.
        out.pos = match turns % 4 {
            1 => [f64::from(size[2]) - self.pos[2], self.pos[1], self.pos[0]],
            2 => [f64::from(size[0]) - self.pos[0], self.pos[1], f64::from(size[2]) - self.pos[2]],
            3 => [self.pos[2], self.pos[1], f64::from(size[0]) - self.pos[0]],
            _ => self.pos,
        };
        if turns % 4 != 0 {
            out.hanging_pos = rotate::turn_local(self.hanging_pos, size, turns);
        }
        out.hanging_facing = match self.hanging_facing {
            2 | 3 | 4 | 5 => {
                const RING: [u8; 4] = [2, 5, 3, 4]; // north, east, south, west
                let index = RING.iter().position(|value| *value == self.hanging_facing).unwrap_or(0);
                RING[(index + usize::from(turns % 4)) % 4]
            }
            other => other,
        };
        out.rotation = (self.rotation + turns) % 4;
        out
    }
}

/// `BlueprintSecurity.PRIVILEGED_BLOCKS`.
pub const PRIVILEGED_BLOCKS: &[&str] = &[
    "minecraft:command_block",
    "minecraft:chain_command_block",
    "minecraft:repeating_command_block",
    "minecraft:structure_block",
    "minecraft:jigsaw",
    "minecraft:spawner",
    "minecraft:trial_spawner",
    "minecraft:vault",
    "minecraft:end_gateway",
    "minecraft:end_portal",
    "minecraft:end_portal_frame",
    "minecraft:nether_portal",
    "minecraft:bedrock",
    "minecraft:barrier",
    "minecraft:structure_void",
    "minecraft:light",
];

/// `BlueprintSecurity.RESOURCE_KEYS`, lowercased.
pub const RESOURCE_KEYS: &[&str] = &[
    "owner", "owneruuid", "ownerid", "ownername", "owners", "items", "inventory", "inventories",
    "contents", "storeditems", "storeditem", "tanks", "tank", "fluidtanks", "fluids", "fluid",
    "storedfluid", "storedfluids", "gases", "gas", "energy", "energystored", "storedenergy",
    "battery", "mj", "fe", "rf", "charge", "power", "fuel", "fueltank", "fuelamount", "burntime",
    "xp", "experience", "pendingfluidrefunds", "reserveditems", "reservedfluids",
    "reservedresources", "storedresources", "apicomponents", "loottable", "loottableseed",
    "loot_table", "loot_table_seed", "loot", "loottables", "item", "book", "recorditem", "bees",
    "bee_data", "storedexperience", "exp", "spawndata", "spawnpotentials", "blockentitytag",
    "blockentitydata", "builder", "blueprintbuilder", "templatebuilder", "snapshotbuilder",
    "pendingbuilderstate", "placetasks", "breaktasks", "tasks", "activejob", "job", "progress",
    "reserved", "pending", "pendingtasks", "creator", "createdby", "trusted", "trustedplayers",
    "permissions", "acl", "security",
];

/// `BlueprintSecurity.ENTITY_UNSAFE_KEYS`.
pub const ENTITY_UNSAFE_KEYS: &[&str] = &[
    "passengers", "uuid", "owner", "owneruuid", "ownerid", "ownername", "invulnerable", "command",
    "commands", "brain", "attributes", "activeeffects", "active_effects", "leash", "leashed",
    "tags", "motion", "portal_cooldown", "loottable", "loottableseed", "loot_table",
    "loot_table_seed", "creator", "createdby", "trusted", "trustedplayers", "permissions", "acl",
];

pub fn is_privileged(id: &str) -> bool {
    PRIVILEGED_BLOCKS.contains(&id)
}

/// `BlueprintSecurity.forBlockEntity`: strips resource state from minecraft/buildcraft block
/// entities, and keeps only identity and name from anything else.
pub fn strip_block_entity(block_id: &str, tag: &mut Nbt) {
    if !(block_id.starts_with("minecraft:") || block_id.starts_with("buildcraft")) {
        let Some(compound) = tag.as_compound() else { return };
        let kept: BTreeMap<String, Nbt> = compound
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "id" | "x" | "y" | "z" | "CustomName"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        *tag = Nbt::Compound(kept);
        return;
    }
    strip_resource_state(tag, 0);
}

fn strip_resource_state(tag: &mut Nbt, depth: usize) {
    if depth > 32 {
        if let Nbt::Compound(compound) = tag {
            compound.clear();
        }
        return;
    }
    match tag {
        Nbt::Compound(compound) => {
            let keys: Vec<String> = compound.keys().cloned().collect();
            for key in keys {
                if RESOURCE_KEYS.contains(&key.to_ascii_lowercase().as_str()) {
                    compound.remove(&key);
                } else if let Some(value) = compound.get_mut(&key) {
                    strip_resource_state(value, depth + 1);
                }
            }
        }
        Nbt::List(list) => {
            for value in list {
                strip_resource_state(value, depth + 1);
            }
        }
        _ => {}
    }
}

/// `BlueprintSecurity.stripUnsafeEntityState`.
pub fn strip_entity(tag: &mut Nbt) {
    let Some(compound) = tag.as_compound() else { return };
    let keys: Vec<String> = compound.keys().cloned().collect();
    for key in keys {
        if ENTITY_UNSAFE_KEYS.contains(&key.to_ascii_lowercase().as_str()) {
            if let Nbt::Compound(compound) = tag {
                compound.remove(&key);
            }
        }
    }
}

/// The paths `SchematicBlockDefault` clears after copying the contents into `deferred`.
pub fn strip_inventory_paths(tag: &mut Nbt, paths: &[Vec<String>]) {
    for path in paths {
        tag.remove_path(path);
    }
}

/// BCCE's `InventoryContentPolicy.canCopyEntityItems`: only armor stands' two item lists.
pub fn entity_item_paths_allowed(entity: &str) -> bool {
    entity == "minecraft:armor_stand"
}

/// The item-list `items_list` extractors of the rules, with the armor-stand filter applied.
pub fn allowed_entity_extractors(entity: &str, rules: &[&Rule]) -> Vec<RequiredExtractor> {
    let mut out = Vec::new();
    for rule in rules {
        if let Some(extractors) = &rule.required_extractors {
            for extractor in extractors {
                if let RequiredExtractor::ItemsList { .. } = extractor
                    && !entity_item_paths_allowed(entity)
                {
                    continue;
                }
                out.push(extractor.clone());
            }
        }
    }
    out
}

/// The 1.21 blocks whose Java class extends `DoublePlantBlock`: each item places both halves.
fn is_tall_plant(base: &str) -> bool {
    matches!(
        base,
        "minecraft:sunflower"
            | "minecraft:lilac"
            | "minecraft:rose_bush"
            | "minecraft:peony"
            | "minecraft:tall_grass"
            | "minecraft:large_fern"
            | "minecraft:pitcher_plant"
            | "minecraft:tall_seagrass"
    )
}

/// BCCE `isSecondaryHalf`: a bed's head, a door's upper half and a tall plant's upper half.
pub fn is_secondary_half(state: &str) -> bool {
    let (base, properties) = split_state(state);
    if base.ends_with("_bed") {
        return properties.get("part").is_some_and(|part| part == "head");
    }
    if base.ends_with("_door") || is_tall_plant(&base) {
        return properties.get("half").is_some_and(|half| half == "upper");
    }
    false
}

/// BCCE `getSecondHalfPosition`: where the item places the partner half.
pub fn second_half(state: &str) -> Option<[i32; 3]> {
    let (base, properties) = split_state(state);
    if base.ends_with("_bed") && properties.get("part").is_some_and(|part| part == "foot") {
        let facing = properties.get("facing").map(String::as_str).unwrap_or("north");
        return Some(match facing {
            "north" => [0, 0, -1],
            "south" => [0, 0, 1],
            "west" => [-1, 0, 0],
            _ => [1, 0, 0],
        });
    }
    if (base.ends_with("_door") || is_tall_plant(&base))
        && properties.get("half").is_some_and(|half| half == "lower")
    {
        return Some([0, 1, 0]);
    }
    None
}

/// BCCE `SchematicBlockDefault.getRequiredBlockOffsets`' virtual part: falling blocks need the
/// block below, beds and doors need the half they build from.
pub fn virtual_required_offsets(state: &str) -> Vec<[i32; 3]> {
    let (base, properties) = split_state(state);
    let mut out = Vec::new();
    if base == "minecraft:sand"
        || base == "minecraft:red_sand"
        || base == "minecraft:gravel"
        || base == "minecraft:dragon_egg"
        || base == "minecraft:scaffolding"
        || base == "minecraft:anvil"
        || base.ends_with("_anvil")
        || base.ends_with("_concrete_powder")
    {
        out.push([0, -1, 0]);
    }
    if base.ends_with("_bed") {
        let facing = properties.get("facing").map(String::as_str).unwrap_or("north");
        if properties.get("part").is_some_and(|part| part == "head") {
            out.push(match facing {
                "north" => [0, 0, 1],
                "south" => [0, 0, -1],
                "west" => [1, 0, 0],
                _ => [-1, 0, 0],
            });
        } else {
            out.push(match facing {
                "north" => [0, -1, -1],
                "south" => [0, -1, 1],
                "west" => [-1, -1, 0],
                _ => [1, -1, 0],
            });
        }
    } else if (base.ends_with("_door") || is_tall_plant(&base))
        && properties.get("half").is_some_and(|half| half == "lower")
    {
        out.push([0, -1, 0]);
    }
    out
}

/// `computeRequiredItemsForPlacement`: the block's own items, not its deferred contents. A
/// secondary half costs nothing because its item places both halves.
pub fn placement_items(
    rules: &[&Rule],
    block: &SchematicBlock,
    nbt: Option<&Nbt>,
    lookup: &dyn super::rules::Lookup,
) -> Vec<Stack> {
    if block.kind != BlockKind::Default || is_secondary_half(&block.state) {
        return Vec::new();
    }
    super::rules::required_items_for_placement(rules, &block.state, &block.place_block, nbt, lookup)
}

/// `computeDeferredRequiredItems`: what the container held, restored after the block is placed.
pub fn deferred_required_items(
    block: &SchematicBlock,
    lookup: &dyn super::rules::Lookup,
    decode: &dyn Fn(&[u8]) -> Option<Nbt>,
) -> Vec<Stack> {
    let mut out = Vec::new();
    for entry in &block.deferred {
        let Some(tag) = decode(&entry.nbt) else { continue };
        if let Some(stack) = lookup.item_from_nbt(&tag) {
            super::rules::merge_stack_public(&mut out, stack);
        }
    }
    out
}

/// `computeRequiredItems`: placement items plus the deferred container contents.
pub fn block_required_items(
    rules: &[&Rule],
    block: &SchematicBlock,
    nbt: Option<&Nbt>,
    lookup: &dyn super::rules::Lookup,
    decode: &dyn Fn(&[u8]) -> Option<Nbt>,
) -> Vec<Stack> {
    let mut out = placement_items(rules, block, nbt, lookup);
    for stack in deferred_required_items(block, lookup, decode) {
        super::rules::merge_stack_public(&mut out, stack);
    }
    out
}

/// `computeRequiredFluids`: a fluid cell is one bucket; rules may add constant fluids or tanks.
pub fn block_required_fluids(
    rules: &[&Rule],
    block: &SchematicBlock,
    nbt: Option<&Nbt>,
    lookup: &dyn super::rules::Lookup,
) -> Vec<super::rules::FluidAmount> {
    let mut out: Vec<super::rules::FluidAmount> = Vec::new();
    if block.kind == BlockKind::Fluid
        && let Some(id) = fluid_id(&block.state)
    {
        out.push(super::rules::FluidAmount { fluid: id, amount: 1000 });
    }
    for fluid in super::rules::required_fluids(rules, nbt, lookup) {
        if let Some(existing) = out.iter_mut().find(|known| known.fluid == fluid.fluid) {
            existing.amount = existing.amount.saturating_add(fluid.amount);
        } else {
            out.push(fluid);
        }
    }
    out
}

/// The fluid a world-fluid block state names (`minecraft:water`, `buildcraftenergy:oil`).
fn fluid_id(state: &str) -> Option<String> {
    let (base, _) = split_state(state);
    Some(base).filter(|base| !base.is_empty())
}

/// The distinct item ids a stack list names, for the security check "has an obtainable item".
pub fn has_item_or_rule(rules: &[&Rule], item_for_block: Option<String>) -> bool {
    if item_for_block.is_some() {
        return true;
    }
    rules.iter().any(|rule| {
        rule.required_extractors
            .as_ref()
            .is_some_and(|extractors| !extractors.is_empty())
    })
}

/// BCCE's `SchematicBlockDefault.deserializeNBT` trust boundary. Returns an error message for a
/// forbidden placement; the caller refuses the snapshot.
pub fn validate_default(
    block: &SchematicBlock,
    rules: &[&Rule],
    item_for_block: Option<String>,
) -> Result<(), String> {
    let id = block.block_id();
    if is_privileged(&id) || is_privileged(&block.place_block) {
        return Err(format!("Blueprint contains a forbidden block: {id}"));
    }
    let allowed_place = block.place_block == id
        || rules.iter().any(|rule| rule.place_block.as_deref() == Some(block.place_block.as_str()));
    if !allowed_place {
        return Err(format!("Blueprint placement block is not authorized: {}", block.place_block));
    }
    if block.tile_nbt.is_some() {
        // A tile's type is decided by the placed state; the host checks that it has one.
    }
    if !has_item_or_rule(rules, item_for_block) {
        return Err("Blueprint block has no obtainable item or cost rule".into());
    }
    let mut permitted: BTreeSet<[i32; 3]> = BTreeSet::new();
    for rule in rules {
        if let Some(offsets) = &rule.required_block_offsets {
            permitted.extend(offsets.iter().copied());
        }
    }
    permitted.extend(virtual_required_offsets(&block.state));
    let stored: BTreeSet<[i32; 3]> = block.required_offsets.iter().copied().collect();
    if stored != permitted {
        return Err("Blueprint altered the required placement dependencies".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_state_is_stripped_deeply() {
        let mut tag = Nbt::compound([
            ("Items", Nbt::List(vec![])),
            ("tanks", Nbt::compound([("tank", Nbt::compound([("Fluid", Nbt::String("water".into()))]))])),
            ("CustomName", Nbt::String("keep".into())),
            ("nested", Nbt::compound([("energy", Nbt::Int(5)), ("ok", Nbt::Int(1))])),
        ]);
        strip_block_entity("buildcraftfactory:tank", &mut tag);
        assert!(tag.get_path(&["Items".into()]).is_none());
        assert!(tag.get_path(&["tanks".into()]).is_none());
        assert_eq!(tag.get_path(&["CustomName".into()]).and_then(|v| v.as_str().map(str::to_owned)).as_deref(), Some("keep"));
        assert!(tag.get_path(&["nested".into(), "energy".into()]).is_none());
        assert!(tag.get_path(&["nested".into(), "ok".into()]).is_some());
    }

    #[test]
    fn unknown_block_entity_keeps_identity_only() {
        let mut tag = Nbt::compound([
            ("id", Nbt::String("addon:machine".into())),
            ("x", Nbt::Int(1)),
            ("Energy", Nbt::Int(9)),
            ("CustomName", Nbt::String("n".into())),
        ]);
        strip_block_entity("addon:machine", &mut tag);
        assert!(tag.get_path(&["Energy".into()]).is_none());
        assert!(tag.get_path(&["x".into()]).is_some());
        assert!(tag.get_path(&["CustomName".into()]).is_some());
    }

    #[test]
    fn entity_state_is_stripped() {
        let mut tag = Nbt::compound([
            ("UUID", Nbt::IntArray(vec![1, 2, 3, 4])),
            ("Attributes", Nbt::List(vec![])),
            ("CustomName", Nbt::String("keep".into())),
        ]);
        strip_entity(&mut tag);
        assert!(tag.get_path(&["UUID".into()]).is_none());
        assert!(tag.get_path(&["Attributes".into()]).is_none());
        assert!(tag.get_path(&["CustomName".into()]).is_some());
    }

    #[test]
    fn beds_and_doors_charge_once() {
        assert!(is_secondary_half("minecraft:red_bed[facing=north,part=head]"));
        assert!(!is_secondary_half("minecraft:red_bed[facing=north,part=foot]"));
        assert_eq!(second_half("minecraft:oak_door[facing=east,half=lower]"), Some([0, 1, 0]));
        assert_eq!(second_half("minecraft:red_bed[facing=west,part=foot]"), Some([-1, 0, 0]));
    }
}
