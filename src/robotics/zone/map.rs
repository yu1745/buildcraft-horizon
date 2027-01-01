//! The zone planner's arithmetic, which needs no host: a map colour shaded as BCCE's
//! `ZonePlannerMapChunk` shades it, and a zone as bits a chunk wide (BCCE's `ZonePlan`/`ZoneChunk`).
use std::collections::HashMap;

/// `MapColor.col` by id, as the engine's own maps list them (`horizon-items/src/blocks.rs`); 0 is none.
pub const MAP_COLORS: [u32; 62] = [
    0, 8368696, 16247203, 13092807, 16711680, 10526975, 10987431, 31744, 16777215, 10791096,
    9923917, 7368816, 4210943, 9402184, 16776437, 14188339, 11685080, 6724056, 15066419, 8375321,
    15892389, 5000268, 10066329, 5013401, 8339378, 3361970, 6704179, 6717235, 10040115, 1644825,
    16445005, 6085589, 4882687, 55610, 8476209, 7340544, 13742497, 10441252, 9787244, 7367818,
    12223780, 6780213, 10505550, 3746083, 8874850, 5725276, 8014168, 4996700, 4993571, 5001770,
    9321518, 2430480, 12398641, 9715553, 6035741, 1474182, 3837580, 5647422, 1356933, 6579300,
    14200723, 8365974,
];

/// `MapColor.WATER`'s id, whose shading follows its depth.
pub const WATER: u8 = 12;

/// The three shades a map colour takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    Low,
    Normal,
    High,
}

/// BCCE `getVanillaBrightness`: a column is lit by the drop to the column north of it and by a
/// checkerboard; water by its depth.
pub fn shade(color: u8, height: i16, north: Option<i16>, x: i32, z: i32) -> Shade {
    let checker = f64::from((x + z) & 1);
    if color == WATER {
        return match checker {
            1.0 => Shade::Normal,
            _ => Shade::High,
        };
    }
    let slope = f64::from(height - north.unwrap_or(height)) + (checker - 0.5) * 0.4;
    if slope > 0.6 {
        Shade::High
    } else if slope < -0.6 {
        Shade::Low
    } else {
        Shade::Normal
    }
}

/// The colour as the engine's maps write it (`Maps::packed_rgba`): `col * 180, 220 or 255 / 255`.
pub fn rgba(color: u8, shade: Shade) -> [u8; 4] {
    let Some(col) = MAP_COLORS
        .get(usize::from(color))
        .copied()
        .filter(|col| *col != 0)
    else {
        return [0, 0, 0, 0];
    };
    let modifier = match shade {
        Shade::Low => 180,
        Shade::Normal => 220,
        Shade::High => 255,
    };
    let channel = |shift: u32| ((col >> shift & 255) * modifier / 255) as u8;
    [channel(16), channel(8), channel(0), 255]
}

/// One chunk of a zone: 16 x 16 bits, a row (z) in a nibble of word `z / 4`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChunkBits([u64; 4]);

impl ChunkBits {
    fn slot(x: i32, z: i32) -> Option<(usize, u32)> {
        ((0..16).contains(&x) && (0..16).contains(&z))
            .then_some((usize::from(z as u16 / 4), (z as u32 % 4) * 16 + x as u32))
    }

    pub fn get(&self, x: i32, z: i32) -> bool {
        Self::slot(x, z).is_some_and(|(word, bit)| self.0[word] >> bit & 1 == 1)
    }

    pub fn set(&mut self, x: i32, z: i32, value: bool) {
        if let Some((word, bit)) = Self::slot(x, z) {
            if value {
                self.0[word] |= 1 << bit;
            } else {
                self.0[word] &= !(1 << bit);
            }
        }
    }

    /// The bits as four little-endian 64-bit words.
    pub fn words(&self) -> [u64; 4] {
        self.0
    }

    pub fn of(words: [u64; 4]) -> Self {
        Self(words)
    }

    pub fn count(&self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }
}

/// A zone: the chunks it covers, by chunk position.
pub type Area = HashMap<[i32; 2], ChunkBits>;

/// BCCE `ZonePlannerEditor.Tool`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    Eraser,
    #[default]
    Rect,
    Oval,
    Pen,
}

impl Tool {
    /// Whether the tool adds to the zone; the eraser takes away.
    #[cfg_attr(test, allow(dead_code))]
    pub fn adds(self) -> bool {
        self != Tool::Eraser
    }
}

/// The cells a tool paints between two cells: a rectangle's, the ellipse in it, or the line a pen
/// was dragged along (one cell for a click).
pub fn cells(tool: Tool, from: [i32; 2], to: [i32; 2]) -> Vec<[i32; 2]> {
    let [low_x, low_z] = [from[0].min(to[0]), from[1].min(to[1])];
    let [high_x, high_z] = [from[0].max(to[0]), from[1].max(to[1])];
    if tool == Tool::Pen {
        return line(from, to)
            .into_iter()
            .flat_map(|[x, z]| {
                (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| [x + dx, z + dz]))
            })
            .collect();
    }
    let mut cells = Vec::new();
    for x in low_x..=high_x {
        for z in low_z..=high_z {
            let inside = if tool == Tool::Oval {
                let (span_x, span_z) = (f64::from(high_x - low_x), f64::from(high_z - low_z));
                let dx = (f64::from(x - low_x) - span_x / 2.0) / (span_x / 2.0).max(0.71);
                let dz = (f64::from(z - low_z) - span_z / 2.0) / (span_z / 2.0).max(0.71);
                dx * dx + dz * dz <= 1.000001
            } else {
                true
            };
            if inside {
                cells.push([x, z]);
            }
        }
    }
    cells
}

/// The cells a line from `from` to `to` passes through (Bresenham).
pub fn line(from: [i32; 2], to: [i32; 2]) -> Vec<[i32; 2]> {
    let (dx, dz) = ((to[0] - from[0]).abs(), (to[1] - from[1]).abs());
    let (sx, sz) = (
        if to[0] >= from[0] { 1 } else { -1 },
        if to[1] >= from[1] { 1 } else { -1 },
    );
    let (mut x, mut z, mut error) = (from[0], from[1], dx - dz);
    let mut cells = Vec::new();
    loop {
        cells.push([x, z]);
        if [x, z] == to {
            break;
        }
        let twice = 2 * error;
        if twice > -dz {
            error -= dz;
            x += sx;
        }
        if twice < dx {
            error += dx;
            z += sz;
        }
    }
    cells
}

pub fn get(area: &Area, cell: [i32; 2]) -> bool {
    area.get(&[cell[0] >> 4, cell[1] >> 4])
        .is_some_and(|chunk| chunk.get(cell[0] & 15, cell[1] & 15))
}

pub fn set(area: &mut Area, cell: [i32; 2], value: bool) {
    let chunk = area.entry([cell[0] >> 4, cell[1] >> 4]).or_default();
    chunk.set(cell[0] & 15, cell[1] & 15, value);
}

#[cfg(test)]
pub fn paint(area: &mut Area, cells: &[[i32; 2]], value: bool) -> usize {
    for cell in cells {
        set(area, *cell, value);
    }
    cells.len()
}

pub fn count(area: &Area) -> usize {
    area.values().map(|chunk| chunk.count() as usize).sum()
}

/// The zone as it travels and is saved: per chunk `cx, cz` and its four 64-bit words as
/// 32-bit halves, least significant first.
pub fn pack(area: &Area) -> Vec<i32> {
    let mut keys: Vec<[i32; 2]> = area
        .keys()
        .copied()
        .filter(|key| area.get(key).is_some_and(|bits| bits.count() > 0))
        .collect();
    keys.sort_unstable();
    let mut out = Vec::with_capacity(keys.len() * 10);
    for key in keys {
        out.extend_from_slice(&key);
        for word in area[&key].words() {
            out.extend_from_slice(&[word as u32 as i32, (word >> 32) as u32 as i32]);
        }
    }
    out
}

/// What [`pack`] wrote; a trailing partial chunk is dropped.
pub fn unpack(packed: &[i32]) -> Area {
    let mut area = Area::new();
    for record in packed.chunks_exact(10) {
        let mut words = [0u64; 4];
        for (word, halves) in words.iter_mut().zip(record[2..].chunks_exact(2)) {
            *word = u64::from(halves[0] as u32) | u64::from(halves[1] as u32) << 32;
        }
        let bits = ChunkBits::of(words);
        if bits.count() > 0 {
            area.insert([record[0], record[1]], bits);
        }
    }
    area
}

/// The zone's cells, by chunk in order and row by row.
pub fn cells_of(area: &Area) -> Vec<[i32; 2]> {
    let mut keys: Vec<[i32; 2]> = area.keys().copied().collect();
    keys.sort_unstable();
    let mut cells = Vec::with_capacity(count(area));
    for key in keys {
        for z in 0..16 {
            for x in 0..16 {
                if area[&key].get(x, z) {
                    cells.push([key[0] * 16 + x, key[1] * 16 + z]);
                }
            }
        }
    }
    cells
}

/// One chunk's columns as the client keeps them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tile {
    /// 256 map colour ids, `x + z * 16`; empty for a chunk the server has not loaded.
    pub colors: Vec<u8>,
    /// The height of each column.
    pub heights: Vec<i16>,
}

impl Tile {
    /// The tile of a whole chunk's answer (256 colours and 256 heights).
    pub fn whole(colors: Vec<u8>, heights: Vec<i16>) -> Option<Self> {
        (colors.len() == 256 && heights.len() == 256).then_some(Self { colors, heights })
    }

    fn column(&self, x: i32, z: i32) -> Option<(u8, i16)> {
        let index = usize::from((x & 15) as u16) + usize::from((z & 15) as u16) * 16;
        Some((*self.colors.get(index)?, *self.heights.get(index)?))
    }
}

/// BCCE's `MAP_BACKGROUND_COLOUR`, for a chunk not kept or not loaded.
pub const BACKGROUND: [u8; 4] = [128, 128, 128, 255];
/// How much of a zone's colour covers the map under it (BCCE blends at `0x88`).
pub const OVERLAY_ALPHA: u32 = 0x88;

/// The colour of one block on the map: its top block's colour, shaded, with the first zone over
/// it blended in.
pub fn pixel(
    tiles: &HashMap<[i32; 2], Tile>,
    zones: &[(&Area, [u8; 3])],
    x: i32,
    z: i32,
) -> [u8; 4] {
    let base = match tiles
        .get(&[x >> 4, z >> 4])
        .and_then(|tile| tile.column(x, z))
    {
        Some((color, height)) => {
            let north = tiles
                .get(&[x >> 4, (z - 1) >> 4])
                .and_then(|tile| tile.column(x, z - 1))
                .map(|(_, height)| height);
            rgba(color, shade(color, height, north, x, z))
        }
        None => BACKGROUND,
    };
    let Some((_, dye)) = zones.iter().find(|(area, _)| get(area, [x, z])) else {
        return base;
    };
    let mut out = base;
    for (channel, dye) in dye.iter().enumerate() {
        out[channel] = ((u32::from(*dye) * OVERLAY_ALPHA
            + u32::from(base[channel]) * (255 - OVERLAY_ALPHA))
            / 255) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(cells: &[[i32; 2]]) -> Area {
        let mut area = Area::new();
        for cell in cells {
            set(&mut area, *cell, true);
        }
        area
    }

    #[test]
    fn shades_as_bcce_does() {
        // A flat meadow is all normal: the checker term (+-0.2) alone never passes +-0.6.
        assert_eq!(shade(1, 70, Some(70), 3, 5), Shade::Normal);
        assert_eq!(shade(1, 70, Some(70), 3, 6), Shade::Normal);
        // A step down to the north is lit, a step up is darkened, whatever the checker.
        assert_eq!(shade(11, 70, Some(69), 3, 5), Shade::High);
        assert_eq!(shade(11, 70, Some(71), 3, 5), Shade::Low);
        assert_eq!(shade(11, 70, Some(71), 3, 6), Shade::Low);
        assert_eq!(shade(11, 70, Some(68), 3, 6), Shade::High);
        // No chunk north: level, so normal.
        assert_eq!(shade(11, 70, None, 3, 6), Shade::Normal);
        assert_eq!(shade(WATER, 62, None, 0, 0), Shade::High);
        assert_eq!(shade(WATER, 62, None, 1, 0), Shade::Normal);
    }

    #[test]
    fn colours_are_the_engine_s() {
        // Grass 0x7FB238 at 180/255: (89, 125, 39); stone 0x707070 at 255: (112, 112, 112).
        assert_eq!(rgba(1, Shade::Low), [89, 125, 39, 255]);
        assert_eq!(rgba(11, Shade::High), [112, 112, 112, 255]);
        assert_eq!(rgba(0, Shade::High), [0, 0, 0, 0]);
        assert_eq!(rgba(99, Shade::High), [0, 0, 0, 0]);
    }

    #[test]
    fn bits_span_chunk_edges() {
        let area = area(&[[-1, 16], [15, 15], [16, -1]]);
        assert_eq!(count(&area), 3);
        assert!(get(&area, [-1, 16]) && get(&area, [15, 15]) && get(&area, [16, -1]));
        assert!(!get(&area, [0, 0]) && !get(&area, [-1, 15]));
        assert_eq!(area[&[-1, 1]], ChunkBits::of([1 << 15, 0, 0, 0]));
    }

    #[test]
    fn shapes() {
        assert_eq!(cells(Tool::Rect, [3, 4], [5, 7]).len(), 12);
        assert_eq!(cells(Tool::Rect, [5, 7], [3, 4]).len(), 12);
        assert_eq!(cells(Tool::Oval, [0, 0], [0, 0]), vec![[0, 0]]);
        assert_eq!(cells(Tool::Oval, [0, 0], [4, 4]).len(), 13);
        assert_eq!(cells(Tool::Pen, [2, 2], [2, 2]).len(), 9);
        let pen = line([0, 0], [6, 3]);
        assert_eq!(
            (pen.len(), pen[0], *pen.last().unwrap()),
            (7, [0, 0], [6, 3])
        );
        assert_eq!(cells(Tool::Eraser, [0, 0], [1, 1]).len(), 4);
    }

    #[test]
    fn painting_and_erasing() {
        let mut zone = Area::new();
        assert_eq!(
            paint(&mut zone, &cells(Tool::Rect, [0, 0], [3, 3]), true),
            16
        );
        assert_eq!(count(&zone), 16);
        paint(&mut zone, &cells(Tool::Rect, [1, 1], [2, 2]), false);
        assert_eq!(count(&zone), 12);
        assert!(!get(&zone, [1, 1]) && get(&zone, [0, 0]));
    }

    #[test]
    fn a_zone_travels_as_32_bit_words() {
        let zone = area(&[
            [-1, 16],
            [-1, 31],
            [0, 0],
            [15, 15],
            [1000, -1000],
            [1007, -993],
        ]);
        let packed = pack(&zone);
        // Three chunks of two cells each: (-1, 1), (0, 0), (62, -63).
        assert_eq!(packed.len(), 30);
        assert_eq!(&packed[..2], &[-1, 1]);
        assert_eq!(&packed[10..12], &[0, 0]);
        // The highest bit of the last word is set: (15, 15) is bit 63 of word 3.
        assert_eq!((packed[18], packed[19]), (0, i32::MIN as u32 as i32));
        let back = unpack(&packed);
        assert_eq!(back, zone);
        assert_eq!(
            cells_of(&back),
            vec![
                [-1, 16],
                [-1, 31],
                [0, 0],
                [15, 15],
                [1000, -1000],
                [1007, -993]
            ]
        );
        // A chunk erased to nothing is not packed; a partial record is dropped.
        assert_eq!(pack(&Area::new()).len(), 0);
        assert_eq!(unpack(&packed[..25]).len(), 2);
    }

    #[test]
    fn cells_come_in_order() {
        let zone = area(&[[17, 2], [3, 3], [-1, -1], [16, 2]]);
        assert_eq!(cells_of(&zone), vec![[-1, -1], [3, 3], [16, 2], [17, 2]]);
        assert!(cells_of(&Area::new()).is_empty());
    }

    fn flat(color: u8, height: i16) -> Tile {
        Tile::whole(vec![color; 256], vec![height; 256]).unwrap()
    }

    #[test]
    fn a_pixel_is_shaded_and_tinted() {
        let mut tiles = HashMap::new();
        // Nothing kept, or an empty answer: the background.
        assert_eq!(pixel(&tiles, &[], 10, 4), BACKGROUND);
        tiles.insert([3, -4], Tile::default());
        assert_eq!(pixel(&tiles, &[], 50, -60), BACKGROUND);
        tiles.insert([0, 0], flat(1, 70));
        // A flat meadow: normal grass 0x7FB238 at 220/255.
        assert_eq!(pixel(&tiles, &[], 10, 4), [109, 153, 48, 255]);
        assert_eq!(pixel(&tiles, &[], -1, -1), BACKGROUND);
        // The chunk north is two higher: its row at the edge is shaded low (180/255), and only there.
        tiles.insert([0, -1], flat(1, 72));
        assert_eq!(pixel(&tiles, &[], 10, 0), [89, 125, 39, 255]);
        assert_eq!(pixel(&tiles, &[], 10, 1), [109, 153, 48, 255]);
        // With nothing known north of the chunk, the edge is level: normal.
        tiles.remove(&[0, -1]);
        assert_eq!(pixel(&tiles, &[], 10, 0), [109, 153, 48, 255]);
        // A zone blends its dye over it: red 0xA12722 at 0x88 over stone 0x707070.
        tiles.insert([0, 0], flat(11, 70));
        let mut zone = Area::new();
        paint(&mut zone, &cells(Tool::Rect, [-3, -3], [3, 3]), true);
        assert_eq!(
            pixel(&tiles, &[(&zone, [0xA1, 0x27, 0x22])], 0, 0),
            [130, 65, 62, 255]
        );
        assert_eq!(
            pixel(&tiles, &[(&zone, [0xA1, 0x27, 0x22])], 3, 3),
            [130, 65, 62, 255]
        );
        assert_eq!(
            pixel(&tiles, &[(&zone, [0xA1, 0x27, 0x22])], 4, 0),
            [96, 96, 96, 255]
        );
    }
}
pub fn bounds(area: &Area) -> Option<[[i32; 2]; 2]> {
    let mut lo = [i32::MAX; 2];
    let mut hi = [i32::MIN; 2];
    for (&[cx, cz], chunk) in area {
        for (i, w) in chunk.words().into_iter().enumerate() {
            for r in 0..4 {
                let row = (w >> (r * 16)) as u16;
                if row == 0 {
                    continue;
                }
                let z = cz * 16 + i as i32 * 4 + r;
                lo[0] = lo[0].min(cx * 16 + row.trailing_zeros() as i32);
                hi[0] = hi[0].max(cx * 16 + 15 - row.leading_zeros() as i32);
                lo[1] = lo[1].min(z);
                hi[1] = hi[1].max(z);
            }
        }
    }
    if (0..2).any(|i| lo[i].abs_diff(hi[i]) >= 256 || lo[i] > hi[i]) {
        return None;
    }
    Some([lo, hi])
}

pub fn rectangle(area: &Area) -> Option<[[i32; 2]; 2]> {
    let [lo, hi] = bounds(area)?;
    (count(area) == ((hi[0] - lo[0] + 1) * (hi[1] - lo[1] + 1)) as usize).then_some([lo, hi])
}

/// 每层只保存被修改区块，避免画一格时复制未触及的其他层。
#[derive(Default)]
pub struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}
type Change = Vec<([i32; 2], Option<ChunkBits>, Option<ChunkBits>)>;
impl History {
    pub fn edit(&mut self, area: &mut Area, stroke: &Area, add: bool) -> bool {
        let mut delta = vec![];
        for (&key, bits) in stroke {
            let before = area.get(&key).copied();
            let mut chunk = before.unwrap_or_default();
            for (w, mask) in chunk.0.iter_mut().zip(bits.0) {
                if add { *w |= mask } else { *w &= !mask }
            }
            let after = (chunk.count() != 0).then_some(chunk);
            if before != after {
                delta.push((key, before, after))
            }
        }
        if delta.is_empty() {
            return false;
        }
        let added = delta.iter().filter(|v| v.1.is_none()).count();
        if area.len() + added > 4096 {
            return false;
        }
        Self::apply(area, &delta, true);
        self.undo.push(delta);
        if self.undo.len() > 24 {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }
    fn apply(area: &mut Area, change: &Change, forward: bool) {
        for &(key, before, after) in change {
            if let Some(bits) = if forward { after } else { before } {
                area.insert(key, bits);
            } else {
                area.remove(&key);
            }
        }
    }
    pub fn step(&mut self, area: &mut Area, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some(change) = from.pop() else {
            return false;
        };
        if change
            .iter()
            .any(|&(key, a, b)| area.get(&key).copied() != if redo { a } else { b })
        {
            from.clear();
            to.clear();
            return false;
        }
        Self::apply(area, &change, redo);
        to.push(change);
        true
    }
}
#[test]
fn history() {
    let mut a = Area::new();
    let mut h = History::default();
    for i in 0..27 {
        let mut b = Area::new();
        set(&mut b, [i - 4, i * 3], true);
        assert!(h.edit(&mut a, &b, true));
        assert!(!h.edit(&mut a, &b, true));
    }
    for _ in 0..24 {
        assert!(h.step(&mut a, false))
    }
    assert!(!h.step(&mut a, false));
    assert_eq!(count(&a), 3);
    assert!(h.step(&mut a, true));
    assert_eq!(count(&a), 4);
    let mask = a.clone();
    assert!(h.edit(&mut a, &mask, false));
    assert!(a.is_empty());
    assert!(!h.step(&mut a, true));
    assert!(h.step(&mut a, false));
    assert_eq!(mask, a);
    set(&mut a, [-4, 0], false);
    assert!(!h.step(&mut a, true));
}
