//! A machine's tanks as the world keeps them: in an attachment of its block entity, read and written
//! only through the fluid handler, so that the host's transactions can undo a write
//! (`move_resources` drains first, fills second, and when the target takes only part it aborts the
//! nested transaction and tries again with that part). No table in memory holds what a tank has.
//!
//! A machine declares its tanks once (`declare`): name, capacity, whether it may be filled or
//! drained, an optional filter, and what each of its six faces opens. The declaration is static;
//! the contents are the attachment `TANKS`.
//!
//! What the clients are told is a second attachment, `TOLD`, which the engine sends to the
//! clients that see the block entity. It is written from the level's tick, at most
//! `MAX_SYNCS` machines a tick and none oftener than every `smoother::DEFAULT_UPDATE_RATE`
//! ticks (`FluidSmoother`'s server half), and is never read back by a handler: it is the network
//! message, not state. A client that comes to see the machine is sent its current value by the
//! engine; `refresh` brings it up to date when a block entity loads.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::fluid::tank::{FluidId, Tank, TankManager};
use crate::util::Pos;

/// What a machine says about one of its tanks.
pub struct TankSpec {
    pub name: &'static str,
    pub capacity: u32,
    pub fill: bool,
    pub drain: bool,
    /// "This kind of fluid with these components is accepted"; none takes anything.
    pub filter: Option<Box<dyn Fn(&FluidId) -> bool + Send + Sync>>,
    /// The most one `insert` call takes; none for all that fits. A test's way to a destination
    /// that says it has room for more than it takes.
    pub per_call: Option<u32>,
}

impl TankSpec {
    /// A tank that may be filled and drained, with no filter.
    pub fn new(name: &'static str, capacity: u32) -> Self {
        Self { name, capacity, fill: true, drain: true, filter: None, per_call: None }
    }

    /// Input-only (`true, false`), output-only (`false, true`) or plain.
    pub fn io(mut self, fill: bool, drain: bool) -> Self {
        self.fill = fill;
        self.drain = drain;
        self
    }

    /// With a filter: a fluid (id and components) it accepts.
    pub fn filter(mut self, filter: impl Fn(&FluidId) -> bool + Send + Sync + 'static) -> Self {
        self.filter = Some(Box::new(filter));
        self
    }

    /// Taking at most `amount` in one `insert` call.
    pub fn per_call(mut self, amount: u32) -> Self {
        self.per_call = Some(amount);
        self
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
    fn fill(self) -> bool {
        matches!(self, Face::In | Face::Both)
    }

    fn drain(self) -> bool {
        matches!(self, Face::Out | Face::Both)
    }
}

/// What a machine declares: its tanks and its faces. `Direction`'s order (down, up, north, south,
/// west, east).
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

    /// One face by `Direction`'s number.
    pub fn face(mut self, side: usize, face: Face) -> Self {
        if let Some(slot) = self.faces.get_mut(side) {
            *slot = face;
        }
        self
    }

    /// The tanks that take fluid, input-only ones first (`TankManager.getFillOrderTanks`).
    fn fill_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tanks.len()).filter(|index| self.tanks[*index].fill && !self.tanks[*index].drain).collect();
        order.extend((0..self.tanks.len()).filter(|index| self.tanks[*index].fill && self.tanks[*index].drain));
        order
    }

    /// The tanks that give fluid, output-only ones first (`TankManager.getDrainOrderTanks`).
    fn drain_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tanks.len()).filter(|index| !self.tanks[*index].fill && self.tanks[*index].drain).collect();
        order.extend((0..self.tanks.len()).filter(|index| self.tanks[*index].fill && self.tanks[*index].drain));
        order.extend((0..self.tanks.len()).filter(|index| self.tanks[*index].fill && !self.tanks[*index].drain));
        order
    }
}

static SPECS: LazyLock<Mutex<Vec<(BlockKey, &'static MachineSpec)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn spec_of(block: BlockKey) -> Option<&'static MachineSpec> {
    let specs = SPECS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    specs.iter().find(|(key, _)| *key == block).map(|(_, spec)| *spec)
}

/// The declaration of the block `block`, if a machine declared tanks for it.
pub fn spec(block: BlockKey) -> Option<&'static MachineSpec> {
    spec_of(block)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Declare the tanks of the block `block`: from now on every face answers `FLUIDS` with them,
/// ahead of whatever the game itself would answer. The block needs a block entity, for the
/// attachment the contents live in.
pub fn declare(r: &mut dyn Registrar, block: BlockKey, spec: MachineSpec) {
    let spec: &'static MachineSpec = Box::leak(Box::new(spec));
    lock(&SPECS).push((block, spec));
    r.block_capability_before_game(&FLUIDS, &block, move |host, at, _, _| {
        let spec = spec_of(block)?;
        // The block at the place asked about is still the one that declared these tanks.
        if at.level.block(host, at.pos)? != block {
            return None;
        }
        let side = at.side.map_or(6, |side| side as usize);
        let face = if side < 6 { spec.faces[side] } else { Face::Both };
        (!spec.tanks.is_empty()).then(|| Box::new(Machine { pos: at.pos, spec, face }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}

/// One tank as the attachment holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    /// The fluid's registered id; empty for none.
    pub fluid: String,
    pub amount: i32,
    /// Its data components, if it has any.
    pub components: Option<Compound>,
}

/// Every tank of a machine as the attachment holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stored {
    pub tanks: Vec<Saved>,
}

impl Stored {
    fn encode(&self) -> Compound {
        let tanks = self
            .tanks
            .iter()
            .map(|tank| {
                let mut entry = Compound::new();
                entry.insert("n".into(), Tag::String(tank.name.as_str().into()));
                entry.insert("f".into(), Tag::String(tank.fluid.as_str().into()));
                entry.insert("a".into(), Tag::Int(tank.amount));
                if let Some(components) = &tank.components {
                    entry.insert("c".into(), Tag::Compound(components.clone()));
                }
                Tag::Compound(entry)
            })
            .collect();
        Compound::from([("t".into(), Tag::List(tanks))])
    }

    fn decode(data: &Compound) -> Option<Self> {
        let Some(Tag::List(tanks)) = data.get(&"t".into()) else {
            return None;
        };
        let mut stored = Stored::default();
        for tank in tanks {
            let Tag::Compound(entry) = tank else {
                return None;
            };
            let text = |key: &str| match entry.get(&key.into()) {
                Some(Tag::String(value)) => Some(value.to_string_lossy()),
                _ => None,
            };
            let Some(name) = text("n") else {
                return None;
            };
            let amount = match entry.get(&"a".into()) {
                Some(Tag::Int(amount)) => *amount,
                _ => 0,
            };
            let components = match entry.get(&"c".into()) {
                Some(Tag::Compound(components)) => Some(components.clone()),
                _ => None,
            };
            stored.tanks.push(Saved { name, fluid: text("f").unwrap_or_default(), amount, components });
        }
        Some(stored)
    }
}

fn encode(stored: &Stored) -> Result<Compound, AttachmentError> {
    Ok(stored.encode())
}

fn decode(data: &Compound) -> Result<Stored, AttachmentError> {
    Stored::decode(data).ok_or(AttachmentError::Decode)
}

/// The tanks of a machine: an attachment of its block entity, server side only. A handler's write is
/// undone with its transaction, no client is told of it, and it is saved and unloaded with the
/// block entity.
pub static TANKS: AttachmentType<Stored> = AttachmentType {
    namespace: "buildcraftlib",
    name: "fluid_tanks",
    default: Stored::default,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};

/// What the clients were last told of a machine's tanks. The engine sends it to the clients that
/// see the block entity, and to a client that comes to see it; nothing but the renderer reads it.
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

/// The tanks of the machine at `pos`, as the logic sees them, and the components of what they hold.
struct Loaded {
    tanks: TankManager<FluidId>,
    components: BTreeMap<String, Compound>,
}

impl Loaded {
    fn new(spec: &MachineSpec) -> Self {
        let tanks = spec
            .tanks
            .iter()
            .map(|tank| {
                let mut built = Tank::new(tank.name, tank.capacity).io(tank.fill, tank.drain);
                if let Some(filter) = &tank.filter {
                    // The filter is the machine's own; it is asked of the key the logic uses. The spec
                    // is leaked in `declare`, so the closure outlives every tank built from it.
                    let filter: &'static (dyn Fn(&FluidId) -> bool + Send + Sync) = unsafe { &*(&**filter as *const _) };
                    built = built.filtered(move |fluid: &FluidId| filter(fluid));
                }
                built
            })
            .collect();
        Self { tanks: TankManager::new(tanks), components: BTreeMap::new() }
    }

    fn load(&mut self, stored: &Stored) {
        let parts: Vec<(String, Option<FluidId>, u32)> = stored
            .tanks
            .iter()
            .map(|saved| {
                let fluid = (!saved.fluid.is_empty() && saved.amount > 0).then(|| {
                    let components = saved.components.as_ref().map(|compound| format!("{compound:?}")).unwrap_or_default();
                    if let Some(compound) = &saved.components {
                        self.components.insert(components.clone(), compound.clone());
                    }
                    FluidId::with_components(saved.fluid.clone(), components)
                });
                (saved.name.clone(), fluid, saved.amount.max(0) as u32)
            })
            .collect();
        self.tanks.load_parts(&parts);
    }

    fn save(&self) -> Stored {
        Stored {
            tanks: self
                .tanks
                .iter()
                .map(|tank| {
                    let (fluid, amount) = tank.fluid().map_or((None, 0), |(fluid, amount)| (Some(fluid), amount));
                    Saved {
                        name: tank.name().to_owned(),
                        fluid: fluid.map_or_else(String::new, |fluid| fluid.id.clone()),
                        amount: amount as i32,
                        components: fluid.and_then(|fluid| self.components.get(&fluid.components).cloned()),
                    }
                })
                .collect(),
        }
    }

    /// The resource a tank holds, if it holds a registered fluid.
    fn resource(&self, host: &mut dyn ServerHost, fluid: &FluidId) -> Option<FluidResource> {
        let key = host.fluid_key(&fluid.id)?;
        let mut stack = FluidStack::new(key, 1);
        if !fluid.components.is_empty() {
            let components = self.components.get(&fluid.components)?.clone();
            stack.components = Some(Box::new(Components::from(components)));
        }
        Some(FluidResource::of(&stack))
    }

    /// The key the logic tells a resource apart by.
    fn key(host: &mut dyn ServerHost, resource: &FluidResource) -> Option<FluidId> {
        let id = resource.fluid().key()?.id(host);
        let components = resource.to_stack(1).components.map(|components| format!("{:?}", components.as_nbt())).unwrap_or_default();
        Some(FluidId::with_components(id, components))
    }

    fn remember(&mut self, fluid: &FluidId, resource: &FluidResource) {
        if fluid.components.is_empty() {
            return;
        }
        if let Some(components) = &resource.to_stack(1).components {
            self.components.insert(fluid.components.clone(), components.as_nbt().clone());
        }
    }
}

/// Read the tanks of `spec` at `pos`, let `read` work on them, and when `write` is set and the
/// contents changed, put them back. `None` when the block entity's attachment cannot be reached.
fn with<T>(host: &mut dyn ServerHost, pos: Pos, spec: &MachineSpec, write: bool, read: impl FnOnce(&mut dyn ServerHost, &mut Loaded) -> T) -> Option<T> {
    let stored = TANKS.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    let mut loaded = Loaded::new(spec);
    loaded.load(&stored);
    let answer = read(host, &mut loaded);
    if write {
        let now = loaded.save();
        if now != stored {
            if TANKS.set(host, holder(pos), now).is_err() {
                return None;
            }
            dirty(host, pos);
        }
    }
    Some(answer)
}

/// The machines whose clients have to be told, by the level they stand in and their position, and
/// when each was last told. This is a list of addresses, not of contents.
#[derive(Default)]
struct Due {
    dirty: BTreeSet<(String, Pos)>,
    sent_at: BTreeMap<(String, Pos), i64>,
}

static DUE: LazyLock<Mutex<Due>> = LazyLock::new(|| Mutex::new(Due::default()));

/// The key of a machine in `DUE`: the level in place and its position.
fn key_of(host: &dyn ServerHost, pos: Pos) -> (String, Pos) {
    (host.dimension().to_owned(), pos)
}

/// The tanks of the machine at `pos` changed: its clients have to be told.
fn dirty(host: &dyn ServerHost, pos: Pos) {
    lock(&DUE).dirty.insert(key_of(host, pos));
}

/// Bring what the clients are told of the machine at `pos` up to date with what it holds.
fn tell(host: &mut dyn ServerHost, pos: Pos) {
    let Ok(Some(stored)) = TANKS.get_existing(host, holder(pos)) else {
        return;
    };
    if TOLD.get_existing(host, holder(pos)).ok().flatten().as_ref() == Some(&stored) {
        return;
    }
    let _ = TOLD.set(host, holder(pos), stored);
}

/// Read the attachment of the machine at `pos` into what the clients are told. A machine calls it
/// when its block entity loads, so a client that comes with the chunk sees what is there.
pub fn refresh(host: &mut dyn ServerHost, pos: Pos) {
    tell(host, pos);
}

/// The most machines whose clients are told in one tick; the rest wait for the next.
pub const MAX_SYNCS: usize = 32;

/// After a level's tick: tell the clients of the machines whose tanks moved, `MAX_SYNCS` of them
/// at most, each no oftener than every `fluid::smoother::DEFAULT_UPDATE_RATE` ticks.
pub fn tick(host: &mut dyn ServerHost, name: &str, now: i64) {
    let mut due: Vec<Pos> = Vec::new();
    {
        let mut table = lock(&DUE);
        let mine: Vec<(String, Pos)> = table.dirty.iter().filter(|(level, _)| level == name).cloned().collect();
        for key in mine {
            table.dirty.remove(&key);
            let last = table.sent_at.get(&key).copied().unwrap_or(i64::MIN / 2);
            if now - last >= crate::fluid::smoother::DEFAULT_UPDATE_RATE && due.len() < MAX_SYNCS {
                table.sent_at.insert(key, now);
                due.push(key.1);
            } else {
                table.dirty.insert(key);
            }
        }
    }
    for pos in due {
        tell(host, pos);
    }
}

/// What the clients were last told of the machine at `pos`, on the server or on a client.
pub fn told(host: &dyn Host, pos: Pos) -> Option<Stored> {
    let level = host.level(host.dimension())?;
    let entity = host.block_entity(level, pos)?;
    read_state(host, entity, &TOLD).ok().flatten()
}

/// Forget the machines of a level that goes away, or everything when the server stops.
pub fn reset(level: Option<&str>) {
    let mut table = lock(&DUE);
    match level {
        Some(name) => {
            table.dirty.retain(|(found, _)| found != name);
            table.sent_at.retain(|(found, _)| found != name);
        }
        None => {
            table.dirty.clear();
            table.sent_at.clear();
        }
    }
}

/// What each tank of a machine holds, for a machine's own code (its menu, its logic): `(fluid,
/// amount)` by tank index, read from the attachment.
pub fn contents(host: &mut dyn ServerHost, pos: Pos, spec: &MachineSpec) -> Vec<(Option<FluidId>, u32)> {
    with(host, pos, spec, false, |_, loaded| loaded.tanks.iter().map(|tank| (tank.fluid().map(|(fluid, _)| fluid.clone()), tank.amount())).collect())
        .unwrap_or_default()
}

/// Change a machine's tanks from its own code (its tick, a button), as a handler would: `edit`
/// works on the tanks and the result is written back. Returns what `edit` answers; `None` when
/// nothing could be written.
pub fn edit<T>(host: &mut dyn ServerHost, pos: Pos, spec: &MachineSpec, edit: impl FnOnce(&mut TankManager<FluidId>) -> T) -> Option<T> {
    with(host, pos, spec, true, |_, loaded| edit(&mut loaded.tanks))
}

/// What a machine's tanks hold, read through any host that keeps their attachment: the level host
/// of `pre_remove_side_effects`, where the block entity is still in place.
pub fn held(level: &mut dyn LevelRandomHost, pos: Pos) -> Option<Stored> {
    TANKS.get_existing(level, holder(pos)).ok().flatten()
}

/// One face of a machine's tanks, as a fluid handler.
struct Machine {
    pos: Pos,
    spec: &'static MachineSpec,
    face: Face,
}

impl Machine {
    /// The tank a slot stands for. Slots are in `TankManager`'s drain order (output-only tanks
    /// first), so that whoever takes fluid slot by slot takes it as BCCE does; filling goes
    /// through `insert_any`, which walks them the other way round, `TankManager`'s fill order.
    fn tank(&self, index: usize) -> Option<usize> {
        self.spec.drain_order().get(index).copied()
    }
}

impl ResourceHandler<FluidResource> for Machine {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        self.spec.tanks.len()
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        let tank = self.tank(index)?;
        with(host, self.pos, self.spec, false, |host, loaded| {
            let (fluid, _) = loaded.tanks.get(tank)?.fluid()?;
            loaded.resource(host, fluid)
        })?
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        with(host, self.pos, self.spec, false, |_, loaded| loaded.tanks.get(tank).map_or(0, Tank::amount)).unwrap_or(0)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        if !self.face.fill() {
            return 0;
        }
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let Some(fluid) = Loaded::key(host, resource) else {
            return 0;
        };
        with(host, self.pos, self.spec, false, |_, loaded| {
            loaded.tanks.get(tank).filter(|tank| tank.is_fluid_valid(&fluid)).map_or(0, |tank| tank.capacity() - tank.amount())
        })
        .unwrap_or(0)
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if !self.face.fill() || amount == 0 {
            return 0;
        }
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let Some(fluid) = Loaded::key(host, resource) else {
            return 0;
        };
        let wanted = self.spec.tanks[tank].per_call.map_or(amount, |most| amount.min(most));
        with(host, self.pos, self.spec, true, |_, loaded| {
            loaded.remember(&fluid, resource);
            loaded.tanks.get_mut(tank).map_or(0, |tank| tank.fill(&fluid, wanted, false))
        })
        .unwrap_or(0)
    }

    fn extract(&self, host: &mut dyn ServerHost, _: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if !self.face.drain() || amount == 0 {
            return 0;
        }
        let Some(tank) = self.tank(index) else {
            return 0;
        };
        let Some(fluid) = Loaded::key(host, resource) else {
            return 0;
        };
        with(host, self.pos, self.spec, true, |_, loaded| {
            loaded.tanks.get_mut(tank).and_then(|tank| tank.drain_fluid(&fluid, amount, false)).map_or(0, |(_, amount)| amount)
        })
        .unwrap_or(0)
    }

    /// `TankManager.fill`: input-only tanks first, which is the slots in reverse.
    fn insert_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        let mut went = 0;
        for index in (0..self.size(host)).rev() {
            if went >= amount {
                break;
            }
            went = went.saturating_add(self.insert(host, tx, index, resource, amount - went));
        }
        went
    }
}
