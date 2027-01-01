//! 规划器，按 spike-07 在客户端维护一张动态纹理。
pub mod codec;
mod machine;
pub mod map;
use crate::gui::menu;
use crate::util::Pos as Cell;
pub use machine::{click, inspect, register};
use map::{Area, Tile, Tool};
use mod_api::*;
use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex, OnceLock};
pub const MENU: &str = "buildcraftrobotics:zone_planner";
/// The map window's image (BCCE: `buildcraftrobotics:dynamic/zone_planner_map`).
pub const TEXTURE: &str = "buildcraftrobotics:zone/map";
const OLD: &str = "buildcraftrobotics:gui/zone_planner_legacy";
const BACKGROUND: &str = "buildcraftrobotics:gui/zone_planner";
const BUTTONS: &str = "buildcraftrobotics:gui/zone_planner_buttons";
/// BCCE's window and its map window (`SIZE_X`, `SIZE_Y`, 213 x 100 at (8, 8)).
pub const WIDTH: f32 = 256.0;
pub const HEIGHT: f32 = 228.0;
pub const MAP: [f32; 4] = [8.0, 8.0, 213.0, 100.0];
const HISTORY_Y: f32 = 110.0;
const TOOL_Y: f32 = 128.0;
const COLOUR: [f32; 2] = [8.0, 146.0];
const STEP: f32 = 18.0;
/// The editor's selection frame on the background (BCCE `drawEditorSelection`).
const SELECTED: [f32; 4] = [0.0, 228.0, 16.0, 16.0];
/// BCCE's zoom range (`blocksPerPixel`).
pub const MIN_BPP: f64 = 0.125;
pub const MAX_BPP: f64 = 8.0;
/// Chunks coloured a level tick.
pub const PER_TICK: usize = 2;
/// Client ticks between two rebuilds of the image (BCCE: 100 ms).
const REFRESH_EVERY: u8 = 2;
/// Client ticks between two requests, and the chunks a request asks for at most.
const ASK_EVERY: u32 = 10;
const ASK_MOST: usize = 24;
/// A chunk the server had not loaded is asked for again after this.
const ASK_AGAIN: u32 = 400;
/// No request at all when the view spans more chunks than this.
const SPAN_MOST: usize = 4096;
/// `DyeColor.getTextColor`, the sixteen brushes in BCCE's order.
const DYES: [[u8; 3]; 16] = [
    [0xF9, 0xFF, 0xFE],
    [0xF9, 0x80, 0x1D],
    [0xC7, 0x4E, 0xBD],
    [0x3A, 0xB3, 0xDA],
    [0xFE, 0xD8, 0x3D],
    [0x80, 0xC7, 0x1F],
    [0xF3, 0x8B, 0xAA],
    [0x47, 0x4F, 0x52],
    [0x9D, 0x9D, 0x97],
    [0x2E, 0xB1, 0xA6],
    [0x89, 0x32, 0xB8],
    [0x3C, 0x44, 0xAA],
    [0x83, 0x54, 0x32],
    [0x54, 0x6D, 0x1B],
    [0xA1, 0x27, 0x22],
    [0x14, 0x15, 0x19],
];

// ---- What crosses the wire and what is saved ----

/// A zone of one colour: for each chunk it covers `cx, cz` and the chunk's 256 bits
/// (`zone_map::pack`).
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct ZoneData {
    pub color: u8,
    pub chunks: Vec<i32>,
}

impl ZoneData {
    pub fn cells(&self) -> usize {
        map::count(&map::unpack(&self.chunks))
    }
}

/// The chunks a client wants coloured, as `cx, cz` pairs.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct ChunkRequest {
    pub token: i32,
    pub chunks: Vec<i32>,
}

/// One chunk's map: 256 map colour ids and the height of each column (the block above its highest
/// one), or nothing at all for a chunk the server has not loaded.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct ChunkColors {
    pub token: i32,
    pub x: i32,
    pub z: i32,
    pub colors: Vec<u8>,
    pub heights: Vec<i16>,
}

/// The planner at `at` and its zones, sent to whoever opens it.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct Zones {
    pub token: i32,
    pub at: Vec<i32>,
    pub list: Vec<ZoneData>,
    pub layer: u8,
    pub name: String,
}

/// The client's whole set of zones for the planner at `at`: what a stroke, an undo or a clear left.
#[derive(Clone, Debug, Default, PartialEq, PayloadCodec)]
pub struct ZoneEdit {
    pub token: i32,
    pub at: Vec<i32>,
    pub zones: Vec<ZoneData>,
    pub layer: u8,
    pub name: String,
}

pub static COLORS: OnceLock<ToClient<ChunkColors>> = OnceLock::new();
pub static ZONE_SET: OnceLock<ToClient<Zones>> = OnceLock::new();
pub static REQUEST: OnceLock<ToServer<ChunkRequest>> = OnceLock::new();
pub static EDIT: OnceLock<ToServer<ZoneEdit>> = OnceLock::new();
/// The chunk's map colours; `None` for a chunk the server has not loaded.
fn colour(host: &dyn Host, level: LevelRef, [cx, cz]: [i32; 2]) -> Option<(Vec<u8>, Vec<i16>)> {
    let chunk = host.chunk(level, [cx, cz])?;
    let heights = chunk.heightmap(host, Heightmap::WorldSurface)?;
    let states = host.block_states();
    let mut colors = Vec::with_capacity(256);
    for z in 0..16usize {
        for x in 0..16usize {
            let top = i32::from(heights.get(x + z * 16).copied().unwrap_or(0));
            // As BCCE's `sampleSurface`: from the top block down to the first one with a colour.
            colors.push(
                (top - 4..top)
                    .rev()
                    .find_map(|y| {
                        level
                            .block_state(host, [cx * 16 + x as i32, y, cz * 16 + z as i32])
                            .and_then(|state| states.map_color(state))
                            .filter(|color| *color != 0)
                    })
                    .unwrap_or(0),
            );
        }
    }
    Some((colors, heights))
}

type Point = [i32; 2];
type Pixels = (Vec<u8>, Vec<i16>);
struct View {
    viewer: PlayerRef,
    dimension: String,
    token: i32,
    sent: HashMap<Point, Pixels>,
}
#[derive(Default)]
struct Maps {
    views: Vec<View>,
    queue: VecDeque<(String, PlayerRef, i32, Point)>,
    requests: u64,
    coloured: u64,
    packets: u64,
    unavailable: u64,
}
static MAPS: LazyLock<Mutex<Maps>> = LazyLock::new(Default::default);
pub fn reset_server() {
    *MAPS.lock().unwrap() = Maps::default()
}
pub fn stats() -> String {
    let m = MAPS.lock().unwrap();
    format!(
        "requests={} coloured={} packets={} pending={} views={} unavailable={}",
        m.requests,
        m.coloured,
        m.packets,
        m.queue.len(),
        m.views.len(),
        m.unavailable
    )
}
pub fn close(uuid: u128) {
    let mut m = MAPS.lock().unwrap();
    m.views.retain(|v| v.viewer.uuid() != uuid);
    m.queue.retain(|v| v.1.uuid() != uuid);
}
pub fn changed(dim: &str, key: Point) {
    invalidate(dim, key, None)
}
pub fn block_changed(dim: &str, [x, y, z]: Cell) {
    invalidate(
        dim,
        [x >> 4, z >> 4],
        Some((y, ((x & 15) + 16 * (z & 15)) as usize)),
    )
}
fn invalidate(dim: &str, key: Point, column: Option<(i32, usize)>) {
    let mut m = MAPS.lock().unwrap();
    let Maps { views, queue, .. } = &mut *m;
    for v in views.iter() {
        if v.dimension == dim
            && v.sent.get(&key).is_some_and(|(_, heights)| {
                column
                    .is_none_or(|(y, i)| heights.get(i).is_some_and(|top| y >= i32::from(*top) - 4))
            })
            && !queue.iter().any(|q| q.2 == v.token && q.3 == key)
        {
            queue.push_back((dim.to_owned(), v.viewer, v.token, key));
        }
    }
}
fn valid(h: &dyn ServerHost, p: PlayerRef, t: i32) -> Option<(LevelRef, Cell)> {
    let (l, pos) = menu::open_for(h, p, t)?;
    (l.block(h, pos) == h.block_key(MENU)).then_some((l, pos))
}
fn on_request(r: ChunkRequest, c: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(p) = c.player() else { return Ok(()) };
    let Ok(h) = c.server_host() else {
        return Ok(());
    };
    let Some((l, pos)) = valid(h, p, r.token) else {
        return Ok(());
    };
    if r.chunks.is_empty() {
        let (layer, list, name, _) = machine::load(h, pos);
        if let Some(tx) = ZONE_SET.get() {
            let _ = tx.send(
                h,
                p,
                &Zones {
                    token: r.token,
                    at: pos.to_vec(),
                    list,
                    name,
                    layer,
                },
            );
        }
        return Ok(());
    }
    let Some(dim) = l.dimension().id(&*h) else {
        return Ok(());
    };
    let mut m = MAPS.lock().unwrap();
    m.requests += 1;
    if !m.views.iter().any(|v| v.token == r.token) {
        m.views.retain(|v| v.viewer != p);
        m.views.push(View {
            viewer: p,
            dimension: dim.clone(),
            token: r.token,
            sent: HashMap::new(),
        });
    }
    let q = &mut m.queue;
    for pair in r.chunks.chunks_exact(2).take(ASK_MOST) {
        if q.len() >= 512 {
            break;
        }
        if pair[0].abs_diff(pos[0] >> 4) <= 128 && pair[1].abs_diff(pos[2] >> 4) <= 128 {
            q.push_back((dim.clone(), p, r.token, [pair[0], pair[1]]));
        }
    }
    Ok(())
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    for _ in 0..PER_TICK {
        let Some((_, p, token, [x, z])) = ({
            let q = &mut MAPS.lock().unwrap().queue;
            q.iter().position(|v| v.0 == dim).and_then(|i| q.remove(i))
        }) else {
            break;
        };
        if valid(h, p, token).is_none() {
            close(p.uuid());
            continue;
        }
        let pixels = colour(h, l, [x, z]);
        {
            let mut m = MAPS.lock().unwrap();
            m.coloured += u64::from(pixels.is_some());
            m.unavailable += u64::from(pixels.is_none());
            let Some(v) = m.views.iter_mut().find(|v| v.token == token) else {
                continue;
            };
            let key = [x, z];
            if v.sent.get(&key) == pixels.as_ref() && pixels.is_some() {
                continue;
            }
            if pixels.is_none() && v.sent.get(&key).is_some_and(|p| p.0.is_empty()) {
                continue;
            }
            if v.sent.len() >= SPAN_MOST && !v.sent.contains_key(&key) {
                continue;
            }
            v.sent.insert(key, pixels.clone().unwrap_or_default());
            m.packets += 1;
        }
        let (colors, heights) = pixels.unwrap_or_default();
        if let Some(tx) = COLORS.get() {
            let _ = tx.send(
                h,
                p,
                &ChunkColors {
                    token,
                    x,
                    z,
                    colors,
                    heights,
                },
            );
        }
    }
}
fn broadcast(
    h: &mut dyn ServerHost,
    pos: Cell,
    layer: u8,
    list: &[ZoneData],
    name: &str,
    except: Option<i32>,
) {
    let Some(tx) = ZONE_SET.get() else { return };
    let dim = h.dimension();
    let viewers: Vec<_> = MAPS
        .lock()
        .unwrap()
        .views
        .iter()
        .filter(|v| v.dimension == dim && except != Some(v.token))
        .map(|v| (v.viewer, v.token))
        .collect();
    for (p, token) in viewers {
        if menu::opening(token).is_some_and(|o| o.pos == pos && o.player == p.uuid()) {
            let _ = tx.send(
                h,
                p,
                &Zones {
                    token,
                    at: pos.to_vec(),
                    list: list.to_vec(),
                    name: name.into(),
                    layer,
                },
            );
        }
    }
}
fn on_edit(e: ZoneEdit, c: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(p) = c.player() else { return Ok(()) };
    let Ok(h) = c.server_host() else {
        return Ok(());
    };
    let Some((l, pos)) = valid(h, p, e.token) else {
        return Ok(());
    };
    if e.layer >= 16 || e.at != pos || e.zones.len() > 16 {
        return Ok(());
    }
    let (_, mut list, _, rev) = machine::load(h, pos);
    let mut seen = 0u16;
    for zone in &e.zones {
        if zone.color >= 16
            || seen & (1 << zone.color) != 0
            || zone.chunks.len() > 40960
            || zone.chunks.len() % 10 != 0
        {
            return Ok(());
        }
        seen |= 1 << zone.color;
        let old = list
            .iter()
            .find(|z| z.color == zone.color)
            .map(|z| map::unpack(&z.chunks))
            .unwrap_or_default();
        for row in zone.chunks.chunks_exact(10) {
            if row[0].abs_diff(pos[0] >> 4) > 128
                || row[1].abs_diff(pos[2] >> 4) > 128
                || (h.chunk(l, [row[0], row[1]]).is_none()
                    && !old.get(&[row[0], row[1]]).is_some_and(|bits| {
                        bits.words().iter().enumerate().all(|(i, b)| {
                            ((row[2 + i * 2] as u32 as u64) | ((row[3 + i * 2] as u64) << 32)) & !b
                                == 0
                        })
                    }))
            {
                return Ok(());
            }
        }
    }
    list.retain(|z| seen & (1 << z.color) == 0);
    list.extend(e.zones.into_iter().filter(|z| !z.chunks.is_empty()));
    machine::store(
        h,
        pos,
        e.layer,
        &list,
        &e.name.chars().take(32).collect::<String>(),
        rev.wrapping_add(1),
    );
    broadcast(h, pos, e.layer, &list, &e.name, Some(e.token));
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// A stroke between two cells.
    Stroke { from: [i32; 2], to: [i32; 2] },
    /// The map's centre is `start` (the centre at the press) less the pointer's way since
    /// `anchor` (window pixels), so the map follows the pointer; `held` is the world point first
    /// under the pointer, where a click (no drag, `moved` false) centres as BCCE's does.
    Pan {
        start: [f64; 2],
        held: [f64; 2],
        anchor: [f32; 2],
        moved: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Undo,
    Redo,
    Clear,
    Tool(Tool),
    Colour(u8),
}

pub struct Client {
    /// The planner whose screen is up.
    pub planner: Option<Cell>,
    /// The world point the map is centred on, and its scale, blocks a pixel.
    pub center: [f64; 2],
    pub bpp: f64,
    tiles: HashMap<[i32; 2], Tile>,
    /// When each chunk was last asked for.
    asked: HashMap<[i32; 2], u32>,
    /// The server named the planner (`Zones` came): its menu data is not looked at any more.
    named: bool,
    name: String,
    focus: bool,
    modified: u16,
    layers: [Area; 16],
    tool: Tool,
    erase: bool,
    color: u8,
    history: [map::History; 16],
    legacy: bool,
    full: bool,
    drag: Option<Drag>,
    /// What the stroke under way would paint.
    preview: Area,
    /// The image exists.
    made: bool,
    /// The image is out of date.
    dirty: bool,
    cooldown: u8,
    /// The zones changed and are not sent yet.
    saving: bool,
    /// Tell the server at once what the client shows.
    tick: u32,
    token: i32,
}

impl Client {
    fn new() -> Self {
        Self {
            planner: None,
            center: [0.5; 2],
            bpp: 1.0,
            tiles: HashMap::new(),
            asked: HashMap::new(),
            named: false,
            name: String::new(),
            focus: false,
            modified: 0,
            layers: Default::default(),
            history: Default::default(),
            tool: Tool::Rect,
            erase: false,
            color: 0,
            legacy: false,
            full: false,
            drag: None,
            preview: Area::new(),
            made: false,
            dirty: true,
            cooldown: 0,
            saving: false,

            tick: 0,
            token: 0,
        }
    }

    /// The planner's screen is up: another planner centres the map on itself.
    fn opened(&mut self, planner: Cell) {
        if self.planner == Some(planner) {
            return;
        }
        self.planner = Some(planner);
        self.name.clear();
        self.full = false;
        self.focus = false;
        self.modified = 0;
        self.saving = false;
        self.center = [f64::from(planner[0]), f64::from(planner[2])];
        self.bpp = 1.0;
        self.asked.clear();
        self.drag = None;
        self.history = Default::default();
        self.layers = Default::default();
        self.erase = false;
        self.tool = Tool::Rect;
        self.dirty = true;
    }

    /// The world point a point of the window shows.
    fn world_at(&self, at: [f32; 2]) -> [f64; 2] {
        std::array::from_fn(|axis| {
            self.center[axis] + f64::from(at[axis] - MAP[axis] - MAP[axis + 2] / 2.0) * self.bpp
        })
    }

    /// The block at a point of the window.
    fn cell_at(&self, at: [f32; 2]) -> [i32; 2] {
        self.world_at(at).map(|value| value.floor() as i32)
    }

    /// Where a block's near corner is in the window.
    fn screen_at(&self, cell: [i32; 2]) -> [f32; 2] {
        std::array::from_fn(|axis| {
            MAP[axis]
                + MAP[axis + 2] / 2.0
                + ((f64::from(cell[axis]) - self.center[axis]) / self.bpp) as f32
        })
    }

    /// The map window's pixels: each takes the colour of the block under its centre (`zone_map::pixel`).
    fn build(&mut self) -> Vec<u8> {
        let (width, height) = (MAP[2] as usize, MAP[3] as usize);
        let i = self.color as usize;
        let zones = [(&self.layers[i], DYES[i])];
        let mut pixels = vec![0u8; width * height * 4];
        for py in 0..height {
            let wz = (self.center[1] + (py as f64 - height as f64 / 2.0) * self.bpp).floor() as i32;
            for px in 0..width {
                let wx =
                    (self.center[0] + (px as f64 - width as f64 / 2.0) * self.bpp).floor() as i32;
                pixels[(py * width + px) * 4..(py * width + px) * 4 + 4]
                    .copy_from_slice(&map::pixel(&self.tiles, &zones, wx, wz));
            }
        }
        self.dirty = false;
        self.cooldown = REFRESH_EVERY;
        pixels
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.saving = true;
        self.modified |= 1 << self.color;
    }
    fn paint(&mut self, cells: Area, add: bool) {
        let i = self.color as usize;
        if self.history[i].edit(&mut self.layers[i], &cells, add) {
            self.changed()
        }
    }
    fn step(&mut self, redo: bool) {
        let i = self.color as usize;
        if self.history[i].step(&mut self.layers[i], redo) {
            self.changed()
        }
    }
    fn serialize(&self) -> Vec<ZoneData> {
        self.layers
            .iter()
            .enumerate()
            .filter(|(i, _)| self.modified & (1 << i) != 0)
            .map(|(i, a)| ZoneData {
                color: i as u8,
                chunks: map::pack(a),
            })
            .collect()
    }
    fn wanted(&mut self) -> Option<ChunkRequest> {
        if self.planner.is_none() || self.tick % ASK_EVERY != 0 {
            return None;
        }
        let (half_w, half_h) = (
            f64::from(MAP[2]) / 2.0 * self.bpp,
            f64::from(MAP[3]) / 2.0 * self.bpp,
        );
        let low = [
            (self.center[0] - half_w).floor() as i32 >> 4,
            (self.center[1] - half_h).floor() as i32 >> 4,
        ];
        let high = [
            (self.center[0] + half_w).ceil() as i32 >> 4,
            (self.center[1] + half_h).ceil() as i32 >> 4,
        ];
        if (high[0] - low[0] + 1) as usize * (high[1] - low[1] + 1) as usize > SPAN_MOST {
            return None;
        }
        let middle = [
            self.center[0].floor() as i32 >> 4,
            self.center[1].floor() as i32 >> 4,
        ];
        let mut missing: Vec<([i32; 2], i32)> = Vec::new();
        for cx in low[0]..=high[0] {
            for cz in low[1]..=high[1] {
                let key = [cx, cz];
                if self.tiles.contains_key(&key)
                    || self
                        .asked
                        .get(&key)
                        .is_some_and(|at| self.tick.wrapping_sub(*at) < ASK_AGAIN)
                {
                    continue;
                }
                let (dx, dz) = (cx - middle[0], cz - middle[1]);
                missing.push((key, dx * dx + dz * dz));
            }
        }
        if missing.is_empty() {
            return None;
        }
        missing.sort_unstable_by_key(|(_, far)| *far);
        missing.truncate(ASK_MOST);
        let mut chunks = Vec::with_capacity(missing.len() * 2);
        for (key, _) in &missing {
            self.asked.insert(*key, self.tick);
            chunks.extend_from_slice(key);
        }
        Some(ChunkRequest {
            token: self.token,
            chunks,
        })
    }
}
static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::new()));

fn lock() -> std::sync::MutexGuard<'static, Client> {
    CLIENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Another world: nothing of the old one is kept.
pub fn reset() {
    *lock() = Client::new();
}

/// The planner's screen is gone: the image and the colours stay, a stroke under way does not.
pub fn closed() {
    let mut client = lock();
    client.planner = None;
    client.tiles.clear();
    client.layers = Default::default();
    client.drag = None;
    client.preview = Area::new();
}

/// The pointer's place in the window.
fn screen_size(screen: &ScreenView<'_>) -> [f32; 2] {
    [2. * screen.rect[0] + WIDTH, 2. * screen.rect[1] + HEIGHT]
}
pub fn foreground(draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if !is_planner(screen) {
        return;
    }
    let cl = lock();
    if !cl.full {
        return;
    }
    let [w, h] = screen_size(screen);
    draw.fill([0., 0., w, h], 0xff808080);
    if cl.made {
        draw.sprite(TEXTURE, [0., 0., MAP[2], MAP[3]], [0., 0., w, h], None);
    }
    if let Some(Drag::Stroke { from, to }) = cl.drag {
        let a = cl.screen_at([from[0].min(to[0]), from[1].min(to[1])]);
        let b = cl.screen_at([from[0].max(to[0]) + 1, from[1].max(to[1]) + 1]);
        frame(
            draw,
            [
                (a[0] - 8.) * w / MAP[2],
                (a[1] - 8.) * h / MAP[3],
                (b[0] - a[0]) * w / MAP[2],
                (b[1] - a[1]) * h / MAP[3],
            ],
            dye(DYES[cl.color as usize]),
        );
    }
}
fn local(screen: &ScreenView<'_>) -> [f32; 2] {
    if lock().full {
        let [w, h] = screen_size(screen);
        return [
            8. + screen.mouse[0] * MAP[2] / w,
            9. + screen.mouse[1] * MAP[3] / h,
        ];
    }

    [
        screen.mouse[0] - screen.rect[0],
        screen.mouse[1] - screen.rect[1],
    ]
}

fn in_map(at: [f32; 2]) -> bool {
    (MAP[0]..MAP[0] + MAP[2]).contains(&at[0]) && (MAP[1]..MAP[1] + MAP[3]).contains(&at[1])
}

fn hit(at: [f32; 2]) -> Option<Hit> {
    let over = |x: f32, y: f32| (x..x + 16.0).contains(&at[0]) && (y..y + 16.0).contains(&at[1]);
    [Hit::Undo, Hit::Redo, Hit::Clear]
        .into_iter()
        .zip([8.0, 26.0, 62.0])
        .find(|(_, x)| over(*x, HISTORY_Y))
        .map(|(hit, _)| hit)
        .or_else(|| {
            [Tool::Eraser, Tool::Rect, Tool::Oval, Tool::Pen]
                .into_iter()
                .enumerate()
                .find(|(index, _)| over(8.0 + STEP * *index as f32, TOOL_Y))
                .map(|(_, tool)| Hit::Tool(tool))
        })
        .or_else(|| {
            (0..16u8)
                .find(|index| {
                    over(
                        COLOUR[0] + STEP * f32::from(index / 4),
                        COLOUR[1] + STEP * f32::from(index % 4),
                    )
                })
                .map(Hit::Colour)
        })
}

fn is_planner(screen: &ScreenView<'_>) -> bool {
    screen.menu == Some(MENU)
}

fn frame(draw: &mut dyn DrawContext, [x, y, width, height]: [f32; 4], argb: u32) {
    draw.fill([x, y, width, 1.0], argb);
    draw.fill([x, y + height - 1.0, width, 1.0], argb);
    draw.fill([x, y + 1.0, 1.0, height - 2.0], argb);
    draw.fill([x + width - 1.0, y + 1.0, 1.0, height - 2.0], argb);
}

fn dye(dye: [u8; 3]) -> u32 {
    0xFF00_0000 | u32::from_be_bytes([0, dye[0], dye[1], dye[2]])
}

/// The planner's screen: the window, the map (the image), what is under the pointer, the tools.
pub fn draw(host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
    let cursor = host.cursor();
    let [ox, oy] = event.origin;
    let draw = &mut *event.draw;
    let at = [cursor[0] - ox, cursor[1] - oy];
    let extra = menu::session(host).unwrap_or_default();
    let mut client = lock();
    if extra.len() >= 16 {
        let i = |at: usize| i32::from_le_bytes(extra[at..at + 4].try_into().unwrap());
        if client.token != i(0) || client.planner.is_none() {
            client.token = i(0);
            client.named = true;
            client.opened([i(4), i(8), i(12)]);
        }
    }
    let policy = crate::config::get().zone_legacy;
    if let Some(legacy) = policy {
        client.legacy = legacy;
    }
    let legacy = client.legacy;
    let base = if legacy { OLD } else { BACKGROUND };
    let rect = |[x, y, width, height]: [f32; 4]| [ox + x, oy + y, width, height];
    if !crate::gui::art::sprite(
        draw,
        base,
        [0.0, 0.0, WIDTH, HEIGHT],
        rect([0.0, 0.0, WIDTH, HEIGHT]),
        None,
    ) {
        draw.fill(rect([0.0, 0.0, WIDTH, HEIGHT]), 0xFF_C6_C6_C6);
    }
    let mut map = rect(MAP);
    if legacy {
        map[1] += 1.;
    }
    // BCCE's `MAP_BACKGROUND_COLOUR` until the image is there.
    draw.fill(map, 0xFF_80_80_80);
    if client.made && !draw.sprite(TEXTURE, [0.0, 0.0, MAP[2], MAP[3]], map, None) {}
    let over = in_map(at);
    if client.planner.is_some() && draw.push_clip(map).is_ok() {
        let side = (1.0 / client.bpp as f32).max(1.0);
        let stroke = match client.drag {
            Some(Drag::Stroke { from, to }) => Some((from, to)),
            Some(Drag::Pan { .. }) => None,
            None => None,
        };
        if let Some((from, to)) = stroke {
            // The stroke's bounds in its colour (BCCE `drawSelectionRect`).
            let [ax, ay] = client.screen_at([from[0].min(to[0]), from[1].min(to[1])]);
            let [bx, by] = client.screen_at([from[0].max(to[0]) + 1, from[1].max(to[1]) + 1]);
            frame(
                draw,
                [ax + ox, ay + oy, (bx - ax).max(1.0), (by - ay).max(1.0)],
                dye(DYES[usize::from(client.color)]),
            );
        } else if over {
            let [x, y] = client.screen_at(client.cell_at(at));
            frame(draw, [x + ox, y + oy, side, side], 0xFF_FF_FF_FF);
        }
        let _ = draw.pop_clip();
    }
    let icon = |draw: &mut dyn DrawContext, sprite: &str, at: [f32; 2], source: [f32; 4]| {
        draw.sprite(sprite, source, rect([at[0], at[1], 16.0, 16.0]), None);
    };
    let button = |d: &mut dyn DrawContext, x: f32, y: f32, w: f32, h: f32, t: &str| {
        d.fill(rect([x, y, w, h]), 0xffa0a0a0);
        d.fill(rect([x, y, w, 1.]), 0xfff0f0f0);
        d.fill(rect([x, y, 1., h]), 0xfff0f0f0);
        d.fill(rect([x, y + h - 1., w, 1.]), 0xff404040);
        d.fill(rect([x + w - 1., y, 1., h]), 0xff404040);
        d.text(
            t,
            [ox + x + (w - 6. * t.len() as f32) * 0.5, oy + y + 3.],
            0xff202020,
            false,
        );
    };
    if policy.is_none() {
        button(draw, 218., -16., 17., 16., "L");
        button(draw, 237., -16., 17., 16., "M");
    }
    let (nx, nw) = if legacy { (28., 156.) } else { (108., 136.) };
    draw.fill(rect([nx, 129., nw, 12.]), 0xffa0a0a0);
    draw.fill(rect([nx + 1., 130., nw - 2., 10.]), 0xff000000);
    draw.text(&client.name, [ox + nx + 3., oy + 131.], 0xffffffff, false);
    if legacy {
        button(
            draw,
            27.,
            111.,
            15.,
            15.,
            if client.erase { "-" } else { "+" },
        );
        button(draw, 44., 111., 20., 15., "FS");
    } else {
        let hover = hit(at);
        for (index, (hit, x)) in [Hit::Undo, Hit::Redo, Hit::Clear]
            .into_iter()
            .zip([8.0, 26.0, 62.0])
            .enumerate()
        {
            icon(
                draw,
                BUTTONS,
                [x, HISTORY_Y],
                [
                    16.0 * index as f32,
                    if hover == Some(hit) { 16.0 } else { 0.0 },
                    16.0,
                    16.0,
                ],
            );
        }
        let tools = [Tool::Eraser, Tool::Rect, Tool::Oval, Tool::Pen];
        let sprites = [
            "buildcraftrobotics:gui/eraser",
            "buildcraftrobotics:gui/2d_square",
            "buildcraftrobotics:gui/2d_circle",
            "buildcraftrobotics:gui/pen",
        ];
        for (index, tool) in tools.into_iter().enumerate() {
            let at = [8.0 + STEP * index as f32, TOOL_Y];
            icon(draw, sprites[index], at, [0.0, 0.0, 16.0, 16.0]);
            if client.tool == tool || tool == Tool::Eraser && client.erase {
                icon(draw, BACKGROUND, at, SELECTED);
            }
        }
    }
    for index in 0..16u8 {
        // BCCE numbers the brushes down each column: `column * 4 + row`.
        let at = [
            COLOUR[0] + STEP * f32::from(index / 4),
            COLOUR[1] + STEP * f32::from(index % 4),
        ];
        draw.sprite(
            &format!("buildcraftrobotics:gui/zone_brush_{index}"),
            [0., 0., 16., 16.],
            rect([at[0], at[1], 16., 16.]),
            Some(0xfffcfcfc),
        );
        if client.color == index {
            icon(draw, BACKGROUND, at, SELECTED);
        }
    }
    let progress = event
        .data
        .first()
        .copied()
        .unwrap_or_default()
        .clamp(0, 120) as f32;
    if progress > 0. {
        let h = (28. * progress / 120.).ceil();
        draw.sprite(
            BACKGROUND,
            [16., 228., 8., h],
            rect([236., 26., 8., h]),
            None,
        );
    }
}
fn stroke_of(tool: Tool, from: [i32; 2], to: [i32; 2]) -> Area {
    map::cells(tool, from, to)
        .into_iter()
        .fold(Area::new(), |mut area, cell| {
            map::set(&mut area, cell, true);
            area
        })
}

/// A press on the planner's screen; true when the mod took it.
pub fn pressed(event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> bool {
    if !is_planner(event.screen) {
        return false;
    }
    let at = local(event.screen);
    let mut client = lock();
    client.focus = (129.0..141.).contains(&at[1])
        && if client.legacy {
            (28.0..184.).contains(&at[0])
        } else {
            (108.0..244.).contains(&at[0])
        };
    if client.focus {
        return true;
    }
    if crate::config::get().zone_legacy.is_none()
        && (-16.0..0.).contains(&at[1])
        && ((218.0..235.).contains(&at[0]) || (237.0..254.).contains(&at[0]))
    {
        client.legacy = at[0] < 235.;
        client.tool = Tool::Rect;
        client.erase = false;
        client.drag = None;
        return true;
    }
    if client.legacy && (111.0..126.).contains(&at[1]) && (44.0..64.).contains(&at[0]) {
        client.full = true;
        client.bpp = client.bpp.min(4.);
        client.dirty = true;
        return true;
    }
    if client.legacy && (111.0..126.).contains(&at[1]) && (27.0..42.).contains(&at[0]) {
        client.erase = !client.erase;
        return true;
    }
    let hit = if client.legacy && at[1] < 146. {
        None
    } else {
        hit(at)
    };
    let at = [at[0], at[1] - if client.legacy { 1. } else { 0. }];
    let taken = match (event.button, hit) {
        (0, Some(Hit::Undo)) => {
            client.step(false);
            true
        }
        (0, Some(Hit::Redo)) => {
            client.step(true);
            true
        }
        (0, Some(Hit::Clear)) => {
            let cells = client.layers[client.color as usize].clone();
            client.paint(cells, false);
            true
        }
        (0, Some(Hit::Tool(Tool::Eraser))) => {
            client.erase = !client.erase;
            true
        }
        (0, Some(Hit::Tool(tool))) => {
            client.tool = tool;
            true
        }
        (0, Some(Hit::Colour(color))) => {
            if client.color != color {
                client.color = color;
                client.changed();
            }
            true
        }
        // A left press on the map starts a stroke.
        (0, None) if in_map(at) => {
            let cell = client.cell_at(at);
            client.preview = stroke_of(client.tool, cell, cell);
            client.drag = Some(Drag::Stroke {
                from: cell,
                to: cell,
            });
            client.dirty = true;
            true
        }
        // A right press takes hold of the map where the pointer is; a right drag carries it
        // along, a right click (no drag) centres it there as BCCE's does (`released`).
        (1, _) if in_map(at) => {
            let held = client.world_at(at);
            client.drag = Some(Drag::Pan {
                start: client.center,
                held,
                anchor: at,
                moved: false,
            });
            client.dirty = true;
            true
        }
        _ => false,
    };
    taken
}

/// The pointer moves with a button down on the planner's screen.
pub fn dragged(event: &mut ScreenMouseDraggedPreEvent<'_>) -> bool {
    if !is_planner(event.screen) {
        return false;
    }
    let mut at = local(event.screen);
    let mut client = lock();
    if client.legacy {
        at[1] -= 1.;
    }
    client.drag = match client.drag {
        Some(Drag::Stroke { from, to: prev }) => {
            let to = client.cell_at([at[0].clamp(8., 220.), at[1].clamp(8., 107.)]);
            if client.tool == Tool::Pen {
                for p in map::cells(Tool::Pen, prev, to) {
                    map::set(&mut client.preview, p, true)
                }
            } else if prev != to {
                client.preview = stroke_of(client.tool, from, to)
            }
            client.dirty = true;
            Some(Drag::Stroke { from, to })
        }
        Some(Drag::Pan {
            start,
            held,
            anchor,
            ..
        }) => {
            client.center = [
                start[0] - f64::from(at[0] - anchor[0]) * client.bpp,
                start[1] - f64::from(at[1] - anchor[1]) * client.bpp,
            ];
            client.dirty = true;
            Some(Drag::Pan {
                start,
                held,
                anchor,
                moved: true,
            })
        }
        None => None,
    };
    client.drag.is_some()
}

/// A button goes up on the planner's screen: a stroke ends and is painted.
pub fn released(event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> bool {
    if !is_planner(event.screen) {
        return false;
    }
    let mut client = lock();
    match client.drag.take() {
        Some(Drag::Stroke { .. }) => {
            let cells = std::mem::take(&mut client.preview);
            if map::count(&cells) > 0 {
                let add = !client.erase;
                client.paint(cells, add);
            }
            client.dirty = true;
            true
        }
        // A right click without a drag: BCCE centres on the block under the pointer
        // (`screenToWorld`), not between blocks.
        Some(Drag::Pan {
            held, moved: false, ..
        }) => {
            client.center = held.map(|value| value.floor());
            client.dirty = true;
            true
        }
        Some(Drag::Pan { moved: true, .. }) => true,
        None => false,
    }
}

/// The wheel over the map: the scale halves or doubles about the pointer (BCCE `mouseScrolled`).
pub fn scrolled(event: &mut ScreenMouseScrolledPreEvent<'_>) -> bool {
    if !is_planner(event.screen) {
        return false;
    }
    let mut at = local(event.screen);
    if lock().legacy {
        at[1] -= 1.;
    }
    if !in_map(at) {
        return false;
    }
    let mut client = lock();
    let factor = match event.scroll[1] {
        value if value > 0.0 => 0.5,
        value if value < 0.0 => 2.0,
        _ => return false,
    };
    let next = (client.bpp * factor).clamp(MIN_BPP, if client.full { 4. } else { MAX_BPP });
    if (next - client.bpp).abs() < 1e-9 {
        return false;
    }
    // The point under the pointer stays under it.
    let shown = client.world_at(at);
    client.bpp = next;
    client.center = [
        shown[0] - (shown[0] - client.center[0]) * factor,
        shown[1] - (shown[1] - client.center[1]) * factor,
    ];
    client.dirty = true;
    true
}

/// A client tick: the image when it is out of date (at most every [`REFRESH_EVERY`] ticks), the
/// chunks to ask for, the zones to save, and every two seconds what the client did.
pub fn client_tick(host: &mut dyn ClientHost) {
    let (pixels, request, edit) = {
        let mut client = lock();
        if client.planner.is_none() {
            return;
        }
        client.tick = client.tick.wrapping_add(1);
        client.cooldown = client.cooldown.saturating_sub(1);
        let pixels = (client.planner.is_some() && client.dirty && client.cooldown == 0)
            .then(|| client.build());
        let request = if client.named {
            client.named = false;
            Some(ChunkRequest {
                token: client.token,
                chunks: vec![],
            })
        } else {
            client.wanted()
        };
        let edit = std::mem::take(&mut client.saving).then(|| ZoneEdit {
            layer: client.color,
            token: client.token,
            at: client
                .planner
                .map(|planner| planner.to_vec())
                .unwrap_or_default(),
            zones: client.serialize(),
            name: client.name.clone(),
        });
        client.modified = 0;
        (pixels, request, edit)
    };
    if let Some(pixels) = pixels {
        let id = Identifier::parse(TEXTURE).unwrap();
        let made = lock().made;
        let result = if made {
            host.update_dynamic_texture(&id, MAP[2] as u32, MAP[3] as u32, &pixels)
        } else {
            host.create_dynamic_texture(&id, MAP[2] as u32, MAP[3] as u32, &pixels)
        };
        let mut client = lock();
        match result {
            Ok(()) => client.made = true,
            Err(DynamicTextureError::NameTaken) => {
                client.made = true;
                client.dirty = true;
            }
            Err(_) => {
                // Nothing comes of trying again at once.
                client.cooldown = REFRESH_EVERY;
            }
        }
    }
    if let Some(request) = request
        && let Some(token) = REQUEST.get()
        && let Err(error) = token.send(host, &request)
    {
        let _ = error;
    }
    if let Some(edit) = edit
        && let Some(token) = EDIT.get()
    {
        let _ = token.send(host, &edit);
    }
}
pub fn on_colors(colors: ChunkColors, _: &mut dyn IPayloadContext) -> Result<(), String> {
    let mut client = lock();
    if client.token != colors.token {
        return Ok(());
    }
    client.tiles.insert(
        [colors.x, colors.z],
        Tile::whole(colors.colors, colors.heights).unwrap_or_default(),
    );
    client.dirty = true;
    Ok(())
}

pub fn on_zones(zones: Zones, _: &mut dyn IPayloadContext) -> Result<(), String> {
    let mut client = lock();
    // The server names the planner and holds its zones, unless a stroke of ours is still on its way.
    if let Some(at) = zones.at.get(..3) {
        if client.token != zones.token {
            return Ok(());
        }
        client.color = zones.layer;
        client.name = zones.name;
        client.opened(std::array::from_fn(|axis| at[axis]));
    }
    if !client.saving {
        client.history = Default::default();
        client.layers = Default::default();
        for z in zones.list {
            if z.color < 16 {
                client.layers[z.color as usize] = map::unpack(&z.chunks)
            }
        }
    }
    client.dirty = true;
    Ok(())
}

pub fn input(screen: &ScreenView<'_>, key: &str, c: Option<char>, modifiers: u32) -> bool {
    if !is_planner(screen) {
        return false;
    }
    let mut cl = lock();
    if !cl.focus {
        if cl.legacy && key == "key.keyboard.m" {
            cl.full = modifiers & 1 != 0;
            if cl.full {
                cl.bpp = cl.bpp.min(4.);
            }
            cl.dirty = true;
            return true;
        }
        if cl.full && key == "key.keyboard.escape" {
            cl.full = false;
            cl.drag = None;
            return true;
        }
        if !cl.legacy && modifiers & 2 != 0 {
            match key {
                "key.keyboard.z" => cl.step(modifiers & 1 != 0),
                "key.keyboard.y" => cl.step(true),
                "key.keyboard.backspace" => {
                    let stroke = cl.layers[cl.color as usize].clone();
                    cl.paint(stroke, false);
                }
                _ => return false,
            }
            return true;
        }
        return false;
    }
    if let Some(ch) = c {
        if !ch.is_control() && cl.name.chars().count() < 32 {
            cl.name.push(ch);
            cl.saving = true;
        }
    } else if key == "key.keyboard.backspace" {
        if cl.name.pop().is_some() {
            cl.saving = true;
        }
    } else if matches!(key, "key.keyboard.enter" | "key.keyboard.escape") {
        cl.focus = false;
    }
    true
}
