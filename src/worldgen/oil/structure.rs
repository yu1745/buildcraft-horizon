//! The oil well as a Horizon structure type. `find_generation_point` lays a well out with `oilgen`
//! (one piece a shape); the engine then calls each piece's `post_process` once for every chunk the
//! piece's box touches, and the piece writes only what falls in that chunk.
#![allow(dead_code)]

use super::oilgen::{self as generator, Shape};
use mod_api::{
    BlockKey, BlockMetadata, BlockState, BoundingBox, Compound, FoundStructure, GenerationContext,
    HeightmapType, PieceContext, StateConstraint, StructureError, StructurePiece, StructureType,
    Tag,
};
use std::collections::HashMap;
use std::sync::Arc;

pub type Pos = [i32; 3];

/// The structure definition's own keys (`data/<ns>/worldgen/structure/<name>.json`).
pub const RATE: &str = "buildcraft:rate";
pub const BIOME_BONUS: &str = "buildcraft:biome_bonus";
pub const WELLS: &str = "buildcraft:wells";
pub const LAKES: &str = "buildcraft:lakes";
pub const EXCESSIVE: &str = "buildcraft:excessive";
pub const SPOUTS: &str = "buildcraft:spouts";
pub const SPRING: &str = "buildcraft:spring";

/// Any NBT number, as the JSON-to-NBT conversion typed it (byte, short, int, long, float, double).
fn number(tag: &Tag) -> Option<f64> {
    Some(match tag {
        Tag::Byte(value) => f64::from(*value),
        Tag::Short(value) => f64::from(*value),
        Tag::Int(value) => f64::from(*value),
        Tag::Long(value) => *value as f64,
        Tag::Float(bits) => f64::from(f32::from_bits(*bits)),
        Tag::Double(bits) => f64::from_bits(*bits),
        _ => return None,
    })
}

/// A compound's field by a plain name.
fn field<'a>(compound: &'a Compound, key: &str) -> Option<&'a Tag> {
    compound.get(&key.into())
}

/// The definition's `Settings`: BCCE's stock values wherever the JSON says nothing.
fn settings(config: &Tag) -> generator::Settings {
    let oil = crate::config::oil();
    let get = |key: &str| config.get(key).and_then(number);
    let flag = |key: &str| get(key).is_some_and(|value| value != 0.0);
    let height = |key: &str, default: i32| {
        get(key)
            .map(|v| (v as i32).clamp(0, 320))
            .unwrap_or(default)
    };
    let mut settings = generator::Settings {
        rate: get(RATE).unwrap_or(0.3) * oil.multiplier,
        biome_bonus: get(BIOME_BONUS).unwrap_or(1.0),
        wells: get(WELLS).is_none_or(|value| value != 0.0),
        lakes: flag(LAKES),
        spouts: oil.spouts && get(SPOUTS).is_none_or(|value| value != 0.0),
        spring: get(SPRING).is_none_or(|value| value != 0.0),
        large: get("buildcraft:large").unwrap_or(0.04).clamp(0.0, 100.0),
        medium: get("buildcraft:medium").unwrap_or(0.1).clamp(0.0, 100.0),
        small: get("buildcraft:small").unwrap_or(2.0).clamp(0.0, 100.0),
        small_spout: if oil.small != (6, 12) { oil.small } else { (
            height("buildcraft:small_min", oil.small.0),
            height("buildcraft:small_max", oil.small.1),
        ) },
        large_spout: if oil.large != (10, 20) { oil.large } else { (
            height("buildcraft:large_min", oil.large.0),
            height("buildcraft:large_max", oil.large.1),
        ) },
        excessive: None,
    };
    if let Some(Tag::Compound(excessive)) = config.get(EXCESSIVE)
        && let (Some(scale), Some(threshold)) = (
            field(excessive, "noise_scale").and_then(number),
            field(excessive, "noise_threshold").and_then(number),
        )
    {
        settings.excessive = Some((scale.clamp(0.0, 1.0), threshold.clamp(0.0, 1.0)));
    }
    settings
}

/// The part of `bounds` inside `by`, if any.
fn clip(bounds: &BoundingBox, by: &BoundingBox) -> Option<(Pos, Pos)> {
    generator::clip(bounds.min, bounds.max, by.min, by.max)
}

/// `OilStructure.canReplaceForOil`.
fn replaceable(
    cache: &mut HashMap<BlockState, bool>,
    context: &mut dyn PieceContext,
    pos: Pos,
) -> bool {
    let Some(state) = context.block(pos) else {
        return false;
    };
    if let Some(known) = cache.get(&state) {
        return *known;
    }
    let name = context
        .metadata()
        .name(state.block())
        .map(str::to_owned)
        .ok();
    let verdict = match name.as_deref().and_then(|name| name.split_once(':')) {
        // Air is `minecraft:air`, `cave_air` or `void_air`: BCCE takes it.
        Some(("minecraft", "air" | "cave_air" | "void_air")) => true,
        Some((namespace, path)) => generator::can_replace(namespace, path),
        None => context.is_air(state),
    };
    cache.insert(state, verdict);
    verdict
}

fn named(context: &mut dyn PieceContext, pos: Pos, block: &str) -> bool {
    context.block(pos).is_some_and(|state| {
        context
            .metadata()
            .name(state.block())
            .is_ok_and(|name| name == block)
    })
}

// a397cae maps PieceContext::set_block to legacy::write_block, which
// schedules a delay-0 tick for the fluid it reads after the write.
fn set_oil(
    cache: &mut HashMap<BlockState, bool>,
    context: &mut dyn PieceContext,
    pos: Pos,
    oil: BlockState,
) -> bool {
    replaceable(cache, context, pos) && context.set_block(pos, oil)
}

/// A sphere's or a tube's part in this chunk: `GenByPredicate.generateWithin`.
fn place_shape(
    cache: &mut HashMap<BlockState, bool>,
    context: &mut dyn PieceContext,
    shape: &Shape,
    oil: BlockState,
) -> u64 {
    let (min, max) = generator::bounds(shape, 0, 0);
    let Some((min, max)) = clip(&BoundingBox::new(min, max), &context.chunk_box()) else {
        return 0;
    };
    let mut written = 0;
    for x in min[0]..=max[0] {
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                if generator::predicate(shape, [x, y, z]) && set_oil(cache, context, [x, y, z], oil)
                {
                    written += 1;
                }
            }
        }
    }
    written
}

/// The states a piece writes.
#[derive(Clone, Copy, Debug)]
struct States {
    spout: BlockState,
    air: BlockState,
    spring: BlockState,
}

/// One shape of a well as the engine holds it.
#[derive(Debug)]
struct Piece {
    shape: Shape,
    bounds: BoundingBox,
    /// BCCE's spring `count`: the well's whole, on every piece of it.
    total: i32,
    /// The world's block Y range, for a surface pattern's box.
    range: (i32, i32),
    states: States,
}

impl Piece {
    fn new(shape: Shape, total: i32, range: (i32, i32), states: States) -> Self {
        let (min, max) = generator::bounds(&shape, range.0, range.1);
        Self {
            shape,
            bounds: BoundingBox::new(min, max),
            total,
            range,
            states,
        }
    }

    fn triple(tag: &Compound, key: &str) -> Result<Pos, StructureError> {
        match field(tag, key) {
            Some(Tag::IntArray(values)) if values.len() == 3 => {
                Ok([values[0], values[1], values[2]])
            }
            _ => Err(StructureError(format!("missing or invalid saved {key}"))),
        }
    }

    fn number(tag: &Compound, key: &str) -> Result<i32, StructureError> {
        match field(tag, key).and_then(number) {
            Some(value) if value.fract() == 0.0 && value.abs() <= f64::from(i32::MAX) => {
                Ok(value as i32)
            }
            _ => Err(StructureError(format!("missing or invalid saved {key}"))),
        }
    }

    fn put(tag: &mut Compound, key: &str, value: Pos) {
        tag.insert(key.into(), Tag::IntArray(value.to_vec()));
    }

    /// The shape, the spring's count and the Y range back from a saved tag.
    fn load(tag: &Compound) -> Result<(Shape, i32, (i32, i32)), StructureError> {
        let kind = match field(tag, "Kind") {
            Some(Tag::String(kind)) => kind
                .to_string()
                .map_err(|error| StructureError(format!("{error:?}")))?,
            _ => return Err(StructureError("missing saved Kind".into())),
        };
        let shape = match kind.as_str() {
            "surface" => {
                let (start, size) = (Self::triple(tag, "Start")?, Self::number(tag, "Size")?);
                let cells = match field(tag, "Pattern") {
                    Some(Tag::ByteArray(cells))
                        if (1..=89).contains(&size) && cells.len() == (size * size) as usize =>
                    {
                        cells
                    }
                    _ => return Err(StructureError("missing or invalid saved Pattern".into())),
                };
                Shape::Surface {
                    start: [start[0], start[2]],
                    size: size as usize,
                    pattern: cells.iter().map(|cell| *cell != 0).collect(),
                    depth: Self::number(tag, "Depth")?,
                    spot: Self::number(tag, "Spot")?,
                }
            }
            "sphere" => Shape::Sphere {
                center: Self::triple(tag, "Center")?,
                radius: Self::number(tag, "Radius")?,
            },
            "tube" => Shape::Tube {
                center: Self::triple(tag, "Center")?,
                length: Self::number(tag, "Length")?,
                radius: Self::number(tag, "Radius")?,
            },
            "spout" => Shape::Spout {
                start: Self::triple(tag, "Start")?,
                radius: Self::number(tag, "Radius")?,
                height: Self::number(tag, "Height")?,
                top: Self::number(tag, "Top")?,
            },
            "spring" => Shape::Spring {
                pos: Self::triple(tag, "Pos")?,
            },
            _ => return Err(StructureError(format!("unknown saved Kind {kind}"))),
        };
        Ok((
            shape,
            Self::number(tag, "Total")?,
            (Self::number(tag, "Min")?, Self::number(tag, "Max")?),
        ))
    }
}

impl StructurePiece for Piece {
    fn bounding_box(&self) -> BoundingBox {
        self.bounds
    }

    /// `OilStructure.generate(world, chunk)`: the shape's part in this chunk.
    fn post_process(&self, context: &mut dyn PieceContext) -> Result<(), StructureError> {
        let cache = &mut HashMap::new();
        match &self.shape {
            Shape::Surface {
                start,
                size,
                pattern,
                depth,
                spot,
            } => {
                let Some((min, max)) = clip(&self.bounds, &context.chunk_box()) else {
                    return Ok(());
                };
                for x in min[0]..=max[0] {
                    for z in min[2]..=max[2] {
                        let (px, pz) = (x - start[0], z - start[1]);
                        if !pattern[(px * *size as i32 + pz) as usize] {
                            continue;
                        }
                        // WORLD_SURFACE may include plants from an adjacent chunk that
                        // decorated first. In seed 25890 this lifted two sources by one
                        // compared with BCCE. Keep the fluid surface and skip decoration.
                        let Some(mut h) = context.height(HeightmapType::MotionBlocking, x, z)
                            .map(|top| top - 1)
                        else {
                            continue;
                        };
                        for _ in 0..5 {
                            if !named(context, [x, h, z], "minecraft:cactus") {
                                break;
                            }
                            h -= 1;
                        }
                        if h > spot + generator::MAX_SURFACE_RISE
                            || !(0..5).all(|dy| replaceable(cache, context, [x, h + dy, z]))
                        {
                            continue;
                        }
                        for dy in 0..5 {
                            context.set_block([x, h + dy, z], self.states.air);
                        }
                        for dy in 0..*depth {
                            set_oil(cache, context, [x, h - dy, z], self.states.spout);
                        }
                    }
                }
            }
            shape @ (Shape::Sphere { .. } | Shape::Tube { .. }) => {
                place_shape(cache, context, shape, self.states.spout);
            }
            spout @ Shape::Spout { .. } => {
                for tube in generator::spout_tubes(spout) {
                    place_shape(cache, context, &tube, self.states.spout);
                }
            }
            Shape::Spring { pos } => {
                // Up and out of the bedrock floor: BCCE stops at the first block that is none.
                let mut at = *pos;
                let limit = (pos[1] + 16).min(self.range.1);
                while at[1] < limit && named(context, at, "minecraft:bedrock") {
                    at[1] += 1;
                }
                if !replaceable(cache, context, at) || !context.chunk_box().is_inside(at) {
                    return Ok(());
                }
                if context.set_block(at, self.states.spring) {
                    // `WorldGenLevel.setBlockEntity`: the saved block entity, its type id first.
                    let mut tag = Compound::new();
                    tag.insert(
                        "id".into(),
                        Tag::String(super::super::spring::ENTITY.into()),
                    );
                    tag.insert("totalSources".into(), Tag::Int(self.total));
                    context.block_entity(at, tag);
                }
            }
        }
        Ok(())
    }

    fn add_additional_save_data(&self, tag: &mut Compound) {
        tag.insert("Kind".into(), Tag::String(self.shape.name().into()));
        match &self.shape {
            Shape::Surface {
                start,
                size,
                pattern,
                depth,
                spot,
            } => {
                Self::put(tag, "Start", [start[0], 0, start[1]]);
                tag.insert("Size".into(), Tag::Int(*size as i32));
                tag.insert(
                    "Pattern".into(),
                    Tag::ByteArray(pattern.iter().map(|cell| u8::from(*cell)).collect()),
                );
                tag.insert("Depth".into(), Tag::Int(*depth));
                tag.insert("Spot".into(), Tag::Int(*spot));
            }
            Shape::Sphere { center, radius } => {
                Self::put(tag, "Center", *center);
                tag.insert("Radius".into(), Tag::Int(*radius));
            }
            Shape::Tube {
                center,
                length,
                radius,
            } => {
                Self::put(tag, "Center", *center);
                tag.insert("Length".into(), Tag::Int(*length));
                tag.insert("Radius".into(), Tag::Int(*radius));
            }
            Shape::Spout {
                start,
                radius,
                height,
                top,
            } => {
                Self::put(tag, "Start", *start);
                tag.insert("Radius".into(), Tag::Int(*radius));
                tag.insert("Height".into(), Tag::Int(*height));
                tag.insert("Top".into(), Tag::Int(*top));
            }
            Shape::Spring { pos } => Self::put(tag, "Pos", *pos),
        }
        tag.insert("Total".into(), Tag::Int(self.total));
        tag.insert("Min".into(), Tag::Int(self.range.0));
        tag.insert("Max".into(), Tag::Int(self.range.1));
    }
}

/// `buildcraft:oil_well`: every structure definition of the data pack shares this one type.
pub struct OilWell {
    pub spout: BlockKey,
    pub air: BlockKey,
    pub spring: BlockKey,
}

impl OilWell {
    /// The three states a piece writes, resolved against the metadata a worker lends.
    fn states(metadata: &dyn BlockMetadata, keys: &Self) -> Option<States> {
        let spout = BlockState::of(metadata, keys.spout, &[StateConstraint::new("level", "0")])
            .or_else(|_| BlockState::of(metadata, keys.spout, &[]))
            .ok()?;
        let air = BlockState::of(metadata, keys.air, &[]).ok()?;
        let spring = BlockState::of(
            metadata,
            keys.spring,
            &[StateConstraint::new("type", "oil")],
        )
        .ok()?;
        Some(States { spout, air, spring })
    }
}

impl StructureType for OilWell {
    /// `OilGenerator.getStructures` for the chunk: a start, or nothing.
    fn find_generation_point(&self, context: &mut dyn GenerationContext) -> Option<FoundStructure> {
        if !crate::config::oil().enabled {
            return None;
        }
        let config = context.config();
        let settings = settings(&config);
        let chunk = context.chunk();
        let seed = context.seed();
        let mut rand = generator::chunk_random(seed, chunk.x, chunk.z, generator::MAGIC);
        let x = chunk.x * 16 + 8 + rand.next_int(16);
        let z = chunk.z * 16 + 8 + rand.next_int(16);
        let kind = generator::decide(
            &settings,
            || rand.next_double(),
            generator::bonus(&settings, seed, x, z),
        )?;
        // The engine's own test of the definition's `biomes`, at the quart of the answer's
        // position, made first: nothing is laid out for a chunk it would be dropped in.
        let sea_level = context.sea_level();
        if !context.column_has_valid_biome(x, z, sea_level, sea_level) {
            return None;
        }
        // The worker has no Host for resolving opaque BiomeIds. The bundled
        // definitions each match exactly one biome, checked above by the engine.
        let biome = match config.get("buildcraft:biome") {
            Some(Tag::String(id)) => id.to_string().ok(),
            _ => None,
        };
        if !crate::config::oil_allowed("minecraft:overworld", biome.as_deref()) {
            return None;
        }
        let (min_y, max_y) = (context.min_y(), context.max_y());
        let states = Self::states(context.metadata(), self)?;
        // BCCE asks its generator's base height wherever it needs a surface: the same here.
        let well = generator::well(
            kind,
            x,
            z,
            &mut rand,
            sea_level,
            min_y,
            max_y,
            &settings,
            |x, z| context.base_height(x, z, HeightmapType::WorldSurfaceWg),
        );
        let pieces = well
            .shapes
            .into_iter()
            .map(|shape| {
                Arc::new(Piece::new(shape, well.oil, (min_y, max_y), states))
                    as Arc<dyn StructurePiece>
            })
            .collect();
        Some(FoundStructure {
            // Sea level: where BCCE reads the well's biome.
            position: [x, sea_level, z],
            pieces,
        })
    }

    fn load_piece(
        &self,
        metadata: &dyn BlockMetadata,
        tag: &Compound,
    ) -> Result<Arc<dyn StructurePiece>, StructureError> {
        let states = Self::states(metadata, self)
            .ok_or_else(|| StructureError("oil, air or the spring is no block".into()))?;
        let (shape, total, range) = Piece::load(tag)?;
        Ok(Arc::new(Piece::new(shape, total, range, states)))
    }
}
