//! The parts of a pipe holder: a pluggable on each of its six faces and a wire on each of its
//! eight corners (`docs/architecture.md` 3.2). The block state says only whether a pipe has any (`plug`,
//! `wire`), which is what the host's outline and collision can be told; which pluggable stands on
//! which face and which corner holds which colour is its block entity's. The server keeps a table
//! of that for every loaded pipe, as R0's manager does for travelling items: the wires are walked
//! on it and the redstone is answered from it.
//!
//! A pluggable is a [`Pluggable`]: a definition registered once, whose data lives in its pipe's
//! block entity. `docs/wp08.md` has the whole interface for whoever adds one.
//!
//! The table is locked only around plain work on it, never around a call to the host, which would
//! come back into it. A hook takes what it needs out, calls the host, and puts it back; a hook
//! the host asks *during* such a call finds the table taken and answers as if it held nothing,
//! which the call that took it makes right again.

pub mod adaptor;
pub mod blocker;
pub mod edit;
pub mod geom;
pub mod render;
pub mod wire;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use crate::energy::MjHandler;
use crate::transport;
use crate::util::Pos;

use geom::Parts;

/// The six faces, in `Direction`'s order.
pub const SIDES: [&str; 6] = geom::SIDES;
/// The dyes in `DyeColor`'s order: a wire's colour is its number and one.
pub const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue",
    "brown", "green", "red", "black",
];

/// Wire elements one level tick looks at, however long the wires are.
const WIRE_ELEMENTS_A_TICK: usize = 1024;
/// Pipes at most a tick writes the parts of again for their block entity and their clients.
const WRITES_A_TICK: usize = 64;

// ---------------------------------------------------------------------------------------
// The interface
// ---------------------------------------------------------------------------------------

/// One kind of pluggable: BCCE's `PipePluggable` as a definition rather than an instance. What
/// separates one pluggable from another of the kind is `data`, saved in its pipe's block entity
/// and handed to every method. Three are wanted of every pluggable, `id`, `item` and
/// `bounding_box`; every other method has a default, so a pluggable says only what it does.
pub trait Pluggable: Send + Sync {
    /// Its registered name, as BCCE's `PluggableDefinition.identifier` spells it
    /// (`buildcrafttransport:blocker`). A saved pluggable is found again by it: never change it.
    fn id(&self) -> &'static str;
    /// The item that places it and that it is when it drops (`ItemPluggableSimple`); `None` for
    /// one no item places.
    fn item(&self) -> Option<ItemKey>;
    /// Its box in texels, as BCCE's `getBoundingBox` gives it for the face `side`: it is
    /// outlined, hit and picked by it.
    fn bounding_box(&self, side: usize) -> geom::Box16;

    /// `isBlocking`: the pipe does not connect on the face it stands on.
    fn blocking(&self) -> bool {
        false
    }
    fn blocks(&self, _data: &Compound) -> bool { self.blocking() }
    fn valid_stack(&self, _host: &dyn Host, _stack: &ItemStack) -> bool { true }
    fn draw_at(&self, draw: &mut dyn BlockEntityDrawContext, host: &dyn ClientHost, _pos: Pos, side: usize, data: &Compound) {
        self.draw(draw, host, side, data);
    }
    /// Its `onTick` is asked every level tick. Its pipe's redstone output starts from nothing
    /// at each tick, as BCCE's `TilePipeHolder` fills it before its pluggables tick, so a
    /// pluggable sets it again each tick. The wire outputs (`Pipe::set_wire_output`) stand
    /// until changed and are saved, as BCCE's `signalOutputs` are.
    fn ticking(&self) -> bool {
        false
    }
    /// To be sent again whenever a block next to its pipe changes: for a pluggable whose look
    /// depends on its neighbours (a facade's light), since a kept draw is not redrawn for them.
    fn watches_neighbours(&self) -> bool {
        false
    }
    /// 配置变更会重新登记。空门可以完全退出调度。
    fn needs_tick(&self, _data: &Compound) -> bool { self.ticking() }
    /// The block models it is drawn with, each written for the west face as BCCE's plug models
    /// are. They are baked turned to every face, and [`Pluggable::draw`] draws the one of its own.
    fn models(&self) -> &'static [&'static str] {
        &[]
    }
    /// 已离线按面烘焙的插件提供对应资源，其他插件沿用西面旋转。
    fn oriented_model(&self, _model: &str, _side: usize) -> Option<String> { None }

    /// Draws itself in its pipe's block entity, in blocks from the pipe's corner. The default
    /// draws its turned model with the terrain's shading. Nothing here may depend on the frame:
    /// the draw is kept until the pipe's block entity changes.
    fn draw(&self, draw: &mut dyn BlockEntityDrawContext, host: &dyn ClientHost, side: usize, _data: &Compound) {
        render::draw_models(self, draw, host, side);
    }

    /// The data a pluggable just placed starts with (`createSimplePluggable`).
    fn create(&self) -> Compound {
        Compound::new()
    }
    /// The data a pluggable just placed from `stack` starts with (`IItemPluggable.onPlace`).
    /// The default is [`Pluggable::create`]; a pluggable whose item carries data overrides it
    /// and keeps that data in its saved compound, so [`Pluggable::pick`] can put it back.
    fn create_from(&self, _stack: &ItemStack) -> Compound {
        self.create()
    }
    /// `IPlacementPredicate`: whether it may be placed on the face `side` of `pipe`.
    fn can_place(&self, _pipe: &Pipe<'_>, _side: usize) -> bool {
        true
    }
    /// 仅在玩家放置事务提交后发放成就。
    fn placed(&self, _host: &mut dyn ServerHost, _player: PlayerRef, _joined: bool, _data: &Compound) {}

    /// A player right-clicks it (`onPluggableActivate`): true when the click was used.
    fn activate(&self, _pipe: &mut Pipe<'_>, _data: &mut Compound, _player: PlayerRef) -> bool {
        false
    }
    /// `onTick`.
    fn tick(&self, _pipe: &mut Pipe<'_>, _data: &mut Compound) {}
    /// 快照只读时无需复制配置，原有插件可继续实现 tick。
    fn tick_snapshot(&self, pipe: &mut Pipe<'_>, data: &mut Arc<Compound>) {
        if self.needs_tick(data) {
            self.tick(pipe, Arc::make_mut(data));
        }
    }
    /// `onRemove`: it was taken off its pipe. `pipe` is the pipe without it.
    fn removed(&self, _pipe: &mut Pipe<'_>, _data: &Compound) {}
    /// The pipe's connections changed: a pluggable was placed or taken off, or a neighbour went.
    fn connection_changed(&self, _pipe: &mut Pipe<'_>, _data: &mut Compound) {}
    /// A wire of `colour` on its pipe began or stopped being powered.
    fn wires_changed(&self, _pipe: &mut Pipe<'_>, _data: &mut Compound, _colour: u8) {}
    /// `addDrops`: what it drops when its pipe is broken. The default is what it is picked as.
    fn drops(&self, data: &Compound) -> Vec<ItemStack> {
        self.pick(data).into_iter().collect()
    }
    /// `getPickStack`: what picking it gives. The default is its item.
    fn pick(&self, _data: &Compound) -> Option<ItemStack> {
        self.item().and_then(|item| ItemStack::new(item, 1))
    }
    /// `canConnectToRedstone`: it takes redstone from the face `to` of its pipe.
    fn connects_redstone(&self, _to: Option<usize>) -> bool {
        false
    }
    /// Minecraft Joules through it (`PipePluggable.getCapability`): a handler for the face it
    /// stands on, asked of the pipe as of any block.
    fn mj(&self, _at: BlockSide) -> Option<Box<dyn MjHandler>> {
        None
    }
    /// Asked once, when the mod registers: where it takes its item's key, which it then answers
    /// to [`Pluggable::item`].
    fn register(&self, _registrar: &mut dyn Registrar) {}
}

/// A pluggable's pipe while the pluggable is asked something: what `IPipeHolder` is to a
/// pluggable in BCCE. It lasts the one call it was made for; what it changes is written back when
/// the call ends. The pluggable asked holds its own data apart, so [`Pipe::plug`] does not show it.
pub struct Pipe<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    side: usize,
    fittings: &'a mut Fittings,
}

impl<'a> Pipe<'a> {
    pub fn host(&mut self) -> &mut dyn ServerHost {
        self.host
    }
    pub fn level(&self) -> LevelRef {
        self.level
    }
    pub fn pos(&self) -> Pos {
        self.pos
    }
    /// The face the pluggable asked stands on.
    pub fn side(&self) -> usize {
        self.side
    }
    /// The pipe's kind, as its `kind` property spells it.
    pub fn kind(&self) -> &'static str {
        self.fittings.kind
    }
    /// Whether the pipe is joined on `side`.
    pub fn joined(&self, side: usize) -> bool {
        self.fittings.joined >> side & 1 != 0
    }
    /// The pluggable on `side` and its data, if there is one.
    pub fn plug(&self, side: usize) -> Option<(&'static dyn Pluggable, &Compound)> {
        self.fittings.plugs.get(side)?.as_ref().map(|plug| (plug.def, plug.data.as_ref()))
    }
    /// The colour of the wire on the corner `part`, 1 to 16 ([`DYES`]), `None` for none.
    pub fn wire_colour(&self, part: usize) -> Option<u8> {
        self.fittings.wires.get(part).copied().filter(|colour| *colour != 0)
    }
    /// `WireManager.isPowered`: the wire on the corner `part` of this pipe is powered.
    pub fn wire_powered(&self, part: usize) -> bool {
        self.wire_colour(part).is_some() && self.fittings.powered >> part & 1 != 0
    }
    /// `WireManager.isAnyPowered`: a wire of `colour` on this pipe is powered.
    pub fn wire_any_powered(&self, colour: u8) -> bool {
        (0..8).any(|part| self.fittings.wires[part] == colour && self.wire_powered(part))
    }
    /// `isSignalOutputActive`: something feeds the wire of `colour` from the face `side`.
    pub fn wire_output(&self, side: usize, colour: u8) -> bool {
        self.fittings.wire_output(side, colour)
    }
    /// `setSignalOutput`, a pluggable's action: it feeds, or stops feeding, the wire of `colour`
    /// from the face `side`, and every wire of the colour joined to this pipe follows. Whether it
    /// changed.
    pub fn set_wire_output(&mut self, side: usize, colour: u8, active: bool) -> bool {
        let was = self.wire_output(side, colour);
        if let Some(bit) = output_bit(side, colour) {
            self.fittings.outputs = if active { self.fittings.outputs | 1 << bit } else { self.fittings.outputs & !(1 << bit) };
        }
        was != active && output_bit(side, colour).is_some()
    }
    /// What the pipe gives the block beyond its face `side` (`getRedstoneOutput`).
    pub fn redstone_output(&self, side: usize) -> u8 {
        self.fittings.redstone[side]
    }
    /// `IPipeHolder.setRedstoneOutput`: the pipe gives the block beyond its face `side` a signal
    /// of `value`, or all six with `None`. It stands until a tick of its pluggables begins.
    pub fn set_redstone_output(&mut self, side: Option<usize>, value: u8) {
        let value = value.min(15);
        match side {
            Some(side) => self.fittings.redstone[side] = value,
            None => self.fittings.redstone = [value; 6],
        }
    }
    /// `IPipeHolder.getRedstoneInput`: the signal the block beyond the face `side` gives, or the
    /// strongest of the six with `None`.
    pub fn redstone_input(&mut self, side: Option<usize>) -> u8 {
        let signal = |pipe: &mut Self, side: usize| {
            pipe.level
                .signal(pipe.host, offset(pipe.pos, side), Direction::ALL[side])
                .unwrap_or(0)
                .clamp(0, 15) as u8
        };
        match side {
            Some(side) => signal(self, side),
            None => (0..6).map(|side| signal(self, side)).max().unwrap_or(0),
        }
    }
    /// The parts of the pipe as the call sees them, for a caller that is no pluggable.
    pub fn fittings(&self) -> &Fittings {
        self.fittings
    }

    pub fn fittings_mut(&mut self) -> &mut Fittings {
        self.fittings
    }
}

/// The face `side` with a wire of `colour` is bit `side * 16 + colour - 1` of a pipe's outputs.
fn output_bit(side: usize, colour: u8) -> Option<usize> {
    (side < 6 && (1..=16).contains(&colour)).then_some(side * 16 + usize::from(colour - 1))
}

pub fn offset(pos: Pos, face: usize) -> Pos {
    std::array::from_fn(|axis| pos[axis] + geom::NORMALS[face][axis])
}

/// The face whose normal is `step`.
pub fn face_of(step: [i32; 3]) -> Option<usize> {
    geom::NORMALS.iter().position(|normal| *normal == step)
}

/// A dye's colour, 1 to 16, or `None` for a word that names none.
pub fn colour_named(word: &str) -> Option<u8> {
    DYES.iter().position(|dye| dye.eq_ignore_ascii_case(word)).map(|index| index as u8 + 1)
}

// ---------------------------------------------------------------------------------------
// The registry
// ---------------------------------------------------------------------------------------

static WIRE_ITEMS: LazyLock<Mutex<Vec<ItemKey>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Every pluggable there is. A package that adds one puts it here: the list is read without a
/// lock, at any time, on both sides.
pub fn all() -> &'static [&'static dyn Pluggable] {
    &ALL
}

/// Every pluggable, in the order they are registered.
static ALL: LazyLock<Vec<&'static dyn Pluggable>> = LazyLock::new(|| {
    let mut defs: Vec<&'static dyn Pluggable> = vec![
        &blocker::BLOCKER,
        &adaptor::ADAPTOR,
        &crate::robotics::station::ROBOT_STATION,
        &crate::silicon::plug::mounted::GLASS,
        &crate::silicon::plug::mounted::PANEL,
        &crate::silicon::plug::mounted::CLOCK,
        &crate::silicon::plug::devices::PULSE,
        &crate::silicon::plug::mounted::SENSOR,
    ];

    defs.extend(crate::silicon::gate::GATES.iter().map(|gate| gate as &dyn Pluggable));
    defs
});

/// The pluggable registered under `id`.
pub fn lookup(id: &str) -> Option<&'static dyn Pluggable> {
    all().iter().copied().find(|definition| definition.id() == id)
}

/// The pluggable an item places.
pub fn pluggable_of(item: ItemKey) -> Option<&'static dyn Pluggable> {
    all().iter().copied().find(|definition| definition.item() == Some(item))
}

/// The item of the pipe wire of `colour` (`ItemWire`), 1 to 16.
pub fn wire_item(colour: u8) -> Option<ItemKey> {
    WIRE_ITEMS.try_lock().ok()?.get(usize::from(colour.checked_sub(1)?)).copied()
}

/// The colour of a pipe wire's item.
pub fn wire_colour_of(item: ItemKey) -> Option<u8> {
    WIRE_ITEMS.try_lock().ok()?.iter().position(|known| *known == item).map(|index| index as u8 + 1)
}

/// Registers the wire items, the pluggables and the block part that takes the clicks: from
/// `Hooks::register`, once the pipe block's key is.
pub fn register(registrar: &mut dyn Registrar) {
    *WIRE_ITEMS.lock().unwrap() = DYES.iter().map(|dye| registrar.item_key(&format!("buildcrafttransport:wire/{dye}"))).collect();
    for definition in all() {
        definition.register(registrar);
    }
    registrar.block_part(transport::block_key(), edit::PlugBlock);
}

// ---------------------------------------------------------------------------------------
// What a pipe holds
// ---------------------------------------------------------------------------------------

/// A pluggable on a face: its definition and its data.
#[derive(Clone)]
pub struct Plug {
    pub def: &'static dyn Pluggable,
    pub data: Arc<Compound>,
}

impl PartialEq for Plug {
    fn eq(&self, other: &Self) -> bool {
        // One definition is one registered object.
        std::ptr::eq(self.def, other.def) && self.data == other.data
    }
}

/// What one pipe holds, as the server's table and a client's copy of the pipe both keep it.
#[derive(Clone, PartialEq)]
pub struct Fittings {
    pub plugs: [Option<Plug>; 6],
    /// A face whose saved pluggable is one no registered definition knows: it stands as none,
    /// and its data is left as saved, for the package that knows it.
    pub unknown: [bool; 6],
    /// The colour of the wire on each corner: 0 none, else 1 to 16.
    pub wires: [u8; 8],
    /// Bit `side * 16 + colour - 1` while something feeds the wire of `colour` from `side`.
    pub outputs: u128,
    /// The signal the pipe gives beyond each face, 0 to 15.
    pub redstone: [u8; 6],
    /// Bit `part` while that wire is powered.
    pub powered: u8,
    /// The joined faces, from the block state.
    pub joined: u8,
    /// The pipe's kind.
    pub kind: &'static str,
    /// Told to the clients again whenever it changes, which makes a kept draw be made anew.
    pub epoch: u32,
}

impl Default for Fittings {
    fn default() -> Self {
        Self {
            plugs: [None, None, None, None, None, None],
            unknown: [false; 6],
            wires: [0; 8],
            outputs: 0,
            redstone: [0; 6],
            powered: 0,
            joined: 0,
            kind: "structure",
            epoch: 0,
        }
    }
}

impl Fittings {
    /// The pipe as geometry and the wires see it.
    pub fn parts(&self) -> Parts {
        Parts { plugs: self.plug_mask(), blocking: self.blocking(), joined: self.joined, wires: self.wires, powered: self.powered }
    }

    /// Bit `side` when a known pluggable stands there.
    pub fn plug_mask(&self) -> u8 {
        (0..6).filter(|side| self.plugs[*side].is_some()).fold(0, |mask, side| mask | 1 << side)
    }

    /// The blocking faces: bit `side` when a blocking pluggable stands there.
    pub fn blocking(&self) -> u8 {
        (0..6).filter(|side| self.plugs[*side].as_ref().is_some_and(|plug| plug.def.blocks(&plug.data))).fold(0, |mask, side| mask | 1 << side)
    }

    /// Whether something feeds the wire of `colour` from the face `side`.
    pub fn wire_output(&self, side: usize, colour: u8) -> bool {
        output_bit(side, colour).is_some_and(|bit| self.outputs >> bit & 1 != 0)
    }

    /// The paint of a structure pipe (`Pipe.getColour`): none until a package paints one.
    pub fn colour(&self) -> Option<u8> {
        None
    }

    pub fn any_plug(&self) -> bool {
        self.plugs.iter().any(Option::is_some) || self.unknown.iter().any(|face| *face)
    }

    pub fn any_wire(&self) -> bool {
        self.wires.iter().any(|colour| *colour != 0)
    }

    /// Whether it holds nothing that is drawn or asked: an empty pipe.
    pub fn is_empty(&self) -> bool {
        !self.any_plug() && !self.any_wire() && self.outputs == 0
    }

    /// Whether it holds a pluggable that ticks.
    pub fn ticking(&self) -> bool {
        self.plugs.iter().flatten().any(|plug| plug.def.needs_tick(&plug.data))
    }

    /// Whether it holds a pluggable that watches its neighbours.
    pub fn watching(&self) -> bool {
        self.plugs.iter().flatten().any(|plug| plug.def.watches_neighbours())
    }
}

fn plug_key(side: usize) -> String {
    format!("plug_{}", SIDES[side])
}

fn plug_data_key(side: usize) -> String {
    format!("plugdata_{}", SIDES[side])
}

fn text(nbt: &Compound, key: &str) -> String {
    match nbt.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string().unwrap_or_default(),
        _ => String::new(),
    }
}

/// The parts saved in a pipe's block entity. They are flat keys, each always written with a value
/// (a pluggable that is not there is an empty name): a client's copy of a block entity is merged
/// into, so a key that merely went away would stay.
pub fn read(nbt: &Compound) -> Fittings {
    let mut fittings = Fittings::default();
    for side in 0..6 {
        let id = text(nbt, &plug_key(side));
        if id.is_empty() {
            continue;
        }
        match lookup(&id) {
            Some(def) => {
                let data = match nbt.get(&plug_data_key(side).as_str().into()) {
                    Some(Tag::Compound(data)) => data.clone(),
                    _ => Compound::new(),
                };
                fittings.plugs[side] = Some(Plug { def, data: data.into() });
            }
            None => fittings.unknown[side] = true,
        }
    }
    if let Some(Tag::ByteArray(wires)) = nbt.get(&"wires".into())
        && wires.len() == 8
    {
        fittings.wires = std::array::from_fn(|part| wires[part].min(16));
    }
    if let Some(Tag::IntArray(outputs)) = nbt.get(&"outputs".into()) {
        for pair in outputs.chunks_exact(2) {
            if let Some(bit) = output_bit(pair[0].rem_euclid(6) as usize, pair[1].clamp(1, 16) as u8) {
                fittings.outputs |= 1 << bit;
            }
        }
    }
    if let Some(Tag::Int(powered)) = nbt.get(&"powered".into()) {
        fittings.powered = *powered as u8;
    }
    if let Some(Tag::Int(epoch)) = nbt.get(&"epoch".into()) {
        fittings.epoch = epoch.unsigned_abs();
    }
    fittings
}

/// The parts of `fittings` as they are saved and sent: every key of [`read`]. A face with an
/// unknown pluggable is left alone.
pub fn write(fittings: &Fittings, out: &mut Compound) {
    for side in 0..6 {
        if fittings.unknown[side] {
            continue;
        }
        match &fittings.plugs[side] {
            Some(plug) => {
                out.insert(plug_key(side).as_str().into(), Tag::String(plug.def.id().into()));
                out.insert(plug_data_key(side).as_str().into(), Tag::Compound((*plug.data).clone()));
            }
            None => {
                out.insert(plug_key(side).as_str().into(), Tag::String("".into()));
            }
        }
    }
    out.insert("wires".into(), Tag::ByteArray(fittings.wires.to_vec()));
    let mut outputs = Vec::new();
    for side in 0..6 {
        for colour in 1..=16 {
            if fittings.wire_output(side, colour) {
                outputs.extend([side as i32, i32::from(colour)]);
            }
        }
    }
    out.insert("outputs".into(), Tag::IntArray(outputs));
    out.insert("powered".into(), Tag::Int(i32::from(fittings.powered)));
    out.insert("epoch".into(), Tag::Int(fittings.epoch as i32));
}

// ---------------------------------------------------------------------------------------
// The server's table
// ---------------------------------------------------------------------------------------

/// One level's pipes and their wires.
#[derive(Default)]
pub struct Level {
    pub name: String,
    /// The level as a `LevelRef` names it, for a caller that is told no name.
    pub key: Option<DimensionKey>,
    /// Every loaded pipe of the level.
    pub pipes: BTreeMap<Pos, Fittings>,
    pub wires: wire::Wires,
    /// The pipes that hold a wire: where a walk starts.
    pub seeds: BTreeSet<Pos>,
    /// The pipes that hold a pluggable that ticks.
    pub tickers: BTreeSet<Pos>,
    // 仅由单个手动脉冲器驱动时，从已有相位锚派生调度槽，不逐刻解码数据。
    manual: [BTreeSet<Pos>; 20],
    /// The pipes that hold a pluggable that watches its neighbours.
    pub watchers: BTreeSet<Pos>,
    /// Pipes whose parts are to be written to their block entity again, and so sent again.
    pub writes: VecDeque<Pos>,
    /// Pipes to be sent again with a new epoch, for a neighbour's change.
    pub resync: VecDeque<Pos>,
    /// 仅由管理员开启，至多记录同一根管 128 个连续游戏刻。
    trace_pulse: Option<(Pos, Vec<(i64, i32, i32, i32)>)>,
}

#[derive(Default)]
struct Server {
    levels: Vec<Level>,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(|| Mutex::new(Server::default()));

/// The level `name` for `f` to work on, made if the server has not seen it. `f` makes no host
/// call: one would come back into the table, which is locked meanwhile. `None` when the table is
/// taken just then.
pub fn with_level<T>(name: &str, f: impl FnOnce(&mut Level) -> T) -> Option<T> {
    let mut server = SERVER.try_lock().ok()?;
    let index = match server.levels.iter().position(|level| level.name == name) {
        Some(index) => index,
        None => {
            server.levels.push(Level { name: name.to_owned(), ..Level::default() });
            server.levels.len() - 1
        }
    };
    Some(f(&mut server.levels[index]))
}

/// As [`with_level`], for a level the server has seen.
pub fn with_known<T>(name: &str, f: impl FnOnce(&mut Level) -> T) -> Option<T> {
    let mut server = SERVER.try_lock().ok()?;
    let index = server.levels.iter().position(|level| level.name == name)?;
    Some(f(&mut server.levels[index]))
}

/// The parts of the pipe at `pos`, as the server holds them.
pub fn fittings(name: &str, pos: Pos) -> Option<Fittings> {
    with_known(name, |level| level.pipes.get(&pos).cloned()).flatten()
}

/// The blocking faces of the pipe at `pos` of the level `name`: none where the server holds no
/// pipe there. Asked without the host, so `update_shape` may ask it.
pub fn blocking(name: &str, pos: Pos) -> u8 {
    with_known(name, |level| level.pipes.get(&pos).map_or(0, Fittings::blocking)).unwrap_or(0)
}

/// The blocking faces of a pipe at `pos` in whichever level the server holds one: for a hook
/// that is told no level. A pipe of another level at the same place is told apart at the next tick.
pub fn blocking_anywhere(pos: Pos) -> u8 {
    SERVER.try_lock().ok().map_or(0, |server| {
        server.levels.iter().filter_map(|level| level.pipes.get(&pos)).map(Fittings::blocking).fold(0, |all, mask| all | mask)
    })
}

/// The parts of the pipe at `pos` and of the six it touches, for a ray or a walk there to be
/// answered without the table.
pub fn snapshot(name: &str, pos: Pos) -> Option<Snapshot> {
    with_known(name, |level| {
        Some(Snapshot {
            pos,
            here: level.pipes.get(&pos)?.clone(),
            around: std::array::from_fn(|face| level.pipes.get(&offset(pos, face)).map(Fittings::around)),
        })
    })
    .flatten()
}

/// A neighbouring pipe as far as a wire crossing to it cares.
#[derive(Clone, Copy)]
pub struct Around {
    pub parts: Parts,
    pub structure: bool,
    pub colour: Option<u8>,
}

impl Fittings {
    pub fn around(&self) -> Around {
        Around { parts: self.parts(), structure: self.kind == "structure", colour: self.colour() }
    }
}

/// One pipe and its neighbours, taken out of a table.
pub struct Snapshot {
    pub pos: Pos,
    pub here: Fittings,
    pub around: [Option<Around>; 6],
}

impl Snapshot {
    /// The wire segments this pipe draws and that are hit on it: `(segment, colour)`.
    pub fn betweens(&self) -> Vec<(usize, u8)> {
        let around = AroundWorld { pos: self.pos, here: self.here.around(), around: &self.around };
        self.here
            .parts()
            .betweens(|face| self.around[face].filter(|_| wire::can_wire_connect(&around, self.pos, face)).map(|other| other.parts.wires))
    }

    /// The box of the pluggable on `side`.
    pub fn plug_box(&self, side: usize) -> geom::Box16 {
        self.here.plugs[side].as_ref().map_or(geom::CENTER, |plug| plug.def.bounding_box(side))
    }

    /// The part the ray from the eye through `hit` meets in this pipe (`BlockPipeHolder.rayTrace`).
    pub fn select(&self, eye: [f64; 3], hit: [f64; 3]) -> geom::Target {
        geom::select(&self.here.parts(), |side| self.plug_box(side), self.pos, eye, hit, &self.betweens())
    }
}

/// One pipe and its six neighbours as the wires' rules read them.
pub struct AroundWorld<'a> {
    pub pos: Pos,
    pub here: Around,
    pub around: &'a [Option<Around>; 6],
}

impl AroundWorld<'_> {
    fn at(&self, pos: Pos) -> Option<Around> {
        let step: [i32; 3] = std::array::from_fn(|axis| pos[axis] - self.pos[axis]);
        if step == [0; 3] {
            Some(self.here)
        } else {
            face_of(step).and_then(|face| self.around[face])
        }
    }
}

impl wire::WireWorld for AroundWorld<'_> {
    fn parts(&self, pos: Pos) -> Option<Parts> {
        self.at(pos).map(|around| around.parts)
    }

    fn structure(&self, pos: Pos) -> bool {
        self.at(pos).is_some_and(|around| around.structure)
    }

    fn colour(&self, pos: Pos) -> Option<u8> {
        self.at(pos).and_then(|around| around.colour)
    }

    fn emits(&self, _: Pos, _: usize, _: u8) -> bool {
        false
    }
}

/// The table of one level as the wires are walked on it.
struct Table<'a> {
    pipes: &'a BTreeMap<Pos, Fittings>,
}

impl wire::WireWorld for Table<'_> {
    fn parts(&self, pos: Pos) -> Option<Parts> {
        self.pipes.get(&pos).map(Fittings::parts)
    }

    fn structure(&self, pos: Pos) -> bool {
        self.pipes.get(&pos).is_some_and(|fittings| fittings.kind == "structure")
    }

    fn colour(&self, pos: Pos) -> Option<u8> {
        self.pipes.get(&pos).and_then(Fittings::colour)
    }

    fn emits(&self, pos: Pos, side: usize, colour: u8) -> bool {
        self.pipes.get(&pos).is_some_and(|fittings| fittings.wire_output(side, colour))
    }
}

/// Takes a pipe out of the table, and the sets that depend on what it holds; the wires are
/// walked again if it held one.
fn forget(level: &mut Level, pos: Pos) {
    let went = level.pipes.remove(&pos).is_some_and(|fittings| fittings.any_wire());
    level.tickers.remove(&pos);
    for bucket in &mut level.manual { bucket.remove(&pos); }
    level.watchers.remove(&pos);
    level.seeds.remove(&pos);
    if went {
        level.wires.topology_changed();
    }
}

fn schedule(level: &mut Level, pos: Pos, ticker: bool) {
    level.tickers.remove(&pos);
    for bucket in &mut level.manual {
        bucket.remove(&pos);
    }
    if !ticker { return; }
    let f = &level.pipes[&pos];
    let mut parts = f.plugs.iter().flatten();
    if f.redstone == [0; 6] && f.outputs == 0
        && let Some(part) = parts.next()
        && parts.next().is_none()
        && part.def.id() == "buildcraftsilicon:pulsar"
        && let Some(slot) = crate::silicon::plug::devices::slot(&part.data)
    {
        level.manual[slot].insert(pos);
    } else {
        level.tickers.insert(pos);
    }
}

/// Keeps the sets that depend on what the pipe at `pos` holds in step with it, and walks the wires
/// again when it began or stopped holding one.
fn track(level: &mut Level, pos: Pos, held_wire: bool) {
    let Some(fittings) = level.pipes.get(&pos) else { return };
    // 最后一扇门拆下或清空后，仍需一次清零和邻居通知。
    let (wire, ticker, watch) = (fittings.any_wire(), fittings.ticking() || (fittings.redstone != [0; 6] || fittings.outputs != 0) && level.tickers.contains(&pos), fittings.watching());
    if fittings.plugs.iter().flatten().any(|part| part.def.id() == crate::robotics::station::ID) {
        crate::robotics::station::refresh(&level.name, pos);
    }
    if wire != held_wire {
        if wire {
            level.seeds.insert(pos);
        } else {
            level.seeds.remove(&pos);
        }
        level.wires.topology_changed();
    }
    schedule(level, pos, ticker);
    if watch {
        level.watchers.insert(pos);
    } else {
        level.watchers.remove(&pos);
    }
}

fn queue_write(level: &mut Level, pos: Pos) {
    if !level.writes.contains(&pos) {
        level.writes.push_back(pos);
    }
}

/// `setSignalOutput` as a test's tool plays a pluggable's action: whether the output changed.
pub fn emit(name: &str, pos: Pos, side: usize, colour: u8, active: bool) -> bool {
    with_known(name, |table| {
        let Some(fittings) = table.pipes.get_mut(&pos) else { return false };
        let was = fittings.wire_output(side, colour);
        if let Some(bit) = output_bit(side, colour) {
            fittings.outputs = if active { fittings.outputs | 1 << bit } else { fittings.outputs & !(1 << bit) };
        }
        if was != active && output_bit(side, colour).is_some() {
            table.wires.power_changed(pos, side, colour);
            queue_write(table, pos);
        }
        was != active
    })
    .unwrap_or(false)
}

/// `setRedstoneOutput` as a test's tool plays a pluggable's tick: the neighbours are told.
pub fn output(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, side: Option<usize>, value: u8) -> bool {
    let changed = with_known(name, |table| {
        let Some(fittings) = table.pipes.get_mut(&pos) else { return false };
        let value = value.min(15);
        let before = match side {
            Some(side) => {
                let before = fittings.redstone[side] != value;
                fittings.redstone[side] = value;
                before
            }
            None => {
                let before = fittings.redstone != [value; 6];
                fittings.redstone = [value; 6];
                before
            }
        };
        queue_write(table, pos);
        before
    })
    .unwrap_or(false);
    if changed && let Some(state) = level.block_state(&*host, pos) {
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
    }
    changed
}

/// Puts the parts of `next` in place of the pipe's at `pos`, as an edit leaves them: the pipe's
/// joins and kind are kept (a write of its block's state may have changed them meanwhile), and
/// the wires are walked again. `None` where the server holds no pipe there.
pub fn store(name: &str, pos: Pos, next: &Fittings) -> Option<()> {
    with_known(name, |level| {
        let Some(before) = level.pipes.get(&pos) else { return };
        let held_wire = before.any_wire();
        let Some(after) = level.pipes.get_mut(&pos) else { return };
        after.plugs = next.plugs.clone();
        after.unknown = next.unknown;
        after.wires = next.wires;
        after.outputs = next.outputs;
        after.powered = next.powered;
        track(level, pos, held_wire);
        level.wires.topology_changed();
    })
}

// ---------------------------------------------------------------------------------------
// What the hooks tell the table
// ---------------------------------------------------------------------------------------

/// The pipe's block entity came into the world on the server: its parts are what it saved, its
/// kind and joins are its state's, and it is the server's from now on.
pub fn loaded(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(name) = level.dimension().id(&*host) else { return };
    let Some(state) = level.block_state(&*host, pos) else { return };
    let kind = transport::kind_of_state(&*host, state);
    let joined = transport::mask_of(|key| state.property(&host.block_states(), key).ok().flatten().map(str::to_owned));
    let nbt = host.block_entity(level, pos).and_then(|entity| entity.data(&*host)).unwrap_or_default();
    let mut fittings = read(&nbt);
    fittings.joined = joined;
    fittings.kind = kind;
    let _ = with_level(&name, |table| {
        table.key = Some(level.dimension());
        let held_wire = table.pipes.get(&pos).is_some_and(|fittings| fittings.any_wire());
        table.pipes.insert(pos, fittings);
        track(table, pos, held_wire);
        // A pipe come back may be one a wire crosses to.
        table.wires.topology_changed();
    });
}

/// The block at `pos` became a pipe joined on `mask`, or stopped being a pipe (`None`). A pipe
/// that is new to the table has its kind from its entity's load, which follows.
pub fn block_changed(name: &str, pos: Pos, pipe: Option<u8>) {
    let _ = with_level(name, |level| match pipe {
        Some(mask) => {
            let held_wire = level.pipes.get(&pos).is_some_and(|fittings| fittings.any_wire());
            let fittings = level.pipes.entry(pos).or_default();
            let joins_moved = fittings.joined != mask && fittings.any_wire();
            fittings.joined = mask;
            track(level, pos, held_wire);
            if joins_moved {
                level.wires.topology_changed();
            }
        }
        None => forget(level, pos),
    });
}

/// A pipe's block entity left the world with its chunk: it is out of the wires until it loads again.
pub fn unloaded(name: &str, pos: Pos) {
    let _ = with_known(name, |level| forget(level, pos));
}

/// A chunk left the level: its pipes are out of the world until their entities load again.
pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    let _ = with_known(name, |level| {
        let mine: Vec<Pos> =
            level.pipes.keys().filter(|pos| pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]).copied().collect();
        for pos in mine {
            forget(level, pos);
        }
    });
}

/// The level closes: its pipes are not the server's any more.
pub fn level_unload(name: &str) {
    let _ = SERVER.try_lock().map(|mut server| server.levels.retain(|level| level.name != name));
}

/// The server stopped: nothing of any level is.
pub fn stopped() {
    let _ = SERVER.try_lock().map(|mut server| server.levels.clear());
}

/// A block next to the pipe at `pos` changed: a pluggable that watches its neighbours is to be
/// sent again.
pub fn neighbour_changed(name: &str, pos: Pos) {
    let _ = with_known(name, |level| {
        if level.watchers.contains(&pos) && !level.resync.contains(&pos) {
            level.resync.push_back(pos);
        }
    });
}

// BCCE 在调用插件前清零本管输出。批量求值期间，宿主经导体回查
// block_signal 时仍能看见上一轮数据，仅读输入期间屏蔽本管的反馈。
thread_local! {
    static READING: std::cell::Cell<Option<Pos>> = const { std::cell::Cell::new(None) };
}
pub fn gate_input(host: &dyn ServerHost, level: LevelRef, pos: Pos, side: usize) -> i32 {
    let at = offset(pos, side);
    // 管道模板是铁块，但管芯不能把另一面的强信号直接传过来。
    if let Some(value) = SERVER.try_lock().ok().and_then(|server| {
        let table = server.levels.iter().find(|table| table.key == Some(level.dimension()))?;
        table.pipes.get(&at).map(|p| p.redstone[side ^ 1])
    }) {
        return value.into();
    }
    let old = READING.replace(Some(pos));
    let input = level.signal(host, at, Direction::ALL[side]).unwrap_or(0);
    READING.set(old);
    input.clamp(0, 15)
}

/// What the pipe at `pos` gives beyond its face `side` (`getDirectSignal`). Asked very often and
/// from inside the level's updates: answered from the table alone.
pub fn signal(name: &str, pos: Pos, side: usize) -> u8 {
    if READING.get() == Some(pos) { return 0; }
    (side < 6)
        .then(|| with_known(name, |level| level.pipes.get(&pos).map_or(0, |fittings| fittings.redstone[side])))
        .flatten()
        .unwrap_or(0)
}

/// Whether the pipe at `pos` holds a pluggable: what makes it a signal source here, where every
/// pipe holder is one in BCCE (a bare pipe stays as R0 left it).
pub fn has_plug(name: &str, pos: Pos) -> bool {
    with_known(name, |level| level.pipes.get(&pos).is_some_and(|fittings| fittings.any_plug())).unwrap_or(false)
}

/// A pipe's MJ handler for a pluggable of its (`PipePluggable.getCapability`): the pipe is asked
/// as any block is, through the face `at.side`.
pub fn mj_handler(at: BlockSide) -> Option<Box<dyn MjHandler>> {
    let mut server = SERVER.try_lock().ok()?;
    let level = server.levels.iter_mut().find(|level| level.key == Some(at.level.dimension()))?;
    level.pipes.get(&at.pos)?.plugs.get(at.side? as usize)?.as_ref()?.def.mj(at)
}

// ---------------------------------------------------------------------------------------
// The tick
// ---------------------------------------------------------------------------------------

/// One level's tick: the pluggables tick, the wires are walked a fixed number of elements, and
/// what changed is written to the block entities and told to the neighbours and the clients.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    // The pluggables that tick: their pipe's outputs begin from nothing, as BCCE's do.
    let now = level.game_time(host).unwrap_or_default();
    let batch: Vec<(Pos, Fittings)> = with_known(name, |table| {
        table.key = Some(level.dimension());
        table.tickers.iter().chain(&table.manual[now.rem_euclid(20) as usize])
            .filter_map(|&pos| Some((pos, table.pipes.get(&pos)?.clone()))).collect()
    })
    .unwrap_or_default();
    let mut results: Vec<(Pos, Fittings, Fittings)> = Vec::with_capacity(batch.len());
    for (pos, before) in batch {
        let mut after = before.clone();
        after.redstone = [0; 6];
        let saved = ask_snapshot(host, level, pos, &mut after, |definition, _, pipe, data| { definition.tick_snapshot(pipe, data); crate::silicon::plug::devices::apply(pipe); });
        if saved || after.plugs != before.plugs || after.redstone != before.redstone || after.outputs != before.outputs {
            results.push((pos, before, after));
        }
    }
    let observe = with_known(name, |table| table.trace_pulse.as_ref().map(|(p, _)| *p)).flatten();
    let time = observe.and_then(|_| level.game_time(host));
    let mut notify: Vec<Pos> = Vec::new();
    let _ = with_known(name, |table| {
        for (pos, before, after) in results {
            let Some(entry) = table.pipes.get_mut(&pos) else { continue };
            entry.redstone = after.redstone;
            let done = !after.ticking() && after.redstone == [0; 6];
            if before.plugs != after.plugs || before.outputs != after.outputs {
                entry.plugs = after.plugs.clone();
                entry.outputs = after.outputs;
                for side in 0..6 {
                    for colour in 1..=16 {
                        if before.wire_output(side, colour) != after.wire_output(side, colour) {
                            table.wires.power_changed(pos, side, colour);
                        }
                    }
                }
                queue_write(table, pos);
            }
            if done || before.plugs != after.plugs && after.plugs.iter().flatten().all(|p| p.def.id() == "buildcraftsilicon:pulsar") {
                schedule(table, pos, !done);
            }
            if before.redstone != after.redstone {
                notify.push(pos);
            }
        }
        if let Some((pos, rows)) = &mut table.trace_pulse
            && let Some(t) = time
            && let Some(p) = table.pipes.get(pos).and_then(|f| f.plugs.iter().flatten().find(|p| p.def.id()=="buildcraftsilicon:pulsar")) {
            let field = |key| crate::util::int(&p.data, key);
            rows.push((t, crate::silicon::plug::devices::stage(&p.data,t), field("gateEnabledTicks"), field("gateSinglePulses")));
            if rows.len() > 128 { rows.remove(0); }
        }
    });
    // The wires: a fixed number of elements, then the pipes whose power moved.
    let moved: Vec<(Pos, u8, u8)> = with_known(name, |table| {
        // Every tick moves the job in hand; the seeds are read by the one tick that starts it.
        let seeds: Vec<Pos> = if table.wires.starting() { table.seeds.iter().copied().collect() } else { Vec::new() };
        table.wires.step(&Table { pipes: &table.pipes }, &seeds, WIRE_ELEMENTS_A_TICK);
        let mut moved = Vec::new();
        for pos in table.wires.take_changed() {
            let mask = table.wires.mask(pos);
            let Some(fittings) = table.pipes.get_mut(&pos) else { continue };
            if fittings.powered != mask {
                moved.push((pos, fittings.powered, mask));
                fittings.powered = mask;
                queue_write(table, pos);
            }
        }
        moved
    })
    .unwrap_or_default();
    let (writes, resyncs): (Vec<Pos>, Vec<Pos>) = with_known(name, |table| {
        let count = WRITES_A_TICK.min(table.writes.len());
        let writes: Vec<Pos> = table.writes.drain(..count).collect();
        let count = WRITES_A_TICK.min(table.resync.len());
        let resyncs: Vec<Pos> = table.resync.drain(..count).collect();
        for pos in &resyncs {
            if let Some(fittings) = table.pipes.get_mut(pos) {
                fittings.epoch = fittings.epoch.wrapping_add(1) | 1;
            }
        }
        (writes, resyncs)
    })
    .unwrap_or_default();
    for pos in writes.into_iter().chain(resyncs) {
        write_one(host, level, name, pos);
    }
    // What the pluggables told of their wires changed is written at the next tick.
    for (pos, was, now) in moved {
        if told_power(host, level, &name, pos, was, now) {
            let _ = with_known(name, |table| queue_write(table, pos));
        }
    }
    for pos in notify {
        let Some(state) = level.block_state(&*host, pos) else { continue };
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
    }
}

/// Writes the parts of the pipe at `pos` to its block entity, which sends them to its clients.
pub fn write_one(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) {
    let Some(fittings) = with_known(name, |table| table.pipes.get(&pos).cloned()).flatten() else { return };
    let Some(entity) = host.block_entity(level, pos) else { return };
    let mut patch = Compound::new();
    write(&fittings, &mut patch);
    if entity.merge_data(host, patch).unwrap_or(false) {
        host.block_entity_sync(pos);
    }
}

/// Asks every pluggable on the pipe at `pos` something with its pipe in hand. Each is handed its
/// own data apart; whether any left it changed, to be saved.
pub fn ask<F>(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, fittings: &mut Fittings, mut ask: F) -> bool
where
    F: FnMut(&'static dyn Pluggable, usize, &mut Pipe<'_>, &mut Compound),
{
    ask_snapshot(host, level, pos, fittings, |def, side, pipe, data| {
        ask(def, side, pipe, Arc::make_mut(data));
    })
}

fn ask_snapshot<F>(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, fittings: &mut Fittings, mut ask: F) -> bool
where
    F: FnMut(&'static dyn Pluggable, usize, &mut Pipe<'_>, &mut Arc<Compound>),
{
    let mut changed = false;
    for side in 0..6 {
        let Some(mut current) = std::mem::take(&mut fittings.plugs[side]) else { continue };
        let definition = current.def;
        let before = current.data.clone();
        {
            let mut pipe = Pipe { host: &mut *host, level, pos, side, fittings };
            ask(definition, side, &mut pipe, &mut current.data);
        }
        changed |= !Arc::ptr_eq(&before, &current.data) && before != current.data;
        fittings.plugs[side] = Some(current);
    }
    changed
}

/// Tells every pluggable on the pipe which of its wires began or stopped being powered, and puts
/// what they changed back, the new power kept: the table already holds it. Whether they changed
/// their data or what they feed the wires.
fn told_power(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, was: u8, now: u8) -> bool {
    let Some(mut after) = with_known(name, |table| table.pipes.get(&pos).cloned()).flatten() else { return false };
    after.powered = now;
    let before = after.clone();
    let _ = ask(host, level, pos, &mut after, |definition, _, pipe, data| {
        for part in 0..8 {
            if was >> part & 1 != now >> part & 1 && let Some(colour) = pipe.wire_colour(part) {
                definition.wires_changed(pipe, data, colour);
            }
        }
    });
    (after.plugs != before.plugs || after.outputs != before.outputs) && store(name, pos, &after).is_some()
}

/// `bc plug`, `bc wire`, `bc emit`, `bc signal`, `bc wrench`: the tools the acceptance script
/// drives the parts by. A player never needs them.
pub fn command(host: &mut dyn ServerHost, what: &str, argument: edit::Argument<'_>) -> Result<String, String> {
    edit::command(host, what, argument)
}

/// The last `block_drops` events on a pipe, for `bc trace`.
pub fn drop_trace() -> String {
    edit::drop_trace()
}

/// The last right clicks on a pipe as the server had them, for `bc aim`.
pub fn click_trace() -> String {
    edit::click_trace()
}

pub fn pulse_trace(name: &str, pos: Pos) -> String {
    with_known(name, |table| {
        if let Some((at, rows)) = table.trace_pulse.take() && at == pos {
            return format!("{rows:?}");
        }
        table.trace_pulse = Some((pos, Vec::new()));
        "开始逐刻记录".to_owned()
    }).unwrap_or_default()
}

/// 物品过面直接读该维度的插件快照，不复制表，也不在锁内调用宿主。
pub fn lens(level: LevelRef, pos: Pos, side: u8) -> Option<transport::sim::lens::Lens> {
    let server = SERVER.try_lock().ok()?;
    let table = server.levels.iter().find(|l| l.key == Some(level.dimension()))?;
    let plug = table.pipes.get(&pos)?.plugs.get(side as usize)?.as_ref()?;
    (plug.def.id() == "buildcraftsilicon:lens").then(|| transport::sim::lens::Lens::from_damage(crate::util::int(&plug.data, "Damage")))
}

pub fn blocks_mj(at: BlockSide) -> bool {
    let Some(side) = at.side else { return false };
    let Ok(server) = SERVER.try_lock() else { return true };
    server.levels.iter().find(|l| l.key == Some(at.level.dimension()))
        .and_then(|l| l.pipes.get(&at.pos)).is_some_and(|f| f.blocking() & (1 << side as usize) != 0)
}
