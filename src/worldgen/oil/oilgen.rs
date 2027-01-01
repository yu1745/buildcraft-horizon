//! BCCE's oil generator (`OilGenerator`, `OilStructure`, `OilTerrainPaths`) as pure functions of
//! (seed, chunk): which chunk holds a well of what kind, and the shapes the well is made of.
//! Nothing here touches the game, so `tests/host.sh` runs it on the host.
//!
//! Biomes are not read here. BCCE asks the biome at the well and branches on it (surface-deposit
//! biomes, "excessive" biomes); the port moves that into the data pack: one structure definition
//! per biome class, each carrying its own `Settings`, and the engine tests the definition's
//! `biomes` against the returned position, at the quart BCCE samples.
#![allow(dead_code)]

/// `OilGenerator.MAGIC_GEN_NUMBER`.
pub const MAGIC: i64 = 0xD0_46_B4_E4_0C_7D_07_CF_u64 as i64;

/// BCCE's surface oil never climbs more than this above the height at the well's own spot.
pub const MAX_SURFACE_RISE: i32 = 4;

/// `java.util.Random`: a 48-bit LCG, drawn from exactly as BCCE draws from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaRandom(i64);

const MULTIPLIER: i64 = 0x5DEECE66D;
const ADDEND: i64 = 0xB;
const MASK: i64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        Self((seed ^ MULTIPLIER) & MASK)
    }

    /// `next(bits)` for 1..=32.
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND) & MASK;
        ((self.0 as u64) >> (48 - bits)) as i32
    }

    /// `nextInt(bound)` for a positive bound.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }

    pub fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    pub fn next_float(&mut self) -> f32 {
        (self.next(24) as u32 as f32) / (1u32 << 24) as f32
    }

    pub fn next_double(&mut self) -> f64 {
        ((i64::from(self.next(26)) << 27) + i64::from(self.next(27))) as f64 * 2f64.powi(-53)
    }
}

/// `RandUtil.createRandomForChunk(worldSeed, chunkX, chunkZ, magicNumber)`. Java's `>>` binds
/// looser than `+`, so its `nextLong() >> 2 + 1L` is a shift by three.
pub fn chunk_random(seed: i64, chunk_x: i32, chunk_z: i32, magic: i64) -> JavaRandom {
    let mut world = JavaRandom::new(seed);
    let x_seed = world.next_long() >> 3;
    let z_seed = world.next_long() >> 3;
    let chunk = x_seed
        .wrapping_mul(i64::from(chunk_x))
        .wrapping_add(z_seed.wrapping_mul(i64::from(chunk_z)));
    JavaRandom::new((chunk ^ seed) ^ magic)
}

const PERMUTATION: [u16; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69,
    142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219,
    203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230,
    220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76,
    132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173,
    186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206,
    59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163,
    70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162,
    241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141,
    128, 195, 78, 66, 215, 61, 156, 180,
];
const GRADIENTS: [[f64; 2]; 12] = [
    [1.0, 1.0],
    [-1.0, 1.0],
    [1.0, -1.0],
    [-1.0, -1.0],
    [1.0, 0.0],
    [-1.0, 0.0],
    [1.0, 0.0],
    [-1.0, 0.0],
    [0.0, 1.0],
    [0.0, -1.0],
    [0.0, 1.0],
    [0.0, -1.0],
];

/// `buildcraft.lib.delta.SimplexNoise.noise(xin, yin)`: Gustavson's 2D simplex noise over BC's
/// fixed permutation, in [-1, 1].
pub fn simplex(xin: f64, yin: f64) -> f64 {
    let f2 = 0.5 * (3.0f64.sqrt() - 1.0);
    let g2 = (3.0 - 3.0f64.sqrt()) / 6.0;
    // `fastfloor`: Java's `(int)` cast truncates, so a value below its truncation is one less.
    fn fastfloor(x: f64) -> i32 {
        let xi = x as i32;
        if x < f64::from(xi) { xi - 1 } else { xi }
    }
    let s = (xin + yin) * f2;
    let i = fastfloor(xin + s);
    let j = fastfloor(yin + s);
    let t = f64::from(i + j) * g2;
    let x0 = xin - (f64::from(i) - t);
    let y0 = yin - (f64::from(j) - t);
    let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
    let x1 = x0 - f64::from(i1) + g2;
    let y1 = y0 - f64::from(j1) + g2;
    let x2 = x0 - 1.0 + 2.0 * g2;
    let y2 = y0 - 1.0 + 2.0 * g2;
    let (ii, jj) = ((i & 255) as usize, (j & 255) as usize);
    // `perm[i] = p[i & 255]`, so a doubled index needs no wrap.
    let perm = |index: usize| usize::from(PERMUTATION[index & 255]);
    let corner = |gradient: usize, x: f64, y: f64| {
        let mut t = 0.5 - x * x - y * y;
        if t < 0.0 {
            0.0
        } else {
            t *= t;
            t * t * (GRADIENTS[gradient][0] * x + GRADIENTS[gradient][1] * y)
        }
    };
    let gi0 = perm(ii + perm(jj)) % 12;
    let gi1 = perm(ii + i1 as usize + perm(jj + j1 as usize)) % 12;
    let gi2 = perm(ii + 1 + perm(jj + 1)) % 12;
    70.0 * (corner(gi0, x0, y0) + corner(gi1, x1, y1) + corner(gi2, x2, y2))
}

/// BCCE's `GenType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Large,
    Medium,
    Lake,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Large => "large",
            Kind::Medium => "medium",
            Kind::Lake => "lake",
        }
    }
}

/// What one structure definition says (BCCE's `OilFeatureConfiguration`, cut by biome): the JSON
/// of `data/<ns>/worldgen/structure/<name>.json` minus the fields the engine reads itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// `oilWellGenerationRate` (BCCE's stock data pack: 0.3) times the config's multiplier.
    pub rate: f64,
    /// 3.0 in a surface-deposit biome, 1.0 elsewhere.
    pub biome_bonus: f64,
    /// `LARGE` and `MEDIUM` may start under this definition.
    pub wells: bool,
    /// `LARGE` and `MEDIUM` are rolled but left to the well definition; a `LAKE` may start here.
    pub lakes: bool,
    /// This definition's one `excessiveBiomes` entry: its noise scale and threshold.
    pub excessive: Option<(f64, f64)>,
    pub large: f64,
    pub medium: f64,
    pub small: f64,
    pub spouts: bool,
    pub small_spout: (i32, i32),
    pub large_spout: (i32, i32),
    pub spring: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rate: 0.3,
            biome_bonus: 1.0,
            wells: true,
            lakes: false,
            excessive: None,
            large: 0.04,
            medium: 0.1,
            small: 2.0,
            spouts: true,
            small_spout: (6, 12),
            large_spout: (10, 20),
            spring: true,
        }
    }
}

/// The multiplier of every probability at (`x`, `z`): the biome bonus times the rate, times 30
/// where the "excessive" noise of this definition's biome is over its threshold.
pub fn bonus(settings: &Settings, seed: i64, x: i32, z: i32) -> f64 {
    let mut bonus = settings.biome_bonus * settings.rate;
    if let Some((scale, threshold)) = settings.excessive {
        let mut offsets = JavaRandom::new(seed);
        let range = 500_000;
        let x_offset = offsets.next_int(range) - range / 2;
        let z_offset = offsets.next_int(range) - range / 2;
        let noise = simplex(
            (i64::from(x) + i64::from(x_offset)) as f64 * scale,
            (i64::from(z) + i64::from(z_offset)) as f64 * scale,
        );
        if noise > threshold {
            bonus *= 30.0;
        }
    }
    bonus
}

/// BCCE's chain: `LARGE`, else `MEDIUM`, else (surface-deposit biomes) `LAKE`. `draw` is the
/// chunk's `nextDouble`, so the well and the lake definition of one biome read the same draws:
/// a definition without wells hands a winning first or second one to the definition with them.
pub fn decide(settings: &Settings, mut draw: impl FnMut() -> f64, bonus: f64) -> Option<Kind> {
    if bonus <= 0.0 {
        return None;
    }
    let large = draw() * 100.0 <= settings.large * bonus;
    if settings.wells && large {
        return Some(Kind::Large);
    }
    let medium = draw() * 100.0 <= settings.medium * bonus;
    if settings.wells && medium {
        return Some(Kind::Medium);
    }
    // BCCE's chain stops at a well: the chunk is the well definition's, never a lake's too.
    if large || medium || !settings.lakes {
        return None;
    }
    (draw() * 100.0 <= settings.small * bonus).then_some(Kind::Lake)
}

/// One `OilStructure` of a well, in world blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    /// `PatternTerrainHeight`: oil `depth` blocks deep at the surface, five blocks cleared above
    /// it, where `pattern` says (row-major, `size` by `size`, from `start` in x/z). `spot` is the
    /// surface at the well's own spot: a column reaching more than [`MAX_SURFACE_RISE`] above it
    /// keeps its terrain.
    Surface {
        start: [i32; 2],
        size: usize,
        pattern: Vec<bool>,
        depth: i32,
        spot: i32,
    },
    /// `GenByPredicate` around `center`.
    Sphere { center: [i32; 3], radius: i32 },
    /// `createTube` along y: a cylinder of `radius`, from `center.y` up `length` blocks.
    Tube {
        center: [i32; 3],
        length: i32,
        radius: i32,
    },
    /// `Spout`: the column from the sphere up to the ground (`top`), then a geyser `height` tall.
    Spout {
        start: [i32; 3],
        radius: i32,
        height: i32,
        top: i32,
    },
    /// `Spring`: the spring block at the bottom of the world.
    Spring { pos: [i32; 3] },
}

impl Shape {
    /// Its name in a saved piece.
    pub fn name(&self) -> &'static str {
        match self {
            Shape::Surface { .. } => "surface",
            Shape::Sphere { .. } => "sphere",
            Shape::Tube { .. } => "tube",
            Shape::Spout { .. } => "spout",
            Shape::Spring { .. } => "spring",
        }
    }
}

/// The start of one well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Well {
    pub kind: Kind,
    /// (`x`, sea level - 1, `z`): BCCE's tendril centre and where its biome is read.
    pub center: [i32; 3],
    pub shapes: Vec<Shape>,
    /// BCCE's `count` for the spring: every oil block the shapes would hold.
    pub oil: i32,
}

/// Every block position a shape may write, as BCCE's `Box` gives it (inclusive on both ends).
pub fn bounds(shape: &Shape, min_y: i32, max_y: i32) -> ([i32; 3], [i32; 3]) {
    match *shape {
        Shape::Surface { start, size, .. } => (
            [start[0], min_y, start[1]],
            [
                start[0] + size as i32 - 1,
                max_y,
                start[1] + size as i32 - 1,
            ],
        ),
        Shape::Sphere { center, radius } => (
            [center[0] - radius, center[1] - radius, center[2] - radius],
            [center[0] + radius, center[1] + radius, center[2] + radius],
        ),
        Shape::Tube {
            center,
            length,
            radius,
        } => (
            [center[0] - radius, center[1], center[2] - radius],
            [center[0] + radius, center[1] + length, center[2] + radius],
        ),
        Shape::Spout { start, radius, .. } => (
            [start[0] - radius, start[1], start[2] - radius],
            [start[0] + radius, max_y, start[2] + radius],
        ),
        // BCCE's own box for the spring is the one block; the engine only calls a piece for a
        // chunk its box touches, and the world's floor (`min_y`) is below what a chunk may write,
        // so the box runs up through where the spring may come to rest.
        Shape::Spring { pos } => (pos, [pos[0], (pos[1] + 16).min(max_y), pos[2]]),
    }
}

/// The cylinders of a spout, in BCCE's order: from the sphere up to the ground, then one of each
/// radius from the spout's own down to 0, each standing on the top of the last.
pub fn spout_tubes(shape: &Shape) -> Vec<Shape> {
    let Shape::Spout {
        start,
        radius,
        height,
        top,
    } = *shape
    else {
        return Vec::new();
    };
    let mut tubes = vec![Shape::Tube {
        center: start,
        length: top - start[1],
        radius,
    }];
    let mut base = [start[0], top, start[2]];
    for radius in (0..=radius).rev() {
        tubes.push(Shape::Tube {
            center: base,
            length: height,
            radius,
        });
        base[1] += height;
    }
    tubes
}

/// Whether a position is inside the `GenByPredicate` shape (a sphere or a tube).
pub fn predicate(shape: &Shape, pos: [i32; 3]) -> bool {
    match *shape {
        Shape::Sphere { center, radius } => {
            let distance = |axis: usize| f64::from(pos[axis] - center[axis]);
            distance(0) * distance(0) + distance(1) * distance(1) + distance(2) * distance(2)
                <= f64::from(radius * radius) + 0.01
        }
        Shape::Tube {
            center,
            length,
            radius,
        } => {
            let dx = f64::from(pos[0] - center[0]);
            let dz = f64::from(pos[2] - center[2]);
            pos[1] >= center[1]
                && pos[1] <= center[1] + length
                && dx * dx + dz * dz <= f64::from(radius * radius)
        }
        _ => false,
    }
}

/// BCCE's `countOilBlocks`, which counts geometry, not what the ground let it replace.
pub fn count(shape: &Shape, min_y: i32, max_y: i32) -> i32 {
    match *shape {
        Shape::Surface {
            ref pattern, depth, ..
        } => pattern.iter().filter(|cell| **cell).count() as i32 * depth,
        Shape::Sphere { .. } | Shape::Tube { .. } => {
            let (min, max) = bounds(shape, min_y, max_y);
            let mut count = 0;
            for x in min[0]..=max[0] {
                for y in min[1]..=max[1] {
                    for z in min[2]..=max[2] {
                        count += i32::from(predicate(shape, [x, y, z]));
                    }
                }
            }
            count
        }
        Shape::Spout { .. } => spout_tubes(shape)
            .iter()
            .map(|tube| count(tube, min_y, max_y))
            .sum(),
        Shape::Spring { .. } => 0,
    }
}

/// `createTendril`: the lake disc, grown ring by ring where a neighbour is already oil.
fn tendril(
    center: [i32; 3],
    lake_radius: i32,
    radius: i32,
    rand: &mut JavaRandom,
    spot: i32,
) -> Shape {
    let size = (radius * 2 + 1) as i32;
    let mut pattern = vec![false; (size * size) as usize];
    let (x, z) = (radius, radius);
    let is_set = |pattern: &[bool], x: i32, z: i32| {
        if x < 0 || x >= size || z < 0 || z >= size {
            return false;
        }
        pattern[(x * size + z) as usize]
    };
    for dx in -lake_radius..=lake_radius {
        for dz in -lake_radius..=lake_radius {
            pattern[((x + dx) * size + z + dz) as usize] =
                dx * dx + dz * dz <= lake_radius * lake_radius;
        }
    }
    for w in 1..radius {
        let proba = (radius - w + 4) as f32 / (radius + 4) as f32;
        let mut fill = |rand: &mut JavaRandom, x: i32, z: i32| {
            if rand.next_float() <= proba {
                let grown = is_set(&pattern, x, z - 1)
                    || is_set(&pattern, x, z + 1)
                    || is_set(&pattern, x - 1, z)
                    || is_set(&pattern, x + 1, z);
                pattern[(x * size + z) as usize] = grown;
            }
        };
        // The ring, in Java's order and with its duplicates: every call is a draw.
        fill(rand, x, z + w);
        fill(rand, x, z - w);
        fill(rand, x + w, z);
        fill(rand, x - w, z);
        for i in 1..=w {
            for (dx, dz) in [
                (i, w),
                (i, -w),
                (w, i),
                (-w, i),
                (-i, w),
                (-i, -w),
                (w, -i),
                (-w, -i),
            ] {
                fill(rand, x + dx, z + dz);
            }
        }
    }
    let depth = if rand.next_double() < 0.5 { 1 } else { 2 };
    Shape::Surface {
        start: [center[0] - radius, center[2] - radius],
        size: size as usize,
        pattern,
        depth,
        spot,
    }
}

/// `OilGenerator.getStructures` once the kind is drawn. `surface` answers a column's noise
/// surface height (its first free y), which is where BCCE's generator stops its own queries.
pub fn well(
    kind: Kind,
    x: i32,
    z: i32,
    rand: &mut JavaRandom,
    sea_level: i32,
    min_y: i32,
    max_y: i32,
    settings: &Settings,
    mut surface: impl FnMut(i32, i32) -> i32,
) -> Well {
    let (lake_radius, tendril_radius) = match kind {
        Kind::Large => (4, 25 + rand.next_int(20)),
        Kind::Lake => (6, 25 + rand.next_int(20)),
        Kind::Medium => (2, 5 + rand.next_int(10)),
    };
    let center = [x, sea_level - 1, z];
    let mut shapes = vec![tendril(
        center,
        lake_radius,
        tendril_radius,
        rand,
        surface(x, z) - 1,
    )];
    if kind != Kind::Lake {
        let well_y = min_y + 20 + rand.next_int(10);
        let mut radius = if kind == Kind::Large {
            8 + rand.next_int(9)
        } else {
            4 + rand.next_int(4)
        };
        shapes.push(Shape::Sphere {
            center: [x, well_y, z],
            radius,
        });
        if settings.spouts {
            let (first, second) = if kind == Kind::Large {
                settings.large_spout
            } else {
                settings.small_spout
            };
            let (low, high) = (first.min(second), first.max(second));
            let height = if high == low {
                low
            } else {
                low + rand.next_int(high - low + 1)
            };
            radius = i32::from(kind == Kind::Large);
            shapes.push(Shape::Spout {
                start: [x, well_y, z],
                radius,
                height,
                top: surface(x, z) - 1,
            });
        }
        if kind == Kind::Large {
            shapes.push(Shape::Tube {
                center: [x, min_y + 1, z],
                length: (well_y - (min_y + 1)).max(0),
                radius,
            });
            if settings.spring {
                shapes.push(Shape::Spring { pos: [x, min_y, z] });
            }
        }
    }
    let oil = shapes.iter().map(|shape| count(shape, min_y, max_y)).sum();
    Well {
        kind,
        center,
        shapes,
        oil,
    }
}

/// `OilStructure.canReplaceNaturalTerrain` by block name: whether worldgen oil may take a block.
/// BCCE also asks for a block entity and the destroy speed, which a worker context does not
/// answer; none of those vanilla blocks is in the natural lists below, so they come out false.
pub fn can_replace(namespace: &str, path: &str) -> bool {
    if namespace != "minecraft" {
        return (namespace == "buildcraftenergy" && matches!(path, "oil" | "spout_oil"))
            || path.ends_with("_ore")
            || path.ends_with("_stone");
    }
    if is_protected_construction(path) {
        return false;
    }
    matches!(path, "water" | "lava" | "bubble_column")
        || (is_natural_decoration(path) && !path.ends_with("_sapling"))
        || is_natural_terrain(path)
}

pub fn is_protected_construction(path: &str) -> bool {
    path.contains("cobble")
        || path.contains("prismarine")
        || path == "sea_lantern"
        || path == "conduit"
        || path.contains("brick")
        || path.contains("planks")
        || path.contains("leaves")
        || path.contains("glass")
        || path.contains("concrete")
        || path.contains("glazed_terracotta")
        || path.contains("wool")
        || path.contains("carpet")
        || path.contains("purpur")
        || path.contains("polished")
        || path.contains("chiseled")
        || path.contains("_tiles")
        || path.contains("tiled_")
        || path.starts_with("cut_")
        || path.contains("_cut_")
        || path == "smooth_stone"
        || path.contains("quartz_block")
        || path.contains("quartz_pillar")
        || path.ends_with("_slab")
        || path.ends_with("_stairs")
        || path.ends_with("_wall")
        || path.ends_with("_fence")
        || path.ends_with("_fence_gate")
        || path.ends_with("_door")
        || path.ends_with("_trapdoor")
        || path.ends_with("_button")
        || path.ends_with("_pressure_plate")
        || path.ends_with("_sign")
        || path.ends_with("_hanging_sign")
        || path.contains("torch")
        || path.contains("rail")
        || path == "redstone_wire"
        || path == "redstone_block"
        || path == "redstone_lamp"
        || path.contains("repeater")
        || path.contains("comparator")
        || path.contains("lever")
        || path.contains("tripwire")
        || path.contains("ladder")
        || path.contains("lantern")
        || path == "chain"
        || path.contains("iron_bars")
        || path.contains("candle")
        || path.contains("scaffolding")
        || path.contains("mushroom")
}

pub fn is_natural_decoration(path: &str) -> bool {
    matches!(
        path,
        "grass"
            | "short_grass"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "lily_pad"
            | "sugar_cane"
            | "bamboo"
            | "bamboo_sapling"
            | "cactus"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "vine"
            | "glow_lichen"
            | "hanging_roots"
            | "nether_sprouts"
            | "crimson_roots"
            | "warped_roots"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "cave_vines"
            | "cave_vines_plant"
            | "small_dripleaf"
            | "big_dripleaf"
            | "big_dripleaf_stem"
            | "moss_carpet"
            | "snow"
    ) || path.ends_with("_flower")
        || path.ends_with("_tulip")
        || path.ends_with("_orchid")
        || path.ends_with("_bluet")
        || path.ends_with("_daisy")
        || path.ends_with("_cornflower")
        || path.ends_with("_rose")
        || path.ends_with("_sunflower")
        || path.ends_with("_lilac")
        || path.ends_with("_peony")
        || path.ends_with("_sapling")
}

pub fn is_natural_terrain(path: &str) -> bool {
    if path.ends_with("_ore") {
        return true;
    }
    if path.ends_with("_terracotta") && !path.contains("glazed_terracotta") {
        return true;
    }
    if path.ends_with("_stone") && path != "smooth_stone" && path != "lodestone" {
        return true;
    }
    if path.ends_with("_dirt")
        || path.ends_with("_sand")
        || path.ends_with("_gravel")
        || path.ends_with("_clay")
        || path.ends_with("_tuff")
        || path.ends_with("_basalt")
        || path.ends_with("_nylium")
        || path.ends_with("_soil")
        || path.ends_with("_ice")
        || path.ends_with("_snow")
    {
        return true;
    }
    matches!(
        path,
        "stone"
            | "deepslate"
            | "granite"
            | "diorite"
            | "andesite"
            | "tuff"
            | "calcite"
            | "dripstone_block"
            | "pointed_dripstone"
            | "dirt"
            | "grass_block"
            | "gravel"
            | "clay"
            | "sand"
            | "red_sand"
            | "sandstone"
            | "red_sandstone"
            | "terracotta"
            | "snow"
            | "snow_block"
            | "powder_snow"
            | "ice"
            | "packed_ice"
            | "blue_ice"
            | "mud"
            | "moss_block"
            | "netherrack"
            | "basalt"
            | "smooth_basalt"
            | "blackstone"
            | "soul_sand"
            | "soul_soil"
            | "crimson_nylium"
            | "warped_nylium"
            | "magma_block"
            | "end_stone"
            | "glowstone"
            | "ancient_debris"
            | "sculk"
            | "sculk_vein"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(wells: bool, lakes: bool) -> Settings {
        Settings {
            wells,
            lakes,
            ..Settings::default()
        }
    }

    /// Java `Random`'s draws, as Horizon's own adapter test pins them.
    #[test]
    fn java_random_makes_javas_draws() {
        assert_eq!(JavaRandom::new(0).next_int(100), 60);
        assert_eq!(JavaRandom::new(0).next_long(), -4962768465676381896);
        assert_eq!(
            JavaRandom::new(0).next_float().to_bits(),
            0.73096776_f32.to_bits()
        );
        assert_eq!(
            JavaRandom::new(0).next_double().to_bits(),
            0.730967787376657_f64.to_bits()
        );
        // A power of two takes one draw.
        assert_eq!(
            JavaRandom::new(12345).next_int(16),
            (i64::from(JavaRandom::new(12345).next(31)) * 16 >> 31) as i32
        );
        for seed in [1, 2, 3, i64::MAX, i64::MIN] {
            let mut random = JavaRandom::new(seed);
            for _ in 0..10_000 {
                assert!((0..7).contains(&random.next_int(7)));
            }
        }
    }

    #[test]
    fn chunk_random_depends_on_the_chunk_and_the_magic() {
        assert_eq!(chunk_random(7, 3, 9, MAGIC), chunk_random(7, 3, 9, MAGIC));
        for other in [
            chunk_random(7, 4, 9, MAGIC),
            chunk_random(7, 3, 9, 0),
            chunk_random(8, 3, 9, MAGIC),
        ] {
            assert_ne!(chunk_random(7, 3, 9, MAGIC), other);
        }
    }

    /// The same arithmetic worked through in Python (`tests/simplex_oracle.py`).
    #[test]
    fn simplex_matches_an_independent_worked_example() {
        let cases: [(f64, f64, f64); 5] = [
            (0.5, 0.25, -0.6471486502994073),
            (123.456, -789.012, 0.5711400517397096),
            (0.0, 0.0, 0.0),
            (-3000.25, 4.5, -0.20001850140864497),
            (20012.5, -7713.25, 0.13847566689256355),
        ];
        for (x, y, expected) in cases {
            assert_eq!(
                simplex(x, y).to_bits(),
                expected.to_bits(),
                "noise({x}, {y})"
            );
        }
        for step in 0..4000 {
            let noise = simplex(f64::from(step) * 0.0137, -f64::from(step) * 0.0071);
            assert!((-1.0..=1.0).contains(&noise), "{noise}");
        }
    }

    /// Each case hands the chain fixed draws; the counts are what it consumed.
    #[test]
    fn the_chain_is_large_then_medium_then_lake() {
        let run = |settings: &Settings, bonus: f64, draws: &[f64]| {
            let mut draws = draws.iter();
            let mut used = 0;
            let kind = decide(
                settings,
                || {
                    used += 1;
                    *draws.next().unwrap_or(&1.0)
                },
                bonus,
            );
            (kind, used)
        };
        // 0.04 * 0.3 = 0.012 percent.
        assert_eq!(
            run(&settings(true, false), 0.3, &[0.000_119]),
            (Some(Kind::Large), 1)
        );
        assert_eq!(run(&settings(true, false), 0.3, &[0.000_121]), (None, 2));
        assert_eq!(
            run(&settings(true, false), 0.3, &[0.5, 0.000_299]),
            (Some(Kind::Medium), 2)
        );
        assert_eq!(
            run(&settings(true, false), 0.3, &[0.5, 0.000_301]),
            (None, 2)
        );
        // 2 * 0.9 = 1.8 percent for a lake.
        assert_eq!(
            run(&settings(false, true), 0.9, &[0.5, 0.5, 0.017_9]),
            (Some(Kind::Lake), 3)
        );
        assert_eq!(
            run(&settings(false, true), 0.9, &[0.5, 0.5, 0.018_1]),
            (None, 3)
        );
        // A definition without wells hands a winning first or second draw over.
        assert_eq!(
            run(&settings(false, true), 0.9, &[0.0, 0.0, 0.0]),
            (None, 2)
        );
        assert_eq!(
            run(&settings(false, true), 0.9, &[0.5, 0.0, 0.0]),
            (None, 2)
        );
        // A well definition never makes a lake.
        assert_eq!(
            run(&settings(true, false), 0.9, &[0.5, 0.5, 0.0]),
            (None, 2)
        );
        // A rate of zero switches the generator off, without a draw.
        assert_eq!(run(&settings(true, true), 0.0, &[0.0]), (None, 0));
    }

    /// Over a million chunks of a seed the kinds come at BCCE's stock rates: 0.04% and 0.1% of
    /// chunks times the bonus, a lake's 2% where surface deposits are.
    #[test]
    fn kinds_come_at_bcce_s_stock_rates() {
        for (settings, bonus, expected) in [
            (settings(true, false), 0.3_f64, [0.000_12_f64, 0.000_3, 0.0]),
            (settings(true, false), 0.9, [0.000_36, 0.000_9, 0.0]),
            (settings(false, true), 0.9, [0.0, 0.0, 0.018]),
        ] {
            let mut found = [0usize; 3];
            for index in 0..1_000_000_usize {
                let (cx, cz) = ((index % 1000) as i32 - 500, (index / 1000) as i32 - 500);
                let mut rand = chunk_random(827_349, cx, cz, MAGIC);
                rand.next_int(16);
                rand.next_int(16);
                if let Some(kind) = decide(&settings, || rand.next_double(), bonus) {
                    found[match kind {
                        Kind::Large => 0,
                        Kind::Medium => 1,
                        Kind::Lake => 2,
                    }] += 1;
                }
            }
            for (found, expected) in found.into_iter().zip(expected) {
                let rate = found as f64 / 1_000_000.0;
                let sigma = (expected * (1.0 - expected) / 1_000_000.0).sqrt();
                assert!(
                    (rate - expected).abs() <= 4.0 * sigma + 1e-9,
                    "{rate} vs {expected}"
                );
            }
        }
    }

    /// The well and the lake definition of one biome read one stream: wherever the well
    /// definition makes a `LARGE` or `MEDIUM`, the lake definition makes nothing.
    #[test]
    fn the_definitions_of_a_biome_agree_on_every_chunk() {
        let (well, lake) = (settings(true, false), settings(false, true));
        let (mut wells, mut lakes) = (0, 0);
        for cx in -300..300 {
            for cz in -300..300 {
                let mut a = chunk_random(827_349, cx, cz, MAGIC);
                let mut b = chunk_random(827_349, cx, cz, MAGIC);
                assert_eq!(
                    (a.next_int(16), a.next_int(16)),
                    (b.next_int(16), b.next_int(16))
                );
                match (
                    decide(&well, || a.next_double(), 0.9),
                    decide(&lake, || b.next_double(), 0.9),
                ) {
                    (well @ (Some(Kind::Large) | Some(Kind::Medium)), None) => {
                        wells += usize::from(well.is_some())
                    }
                    (None, Some(Kind::Lake)) => lakes += 1,
                    (None, None) => {}
                    other => panic!("{other:?} at ({cx}, {cz})"),
                }
            }
        }
        // 360,000 chunks at 0.036% and 0.09% make about 450 wells, at 1.8% about 6,500 lakes.
        assert!(wells > 300 && wells < 600, "{wells} wells");
        assert!(lakes > 6000 && lakes < 7000, "{lakes} lakes");
    }

    #[test]
    fn the_excessive_noise_multiplies_the_bonus_thirtyfold() {
        let mut excessive = Settings::default();
        excessive.excessive = Some((0.001, 0.7));
        let mut offsets = JavaRandom::new(827_349);
        let x_offset = offsets.next_int(500_000) - 250_000;
        let z_offset = offsets.next_int(500_000) - 250_000;
        let mut boosted = 0;
        let mut samples = 0;
        for x in (-40_000..40_000).step_by(97) {
            for z in (-40_000..40_000).step_by(131) {
                let noise = simplex(
                    f64::from(x + x_offset) * 0.001,
                    f64::from(z + z_offset) * 0.001,
                );
                assert_eq!(
                    bonus(&excessive, 827_349, x, z),
                    if noise > 0.7 { 9.0 } else { 0.3 }
                );
                assert_eq!(bonus(&Settings::default(), 827_349, x, z), 0.3);
                boosted += usize::from(noise > 0.7);
                samples += 1;
            }
        }
        // A threshold of 0.7 keeps a few percent of a noise in [-1, 1], in patches.
        let share = boosted as f64 / f64::from(samples);
        assert!(0.02 < share && share < 0.1, "{share}");
    }

    #[test]
    fn the_same_chunk_makes_the_same_well() {
        for kind in [Kind::Large, Kind::Medium, Kind::Lake] {
            let make = || {
                let mut rand = chunk_random(827_349, 12, -34, MAGIC);
                rand.next_int(16);
                rand.next_int(16);
                well(
                    kind,
                    207,
                    -531,
                    &mut rand,
                    63,
                    -64,
                    319,
                    &Settings::default(),
                    |_, _| 70,
                )
            };
            let first = make();
            assert_eq!(first, make());
            assert_eq!(first.center, [207, 62, -531]);
        }
    }

    fn names(shapes: &[Shape]) -> Vec<&'static str> {
        shapes.iter().map(Shape::name).collect()
    }

    #[test]
    fn a_large_well_is_every_shape_and_a_lake_only_the_surface() {
        let settings = Settings::default();
        let mut rand = chunk_random(1, 0, 0, MAGIC);
        let large = well(
            Kind::Large,
            0,
            0,
            &mut rand,
            63,
            -64,
            319,
            &settings,
            |_, _| 70,
        );
        assert_eq!(
            names(&large.shapes),
            ["surface", "sphere", "spout", "tube", "spring"]
        );
        assert!(matches!(
            large.shapes[4],
            Shape::Spring { pos: [0, -64, 0] }
        ));
        let Shape::Sphere {
            radius,
            center: [0, well_y, 0],
            ..
        } = large.shapes[1]
        else {
            panic!("sphere")
        };
        assert!((8..=16).contains(&radius) && (-44..=-35).contains(&well_y));
        let Shape::Spout {
            radius: 1,
            height,
            top: 69,
            ..
        } = large.shapes[2]
        else {
            panic!("spout")
        };
        assert!((10..=20).contains(&height));
        assert!(
            matches!(large.shapes[3], Shape::Tube { center: [0, -63, 0], radius: 1, length } if length == well_y + 63)
        );
        assert!(large.oil > 1000, "{}", large.oil);
        assert_eq!(
            large.oil,
            large
                .shapes
                .iter()
                .map(|shape| count(shape, -64, 319))
                .sum::<i32>()
        );

        let mut rand = chunk_random(1, 0, 0, MAGIC);
        let medium = well(
            Kind::Medium,
            0,
            0,
            &mut rand,
            63,
            -64,
            319,
            &settings,
            |_, _| 70,
        );
        assert_eq!(names(&medium.shapes), ["surface", "sphere", "spout"]);
        assert!(matches!(medium.shapes[2], Shape::Spout { radius: 0, .. }));
        assert!(matches!(
            medium.shapes[1],
            Shape::Sphere { radius: 4..=7, .. }
        ));

        let mut rand = chunk_random(1, 0, 0, MAGIC);
        let lake = well(
            Kind::Lake,
            0,
            0,
            &mut rand,
            63,
            -64,
            319,
            &settings,
            |_, _| 70,
        );
        assert_eq!(names(&lake.shapes), ["surface"]);
        let Shape::Surface {
            size,
            pattern,
            depth,
            spot,
            ..
        } = &lake.shapes[0]
        else {
            panic!("surface")
        };
        assert_eq!(*spot, 69);
        assert!((51..=89).contains(size));
        assert!((1..=2).contains(depth));
        assert_eq!(pattern.len(), size * size);
        // The lake disc is whole: a `LAKE` is radius 6, around the pattern's centre.
        let middle = (*size / 2) as i32;
        for dx in -6..=6 {
            for dz in -6..=6 {
                if dx * dx + dz * dz <= 36 {
                    assert!(
                        pattern[((middle + dx) * *size as i32 + middle + dz) as usize],
                        "({dx}, {dz})"
                    );
                }
            }
        }
    }

    /// A `LARGE` without its spout keeps the sphere's radius for its tube: BCCE only narrows it
    /// inside its spout branch.
    #[test]
    fn without_spouts_the_large_tube_takes_the_sphere_s_radius() {
        let settings = Settings {
            spouts: false,
            ..Settings::default()
        };
        let mut rand = chunk_random(1, 0, 0, MAGIC);
        let large = well(
            Kind::Large,
            0,
            0,
            &mut rand,
            63,
            -64,
            319,
            &settings,
            |_, _| 70,
        );
        assert_eq!(
            names(&large.shapes),
            ["surface", "sphere", "tube", "spring"]
        );
        let Shape::Sphere { radius, .. } = large.shapes[1] else {
            panic!("sphere")
        };
        assert!(matches!(&large.shapes[2], Shape::Tube { radius: r, .. } if *r == radius));
    }

    #[test]
    fn a_spout_is_the_column_up_and_a_narrowing_geyser() {
        let spout = Shape::Spout {
            start: [5, -40, 7],
            radius: 1,
            height: 10,
            top: 69,
        };
        let tubes = spout_tubes(&spout);
        assert_eq!(names(&tubes), ["tube", "tube", "tube"]);
        assert!(matches!(
            tubes[0],
            Shape::Tube {
                center: [5, -40, 7],
                length: 109,
                radius: 1
            }
        ));
        assert!(matches!(
            tubes[1],
            Shape::Tube {
                center: [5, 69, 7],
                length: 10,
                radius: 1
            }
        ));
        assert!(matches!(
            tubes[2],
            Shape::Tube {
                center: [5, 79, 7],
                length: 10,
                radius: 0
            }
        ));
        // A radius-1 layer is a cross of five, so 110 layers hold 550 and 11 hold 55; a
        // radius-0 one is the column alone: 11.
        assert_eq!(count(&tubes[0], -64, 319), 550);
        assert_eq!(count(&tubes[1], -64, 319), 55);
        assert_eq!(count(&tubes[2], -64, 319), 11);
        assert_eq!(count(&spout, -64, 319), 616);
        assert_eq!(bounds(&spout, -64, 319), ([4, -40, 6], [6, 319, 8]));
        assert_eq!(
            bounds(&Shape::Spring { pos: [1, 2, 3] }, -64, 319),
            ([1, 2, 3], [1, 18, 3])
        );
        assert_eq!(
            bounds(&Shape::Spring { pos: [1, 310, 3] }, -64, 319),
            ([1, 310, 3], [1, 319, 3])
        );
    }

    #[test]
    fn a_sphere_counts_its_ball_and_a_surface_its_cells() {
        let sphere = Shape::Sphere {
            center: [0, 0, 0],
            radius: 2,
        };
        // 1 + 6 + 12 + 8 + 6 lattice points lie within two of the origin.
        assert_eq!(count(&sphere, -64, 319), 33);
        assert!(predicate(&sphere, [2, 0, 0]));
        assert!(!predicate(&sphere, [2, 1, 0]));
        let surface = Shape::Surface {
            start: [0, 0],
            size: 3,
            pattern: vec![true; 9],
            depth: 2,
            spot: 70,
        };
        assert_eq!(count(&surface, -64, 319), 18);
        assert_eq!(bounds(&surface, -64, 319), ([0, -64, 0], [2, 319, 2]));
        assert_eq!(bounds(&sphere, -64, 319), ([-2, -2, -2], [2, 2, 2]));
    }

    #[test]
    fn the_tendril_is_the_lake_and_more() {
        let mut rand = JavaRandom::new(4);
        let Shape::Surface {
            ref pattern,
            size,
            start,
            spot,
            ..
        } = tendril([0, 62, 0], 4, 30, &mut rand, 69)
        else {
            panic!("surface")
        };
        assert_eq!((size, start, spot), (61, [-30, -30], 69));
        assert!(pattern.len() == 61 * 61 && pattern.iter().filter(|cell| **cell).count() > 60);
        // Every cell of the lake disc, wherever the ring passes over it again, is still oil.
        for dx in -4..=4 {
            for dz in -4..=4 {
                if dx * dx + dz * dz <= 16 {
                    assert!(pattern[((30 + dx) * 61 + 30 + dz) as usize]);
                }
            }
        }
        // BCCE's draw count: four calls and eight per step of each ring, then the depth.
        let mut draws = JavaRandom::new(4);
        for w in 1..30 {
            for _ in 0..4 + 8 * w {
                draws.next_float();
            }
        }
        let depth = if draws.next_double() < 0.5 { 1 } else { 2 };
        assert!(
            matches!(tendril([0, 62, 0], 4, 30, &mut JavaRandom::new(4), 69), Shape::Surface { depth: d, .. } if d == depth)
        );
    }

    #[test]
    fn oil_takes_terrain_and_leaves_construction_alone() {
        for path in [
            "stone",
            "deepslate",
            "dirt",
            "grass_block",
            "sand",
            "sandstone",
            "gravel",
            "clay",
            "snow_block",
            "coal_ore",
            "deepslate_diamond_ore",
            "iron_ore",
            "terracotta",
            "calcite",
            "tuff",
            "moss_block",
            "short_grass",
            "snow",
            "seagrass",
            "oxeye_daisy",
        ] {
            assert!(can_replace("minecraft", path), "{path}");
        }
        for path in [
            "oak_log",
            "cobblestone",
            "oak_planks",
            "glass",
            "bricks",
            "smooth_stone",
            "obsidian",
            "bedrock",
            "oak_sapling",
            "oak_leaves",
            "oak_stairs",
            "crafting_table",
            "iron_door",
            "torch",
            "spawner",
            "chest",
            // BCCE's decoration list names none of these flowers, so oil leaves them standing.
            "dandelion",
            "poppy",
            "allium",
        ] {
            assert!(!can_replace("minecraft", path), "{path}");
        }
        // BCCE takes any modded block that is not a block entity and can be broken.
        assert!(can_replace("buildcraftenergy", "spout_oil"));
        assert!(can_replace("ic2_120", "tin_ore"));
        assert!(!can_replace("buildcraftfactory", "tank"));
        assert!(can_replace("minecraft", "water"));
    }
}

pub const CHANCE: i32 = 8;
pub fn interval(oil: bool) -> i64 {
    if oil { 6000 } else { 5 }
}

#[test]
fn spring_cadence() {
    assert_eq!(interval(true), 6000);
    assert_eq!(interval(false), 5);
    let mut random = JavaRandom::new(518);
    let sources = (0..1_000_000)
        .filter(|_| random.next_int(CHANCE) == 0)
        .count();
    assert!(sources.abs_diff(125000) < 1500);
}

pub fn clip(
    min: [i32; 3],
    max: [i32; 3],
    lo: [i32; 3],
    hi: [i32; 3],
) -> Option<([i32; 3], [i32; 3])> {
    let a = std::array::from_fn(|i| min[i].max(lo[i]));
    let b = std::array::from_fn(|i| max[i].min(hi[i]));
    (0..3).all(|i| a[i] <= b[i]).then_some((a, b))
}

#[test]
fn cross_chunk_slices_are_disjoint_and_complete() {
    use std::collections::BTreeSet;
    for shape in [
        Shape::Sphere {
            center: [-1, -41, 32],
            radius: 13,
        },
        Shape::Tube {
            center: [-1, -62, 32],
            length: 111,
            radius: 1,
        },
    ] {
        let (lo, hi) = bounds(&shape, -64, 319);
        let mut points = BTreeSet::new();
        for cx in (-3..=1).rev() {
            for cz in 0..5 {
                if let Some((a, b)) = clip(
                    lo,
                    hi,
                    [16 * cx, -63, 16 * cz],
                    [16 * cx + 15, 319, 16 * cz + 15],
                ) {
                    for x in a[0]..=b[0] {
                        for y in a[1]..=b[1] {
                            for z in a[2]..=b[2] {
                                if predicate(&shape, [x, y, z]) {
                                    assert!(points.insert([x, y, z]))
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(points.len(), count(&shape, -64, 319) as usize);
    }
}

#[test]
fn fixed_seed_crosses_both_chunk_edges() {
    // 1.21.1-neoforge 的 MAGIC 尾字节是 CF。改成 spike 早期的 FC 后两个坐标都会错。
    for (cx, cz, x, z, kind) in [
        (22, 17, 368, 287, Kind::Large),
        (-4, 17, -46, 286, Kind::Medium),
    ] {
        let mut rng = chunk_random(25890, cx, cz, MAGIC);
        assert_eq!(
            (
                cx * 16 + 8 + rng.next_int(16),
                cz * 16 + 8 + rng.next_int(16)
            ),
            (x, z)
        );
        let settings = Settings::default();
        assert_eq!(decide(&settings, || rng.next_double(), 0.3), Some(kind));
        if kind == Kind::Large {
            let layout = well(kind, x, z, &mut rng, 63, -64, 319, &settings, |_, _| 72);
            assert_eq!(layout.oil, 4629);
            assert_eq!(
                layout.shapes[1],
                Shape::Sphere {
                    center: [368, -41, 287],
                    radius: 9
                }
            );
            assert_eq!(
                layout.shapes[2],
                Shape::Spout {
                    start: [368, -41, 287],
                    radius: 1,
                    height: 16,
                    top: 71
                }
            );
        }
    }
}
