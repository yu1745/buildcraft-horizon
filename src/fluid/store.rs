//! A machine's tanks as the world keeps them (`docs/wp05.md` §3): in an attachment of its block
//! entity, read and written only through the fluid handler, so that the host's transactions undo a
//! write (`move_resources` drains first and fills second, and when the target takes only part it
//! aborts the nested transaction and tries again with that part). No table in memory holds what a
//! tank has: `DUE` holds addresses whose clients are owed a message, never contents.
//!
//! A machine declares its tanks once (`declare`): name, capacity, whether it may be filled or
//! drained, an optional filter, and what each of its six faces opens. The declaration is static;
//! the contents are the attachment `TANKS`, laid out as BCCE's `TankManager.serializeNBT()`: a
//! compound per tank under the tank's name, holding the fluid as `FluidStackUtil.saveOptional`
//! writes one (`id`, `amount`, `components`).
//!
//! What the clients are told is a second attachment, `TOLD`, which the engine sends to the clients
//! that see the block entity. It is written from the level's tick for the machines whose tanks
//! moved, each in its own slot of every `DEFAULT_UPDATE_RATE` ticks (the server half of
//! `FluidSmoother`), and is never read back by a handler: it is the message, not state. A tank that
//! went empty leaves no key behind, so a machine that holds nothing sends an empty compound once
//! (the clients merge, so a key once sent has to be cleared once).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::fluid::smoothing::DEFAULT_UPDATE_RATE;
use crate::fluid::tank::{AnyFluid, Stack, Tank, TankManager};
use crate::inventory::filter::FluidFilter;
use crate::inventory::fluid::{Fluid, FluidCompat};
use crate::util::Pos;

/// A fluid as the game names it: its registered id. The flowing form of a fluid
/// (`mymod:flowing_oil`, `minecraft:flowing_water`) is the same fluid as its source, as the two
/// are one `FluidType` in BCCE.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FluidId(pub String);

impl FluidId {
    pub fn new(id: &str) -> Self {
        let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
        Self(if let Some(source) = path.strip_prefix("flowing_") { format!("{namespace}:{source}") } else { id.to_owned() })
    }
}

impl Fluid for FluidId {
    fn is_empty(&self) -> bool {
        self.0.is_empty() || self.0 == "minecraft:empty"
    }

    fn same_type(&self, other: &Self) -> bool {
        self == other
    }
}

/// A fluid's data components: none, or the compound as the game saves it.
pub type Data = Option<Compound>;

/// A fluid stack as the game's tanks hold one.
pub type GameStack = Stack<FluidId, Data>;

/// `FluidCompatRegistry` after `registerFluidCompatibility`: the thirty `c:` groups with their
/// canonical fluids, and the spout's oil in the crude oil's group.
///
/// The registry is built once and lent out for the mod's whole life. `FluidCompat` keeps the rule
/// that decides whether a fluid is in a tag as a boxed closure, which is neither `Send` nor
/// `Sync`; a wasm guest is one thread of execution and the host never runs two callbacks at once,
/// so lending it out of a `static` is what the single-threaded guest allows (the same reason the
/// rest of this mod keeps its state in `LazyLock<Mutex<_>>`).
struct Shared(Option<FluidCompat<FluidId>>);

// SAFETY: a wasm guest has one thread; the value is only ever read, and only from a callback.
unsafe impl Sync for Shared {}
// SAFETY: as above; nothing moves it between guests.
unsafe impl Send for Shared {}

static COMPAT: OnceLock<Shared> = OnceLock::new();

fn compat() -> &'static FluidCompat<FluidId> {
    COMPAT
        .get_or_init(|| {
            let mut compat = FluidCompat::new();
            for group in crate::fluid::table::compat_groups() {
                let aliases: Vec<FluidId> = group.aliases.iter().map(|alias| FluidId::new(&format!("{}:{alias}", crate::fluid::table::NS))).collect();
                compat.register(&group.tag, FluidId::new(&crate::fluid::table::FLUIDS[group.canonical].id()), aliases, |_: &FluidId| false);
            }
            Shared(Some(compat))
        })
        .0
        .as_ref()
        .expect("the compat registry of the fluid commons")
}

/// What a machine says about one of its tanks (`new Tank(name, capacity, tile, filter)`).
pub struct TankSpec {
    pub name: &'static str,
    /// In millibuckets.
    pub capacity: u32,
    configured: Option<fn() -> u32>,
    pub fill: bool,
    pub drain: bool,
    pub filter: Option<Box<dyn FluidFilter<GameStack> + Send + Sync>>,
    /// The most one `insert` call takes however much room the tank reports; none for all that
    /// fits. A destination that takes less than it says, for the rollback tests.
    pub per_call: Option<u32>,
    /// Whether `capacity` answers the tank's total capacity rather than the room it has left, as
    /// NeoForge's `getCapacityAsLong` does (the trait says capacity is not free space). Some
    /// handlers in the wild do this; the move must conserve either way.
    pub total_capacity: bool,
}

impl TankSpec {
    /// A tank that may be filled and drained and takes any fluid.
    pub fn new(name: &'static str, capacity: u32) -> Self {
        Self { name, capacity, configured: None, fill: true, drain: true, filter: None, per_call: None, total_capacity: false }
    }

    /// `setCanFill` and `setCanDrain`: input-only is `io(true, false)`, output-only `io(false, true)`.
    pub fn io(mut self, fill: bool, drain: bool) -> Self {
        self.fill = fill;
        self.drain = drain;
        self
    }

    /// The most one `insert` call takes, however much room the tank reports.
    pub fn per_call(mut self, most: u32) -> Self {
        self.per_call = Some(most);
        self
    }

    /// Answer the tank's total capacity from `capacity` instead of its free room.
    pub fn total_capacity(mut self) -> Self {
        self.total_capacity = true;
        self
    }

    /// `setFilter`: a filter of work package 02's (`inventory::filter`), which borrows the
    /// fluid compat registry for as long as the mod runs (`store::compat`).
    pub fn filter(mut self, filter: impl FluidFilter<GameStack> + Send + Sync + 'static) -> Self {
        self.filter = Some(Box::new(filter));
        self
    }

    /// A filter of a closure over the fluid stack, which is never empty (`Validator`).
    pub fn only(self, rule: impl Fn(&GameStack) -> bool + Send + Sync + 'static) -> Self {
        self.filter(crate::fluid::tank::Validator(rule))
    }

    /// 注册期还没有开世界。创建槽位时才读取本次世界生效的容量。
    pub fn configured(mut self, capacity: fn() -> u32) -> Self {
        self.configured = Some(capacity);
        self
    }

    pub fn limit(&self) -> u32 {
        self.configured.map_or(self.capacity, |read| read())
    }

    fn tank(&'static self) -> Tank<'static, FluidId, Data> {
        let tank = Tank::new(self.name, u64::from(self.limit()), compat()).io(self.fill, self.drain);
        match &self.filter {
            Some(filter) => tank.filtered(SharedFilter(filter.as_ref())),
            None => tank.filtered(AnyFluid),
        }
    }
}

/// A spec's filter as a tank's, without copying it.
struct SharedFilter<'a>(&'a (dyn FluidFilter<GameStack> + Send + Sync));

impl FluidFilter<GameStack> for SharedFilter<'_> {
    fn matches(&self, fluid: Option<&GameStack>) -> bool {
        self.0.matches(fluid)
    }
}

/// What a face of a machine opens: nothing, filling only, draining only, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Closed,
    In,
    Out,
    Both,
}

impl Face {
    pub fn fill(self) -> bool {
        matches!(self, Face::In | Face::Both)
    }

    pub fn drain(self) -> bool {
        matches!(self, Face::Out | Face::Both)
    }
}

/// What a machine declares: its tanks and its faces, by `Direction`'s number (down, up, north,
/// south, west, east; `util::SIDES`).
pub struct MachineSpec {
    pub tanks: Vec<TankSpec>,
    pub faces: [Face; 6],
}

impl MachineSpec {
    /// With every face open to filling and draining.
    pub fn new(tanks: Vec<TankSpec>) -> Self {
        Self { tanks, faces: [Face::Both; 6] }
    }

    pub fn faces(mut self, faces: [Face; 6]) -> Self {
        self.faces = faces;
        self
    }

    pub fn face(mut self, side: usize, face: Face) -> Self {
        if let Some(slot) = self.faces.get_mut(side) {
            *slot = face;
        }
        self
    }

    /// The tanks as the tank logic has them, with what the attachment holds loaded into them.
    fn manager(&'static self, stored: &Stored) -> TankManager<'static, FluidId, Data> {
        let mut tanks = TankManager::with(compat(), self.tanks.iter().map(|tank| tank.tank()).collect());
        tanks.load(&stored.tanks);
        tanks
    }

    /// The slots of the fluid handler: the tanks that can be drained at all, output-only ones
    /// first (`TankManager.getDrainOrderTanks`). Whoever takes fluid slot by slot takes it as
    /// `TankManager.drain` would.
    pub fn slots(&self) -> Vec<usize> {
        let order = |both: bool| {
            (0..self.tanks.len()).filter(move |index| {
                let tank = &self.tanks[*index];
                tank.drain && (if both { tank.fill } else { !tank.fill })
            })
        };
        order(false).chain(order(true)).collect()
    }

    /// The tanks that may be filled, input-only ones first (`TankManager.getFillOrderTanks`).
    fn fill_order(&self) -> Vec<usize> {
        let order = |both: bool| {
            (0..self.tanks.len()).filter(move |index| {
                let tank = &self.tanks[*index];
                tank.fill && (if both { tank.drain } else { !tank.drain })
            })
        };
        order(false).chain(order(true)).collect()
    }
}

/// What a tank of the machine holds, by its name: the attachment keeps only the tanks that hold
/// something.
fn held_of<'a>(stored: &'a Stored, name: &str) -> Option<&'a GameStack> {
    stored.tanks.iter().find(|(found, _)| found == name).and_then(|(_, fluid)| fluid.as_ref())
}

/// The machines that declared tanks: their block, and the declaration. A block is what a face's
/// handler is looked up by, so four blocks of one block entity kind may declare differently.
type Applies = fn(&dyn Host, LevelRef, Pos) -> bool;
static SPECS: LazyLock<Mutex<Vec<(BlockKey, Applies, &'static MachineSpec)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// The block entity kinds that already have the handler registered, so one kind registers once.
static KINDS: LazyLock<Mutex<Vec<BlockEntityTypeKey>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The declaration of the machine whose block is `block`, if one declared tanks for it.
pub fn declared(block: BlockKey) -> Option<&'static MachineSpec> {
    lock(&SPECS).iter().find(|(key, _, _)| *key == block).map(|(_, _, spec)| *spec)
}

/// The declaration of the machine at `pos`, if the block there is one of ours.
pub fn here(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<&'static MachineSpec> {
    let block = level.block(host, pos)?;
    // Copy the small entries out before asking a predicate: predicates read the world, and no
    // socket of ours may be held while the host is called.
    let entries: Vec<(BlockKey, Applies, &'static MachineSpec)> = lock(&SPECS).iter().rev().copied().collect();
    entries
        .into_iter()
        .find(|(key, applies, _)| *key == block && applies(host, level, pos))
        .map(|(_, _, spec)| spec)
}

/// Declare the tanks of the machines of `kind` whose block is `block`: from now on every face of
/// that block answers `FLUIDS` with them, ahead of whatever the game itself would answer. The
/// handler of the block entity kind is registered by the first call for that kind.
pub fn declare(r: &mut dyn Registrar, kind: BlockEntityTypeKey, block: BlockKey, spec: MachineSpec) -> &'static MachineSpec {
    declare_if(r, kind, block, |_, _, _| true, spec)
}

/// [`declare`], for a block whose state decides whether it is this machine (an engine's iron
/// type is the only one with three tanks).
pub fn declare_if(
    r: &mut dyn Registrar,
    kind: BlockEntityTypeKey,
    block: BlockKey,
    applies: Applies,
    spec: MachineSpec,
) -> &'static MachineSpec {
    let spec: &'static MachineSpec = Box::leak(Box::new(spec));
    declare_if_ref(r, kind, block, applies, spec)
}

/// [`declare_if`] with a declaration that is already lent for the mod's life.
pub fn declare_if_ref(
    r: &mut dyn Registrar,
    kind: BlockEntityTypeKey,
    block: BlockKey,
    applies: Applies,
    spec: &'static MachineSpec,
) -> &'static MachineSpec {
    lock(&SPECS).push((block, applies, spec));
    if lock(&KINDS).contains(&kind) {
        return spec;
    }
    lock(&KINDS).push(kind);
    r.block_entity_capability_before_game(&FLUIDS, &kind, move |host, at| {
        // The attachment lives in the host's current dimension: a handler asked of another
        // level's block entity would read (and write) the same position there, so it answers
        // nothing instead.
        if !same_level(host, at.level) {
            return None;
        }
        let spec = here(host, at.level, at.pos)?;
        if spec.tanks.is_empty() {
            return None;
        }
        let face = at.side.map_or(Face::Both, |side| spec.faces[side as usize]);
        (face.fill() || face.drain() && !spec.slots().is_empty())
            .then(|| Box::new(Machine { pos: at.pos, spec, face }) as Box<dyn ResourceHandler<FluidResource>>)
    });
    spec
}

/// Whether `level` is the dimension the host is working in.
fn same_level(host: &dyn Host, level: LevelRef) -> bool {
    level.dimension().id(host).is_some_and(|id| id == host.dimension())
}

/// One tank as the attachment holds it, as BCCE's own NBT: `FluidStackUtil.saveOptional`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stored {
    /// `(tank name, fluid)`, in the machine's order.
    pub tanks: Vec<(String, Option<GameStack>)>,
}

impl Stored {
    pub(crate) fn visual_key(&self) -> u32 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        self.tanks.iter().fold(0, |key, (name, stack)| {
            let Some(stack) = stack else { return key };
            let mut hash = DefaultHasher::new();
            (name, &stack.fluid.0, stack.amount).hash(&mut hash);
            key ^ hash.finish() as u32
        })
    }

    fn of(tanks: Vec<(String, Option<GameStack>)>) -> Self {
        Self { tanks: tanks.into_iter().filter(|(_, fluid)| fluid.is_some()).collect() }
    }

    fn encode(&self) -> Compound {
        let mut out = Compound::new();
        for (name, fluid) in &self.tanks {
            let Some(fluid) = fluid else { continue };
            let mut saved = Compound::new();
            saved.insert("id".into(), Tag::String(fluid.fluid.0.as_str().into()));
            saved.insert("amount".into(), Tag::Int(i32::try_from(fluid.amount).unwrap_or(i32::MAX)));
            if let Some(components) = &fluid.components {
                saved.insert("components".into(), Tag::Compound(components.clone()));
            }
            out.insert(name.as_str().into(), Tag::Compound(saved));
        }
        out
    }

    fn decode(data: &Compound) -> Option<Self> {
        let mut tanks = Vec::new();
        for (name, tag) in data {
            let Tag::Compound(saved) = tag else { continue };
            let id = match saved.get(&"id".into()) {
                Some(Tag::String(id)) => FluidId::new(&id.to_string_lossy()),
                _ => continue,
            };
            let amount = match saved.get(&"amount".into()) {
                Some(Tag::Int(amount)) if *amount > 0 => *amount as u64,
                _ => continue,
            };
            let components = match saved.get(&"components".into()) {
                Some(Tag::Compound(components)) => Some(components.clone()),
                _ => None,
            };
            tanks.push((name.to_string_lossy(), Some(GameStack { fluid: id, components, amount })));
        }
        Some(Self { tanks })
    }
}

fn encode(stored: &Stored) -> Result<Compound, AttachmentError> {
    Ok(stored.encode())
}

fn decode(data: &Compound) -> Result<Stored, AttachmentError> {
    Stored::decode(data).ok_or(AttachmentError::Decode)
}

/// The tanks of a machine: an attachment of its block entity, server side only. A handler's
/// write is undone with its transaction, no client is told of it, and it is saved and unloaded
/// with the block entity.
pub static TANKS: AttachmentType<Stored> = AttachmentType {
    namespace: "buildcraftlib",
    name: "fluid_tanks",
    default: Stored::default,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};

/// What the clients were last told of a machine's tanks (`FluidSmoother`'s message). The engine
/// sends it to the clients that see the block entity; nothing but the renderer reads it.
pub static TOLD: AttachmentType<Stored> = AttachmentType {
    namespace: "buildcraftlib",
    name: "fluid_tanks_told",
    default: Stored::default,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: true,
};

fn holder(pos: Pos) -> Holder {
    Holder::BlockEntity(pos)
}

/// What the machine at `pos` holds, as the attachment has it; none when it holds nothing.
pub fn held_at(host: &mut dyn ServerHost, pos: Pos) -> Option<Stored> {
    if let Some(snapshot) = crate::factory::hot::TANKS.cached(host, pos) {
        return Some((*snapshot).clone());
    }
    TANKS.get_existing(host, holder(pos)).ok().flatten()
}

/// The same, for a level being changed (`pre_remove_side_effects`), which reads attachments too.
pub fn held_in(level: &mut dyn LevelRandomHost, pos: Pos) -> Option<Stored> {
    TANKS.get_existing(level, holder(pos)).ok().flatten()
}

/// Read the tanks of the machine at `pos`, let `read` work on them, and when `write` is set and
/// the contents changed, put them back. `None` when the block entity's attachment cannot be
/// reached.
fn with<T>(
    host: &mut dyn ServerHost,
    pos: Pos,
    spec: &'static MachineSpec,
    write: bool,
    read: impl FnOnce(&mut dyn ServerHost, &mut TankManager<'static, FluidId, Data>) -> T,
) -> Option<T> {
    let stored = held_at(host, pos).unwrap_or_default();
    let mut tanks = spec.manager(&stored);
    let answer = read(host, &mut tanks);
    if write {
        let now = Stored::of(tanks.save());
        if now != stored {
            replace(host, pos, now)?;
        }
    }
    Some(answer)
}

pub(crate) fn produced(host: &dyn ServerHost, pos: Pos, now: Stored) {
    crate::factory::hot::TANKS.put(host.dimension(), pos, now);
    lock(&DUE).dirty.insert((level_of(host), pos));
}

fn replace(host: &mut dyn ServerHost, pos: Pos, now: Stored) -> Option<()> {
    crate::factory::hot::TANKS.external(host, pos, now)?;
    dirty(host, pos);
    Some(())
}

/// The machines whose clients have to be told, by the level they stand in and their position.
#[derive(Default)]
struct Due {
    dirty: BTreeSet<(String, Pos)>,
}

static DUE: LazyLock<Mutex<Due>> = LazyLock::new(|| Mutex::new(Due::default()));

/// How many ticks each level has seen, by level: the clock a message is due by. The server ticks
/// every level once a tick, so this is the level's own count of ticks.
static TICKS: LazyLock<Mutex<BTreeMap<String, i64>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

fn level_of(host: &dyn ServerHost) -> String {
    host.dimension().to_string()
}

/// The tanks of the machine at `pos` changed: its clients have to be told.
fn dirty(host: &dyn ServerHost, pos: Pos) {
    crate::factory::distiller::wake(host.dimension(), pos);
    crate::factory::heat_exchange::wake(host.dimension(), pos);
    lock(&DUE).dirty.insert((level_of(host), pos));
}

/// Bring what the clients are told of the machine at `pos` up to date with what it holds.
fn tell(host: &mut dyn ServerHost, pos: Pos) {
    let told = TOLD.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    let mut stored = held_at(host, pos).unwrap_or_default();
    let level = host.level(host.dimension());
    let block = level.and_then(|level| level.block(host, pos));
    let capacity = if block == Some(crate::factory::distiller::block()) {
        crate::factory::distiller::logic::TANK_CAPACITY
    } else if block == Some(crate::factory::heat_exchange::block()) {
        crate::factory::heat_exchange::logic::TANK_CAPACITY
    } else { 0 };
    // 仅量化客户端显示副本，空罐与满罐各保留一个端点。
    if capacity != 0 {
        let cap = u64::from(capacity);
        for (_, stack) in &mut stored.tanks {
            if let Some(stack) = stack && stack.amount > 0 && stack.amount < cap {
                let step = ((stack.amount * 64 + cap / 2) / cap).clamp(1, 63);
                stack.amount = (step * cap + 32) / 64;
            }
        }
    }
    if told == stored {
        return;
    }
    if TOLD.set(host, holder(pos), stored).is_ok()
        && capacity != 0
        && let Some(level) = level
    {
        crate::factory::bump_visual(host, level, pos);
    }
}

/// Read the attachment of the machine at `pos` into what the clients are told. A machine calls it
/// when its block entity loads, so a client that comes with the chunk sees what is there.
pub fn refresh(host: &mut dyn ServerHost, pos: Pos) {
    tell(host, pos);
}

/// The most machines whose clients are told in one tick.
pub const MAX_SYNCS: usize = 64;

/// After a level's tick (`level_tick_post`): tell the clients of the machines of that level whose
/// tanks moved, each in its own slot of every `DEFAULT_UPDATE_RATE` ticks, at most `MAX_SYNCS` of
/// them a tick. The rest wait for the next tick.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef) {
    let Some(name) = level.dimension().id(host) else { return };
    let now = {
        let mut ticks = lock(&TICKS);
        let counter = ticks.entry(name.clone()).or_insert(0);
        *counter += 1;
        *counter
    };
    let due: Vec<Pos> = {
        let mut table = lock(&DUE);
        let batch: Vec<Pos> = table
            .dirty
            .iter()
            .filter(|(found, _)| *found == name)
            .filter(|(_, pos)| (now + slot(*pos)).rem_euclid(DEFAULT_UPDATE_RATE) == 0)
            .take(MAX_SYNCS)
            .map(|(_, pos)| *pos)
            .collect();
        for pos in &batch {
            table.dirty.remove(&(name.clone(), *pos));
        }
        batch
    };
    for pos in &due {
        tell(host, *pos);
    }
}

/// The tick of the `DEFAULT_UPDATE_RATE` a machine is told in: spread by its position, so a
/// hundred tanks filling at once are told ten at a time.
fn slot(pos: Pos) -> i64 {
    (i64::from(pos[0]) * 7 + i64::from(pos[1]) * 13 + i64::from(pos[2]) * 17).rem_euclid(DEFAULT_UPDATE_RATE)
}

/// What the clients were last told of the machine at `pos`; `None` while nothing was.
pub fn told(store: &mut dyn Host, pos: Pos) -> Option<Stored> {
    TOLD.get_existing(store, holder(pos)).ok().flatten().filter(|told| !told.tanks.is_empty())
}

/// Forget the machines of a level that goes away, or everything when the server stops.
pub fn reset(level: Option<&str>) {
    match level {
        Some(name) => {
            lock(&DUE).dirty.retain(|(found, _)| found != name);
            lock(&TICKS).remove(name);
        }
        None => {
            lock(&DUE).dirty.clear();
            lock(&TICKS).clear();
        }
    }
}

/// What each tank of the machine at `pos` holds, read from the attachment: `(fluid, amount)`
/// by tank, in the machine's order.
pub fn contents(host: &mut dyn ServerHost, pos: Pos, spec: &MachineSpec) -> Vec<(Option<FluidId>, u64)> {
    let stored = held_at(host, pos).unwrap_or_default();
    spec.tanks
        .iter()
        .map(|tank| {
            held_of(&stored, tank.name)
                .filter(|fluid| fluid.amount > 0)
                .map_or((None, 0), |fluid| (Some(fluid.fluid.clone()), fluid.amount))
        })
        .collect()
}

/// Change a machine's tanks from its own code (its tick, a button), as a handler would: `edit`
/// works on the tanks and what it leaves is written back. `None` when the attachment cannot be
/// reached; then nothing was written.
pub fn edit<T>(host: &mut dyn ServerHost, pos: Pos, spec: &'static MachineSpec, edit: impl FnOnce(&mut TankManager<'static, FluidId, Data>) -> T) -> Option<T> {
    with(host, pos, spec, true, |_, tanks| edit(tanks))
}

/// Read a machine's tanks from its own code without changing them.
pub fn read<T>(host: &mut dyn ServerHost, pos: Pos, spec: &'static MachineSpec, read: impl FnOnce(&TankManager<'static, FluidId, Data>) -> T) -> Option<T> {
    let stored = held_at(host, pos).unwrap_or_default();
    Some(read(&spec.manager(&stored)))
}

/// The fluid a resource names as the tank logic knows it; `None` for the empty fluid.
pub fn fluid_of(host: &dyn Host, resource: &FluidResource) -> Option<FluidId> {
    resource.fluid().key().map(|key| FluidId::new(&key.id(host)))
}

/// `FluidCompatRegistry.areEquivalent`: two non-empty stacks hold the same fluid (an alias group
/// counts) and the same data components. Work package 14's tank column needs this without a tank
/// to ask: `Tank::is_fluid_valid` is the same rule with one side already held.
pub fn equivalent(first: &GameStack, second: &GameStack) -> bool {
    !first.fluid.is_empty()
        && !second.fluid.is_empty()
        && compat().equivalent(Some(first), Some(second))
}

/// The components a resource carries, as the tank logic knows them.
pub fn components_of(resource: &FluidResource) -> Data {
    resource.to_stack(1).components.map(|components| components.as_nbt().clone())
}

/// The resource of a fluid stack; `None` for a fluid nobody registered.
pub fn resource_of(host: &mut dyn Host, stack: &GameStack) -> Option<FluidResource> {
    let mut fluid = FluidStack::new(host.fluid_key(&stack.fluid.0)?, u32::try_from(stack.amount).unwrap_or(u32::MAX).max(1));
    if let Some(components) = &stack.components {
        fluid.components = Some(Box::new(mod_api::Components::from(components.clone())));
    }
    Some(FluidResource::of(&fluid))
}

/// A stack of what a resource is, with no amount.
fn stack_of(host: &dyn Host, resource: &FluidResource) -> Option<GameStack> {
    Some(GameStack { fluid: fluid_of(host, resource)?, components: components_of(resource), amount: 0 })
}

/// One face of a machine's tanks, as a fluid handler.
struct Machine {
    pos: Pos,
    spec: &'static MachineSpec,
    face: Face,
}

impl Machine {
    /// The tank a slot stands for.
    fn tank(&self, index: usize) -> Option<usize> {
        self.spec.slots().get(index).copied()
    }

    fn edit(&self, host: &mut dyn ServerHost, edit: impl FnOnce(&mut TankManager<'static, FluidId, Data>) -> u64) -> u32 {
        u32::try_from(with(host, self.pos, self.spec, true, |_, tanks| edit(tanks)).unwrap_or(0)).unwrap_or(u32::MAX)
    }
}

impl ResourceHandler<FluidResource> for Machine {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        self.spec.slots().len()
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        let tank = self.tank(index)?;
        let stored = TANKS.get_existing(host, holder(self.pos)).ok().flatten().unwrap_or_default();
        resource_of(host, held_of(&stored, self.spec.tanks[tank].name)?)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let stored = TANKS.get_existing(host, holder(self.pos)).ok().flatten().unwrap_or_default();
        u32::try_from(held_of(&stored, self.spec.tanks[tank].name).map_or(0, |fluid| fluid.amount)).unwrap_or(u32::MAX)
    }

    /// The room the tank has for the fluid when it could take it; the face's rule is not looked
    /// at, as capacity is not permission to insert.
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let Some(fluid) = stack_of(host, resource).filter(|fluid| !fluid.fluid.is_empty()) else {
            return 0;
        };
        with(host, self.pos, self.spec, false, |_, tanks| {
            match tanks.get(tank) {
                Some(found) if found.can_fill() && found.is_fluid_valid(&fluid) => {
                    if self.spec.tanks[tank].total_capacity {
                        u64::from(self.spec.tanks[tank].limit())
                    } else {
                        found.capacity().saturating_sub(found.amount())
                    }
                }
                _ => 0,
            }
        })
        .and_then(|room| u32::try_from(room).ok())
        .unwrap_or(0)
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if !self.face.fill() || amount == 0 {
            return 0;
        }
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let Some(mut fluid) = stack_of(host, resource) else {
            return 0;
        };
        fluid.amount = u64::from(self.spec.tanks[tank].per_call.map_or(amount, |most| amount.min(most)));
        self.edit(host, |tanks| tanks.get_mut(tank).map_or(0, |tank| tank.fill(&fluid, false)))
    }

    fn extract(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if !self.face.drain() || amount == 0 {
            return 0;
        }
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let Some(mut fluid) = stack_of(host, resource) else {
            return 0;
        };
        fluid.amount = u64::from(amount);
        self.edit(host, |tanks| tanks.get_mut(tank).and_then(|tank| tank.drain_fluid(&fluid, false)).map_or(0, |out| out.amount))
    }

    /// `TankManager.fill`: tank after tank in fill order, in one write.
    fn insert_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        let _ = tx;
        if !self.face.fill() || amount == 0 {
            return 0;
        }
        let Some(mut fluid) = stack_of(host, resource) else {
            return 0;
        };
        fluid.amount = u64::from(amount);
        self.edit(host, |tanks| {
            let mut went = 0;
            for index in self.spec.fill_order() {
                let Some(tank) = tanks.get_mut(index) else { continue };
                // `per_call` limits every entry: the slots reached by `insert_any` too, not only a
                // numbered `insert`.
                let asked = fluid.amount - went;
                let asked = self.spec.tanks[index].per_call.map_or(asked, |most| asked.min(u64::from(most)));
                went += tank.fill(&GameStack { amount: asked, ..fluid.clone() }, false);
                if went >= fluid.amount {
                    break;
                }
            }
            went
        })
    }

    /// `TankManager.drain(resource)`: slot by slot in drain order (`extract` each), in one write.
    fn extract_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        let _ = tx;
        if !self.face.drain() || amount == 0 {
            return 0;
        }
        let Some(mut fluid) = stack_of(host, resource) else {
            return 0;
        };
        fluid.amount = u64::from(amount);
        let slots = self.spec.slots();
        self.edit(host, |tanks| {
            let mut came = 0;
            for index in slots {
                let Some(tank) = tanks.get_mut(index) else { continue };
                if !tank.can_drain() {
                    continue;
                }
                came += tank.drain_fluid(&GameStack { amount: fluid.amount - came, ..fluid.clone() }, false).map_or(0, |out| out.amount);
                if came >= fluid.amount {
                    break;
                }
            }
            came
        })
    }
}
