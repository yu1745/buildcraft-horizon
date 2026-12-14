//! The snapshot itself: header, content key, blueprint/template cells, entities, rotation,
//! requirements and its byte form. No Horizon type is used here.

use std::collections::BTreeMap;

use super::nbt::Nbt;
use super::rules::{self, Lookup, RuleSet, Stack};
use super::schematic::{self, BlockKind, SchematicBlock, SchematicEntity};
use super::{rotate, sha256};

/// What placing a whole blueprint needs, split the way BCCE splits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Requirements {
    pub items: Vec<Stack>,
    pub fluids: Vec<rules::FluidAmount>,
}

pub const MAGIC: &[u8; 4] = b"BCS2";
pub const VERSION: u8 = 2;
/// BCCE `Snapshot.getDataSize`: 512 a side and 2,097,152 cells.
pub const MAX_SIDE: i32 = 512;
pub const MAX_CELLS: i64 = 2_097_152;
pub const MAX_PALETTE: usize = 16_384;
pub const MAX_ENTITIES: usize = 4_096;
pub const MAX_TILE_NBT: usize = 16 * 1024;

/// Who may receive a snapshot's contents: an operator (permission 2), its owner, or anyone
/// holding a used item with the same content key (a ghost preview needs the blocks it shows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchAccess {
    pub permission: u8,
    pub owner: Option<u128>,
    pub player: u128,
    pub holds_key: bool,
}

impl FetchAccess {
    pub fn allows(&self) -> bool {
        self.permission >= 2 || self.owner == Some(self.player) || self.holds_key
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Template = 0,
    Blueprint = 1,
}

impl Kind {
    pub fn max_per_tick(self) -> usize {
        match self {
            Self::Template => 900,
            Self::Blueprint => 300,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Template => "template",
            Self::Blueprint => "blueprint",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub owner: u128,
    pub owner_name: String,
    pub created: i64,
    pub name: String,
    pub allow_creative: bool,
    pub can_rotate: bool,
    pub can_excavate: bool,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            owner: 0,
            owner_name: String::new(),
            created: 0,
            name: String::new(),
            allow_creative: true,
            can_rotate: true,
            can_excavate: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub hash: [u8; 32],
    pub header: Option<Header>,
}

impl Key {
    pub fn hex(&self) -> String {
        sha256::hex(&self.hash)
    }

    pub fn same_content(&self, other: &Key) -> bool {
        self.hash == other.hash
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub key: Key,
    pub kind: Kind,
    pub size: [i32; 3],
    /// `Direction` index in `rotate::DIRS` order.
    pub facing: u8,
    pub offset: [i32; 3],
    pub palette: Vec<SchematicBlock>,
    pub data: Vec<u16>,
    pub bits: Vec<u64>,
    pub entities: Vec<SchematicEntity>,
}

/// BCCE `Snapshot.posToIndex`: x fastest, then y, then z.
pub fn index_of(size: [i32; 3], [x, y, z]: [i32; 3]) -> Option<usize> {
    if !valid_size(size) || x < 0 || y < 0 || z < 0 || x >= size[0] || y >= size[1] || z >= size[2] {
        return None;
    }
    Some((((z as i64 * size[1] as i64) + y as i64) * size[0] as i64 + x as i64) as usize)
}

pub fn local_of(size: [i32; 3], index: usize) -> Option<[i32; 3]> {
    let sx = size[0] as usize;
    let sy = size[1] as usize;
    if sx == 0 || sy == 0 || index >= cells_of(size)? as usize {
        return None;
    }
    Some([(index % sx) as i32, ((index / sx) % sy) as i32, (index / (sx * sy)) as i32])
}

pub fn cells_of(size: [i32; 3]) -> Option<i64> {
    if !valid_size(size) {
        return None;
    }
    Some(i64::from(size[0]) * i64::from(size[1]) * i64::from(size[2]))
}

pub fn valid_size(size: [i32; 3]) -> bool {
    size.iter().all(|side| (1..=MAX_SIDE).contains(side))
        && size.iter().map(|side| i64::from(*side)).product::<i64>() <= MAX_CELLS
}

impl Snapshot {
    pub fn template(size: [i32; 3], facing: u8) -> Self {
        let mut snapshot = Self {
            key: Key { hash: [0; 32], header: None },
            kind: Kind::Template,
            size,
            facing,
            offset: [0; 3],
            palette: vec![SchematicBlock::air()],
            data: Vec::new(),
            bits: vec![0; (cells_of(size).unwrap_or(0) as usize).div_ceil(64)],
            entities: Vec::new(),
        };
        snapshot.compute_key();
        snapshot
    }

    pub fn blueprint(size: [i32; 3], facing: u8) -> Self {
        let mut snapshot = Self {
            key: Key { hash: [0; 32], header: None },
            kind: Kind::Blueprint,
            size,
            facing,
            offset: [0; 3],
            palette: vec![SchematicBlock::air()],
            data: vec![0; cells_of(size).unwrap_or(0) as usize],
            bits: Vec::new(),
            entities: Vec::new(),
        };
        snapshot.compute_key();
        snapshot
    }

    pub fn cells(&self) -> usize {
        cells_of(self.size).unwrap_or(0) as usize
    }

    pub fn filled(&self, local: [i32; 3]) -> bool {
        let Some(index) = index_of(self.size, local) else { return false };
        match self.kind {
            Kind::Template => self.bits.get(index / 64).is_some_and(|word| word >> (index % 64) & 1 == 1),
            Kind::Blueprint => self.palette_index(local).is_some_and(|index| index != 0),
        }
    }

    pub fn set_filled(&mut self, local: [i32; 3], value: bool) {
        if self.kind != Kind::Template {
            return;
        }
        let Some(index) = index_of(self.size, local) else { return };
        if let Some(word) = self.bits.get_mut(index / 64) {
            let bit = 1u64 << (index % 64);
            *word = if value { *word | bit } else { *word & !bit };
        }
    }

    pub fn palette_index(&self, local: [i32; 3]) -> Option<u16> {
        let index = index_of(self.size, local)?;
        self.data.get(index).copied()
    }

    pub fn set_palette_index(&mut self, local: [i32; 3], value: u16) -> bool {
        let Some(index) = index_of(self.size, local) else { return false };
        match self.data.get_mut(index) {
            Some(slot) => {
                *slot = value;
                true
            }
            None => false,
        }
    }

    pub fn entry(&self, local: [i32; 3]) -> Option<&SchematicBlock> {
        if self.kind != Kind::Blueprint {
            return None;
        }
        let index = self.palette_index(local)? as usize;
        self.palette.get(index)
    }

    pub fn invert(&mut self) {
        if self.kind == Kind::Template {
            for word in &mut self.bits {
                *word = !*word;
            }
        }
    }

    /// BCCE `computeKey`: SHA-256 of the content, without the key and the header's metadata.
    pub fn compute_key(&mut self) {
        self.key.hash = sha256::digest(&self.encode_content());
    }

    /// A copy with the content key recomputed; the header (name, author, date) survives.
    pub fn copy_with_header(&self) -> Self {
        let mut copy = self.clone();
        copy.compute_key();
        copy.key.header = self.key.header.clone();
        copy
    }

    /// `RotationUtil`'s quarter turns that turn the snapshot's facing into a builder's.
    pub fn turns_for(&self, builder_facing: u8) -> u8 {
        (0..4u8)
            .find(|turns| rotate::turn_dir(rotate::DIRS[self.facing as usize % 6], *turns)
                == rotate::DIRS[builder_facing as usize % 6])
            .unwrap_or(0)
    }

    /// The building box's lower corner relative to the table's front block, turned.
    pub fn offset_pos(&self, base: [i32; 3], turns: u8) -> [i32; 3] {
        let turned = rotate::turn_pos(self.offset, turns);
        [base[0] + turned[0], base[1] + turned[1], base[2] + turned[2]]
    }

    pub fn to_world(&self, base: [i32; 3], turns: u8, local: [i32; 3]) -> [i32; 3] {
        let offset = self.offset_pos(base, turns);
        let turned = rotate::turn_local(local, self.size, turns);
        [offset[0] + turned[0], offset[1] + turned[1], offset[2] + turned[2]]
    }

    pub fn turned_size(&self, turns: u8) -> [i32; 3] {
        rotate::turned_size(self.size, turns)
    }

    /// The content turned: palette entries and cells (or bits) keep their blocks, the box's X/Z
    /// swap on an odd quarter turn. The header is kept; the key is recomputed.
    pub fn rotated(&self, turns: u8) -> Self {
        let turns = turns % 4;
        let mut out = self.clone();
        if turns == 0 {
            return out;
        }
        out.size = self.turned_size(turns);
        let cells = cells_of(out.size).unwrap_or(0) as usize;
        out.palette = self.palette.iter().map(|block| block.rotated(turns)).collect();
        match self.kind {
            Kind::Blueprint => {
                out.data = vec![0; cells];
                for (index, value) in self.data.iter().enumerate() {
                    let Some(local) = local_of(self.size, index) else { continue };
                    let turned = rotate::turn_local(local, self.size, turns);
                    if let Some(at) = index_of(out.size, turned) {
                        out.data[at] = *value;
                    }
                }
            }
            Kind::Template => {
                out.bits = vec![0; cells.div_ceil(64)];
                for index in 0..self.cells() {
                    let Some(local) = local_of(self.size, index) else { continue };
                    if !self.filled(local) {
                        continue;
                    }
                    let turned = rotate::turn_local(local, self.size, turns);
                    if let Some(at) = index_of(out.size, turned) {
                        if let Some(word) = out.bits.get_mut(at / 64) {
                            *word |= 1u64 << (at % 64);
                        }
                    }
                }
            }
        }
        out.entities = self.entities.iter().map(|entity| entity.rotated(self.size, turns)).collect();
        out.compute_key();
        out.key.header = self.key.header.clone();
        out
    }

    /// Replaces every palette entry that equals `from` and compacts the palette (`Blueprint.replace`).
    pub fn replace(&mut self, from: &SchematicBlock, to: &SchematicBlock) -> usize {
        let count = self.data.iter().filter(|index| {
            self.palette.get(**index as usize).is_some_and(|block| block == from)
        }).count();
        if count == 0 {
            return 0;
        }
        let mut palette = Vec::new();
        let mut remap = Vec::with_capacity(self.palette.len());
        for block in &self.palette {
            let replacement = if block == from { to } else { block };
            let index = palette.iter().position(|known| known == replacement).unwrap_or_else(|| {
                palette.push(replacement.clone());
                palette.len() - 1
            });
            remap.push(index as u16);
        }
        for index in &mut self.data {
            if let Some(mapped) = remap.get(*index as usize) {
                *index = *mapped;
            }
        }
        self.palette = palette;
        count
    }

    /// `SchematicBlockDefault`'s palette lookup by equality, as `indexOf`.
    pub fn palette_index_of(&self, block: &SchematicBlock) -> Option<u16> {
        self.palette.iter().position(|known| known == block).map(|index| index as u16)
    }

    /// BCCE `BlueprintInventoryRequirements`: every cell's cost, merged by item id and data.
    /// Items and fluids stay apart, as `computeRequiredItems` and `computeRequiredFluids` do.
    pub fn requirements(
        &self,
        rules: &RuleSet,
        lookup: &dyn Lookup,
        decode_nbt: &dyn Fn(&[u8]) -> Option<Nbt>,
    ) -> Requirements {
        if self.kind != Kind::Blueprint {
            return Requirements::default();
        }
        let mut counts: Vec<(&SchematicBlock, usize)> = Vec::new();
        for index in &self.data {
            let Some(block) = self.palette.get(*index as usize) else { continue };
            if block.is_air() {
                continue;
            }
            match counts.iter_mut().find(|(known, _)| *known == block) {
                Some((_, count)) => *count += 1,
                None => counts.push((block, 1)),
            }
        }
        let mut out = Requirements::default();
        for (block, count) in counts {
            let (id, properties) = rules::split_state(&block.state);
            let nbt = block.tile_nbt.as_deref().and_then(decode_nbt);
            let matching = rules.matching(&id, &properties, nbt.as_ref());
            for mut stack in schematic::block_required_items(&matching, block, nbt.as_ref(), lookup, decode_nbt) {
                stack.count = stack.count.saturating_mul(count as i32);
                rules::merge_stack_public(&mut out.items, stack);
            }
            for mut fluid in schematic::block_required_fluids(&matching, block, nbt.as_ref(), lookup) {
                fluid.amount = fluid.amount.saturating_mul(count as u32);
                if let Some(existing) = out.fluids.iter_mut().find(|known| known.fluid == fluid.fluid) {
                    existing.amount = existing.amount.saturating_add(fluid.amount);
                } else {
                    out.fluids.push(fluid);
                }
            }
        }
        for entity in &self.entities {
            let nbt = decode_nbt(&entity.nbt);
            let matching = rules.matching(&entity.kind, &BTreeMap::new(), nbt.as_ref());
            let empty = Nbt::Compound(BTreeMap::new());
            for stack in rules::required_entity_items(&matching, nbt.as_ref().unwrap_or(&empty), lookup) {
                rules::merge_stack_public(&mut out.items, stack);
            }
        }
        out
    }

    fn encode_content(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(VERSION);
        out.push(self.kind as u8);
        out.push(self.facing);
        for side in self.size {
            put_i32(&mut out, side);
        }
        for value in self.offset {
            put_i32(&mut out, value);
        }
        put_u16(&mut out, self.palette.len() as u16);
        for block in &self.palette {
            put_block(&mut out, block);
        }
        match self.kind {
            Kind::Blueprint => {
                let wide = self.palette.len() > 256;
                out.push(u8::from(wide));
                for index in &self.data {
                    if wide {
                        put_u16(&mut out, *index);
                    } else {
                        out.push(*index as u8);
                    }
                }
            }
            Kind::Template => {
                for word in &self.bits {
                    out.extend_from_slice(&word.to_le_bytes());
                }
            }
        }
        put_u16(&mut out, self.entities.len() as u16);
        for entity in &self.entities {
            put_text(&mut out, &entity.kind);
            put_blob(&mut out, &entity.nbt);
            for value in entity.pos {
                out.extend_from_slice(&value.to_le_bytes());
            }
            for value in entity.hanging_pos {
                put_i32(&mut out, value);
            }
            out.push(entity.hanging_facing);
            out.push(entity.rotation);
        }
        out
    }

    /// The full stored form: magic, content, the header when present, and the content key.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.encode_content());
        match &self.key.header {
            Some(header) => {
                out.push(1);
                out.extend_from_slice(&header.owner.to_le_bytes());
                put_text(&mut out, &header.owner_name);
                out.extend_from_slice(&header.created.to_le_bytes());
                put_text(&mut out, &header.name);
                out.push(u8::from(header.allow_creative));
                out.push(u8::from(header.can_rotate));
                out.push(u8::from(header.can_excavate));
            }
            None => out.push(0),
        }
        out.extend_from_slice(&self.key.hash);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4)? != MAGIC {
            return None;
        }
        let content_start = reader.at;
        if reader.u8()? != VERSION {
            return None;
        }
        let kind = match reader.u8()? {
            0 => Kind::Template,
            1 => Kind::Blueprint,
            _ => return None,
        };
        let facing = reader.u8()?;
        if facing > 5 {
            return None;
        }
        let mut size = [0i32; 3];
        for side in &mut size {
            *side = reader.i32()?;
        }
        if !valid_size(size) {
            return None;
        }
        let mut offset = [0i32; 3];
        for value in &mut offset {
            *value = reader.i32()?;
        }
        let palette_len = reader.u16()? as usize;
        if palette_len == 0 || palette_len > MAX_PALETTE {
            return None;
        }
        let mut palette = Vec::with_capacity(palette_len);
        for _ in 0..palette_len {
            palette.push(read_block(&mut reader)?);
        }
        let cells = cells_of(size)? as usize;
        let (data, bits) = match kind {
            Kind::Blueprint => {
                let wide = reader.u8()? == 1;
                let mut data = Vec::with_capacity(cells);
                for _ in 0..cells {
                    let index = if wide { reader.u16()? } else { u16::from(reader.u8()?) };
                    if usize::from(index) >= palette.len() {
                        return None;
                    }
                    data.push(index);
                }
                (data, Vec::new())
            }
            Kind::Template => {
                let mut bits = Vec::with_capacity(cells.div_ceil(64));
                for _ in 0..cells.div_ceil(64) {
                    bits.push(reader.u64()?);
                }
                (Vec::new(), bits)
            }
        };
        let entities_len = reader.u16()? as usize;
        if entities_len > MAX_ENTITIES {
            return None;
        }
        let mut entities = Vec::with_capacity(entities_len);
        for _ in 0..entities_len {
            let kind = reader.text()?;
            let nbt = reader.blob()?;
            let mut pos = [0f64; 3];
            for value in &mut pos {
                *value = f64::from_le_bytes(reader.take(8)?.try_into().ok()?);
            }
            if !pos.iter().all(|value| value.is_finite()) {
                return None;
            }
            let mut hanging_pos = [0i32; 3];
            for value in &mut hanging_pos {
                *value = reader.i32()?;
            }
            let hanging_facing = reader.u8()?;
            let rotation = reader.u8()?;
            entities.push(SchematicEntity { kind, nbt, pos, hanging_pos, hanging_facing, rotation });
        }
        let content_end = reader.at;
        let header = read_header(&mut reader)?;
        let hash: [u8; 32] = reader.take(32)?.try_into().ok()?;
        if reader.at != bytes.len() {
            return None;
        }
        if sha256::digest(&bytes[content_start..content_end]) != hash {
            return None;
        }
        let snapshot = Self {
            key: Key { hash, header },
            kind,
            size,
            facing,
            offset,
            palette,
            data,
            bits,
            entities,
        };
        snapshot.sanitize()?;
        Some(snapshot)
    }

    /// What a library row shows, read past the cells without decoding or hashing them: a world
    /// load lists every stored snapshot inside one host callback.
    pub fn info(bytes: &[u8]) -> Option<Info> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4)? != MAGIC || reader.u8()? != VERSION {
            return None;
        }
        let kind = match reader.u8()? {
            0 => Kind::Template,
            1 => Kind::Blueprint,
            _ => return None,
        };
        reader.u8()?;
        let size = [reader.i32()?, reader.i32()?, reader.i32()?];
        let cells = cells_of(size)? as usize;
        reader.take(12)?;
        for _ in 0..reader.u16()? {
            read_block(&mut reader)?;
        }
        match kind {
            Kind::Blueprint => {
                let width = if reader.u8()? == 1 { 2 } else { 1 };
                reader.take(cells * width)?;
            }
            Kind::Template => {
                reader.take(cells.div_ceil(64) * 8)?;
            }
        }
        for _ in 0..reader.u16()? {
            reader.text()?;
            reader.blob()?;
            // Position, hanging position, hanging facing, rotation.
            reader.take(3 * 8 + 3 * 4 + 2)?;
        }
        let header = read_header(&mut reader)?;
        let hash: [u8; 32] = reader.take(32)?.try_into().ok()?;
        (reader.at == bytes.len()).then_some(Info { key: Key { hash, header }, kind, size })
    }

    /// The checks BCCE runs after reading a snapshot: palette indices, entity bounds, limits.
    fn sanitize(&self) -> Option<()> {
        if self.palette.len() > MAX_PALETTE || self.entities.len() > MAX_ENTITIES {
            return None;
        }
        for block in &self.palette {
            if block.tile_nbt.as_ref().is_some_and(|nbt| nbt.len() > MAX_TILE_NBT) {
                return None;
            }
        }
        for entity in &self.entities {
            let inside = entity.pos.iter().zip(self.size).all(|(value, side)| *value >= 0.0 && *value < f64::from(side));
            let hanging = entity.hanging_pos.iter().zip(self.size).all(|(value, side)| *value >= 0 && *value < side);
            if !inside || !hanging {
                return None;
            }
        }
        Some(())
    }
}

/// A stored snapshot's key, kind and size: everything the library lists.
#[derive(Clone, Debug)]
pub struct Info {
    pub key: Key,
    pub kind: Kind,
    pub size: [i32; 3],
}

fn read_header(reader: &mut Reader<'_>) -> Option<Option<Header>> {
    Some(match reader.u8()? {
        0 => None,
        1 => Some(Header {
            owner: u128::from_le_bytes(reader.take(16)?.try_into().ok()?),
            owner_name: reader.text()?,
            created: i64::from_le_bytes(reader.take(8)?.try_into().ok()?),
            name: reader.text()?,
            allow_creative: reader.u8()? != 0,
            can_rotate: reader.u8()? != 0,
            can_excavate: reader.u8()? != 0,
        }),
        _ => return None,
    })
}

fn put_block(out: &mut Vec<u8>, block: &SchematicBlock) {
    out.push(block.kind as u8);
    put_text(out, &block.state);
    out.push(u8::from(block.is_flowing));
    put_u16(out, block.required_offsets.len() as u16);
    for pos in &block.required_offsets {
        for value in pos {
            put_i32(out, *value);
        }
    }
    put_u16(out, block.ignored_properties.len() as u16);
    for name in &block.ignored_properties {
        put_text(out, name);
    }
    match &block.tile_nbt {
        Some(nbt) => {
            out.push(1);
            put_blob(out, nbt);
        }
        None => out.push(0),
    }
    put_u32(out, block.deferred.len() as u32);
    for stack in &block.deferred {
        put_i32(out, stack.slot);
        out.push(stack.side as u8);
        put_blob(out, &stack.nbt);
    }
    out.push(block.tile_rotation);
    put_text(out, &block.place_block);
    put_u16(out, block.update_offsets.len() as u16);
    for pos in &block.update_offsets {
        for value in pos {
            put_i32(out, *value);
        }
    }
    put_u16(out, block.replaceable.len() as u16);
    for name in &block.replaceable {
        put_text(out, name);
    }
}

/// One palette entry as bytes, for `ItemSchematicSingle`'s `custom_data.schematic`.
pub fn encode_block(block: &SchematicBlock) -> Vec<u8> {
    let mut out = Vec::new();
    put_block(&mut out, block);
    out
}

/// The palette index of `block`, adding it when its content is new. None when a new entry would
/// exceed [`MAX_PALETTE`]: a scan that meets it fails the save instead of writing air
/// (BCCE `Blueprint` palette limit).
pub fn palette_index(
    palette: &mut Vec<SchematicBlock>,
    known: &mut BTreeMap<Vec<u8>, u16>,
    block: SchematicBlock,
) -> Option<u16> {
    let content = encode_block(&block);
    if let Some(index) = known.get(&content) {
        return Some(*index);
    }
    if palette.len() >= MAX_PALETTE {
        return None;
    }
    let index = u16::try_from(palette.len()).ok()?;
    known.insert(content, index);
    palette.push(block);
    Some(index)
}

pub fn decode_block(bytes: &[u8]) -> Option<SchematicBlock> {
    let mut reader = Reader { bytes, at: 0 };
    let block = read_block(&mut reader)?;
    (reader.at == bytes.len()).then_some(block)
}

fn read_block(reader: &mut Reader<'_>) -> Option<SchematicBlock> {
    let kind = match reader.u8()? {
        0 => BlockKind::Air,
        1 => BlockKind::Default,
        2 => BlockKind::Fluid,
        _ => return None,
    };
    let state = reader.text()?;
    let is_flowing = reader.u8()? != 0;
    let mut required_offsets = Vec::new();
    for _ in 0..reader.u16()? {
        required_offsets.push([reader.i32()?, reader.i32()?, reader.i32()?]);
    }
    let mut ignored_properties = Vec::new();
    for _ in 0..reader.u16()? {
        ignored_properties.push(reader.text()?);
    }
    let tile_nbt = match reader.u8()? {
        0 => None,
        1 => Some(reader.blob()?),
        _ => return None,
    };
    let mut deferred = Vec::new();
    for _ in 0..reader.u32()? {
        deferred.push(super::schematic::DeferredStack {
            slot: reader.i32()?,
            side: reader.u8()? as i8,
            nbt: reader.blob()?,
        });
    }
    let tile_rotation = reader.u8()?;
    let place_block = reader.text()?;
    let mut update_offsets = Vec::new();
    for _ in 0..reader.u16()? {
        update_offsets.push([reader.i32()?, reader.i32()?, reader.i32()?]);
    }
    let mut replaceable = Vec::new();
    for _ in 0..reader.u16()? {
        replaceable.push(reader.text()?);
    }
    Some(SchematicBlock {
        kind,
        state,
        is_flowing,
        required_offsets,
        ignored_properties,
        tile_nbt,
        deferred,
        tile_rotation,
        place_block,
        update_offsets,
        replaceable,
    })
}

fn put_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn put_blob(out: &mut Vec<u8>, bytes: &[u8]) {
    put_u32(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}
fn put_text(out: &mut Vec<u8>, text: &str) {
    put_u16(out, text.len() as u16);
    out.extend_from_slice(text.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<String> {
        let len = self.u16()? as usize;
        String::from_utf8(self.take(len)?.to_vec()).ok()
    }
    fn blob(&mut self) -> Option<Vec<u8>> {
        let len = self.u32()? as usize;
        Some(self.take(len)?.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        let mut snapshot = Snapshot::blueprint([3, 2, 5], 2);
        let stairs = SchematicBlock {
            kind: BlockKind::Default,
            state: "minecraft:oak_stairs[facing=north,half=bottom,shape=straight]".into(),
            is_flowing: false,
            required_offsets: vec![[0, -1, 0]],
            ignored_properties: Vec::new(),
            tile_nbt: None,
            deferred: Vec::new(),
            tile_rotation: 0,
            place_block: "minecraft:oak_stairs".into(),
            update_offsets: vec![[0, 0, 0]],
            replaceable: Vec::new(),
        };
        snapshot.palette.push(stairs);
        snapshot.set_palette_index([1, 1, 2], 1);
        snapshot.set_palette_index([2, 0, 4], 1);
        snapshot.compute_key();
        snapshot
    }

    #[test]
    fn round_trip_non_cubic() {
        let original = sample();
        let bytes = original.to_bytes();
        let read = Snapshot::from_bytes(&bytes).expect("valid snapshot");
        assert_eq!(read, original);
        assert_eq!(read.size, [3, 2, 5]);
        assert!(read.filled([2, 0, 4]));
        assert!(!read.filled([0, 0, 0]));
    }

    #[test]
    fn round_trip_template_and_empty() {
        let mut template = Snapshot::template([1, 1, 1], 0);
        template.set_filled([0, 0, 0], true);
        template.compute_key();
        assert_eq!(Snapshot::from_bytes(&template.to_bytes()).unwrap(), template);
        let empty = Snapshot::blueprint([2, 3, 1], 4);
        assert_eq!(Snapshot::from_bytes(&empty.to_bytes()).unwrap(), empty);
    }

    #[test]
    fn key_ignores_the_header_but_not_the_content() {
        let mut a = sample();
        a.key.header = Some(Header { name: "a".into(), ..Header::default() });
        let mut b = a.clone();
        b.key.header = Some(Header { name: "b".into(), ..Header::default() });
        b.compute_key();
        assert_eq!(a.key.hash, b.key.hash);
        let mut c = sample();
        c.set_palette_index([0, 0, 0], 1);
        c.compute_key();
        assert_ne!(a.key.hash, c.key.hash);
    }

    #[test]
    fn four_quarter_turns_return_the_original() {
        let original = sample();
        for turns in 0..4 {
            let turned = original.rotated(turns);
            let back = turned.rotated(rotate::invert(turns));
            assert_eq!(back.size, original.size, "turns={turns}");
            assert_eq!(back.data, original.data, "turns={turns}");
            assert_eq!(back.key.hash, original.key.hash, "turns={turns}");
        }
        let east = original.rotated(1);
        assert_eq!(east.size, [5, 2, 3]);
        assert!(east.filled([2, 1, 1]));
        assert!(east.filled([0, 0, 2]));
    }

    #[test]
    fn max_size_is_bounded() {
        assert!(valid_size([512, 8, 512]));
        assert!(!valid_size([513, 1, 1]));
        assert!(!valid_size([512, 512, 9]));
        assert!(!valid_size([0, 1, 1]));
    }
}
