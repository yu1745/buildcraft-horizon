//! Fluid pipes (`buildcrafttransport:*_fluid`): the server's per-level table of seven-section
//! pipes, the fluid capability of each face, what a wooden pipe takes with MJ, the drops of a
//! broken one, and what its clients are told.
//!
//! The sections are `sim`'s (BCCE's `PipeFlowFluids`); this file is what needs the world. The
//! truth is BCCE's: the block entity's attachment `SECTIONS` holds the fluid and the seven
//! sections, so it is saved, unloaded and rolled back with the block entity. The level's table is
//! a runtime view; a pipe a handler wrote between ticks is read back from its attachment at the
//! next tick, so a transaction that aborted leaves no fluid behind.

pub mod client;
pub mod render;
pub mod sim;
pub mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::*;

use crate::fluid::items;
use crate::fluid::util as fluid_util;
use crate::transport::{behaviour, kind_of_state, sim as items_sim};
use crate::util::Pos;

pub use sim::{Pipe, Params};

/// Every block with a fluid capability that a pipe may join, for the checks the host's shape and
/// placement callbacks can make (they have no host to ask for a capability). A block joins
/// anyway when the level's tick finds its capability; this only makes the first state right.
pub const FLUIDS_TAG: &str = "buildcrafttransport:pipe_connects/fluids";

/// A fluid pipe's block entity attachment: BCCE's `writeToNbt` (`fluid` plus `tank[0..6]`).
pub static SECTIONS: AttachmentType<Stored> = AttachmentType {
    namespace: "buildcrafttransport",
    name: "fluid_sections",
    default: Stored::default,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};

/// A fluid as a pipe holds it: the game's id (a `flowing_` form is the same fluid), its data
/// components, and the key the capability needs.
#[derive(Clone, Debug)]
pub struct PipeFluid {
    pub id: String,
    pub components: Option<Compound>,
    pub key: Option<FluidKey>,
}

impl PartialEq for PipeFluid {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.components == other.components
    }
}

impl Eq for PipeFluid {}

impl sim::Fluid for PipeFluid {
    fn empty() -> Self {
        Self { id: String::new(), components: None, key: None }
    }

    fn is_empty(&self) -> bool {
        self.id.is_empty() || self.id == "minecraft:empty"
    }
}

impl PipeFluid {
    fn named(host: &dyn Host, id: &str) -> Self {
        let id = normalise(id);
        Self { key: host.fluid_key(&id), id, components: None }
    }

    fn from_resource(host: &dyn Host, resource: &FluidResource) -> Option<Self> {
        let key = resource.fluid().key()?;
        let id = normalise(&key.id(host));
        let components = resource
            .to_stack(1)
            .components
            .map(|components| components.as_nbt().clone())
            .filter(|components| !components.is_empty());
        Some(Self { id, key: Some(key), components })
    }

    fn resource(&self, host: &mut dyn Host) -> Option<FluidResource> {
        let key = self.key.or_else(|| host.fluid_key(&self.id))?;
        let mut stack = FluidStack::new(key, 1);
        if let Some(components) = &self.components {
            stack.components = Some(Box::new(Components::from(components.clone())));
        }
        Some(FluidResource::of(&stack))
    }
}

/// `flowing_oil` is the same fluid as `oil` (`FluidCompatRegistry`'s one type).
pub fn normalise(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let path = path.strip_prefix("flowing_").unwrap_or(path);
    format!("{namespace}:{path}")
}

/// One section as the attachment saves it.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionData {
    pub amount: u32,
    pub ticks: i32,
    pub current_time: u32,
    /// The delay ring; all fluid pipe delays are at most ten ticks.
    pub incoming: [u32; MAX_DELAY],
    pub incoming_len: u8,
}

impl Default for SectionData {
    fn default() -> Self {
        Self { amount: 0, ticks: 0, current_time: 0, incoming: [0; MAX_DELAY], incoming_len: 0 }
    }
}

pub const MAX_DELAY: usize = 10;

/// One pipe's sections as the attachment saves them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stored {
    pub fluid: Option<String>,
    pub components: Option<Compound>,
    pub sections: Vec<SectionData>,
}

impl Stored {
    fn encode(&self) -> Compound {
        let mut out = Compound::new();
        if let Some(fluid) = &self.fluid {
            out.insert("fluid".into(), Tag::String(fluid.as_str().into()));
        }
        if let Some(components) = &self.components {
            out.insert("components".into(), Tag::Compound(components.clone()));
        }
        if self.sections.len() == 7 {
            let delay = usize::from(self.sections[0].incoming_len);
            let mut amounts = Vec::with_capacity(7);
            let mut ticks = Vec::with_capacity(7);
            let mut times = Vec::with_capacity(7);
            let mut incoming = Vec::with_capacity(7 * delay);
            for section in &self.sections {
                amounts.push(section.amount.min(i32::MAX as u32) as i32);
                ticks.push(section.ticks);
                times.push(section.current_time.min(i32::MAX as u32) as i32);
                incoming.extend(
                    section.incoming[..usize::from(section.incoming_len)]
                        .iter()
                        .map(|amount| (*amount).min(i32::MAX as u32) as i32),
                );
            }
            out.insert("delay".into(), Tag::Int(delay as i32));
            out.insert("amount".into(), Tag::IntArray(amounts));
            out.insert("ticks".into(), Tag::IntArray(ticks));
            out.insert("time".into(), Tag::IntArray(times));
            out.insert("incoming".into(), Tag::IntArray(incoming));
        }
        out
    }

    fn decode(data: &Compound) -> Option<Self> {
        let fluid = match data.get(&"fluid".into()) {
            Some(Tag::String(fluid)) => Some(normalise(&fluid.to_string_lossy())),
            _ => None,
        };
        let components = match data.get(&"components".into()) {
            Some(Tag::Compound(components)) => Some(components.clone()),
            _ => None,
        };
        let mut sections = Vec::new();
        if let (Some(Tag::IntArray(amounts)), Some(Tag::IntArray(ticks)), Some(Tag::IntArray(times))) =
            (data.get(&"amount".into()), data.get(&"ticks".into()), data.get(&"time".into()))
        {
            let delay = match data.get(&"delay".into()) {
                Some(Tag::Int(delay)) => (*delay).clamp(0, MAX_DELAY as i32) as usize,
                _ => 0,
            };
            let empty = Vec::new();
            let incoming: &[i32] = match data.get(&"incoming".into()) {
                Some(Tag::IntArray(values)) => values.as_slice(),
                _ => empty.as_slice(),
            };
            for index in 0..7 {
                let mut saved = SectionData {
                    amount: amounts.get(index).copied().unwrap_or(0).max(0) as u32,
                    ticks: ticks.get(index).copied().unwrap_or(0),
                    current_time: times.get(index).copied().unwrap_or(0).max(0) as u32,
                    ..SectionData::default()
                };
                let start = index * delay;
                for slot in 0..delay {
                    saved.incoming[slot] = incoming.get(start + slot).copied().unwrap_or(0).max(0) as u32;
                }
                saved.incoming_len = delay as u8;
                sections.push(saved);
            }
            return Some(Self { fluid, components, sections });
        }
        // A save from before the flat layout: `sectionN` compounds.
        for index in 0..7 {
            if let Some(Tag::Compound(saved)) = data.get(&format!("section{index}").as_str().into()) {
                let amount = match saved.get(&"amount".into()) {
                    Some(Tag::Int(amount)) => (*amount).max(0) as u32,
                    _ => 0,
                };
                let ticks = match saved.get(&"ticks".into()) {
                    Some(Tag::Int(ticks)) => *ticks,
                    _ => 0,
                };
                let current_time = match saved.get(&"time".into()) {
                    Some(Tag::Int(time)) => (*time).max(0) as u32,
                    _ => 0,
                };
                let incoming = match saved.get(&"incoming".into()) {
                    Some(Tag::IntArray(values)) => values.iter().map(|value| (*value).max(0) as u32).collect(),
                    _ => Vec::new(),
                };
                let mut section = SectionData { amount, ticks, current_time, ..SectionData::default() };
                for (slot, value) in incoming.iter().take(MAX_DELAY).enumerate() {
                    section.incoming[slot] = *value;
                }
                section.incoming_len = incoming.len().min(MAX_DELAY) as u8;
                sections.push(section);
            }
        }
        Some(Self { fluid, components, sections })
    }
}

fn encode(stored: &Stored) -> Result<Compound, AttachmentError> {
    Ok(stored.encode())
}

fn decode(data: &Compound) -> Result<Stored, AttachmentError> {
    Stored::decode(data).ok_or(AttachmentError::Decode)
}

/// One level's pipes and what the last tick sent.
#[derive(Default)]
struct Level {
    pipes: BTreeMap<Pos, Pipe<PipeFluid>>,
    /// The pipes that need the next tick: awake, dirty or waiting to send. An empty set keeps
    /// the tick from walking every sleeping pipe.
    awake: BTreeSet<Pos>,
    /// Pipes a handler wrote since the last tick, each with the state before the first write and
    /// after every one. Only the host knows whether the transaction committed, and only by what
    /// the attachment holds; see `reload_pending`.
    reload: BTreeMap<Pos, Vec<Pipe<PipeFluid>>>,
    /// What the attachment already holds, ignoring the ring's phase: a static pipe is not
    /// written again every tick just because its pointer moved.
    last_hash: BTreeMap<Pos, u64>,
    /// Diagnostics for the acceptance report.
    reloads: u64,
    reload_delta: i64,
    flushes: u64,
    lights_on: u64,
    lights_off: u64,
    /// A pipe's attachment is dirty and the periodic whole-level write is owed.
    save_dirty: bool,
    /// Ticks until the next periodic write while something stayed dirty.
    save_in: u32,
}

#[derive(Default)]
struct Server {
    levels: Vec<(String, Level)>,
    /// Pipes whose block went away (`block_changed` before `pre_remove_side_effects`), by level.
    gone: BTreeSet<(String, Pos)>,
    /// Pipes whose block went away and whose clients must drop what they remember, by level.
    removed: BTreeSet<(String, Pos)>,
    /// Pipes placed by a block change (not loaded from disk): their old attachment, if a block
    /// entity at the position was reused, is not theirs.
    fresh: BTreeSet<(String, Pos)>,
    /// The last message's entries and bytes, for `bc fpipe` and the acceptance log.
    pub last_entries: usize,
    pub last_bytes: usize,
    pub total_bytes: usize,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(|| Mutex::new(Server::default()));
static NEWS: OnceLock<ToClient<wire::Message>> = OnceLock::new();
/// A diagnostic switch: `bc fpipe save 0` stops attachment writes so the acceptance can measure
/// what they cost. Normal play always leaves it on.
pub static SAVE_ENABLED: AtomicBool = AtomicBool::new(true);

impl Server {
    fn level(&mut self, name: &str) -> &mut Level {
        if let Some(index) = self.levels.iter().position(|(known, _)| known == name) {
            return &mut self.levels[index].1;
        }
        self.levels.push((name.to_owned(), Level::default()));
        &mut self.levels.last_mut().expect("just pushed").1
    }

    fn known(&mut self, name: &str) -> Option<&mut Level> {
        self.levels.iter_mut().find(|(known, _)| known == name).map(|(_, level)| level)
    }
}

fn lock() -> std::sync::MutexGuard<'static, Server> {
    SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn holder(pos: Pos) -> Holder {
    Holder::BlockEntity(pos)
}

fn params_at(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Params> {
    let state = level.block_state(host, pos)?;
    let kind = kind_of_state(host, state);
    sim::params_named(kind)
}

fn mask_of_state(host: &dyn Host, state: BlockState) -> u8 {
    let states = host.block_states();
    crate::transport::mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned))
}

/// Reads the six faces a pipe joins into its cache: another fluid pipe (and its parameters), a
/// fluid container, or nothing. Rebuilt on a block or connection change, never every tick.
fn refresh_neighbours(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, pipe: &mut Pipe<PipeFluid>) {
    for side in 0..6u8 {
        pipe.neighbours[side as usize] = if pipe.connected & (1 << side) == 0 {
            sim::Neighbour::None
        } else {
            let at = items_sim::offset(pos, side);
            match level.block_state(&*host, at) {
                None => sim::Neighbour::None,
                Some(state) if state.block() == crate::transport::block_key() => {
                    sim::params_named(kind_of_state(&*host, state))
                        .map_or(sim::Neighbour::Other, sim::Neighbour::Pipe)
                }
                Some(_) => {
                    let face = Some(fluid_util::direction((side ^ 1) as usize));
                    if level.capability(&mut *host, &FLUIDS, at, face).is_some() {
                        sim::Neighbour::Container
                    } else {
                        sim::Neighbour::Other
                    }
                }
            }
        };
    }
    pipe.neighbours_valid = true;
}

fn state_dir(state: &behaviour::State) -> i8 {
    state.dir
}

fn filters_of(host: &dyn Host, state: &behaviour::State) -> Vec<Option<PipeFluid>> {
    state
        .filters
        .iter()
        .map(|filter| {
            let content = items::fluid_of(host, filter.as_ref()?)?;
            if content.amount == 0 {
                return None;
            }
            let id = normalise(&content.fluid);
            Some(PipeFluid { key: host.fluid_key(&id), id, components: content.components })
        })
        .collect()
}

fn stored_of(pipe: &Pipe<PipeFluid>) -> Stored {
    Stored {
        fluid: pipe.fluid.as_ref().map(|fluid| fluid.id.clone()),
        components: pipe.fluid.as_ref().and_then(|fluid| fluid.components.clone()),
        sections: pipe
            .sections
            .iter()
            .map(|section| SectionData {
                amount: section.amount,
                ticks: section.ticks,
                current_time: section.current_time as u32,
                incoming: {
                    let mut incoming = [0; MAX_DELAY];
                    for (slot, amount) in section.incoming.iter().take(MAX_DELAY).enumerate() {
                        incoming[slot] = *amount;
                    }
                    incoming
                },
                incoming_len: section.incoming.len().min(MAX_DELAY) as u8,
            })
            .collect(),
    }
}

fn load_sections(host: &mut dyn ServerHost, pos: Pos, pipe: &mut Pipe<PipeFluid>) {
    let Some(stored) = SECTIONS.get_existing(host, holder(pos)).ok().flatten() else { return };
    pipe.fluid = stored.fluid.map(|id| PipeFluid { key: host.fluid_key(&id), id, components: stored.components.clone() });
    for (index, saved) in stored.sections.iter().take(7).enumerate() {
        let section = &mut pipe.sections[index];
        section.amount = saved.amount;
        section.ticks = saved.ticks;
        let delay = pipe.params.delay.max(1) as usize;
        if usize::from(saved.incoming_len) == delay && delay <= MAX_DELAY {
            section.incoming = saved.incoming[..delay].to_vec();
        } else {
            section.incoming = vec![0; delay];
        }
        section.current_time = (saved.current_time as usize) % delay;
        section.incoming_total = section.incoming.iter().sum();
    }
}

fn save_sections(host: &mut dyn ServerHost, pos: Pos, pipe: &Pipe<PipeFluid>) {
    let _ = SECTIONS.set(host, holder(pos), stored_of(pipe));
}

/// Marks the attachment dirty when the pipe's saved state differs from what it last held. The
/// write itself is deferred to an unload, the world save or a capability transaction: a steady
/// flow changes every tick, and writing 200 block entities a tick is what made the flowing case
/// expensive. The table is the truth in between.
fn flush(table: &mut Level, pos: Pos, pipe: &mut Pipe<PipeFluid>) {
    let now = pipe.save_hash();
    if table.last_hash.get(&pos) != Some(&now) {
        table.last_hash.insert(pos, now);
        table.flushes += 1;
        pipe.dirty_save = true;
        table.save_dirty = true;
    }
}

/// Writes a pipe's attachment when it is owed, at a point where the block entity is still there.
fn write_at(host: &mut dyn ServerHost, table: &mut Level, pos: Pos) {
    let Some(pipe) = table.pipes.get_mut(&pos) else { return };
    if !pipe.dirty_save {
        return;
    }
    if SAVE_ENABLED.load(Ordering::Relaxed) {
        save_sections(host, pos, pipe);
    }
    pipe.dirty_save = false;
}

fn write_all(host: &mut dyn ServerHost, table: &mut Level) {
    let owed: Vec<Pos> = table.pipes.iter().filter(|(_, pipe)| pipe.dirty_save).map(|(pos, _)| *pos).collect();
    for pos in owed {
        write_at(host, table, pos);
    }
}

/// Settles a handler-written pipe before anyone reads or changes it. The attachment was written
/// with each insert, so it names the state the host kept: the last one it equals. When it equals
/// none, the transaction was rolled back, to an attachment that may be a write period old, and the
/// pipe goes back to what the table held before the first write. A read or write that may itself be
/// inside the open transaction (`last` false) keeps the states, because the abort can still come.
fn reload_pending(host: &mut dyn ServerHost, table: &mut Level, pos: Pos, pipe: &mut Pipe<PipeFluid>, last: bool) {
    let Some(mut states) = table.reload.remove(&pos) else { return };
    let held = SECTIONS.get_existing(host, holder(pos)).ok().flatten();
    let keep = if SAVE_ENABLED.load(Ordering::Relaxed) {
        states.iter().rposition(|state| held.as_ref() == Some(&stored_of(state))).unwrap_or(0)
    } else {
        states.len() - 1
    };
    states.truncate(keep + 1);
    let state = &states[keep];
    let before = pipe.total();
    pipe.fluid = state.fluid.clone();
    pipe.sections = state.sections.clone();
    pipe.current = state.current;
    if held.as_ref() != Some(&stored_of(pipe)) {
        pipe.dirty_save = true;
        table.save_dirty = true;
    }
    table.last_hash.insert(pos, pipe.save_hash());
    table.reloads += 1;
    table.reload_delta += i64::from(pipe.total()) - i64::from(before);
    if !last {
        table.reload.insert(pos, states);
    }
}

/// One read-modify-write of a pipe of the table. `watch` is a handler's write: it goes to the
/// attachment at once, so the host's transaction can take it back.
fn edit_pipe<R>(
    host: &mut dyn ServerHost,
    server: &mut Server,
    name: &str,
    pos: Pos,
    watch: bool,
    edit: impl FnOnce(&mut Pipe<PipeFluid>) -> R,
) -> Option<R> {
    let table = server.level(name);
    if table.reload.contains_key(&pos) {
        let mut pipe = table.pipes.remove(&pos)?;
        reload_pending(host, table, pos, &mut pipe, !watch);
        table.pipes.insert(pos, pipe);
    }
    let pipe = table.pipes.get_mut(&pos)?;
    let base = watch.then(|| pipe.clone());
    let before = pipe.save_hash();
    let out = edit(pipe);
    let now = pipe.save_hash();
    if now != before {
        pipe.active = true;
        pipe.send_pending = true;
        if let Some(base) = base {
            if SAVE_ENABLED.load(Ordering::Relaxed) {
                save_sections(host, pos, pipe);
            }
            pipe.dirty_save = false;
            table.last_hash.insert(pos, now);
            table.flushes += 1;
            let after = pipe.clone();
            table.reload.entry(pos).or_insert_with(|| vec![base]).push(after);
        } else {
            pipe.dirty_save = true;
            table.save_dirty = true;
        }
        table.awake.insert(pos);
    }
    Some(out)
}

/// A pipe as its attachment has it, with a pending handler write read back first. Reads that a
/// capability or an extraction is about to act on must not use a table entry a rolled-back
/// transaction has left behind.
fn fresh_pipe(
    host: &mut dyn ServerHost,
    server: &mut Server,
    name: &str,
    pos: Pos,
) -> Option<Pipe<PipeFluid>> {
    let mut pipe = server.level(name).pipes.remove(&pos)?;
    reload_pending(host, server.level(name), pos, &mut pipe, false);
    let copy = pipe.clone();
    server.level(name).pipes.insert(pos, pipe);
    Some(copy)
}

fn make_pipe(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, params: Params) -> Pipe<PipeFluid> {
    let mut pipe = Pipe::new(params);
    if let Some(state) = level.block_state(&*host, pos) {
        pipe.connected = mask_of_state(&*host, state);
    }
    if let Some(entity) = host.block_entity(level, pos)
        && let Some(nbt) = entity.data(&*host)
    {
        let state = behaviour::read(&*host, &nbt, items_sim::material(params.name));
        pipe.dir = state_dir(&state);
        pipe.mode = match state.mode {
            items_sim::FilterMode::WhiteList => sim::Mode::WhiteList,
            items_sim::FilterMode::BlackList => sim::Mode::BlackList,
            items_sim::FilterMode::RoundRobin => sim::Mode::RoundRobin,
            items_sim::FilterMode::RoundRobinBlocking => sim::Mode::RoundRobinBlocking,
        };
        pipe.current = state.current;
        pipe.filters = filters_of(&*host, &state);
    }
    load_sections(host, pos, &mut pipe);
    pipe
}

/// A pipe's entry in its level's table, made from its block entity if it is not there yet.
fn ensure(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) -> Option<()> {
    let params = params_at(&*host, level, pos)?;
    let (missing, fresh) = {
        let mut server = lock();
        let fresh = server.fresh.remove(&(name.to_owned(), pos));
        (server.level(name).pipes.contains_key(&pos) == false, fresh)
    };
    if !missing {
        return Some(());
    }
    if fresh {
        let _ = SECTIONS.remove(host, holder(pos));
    }
    let pipe = make_pipe(host, level, pos, params);
    let mut server = lock();
    let table = server.level(name);
    table.last_hash.insert(pos, pipe.save_hash());
    table.pipes.insert(pos, pipe);
    table.awake.insert(pos);
    Some(())
}

/// A pipe's block entity loaded: its sections come back from the attachment, and its facing and
/// filters from its NBT.
pub fn loaded(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(name) = level.dimension().id(&*host) else { return };
    let Some(params) = params_at(&*host, level, pos) else { return };
    let fresh = {
        let mut server = lock();
        server.fresh.remove(&(name.clone(), pos))
    };
    if fresh {
        // A new block entity at a position an old pipe stood at: its attachment is not ours.
        let _ = SECTIONS.remove(host, holder(pos));
    }
    let mut pipe = make_pipe(host, level, pos, params);
    // The pipes it joins decide a clay pipe's preference and a wooden pipe's facing.
    if let Some(mask) = level.block_state(&*host, pos).map(|state| mask_of_state(&*host, state)) {
        let pipes = crate::transport::pipe_sides(&name, pos, mask);
        pipe.connected = mask;
        pipe.containers = mask & !pipes;
    }
    let mut server = lock();
    let table = server.level(&name);
    // The full entry below is this pipe's snapshot; do not tick it again just to send the same
    // thing. A loaded pipe with fluid still has to flow.
    pipe.force_send = false;
    pipe.dirty = false;
    pipe.active = pipe.has_fluid();
    let active = pipe.active;
    table.last_hash.insert(pos, pipe.save_hash());
    let mut entry = wire::Entry::of(pos, &pipe);
    entry.reset = true;
    table.pipes.insert(pos, pipe);
    if active {
        table.awake.insert(pos);
    }
    drop(server);
    // One pipe loaded: replace exactly that pipe's client copy, not the whole chunk.
    send(host, level, &[entry], false);
}

/// A pipe's connections changed (the level's reconnect). `pipe_sides` is which of the joined
/// sides hold another pipe.
pub fn set_connections(name: &str, pos: Pos, mask: u8, pipe_sides: u8) {
    let mut server = lock();
    let table = server.level(name);
    if let Some(pipe) = table.pipes.get_mut(&pos) {
        pipe.connected = mask;
        pipe.containers = mask & !pipe_sides;
        pipe.neighbours_valid = false;
        pipe.dirty = true;
        pipe.active = true;
    }
    table.awake.insert(pos);
}

/// The block at `pos` is a fluid pipe of material `kind`, or stopped being one.
pub fn block_changed(name: &str, pos: Pos, kind: Option<u8>) {
    let mut server = lock();
    // Every block at `pos` changes what its six neighbours see.
    let table = server.level(name);
    for at in std::iter::once(pos).chain((0..6u8).map(|side| items_sim::offset(pos, side))) {
        if let Some(pipe) = table.pipes.get_mut(&at) {
            pipe.neighbours_valid = false;
            pipe.dirty = true;
            pipe.active = true;
            table.awake.insert(at);
        }
    }
    match kind.and_then(sim::params_of) {
        Some(params) => {
            // A pipe's own block state also changes when we write its `light` property (and the
            // game may report a connection property change the same way). Replacing the pipe
            // then would throw away the fluid the tick just put in it, so a change that keeps
            // the same material leaves the existing pipe's sections alone.
            let same = server.level(name).pipes.get(&pos).is_some_and(|pipe| pipe.params.name == params.name);
            if same {
                let table = server.level(name);
                if let Some(pipe) = table.pipes.get_mut(&pos) {
                    pipe.neighbours_valid = false;
                    pipe.dirty = true;
                    pipe.active = true;
                }
            } else {
                server.fresh.insert((name.to_owned(), pos));
                let table = server.level(name);
                let pipe = Pipe::new(params);
                table.last_hash.insert(pos, pipe.save_hash());
                table.pipes.insert(pos, pipe);
                table.awake.insert(pos);
            }
        }
        None => {
            // The removal's side effects come after this: keep the fluid until they take it.
            // Every block change of the level comes here, not only a pipe's.
            if server.level(name).pipes.contains_key(&pos) {
                server.gone.insert((name.to_owned(), pos));
                server.removed.insert((name.to_owned(), pos));
            }
        }
    }
}

pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    let mut server = lock();
    if let Some(table) = server.known(name) {
        table.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
        table.awake.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
        table.reload.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
        table.last_hash.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    }
}

pub fn unloaded(name: &str, pos: Pos) {
    let mut server = lock();
    if let Some(table) = server.known(name) {
        table.pipes.remove(&pos);
        table.awake.remove(&pos);
        table.reload.remove(&pos);
        table.last_hash.remove(&pos);
    }
}

pub fn level_unload(name: &str) {
    let mut server = lock();
    server.levels.retain(|(known, _)| known != name);
}

/// The server is about to save: every level's owed attachments are written now.
pub fn flush_all(host: &mut dyn ServerHost) {
    let mut server = lock();
    let names: Vec<String> = server.levels.iter().map(|(name, _)| name.clone()).collect();
    for name in names {
        if let Some(table) = server.known(&name) {
            write_all(host, table);
        }
    }
}

pub fn stopped() {
    let mut server = lock();
    server.levels.clear();
    server.gone.clear();
    server.removed.clear();
    server.fresh.clear();
    server.last_entries = 0;
    server.last_bytes = 0;
    server.total_bytes = 0;
}

/// A pipe's own state changed outside its tick (a wrench, a menu): its facing and its fluid
/// filters are read again.
pub fn state_changed(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, state: &behaviour::State) {
    let Some(name) = level.dimension().id(&*host) else { return };
    let mut server = lock();
    let table = server.level(&name);
    let Some(pipe) = table.pipes.get_mut(&pos) else { return };
    // A full pipe asleep against its old facing has somewhere to flow now.
    pipe.active = true;
    table.awake.insert(pos);
    pipe.dir = state.dir;
    pipe.mode = match state.mode {
        items_sim::FilterMode::WhiteList => sim::Mode::WhiteList,
        items_sim::FilterMode::BlackList => sim::Mode::BlackList,
        items_sim::FilterMode::RoundRobin => sim::Mode::RoundRobin,
        items_sim::FilterMode::RoundRobinBlocking => sim::Mode::RoundRobinBlocking,
    };
    pipe.current = state.current;
    pipe.filters = filters_of(&*host, state);
}

/// What `push` needs: the server table, the host, and where the fluid came from.
struct Push<'a> {
    server: &'a mut Server,
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    name: String,
    source: &'static str,
    to_container: bool,
    current: Pos,
    /// The pipe's own joined sides: a face it does not join has no capability (BCCE's
    /// `getCapabilityFromPipe` also refuses a face with a blocking pluggable).
    connected: u8,
    neighbours: [sim::Neighbour; 6],
}

impl sim::Push<PipeFluid> for Push<'_> {
    fn accepts(&mut self, side: u8, fluid: &PipeFluid) -> bool {
        if self.connected & (1 << side) == 0 {
            return false;
        }
        let pos = self.pos(side);
        match self.neighbours[side as usize] {
            sim::Neighbour::Pipe(other) => {
                items_sim::connects_kinds(self.source, other.name)
                    && self
                        .server
                        .level(&self.name)
                        .pipes
                        .get_mut(&pos)
                        .is_some_and(|pipe| pipe.face_accepts(side ^ 1, fluid))
            }
            sim::Neighbour::Container => {
                self.to_container
                    && self
                        .level
                        .capability(&mut *self.host, &FLUIDS, pos, Some(fluid_util::direction((side ^ 1) as usize)))
                        .is_some()
            }
            sim::Neighbour::Unknown | sim::Neighbour::None | sim::Neighbour::Other => false,
        }
    }

    fn push(&mut self, side: u8, fluid: &PipeFluid, amount: u32) -> u32 {
        if self.connected & (1 << side) == 0 {
            return 0;
        }
        let pos = self.pos(side);
        match self.neighbours[side as usize] {
            sim::Neighbour::Pipe(_) => {
                return edit_pipe(&mut *self.host, self.server, &self.name, pos, false, |pipe| {
                    pipe.fill_face(side ^ 1, fluid, amount, true)
                })
                .unwrap_or(0);
            }
            sim::Neighbour::Container if self.to_container => {}
            _ => return 0,
        }
        let Some(resource) = fluid.resource(&mut *self.host) else { return 0 };
        let face = Some(fluid_util::direction((side ^ 1) as usize));
        let Some(handler) = self.level.capability(&mut *self.host, &FLUIDS, pos, face) else { return 0 };
        self.host
            .transaction(|host, tx| Ok::<u32, ()>(handler.insert_any(host, tx, &resource, amount)))
            .unwrap_or(0)
            .min(amount)
    }
}

impl Push<'_> {
    fn pos(&self, side: u8) -> Pos {
        items_sim::offset(self.current, side)
    }
}

/// The level's tick: every fluid pipe advances and pushes its faces, then the faces' clients are
/// told what changed, a pipe at a time in `networkUpdateRate` steps (`SafeTimeTracker(10, 4)`).
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let mut dir_writes: Vec<(Pos, i8)> = Vec::new();
    let mut lights: Vec<(Pos, bool)> = Vec::new();
    let mut entries: Vec<wire::Entry> = Vec::new();
    let mut spill: Vec<(Pos, Vec<ItemStack>)> = Vec::new();
    {
        let mut server = lock();
        let removed: Vec<Pos> = {
            let mine: Vec<(String, Pos)> =
                server.removed.iter().filter(|(level, _)| level == name).cloned().collect();
            for entry in &mine {
                server.removed.remove(entry);
            }
            mine.into_iter().map(|(_, pos)| pos).collect()
        };
        for pos in removed {
            // A removed pipe has no later tick to say it is empty; this entry clears the client's
            // remembered sections (and, with `fluid: None`, stops drawing it).
            entries.push(wire::Entry { pos, fluid: None, reset: true, amounts: [0; 7], dirs: [0; 7] });
        }
        let gone: Vec<Pos> = {
            let mine: Vec<(String, Pos)> =
                server.gone.iter().filter(|(level, _)| level == name).cloned().collect();
            for entry in &mine {
                server.gone.remove(entry);
            }
            mine.into_iter().map(|(_, pos)| pos).collect()
        };
        for pos in gone {
            server.level(name).awake.remove(&pos);
            if let Some(pipe) = server.level(name).pipes.remove(&pos)
                && let Some(fluid) = pipe.fluid.clone()
                && pipe.total() > 0
            {
                spill.push((pos, shards(&fluid.id, fluid.components.clone(), pipe.total())));
            }
        }
        let positions: Vec<Pos> = server.level(name).awake.iter().copied().collect();
        let mut sample_tick = None;
        for pos in positions {
            let mut pipe = match server.level(name).pipes.remove(&pos) {
                Some(pipe) => pipe,
                None => continue,
            };
            reload_pending(host, server.level(name), pos, &mut pipe, true);
            if !pipe.neighbours_valid {
                refresh_neighbours(host, level, pos, &mut pipe);
            }
            // `PipeBehaviourDirectional.onTick`: a faced side that stopped joining advances.
            if pipe.dirty && pipe.params.directional {
                let iron = pipe.params.router == sim::Router::Iron;
                let connected = pipe.connected;
                let containers = pipe.containers;
                let joinable = |side: u8| {
                    if iron {
                        connected & (1 << side) != 0
                    } else {
                        containers & (1 << side) != 0
                    }
                };
                let ok = pipe.dir >= 0 && (pipe.dir as u8) < 6 && pipe.can_face(pipe.dir as u8, &joinable);
                if !ok {
                    let before = pipe.dir;
                    if !pipe.advance_dir(&joinable) {
                        pipe.dir = -1;
                    }
                    if before != pipe.dir {
                        dir_writes.push((pos, pipe.dir));
                    }
                }
            }
            pipe.dirty = false;
            let source = pipe.params.name;
            let to_container = pipe.params.to_container;
            let connected = pipe.connected;
            let neighbours = pipe.neighbours;
            let step = {
                let mut push = Push {
                    server: &mut server,
                    host,
                    level,
                    name: name.to_owned(),
                    source,
                    to_container,
                    current: pos,
                    connected,
                    neighbours,
                };
                pipe.tick(&mut push)
            };
            let flow = step.from_center.max(step.to_center).min(pipe.params.transfer);
            if flow != 0 {
                let t = *sample_tick.get_or_insert_with(|| level.game_time(host).unwrap_or(0));
                pipe.moved[t.rem_euclid(10) as usize] = (t, flow);
            }
            let moved = step.from_pipe + step.from_center + step.to_center;
            if moved > 0 {
                // A pipe that moved has room now: its connected pipe neighbours, which may have
                // been asleep against it, are woken.
                for side in 0..6u8 {
                    if matches!(pipe.neighbours[side as usize], sim::Neighbour::Pipe(_)) {
                        let at = items_sim::offset(pos, side);
                        if let Some(other) = server.level(name).pipes.get_mut(&at) {
                            other.active = true;
                        }
                        server.level(name).awake.insert(at);
                    }
                }
            }
            pipe.active = pipe.next_active(moved > 0);
            if pipe.force_send {
                pipe.force_send = false;
                pipe.send_pending = false;
                pipe.mark_sent();
                pipe.send_in = crate::config::get().update_factor + (pipe.rng.rotate_left(7) % 4) as i32;
                let mut entry = wire::Entry::of(pos, &pipe);
                entry.reset = true;
                entries.push(entry);
            } else if (step.changed || pipe.send_pending) && pipe.send_in <= 0 {
                pipe.send_pending = false;
                pipe.mark_sent();
                pipe.send_in = crate::config::get().update_factor + (pipe.rng.rotate_left(7) % 4) as i32;
                entries.push(wire::Entry::of(pos, &pipe));
            } else if pipe.send_in > 0 {
                if step.changed {
                    pipe.send_pending = true;
                }
                pipe.send_in -= 1;
            }
            let wants = pipe.active || pipe.dirty || pipe.send_pending || pipe.force_send;
            let lit = pipe.has_fluid() && pipe.fluid.as_ref().is_some_and(|fluid| glows(&*host, &fluid.id));
            if lit != pipe.lit {
                pipe.lit = lit;
                let table = server.level(name);
                if lit {
                    table.lights_on += 1;
                } else {
                    table.lights_off += 1;
                }
                lights.push((pos, lit));
            }
            // Remember what the attachment still owes; the write waits for an unload, the world
            // save or a capability transaction.
            let table = server.level(name);
            flush(table, pos, &mut pipe);
            table.pipes.insert(pos, pipe);
            if wants {
                table.awake.insert(pos);
            } else {
                table.awake.remove(&pos);
            }
        }
        // Write every owed attachment of the dimension in the same tick, at BCCE's item-pipe
        // cadence (`FLUSH_EVERY`): neighbours then save a consistent snapshot, and an unload or
        // crash loses at most one period of flow.
        let table = server.level(name);
        if table.save_dirty {
            if table.save_in == 0 {
                if SAVE_ENABLED.load(Ordering::Relaxed) {
                    write_all(host, table);
                    table.save_dirty = false;
                }
                table.save_in = crate::transport::FLUSH_EVERY;
            } else {
                table.save_in -= 1;
            }
        }
    }
    for (pos, dir) in dir_writes {
        store_dir(host, level, pos, dir);
    }
    for (pos, lit) in lights {
        set_light(host, level, pos, lit);
    }
    for (pos, stacks) in spill {
        let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
        for stack in stacks {
            let _ = level.spawn_item(host, at[0], at[1], at[2], stack, 10);
        }
    }
    if !entries.is_empty() {
        send(host, level, &entries, false);
    }
}

/// Writes a pipe's automatic facing into its block entity (and the item table it mirrors).
fn store_dir(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, dir: i8) {
    let Some(name) = level.dimension().id(&*host) else { return };
    let Some(state) = level.block_state(&*host, pos) else { return };
    let kind = items_sim::material(kind_of_state(&*host, state));
    let mut pipe_state = crate::transport::state_at(&name, pos).or_else(|| {
        let entity = host.block_entity(level, pos)?;
        let nbt = entity.data(&*host)?;
        Some(behaviour::read(&*host, &nbt, kind))
    });
    let Some(pipe_state) = &mut pipe_state else { return };
    if pipe_state.dir == dir {
        return;
    }
    pipe_state.dir = dir;
    let _ = behaviour::store(host, level, pos, pipe_state);
}

/// Whether a fluid's light (`FluidType.getLightLevel`) is nearer 15 than 0. The pipe's block state
/// has only those two: sixteen would multiply a pipe's 20480 states by eight.
fn glows(host: &dyn Host, id: &str) -> bool {
    host.fluid_key(id)
        .and_then(|key| host.fluid_states().type_properties(key))
        .is_some_and(|properties| properties.light_level >= 8)
}

/// A pipe's light state: `state_light` reads the block state's `light` property.
fn set_light(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, lit: bool) {
    let Some(state) = level.block_state(&*host, pos) else { return };
    if state.block() != crate::transport::block_key() {
        return;
    }
    let states = host.block_states();
    let now = state.property(&states, "light").ok().flatten().unwrap_or_default();
    let want = if lit { "15" } else { "0" };
    if now != want {
        host.set_block_property(pos, "light", want);
    }
}

fn send(host: &mut dyn ServerHost, level: LevelRef, entries: &[wire::Entry], snapshot: bool) {
    let Some(token) = NEWS.get() else { return };
    let messages = wire::Message::pack(snapshot, entries);
    let bytes: usize = messages.iter().map(|message| message.bytes.len()).sum();
    let players = level.online_players(host).unwrap_or_default();
    for message in &messages {
        for player in &players {
            let _ = token.send(host, *player, message);
        }
    }
    let mut server = lock();
    server.last_entries = entries.len();
    server.last_bytes = bytes;
    server.total_bytes = server.total_bytes.saturating_add(bytes * players.len().max(1));
}

/// A player is sent `chunk`: the fluid pipes in it, in full (`NET_ID_FULL_STATE`).
pub fn chunk_sent(host: &mut dyn ServerHost, level: LevelRef, name: &str, chunk: [i32; 2], player: PlayerRef) {
    let entries: Vec<wire::Entry> = {
        let mut server = lock();
        let Some(table) = server.known(name) else { return };
        table
            .pipes
            .iter()
            .filter(|(pos, _)| pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1])
            .map(|(pos, pipe)| wire::Entry::of(*pos, pipe))
            .collect()
    };
    if entries.is_empty() {
        return;
    }
    let Some(token) = NEWS.get() else { return };
    for message in wire::Message::pack(true, &entries) {
        let _ = token.send(host, player, &message);
    }
}

/// The block entity's fluid capability, one face at a time (`EnumPipePart.fromFacing`).
struct Face {
    at: BlockSide,
}

fn face_side(at: &BlockSide) -> usize {
    at.side.map_or(sim::CENTER, |side| side as usize)
}

impl ResourceHandler<FluidResource> for Face {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        if index != 0 {
            return None;
        }
        let side = face_side(&self.at);
        let name = self.at.level.dimension().id(&*host)?;
        let mut server = lock();
        let pipe = fresh_pipe(host, &mut server, &name, self.at.pos)?;
        if pipe.sections.get(side)?.amount == 0 {
            return None;
        }
        pipe.fluid.as_ref()?.resource(host)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index != 0 {
            return 0;
        }
        let side = face_side(&self.at);
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let mut server = lock();
        fresh_pipe(host, &mut server, &name, self.at.pos)
            .and_then(|pipe| pipe.sections.get(side).map(|section| section.amount))
            .unwrap_or(0)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, _: &FluidResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let mut server = lock();
        server
            .known(&name)
            .and_then(|table| table.pipes.get(&self.at.pos))
            .map_or(0, |pipe| pipe.params.capacity)
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> bool {
        if index != 0 {
            return false;
        }
        let Some(fluid) = PipeFluid::from_resource(&*host, resource) else { return false };
        let side = face_side(&self.at);
        let Some(name) = self.at.level.dimension().id(&*host) else { return false };
        let mut server = lock();
        let Some(pipe) = fresh_pipe(host, &mut server, &name, self.at.pos) else { return false };
        if side == sim::CENTER {
            pipe.fluid.as_ref().is_none_or(|held| held == &fluid)
        } else {
            pipe.face_accepts(side as u8, &fluid)
        }
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &FluidResource,
        amount: u32,
    ) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(fluid) = PipeFluid::from_resource(&*host, resource) else { return 0 };
        let side = face_side(&self.at);
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        if ensure(host, self.at.level, &name, self.at.pos).is_none() {
            return 0;
        }
        let mut server = lock();
        edit_pipe(host, &mut server, &name, self.at.pos, true, |pipe| {
            if side == sim::CENTER {
                pipe.insert_force(&fluid, None, amount, true)
            } else {
                pipe.fill_face(side as u8, &fluid, amount, true)
            }
        })
        .unwrap_or(0)
    }

    fn extract(
        &self,
        _host: &mut dyn ServerHost,
        _tx: &Transaction,
        _index: usize,
        _resource: &FluidResource,
        _amount: u32,
    ) -> u32 {
        // `Section.drain` answers EMPTY: a pipe is fed by a capability and emptied by its flow.
        0
    }
}

/// Registers the fluid capability and the payload (`Hooks::register`).
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    register_capability(r);
    register_payload(r);
    Ok(())
}

/// The pipes' fluid capability, from `Hooks::register`.
pub fn register_capability(r: &mut dyn Registrar) {
    let pipe = crate::transport::block_key();
    r.block_capability(&FLUIDS, &pipe, |host, at, state, _| {
        let kind = kind_of_state(host, state);
        sim::params_named(kind)?;
        Some(Box::new(Face { at }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}

fn receive(message: wire::Message, context: &mut dyn IPayloadContext) -> Result<(), String> {
    let host = context.client_host().map_err(|error| format!("{error:?}"))?;
    client::received(&*host, &message);
    Ok(())
}

/// Registers the payload. The block's capability comes from `crate::transport::register`.
pub fn register_payload(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut registrar = handlers.registrar("1");
    let _ = NEWS.set(registrar.play_to_client_typed(PayloadId(wire::ID.to_owned()), receive));
}

/// `mjPerMillibucket` (BCTransportConfig's default; the setting is fixed in this port).
pub const MJ_PER_MB: i64 = 1_000;

/// What a wooden pipe can spend of `micro` on fluid: `getPowerRequested` calls it with
/// `execute` false, `receivePower` with the engine's transaction.
pub fn spend_mj(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, micro: i64, execute: bool, tx: Option<&Transaction>) -> i64 {
    if micro <= 0 {
        return 0;
    }
    let Some(name) = level.dimension().id(&*host) else { return 0 };
    if ensure(host, level, &name, pos).is_none() {
        return 0;
    }
    let (side, params, room) = {
        let mut server = lock();
        let Some(pipe) = server.level(&name).pipes.get(&pos) else { return 0 };
        if !pipe.params.extracts || pipe.dir < 0 || pipe.dir as usize >= 6 {
            return 0;
        }
        (pipe.dir as u8, pipe.params, pipe.pull_room(pipe.dir as u8))
    };
    let want = (micro / crate::config::get().extraction_mb).min(i64::from(room)) as u32;
    if want == 0 {
        return 0;
    }
    let target = items_sim::offset(pos, side);
    let face = Some(fluid_util::direction((side ^ 1) as usize));
    let Some(handler) = level.capability(&mut *host, &FLUIDS, target, face) else { return 0 };
    if target_state_is_pipe(host, level, target) {
        return 0;
    }
    // The selection runs on a copy so the host transaction below never holds the server lock.
    let mut probe = {
        let mut server = lock();
        let Some(pipe) = fresh_pipe(host, &mut server, &name, pos) else { return 0 };
        pipe
    };
    let diamond = params.router == sim::Router::WoodDiamond;
    let mut extracted: Option<(PipeFluid, u32)> = None;
    let mut run = |host: &mut dyn ServerHost, tx: &Transaction| {
        extracted = probe.extract_filter(
            want,
            diamond,
            &mut |exact, blacklist, max| drain_one(host, tx, &handler, exact, blacklist, max),
            execute,
        );
    };
    if execute {
        let Some(tx) = tx else { return 0 };
        run(host, tx);
    } else {
        let _ = host.transaction(|host, tx| -> Result<(), ()> {
            run(host, tx);
            Err(())
        });
    }
    let Some((fluid, amount)) = extracted else { return 0 };
    if !execute {
        return (amount as i64) * crate::config::get().extraction_mb;
    }
    let mut server = lock();
    let next = probe.current;
    let accepted = edit_pipe(host, &mut server, &name, pos, true, |pipe| {
        let accepted = pipe.fill_from_source(side, &fluid, amount, true);
        pipe.current = next;
        accepted
    })
    .unwrap_or(0);
    drop(server);
    // The pipe's room was checked before the drain, so a well-behaved handler gives it all. A
    // handler that returns more than asked, or a pipe that changed underneath, must not destroy
    // the difference: put it back before the transaction commits.
    if accepted < amount
        && let Some(tx) = tx
        && let Some(resource) = fluid.resource(&mut *host)
    {
        let _ = handler.insert_any(&mut *host, tx, &resource, amount - accepted);
    }
    (accepted as i64) * crate::config::get().extraction_mb
}

fn target_state_is_pipe(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level.block_state(host, pos).is_some_and(|state| state.block() == crate::transport::block_key())
}

/// Drains the first tank of a handler matching `exact` (none: any), skipping `blacklist`; the
/// fluid and the amount taken. A handler that returns more than asked keeps the overage.
fn drain_one(
    host: &mut dyn ServerHost,
    tx: &Transaction,
    handler: &Capability<dyn ResourceHandler<FluidResource>>,
    exact: Option<&PipeFluid>,
    blacklist: Option<&[PipeFluid]>,
    max: u32,
) -> Option<(PipeFluid, u32)> {
    for index in 0..handler.size(host) {
        let Some(resource) = handler.resource(host, index) else { continue };
        let Some(fluid) = PipeFluid::from_resource(&*host, &resource) else { continue };
        if let Some(exact) = exact
            && exact != &fluid
        {
            continue;
        }
        if let Some(blacklist) = blacklist
            && blacklist.contains(&fluid)
        {
            continue;
        }
        let want = max.min(handler.amount(host, index));
        if want == 0 {
            continue;
        }
        let raw = handler.extract(host, tx, index, &resource, want);
        // BCCE's `restoreUnexpectedFluid`: a third-party handler that returns more than asked
        // keeps the overage instead of letting the pipe duplicate or destroy it.
        let took = raw.min(want);
        if raw > took {
            let _ = handler.insert_any(host, tx, &resource, raw - took);
        }
        if took > 0 {
            return Some((fluid, took));
        }
    }
    None
}

/// The fluid a broken pipe held: taken out of the level's table, as (fluid, components, mB).
pub fn take_fluid(name: &str, pos: Pos) -> Option<(String, Option<Compound>, u32)> {
    let mut server = lock();
    let table = server.known(name)?;
    let pipe = table.pipes.remove(&pos)?;
    table.reload.remove(&pos);
    table.last_hash.remove(&pos);
    let fluid = pipe.fluid.clone()?;
    (pipe.total() > 0).then_some((fluid.id, fluid.components, pipe.total()))
}

/// The fluid a pipe held, from any level that still has it; for `pre_remove_side_effects`, which
/// is told only a position. `block_changed` came first and knows the level; a pipe at the same
/// position of another dimension keeps its fluid.
pub fn take_fluid_any(pos: Pos) -> Vec<(String, Option<Compound>, u32)> {
    let mut server = lock();
    let levels: Vec<String> = server.gone.iter().filter(|(_, at)| *at == pos).map(|(name, _)| name.clone()).collect();
    server.gone.retain(|(_, at)| *at != pos);
    let mut out = Vec::new();
    for (name, table) in &mut server.levels {
        if !levels.is_empty() && !levels.contains(name) {
            continue;
        }
        if let Some(pipe) = table.pipes.remove(&pos) {
            table.reload.remove(&pos);
            table.last_hash.remove(&pos);
            if let Some(fluid) = pipe.fluid.clone()
                && pipe.total() > 0
            {
                out.push((fluid.id, fluid.components, pipe.total()));
            }
        }
    }
    out
}

/// BCCE's fragile shards for `amount` (500 mB each, 64 at most), or 05's own split when the
/// shard item is not registered.
pub fn shards(fluid: &str, components: Option<Compound>, amount: u32) -> Vec<ItemStack> {
    if let Some(shard) = crate::core::items::FRAGILE_KEY.get().copied() {
        let empty = ItemStack::of(shard);
        let mut left = amount;
        let mut out = Vec::new();
        let mut emitted = 0;
        while left >= 500 && emitted < 63 {
            if let Some(stack) = items::with_content(
                &empty,
                &items::Content { fluid: fluid.to_owned(), amount: 500, components: components.clone() },
            ) {
                out.push(stack);
            }
            left -= 500;
            emitted += 1;
        }
        if left > 0
            && let Some(stack) = items::with_content(
                &empty,
                &items::Content { fluid: fluid.to_owned(), amount: left, components },
            )
        {
            out.push(stack);
        }
        return out;
    }
    items::fluid_drops(&items::Content { fluid: fluid.to_owned(), amount, components })
}

/// `bc fpipe`: a pipe's fluid and its seven sections, as the server's table has them.
pub fn probe(name: &str, pos: Pos) -> Option<String> {
    let mut server = lock();
    let pipe = server.known(name)?.pipes.get(&pos)?;
    let fluid = pipe.fluid.as_ref().map_or_else(|| "empty".to_owned(), |fluid| fluid.id.clone());
    let mut sections = String::new();
    for (index, section) in pipe.sections.iter().enumerate() {
        let part = if index == sim::CENTER { "center".to_owned() } else { items_sim::SIDES[index].to_owned() };
        sections.push_str(&format!(
            "{part}={}mB/{}t ",
            section.amount, section.ticks
        ));
    }
    Some(format!(
        "kind={} fluid={fluid} total={} capacity={} transfer={} delay={} dir={} conn={:#08b} lit={} {sections}",
        pipe.params.name,
        pipe.total(),
        pipe.params.capacity,
        pipe.params.transfer,
        pipe.params.delay,
        pipe.dir,
        pipe.connected,
        u8::from(pipe.lit)
    ))
}

/// `bc fpipe set`: put `amount` of `fluid` straight into the centre, as BCCE's force insertion.
pub fn force_insert(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, fluid: &str, amount: u32) -> Result<u32, String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    ensure(host, level, &name, pos).ok_or("no fluid pipe there")?;
    let fluid = PipeFluid::named(&*host, fluid);
    let mut server = lock();
    let accepted = edit_pipe(host, &mut server, &name, pos, true, |pipe| pipe.insert_force(&fluid, None, amount, true))
        .unwrap_or(0);
    Ok(accepted)
}

/// `bc fpipe seed`: setup only, the centre to its capacity (`fillInternal`, no per-tick limit).
/// BCCE has no such entry; it is how the acceptance script loads a pipe without a tank.
pub fn seed(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, fluid: &str, amount: u32) -> Result<u32, String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    ensure(host, level, &name, pos).ok_or("no fluid pipe there")?;
    let fluid = PipeFluid::named(&*host, fluid);
    let mut server = lock();
    let accepted = edit_pipe(host, &mut server, &name, pos, true, |pipe| {
        if pipe.total() == 0 && pipe.fluid.as_ref().is_some_and(|held| held != &fluid) {
            pipe.set_fluid(None);
        }
        if pipe.fluid.as_ref().is_some_and(|held| held != &fluid) {
            return 0;
        }
        if pipe.fluid.is_none() {
            pipe.set_fluid(Some(fluid.clone()));
        }
        let capacity = pipe.params.capacity;
        pipe.sections[sim::CENTER].fill_internal(amount, capacity, true)
    })
    .unwrap_or(0);
    Ok(accepted)
}

/// `bc fpipe push`: put `amount` into one face section, as an adjacent handler filling it.
pub fn force_fill_face(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: u8, fluid: &str, amount: u32) -> Result<u32, String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    ensure(host, level, &name, pos).ok_or("no fluid pipe there")?;
    let fluid = PipeFluid::named(&*host, fluid);
    let mut server = lock();
    let accepted = edit_pipe(host, &mut server, &name, pos, true, |pipe| pipe.fill_face(side, &fluid, amount, true))
        .unwrap_or(0);
    Ok(accepted)
}

/// `bc fpipe drain`: take `amount` out of one section by force (`extractFluidsForce`).
pub fn force_drain(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Option<u8>, amount: u32) -> Result<u32, String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    ensure(host, level, &name, pos).ok_or("no fluid pipe there")?;
    let mut server = lock();
    let taken = edit_pipe(host, &mut server, &name, pos, true, |pipe| {
        pipe.extract_force(0, amount, side, true).map_or(0, |(_, got)| got)
    })
    .unwrap_or(0);
    Ok(taken)
}

/// `bc fpipe abort`: fill one face through the real capability inside a transaction that is
/// rolled back. The attachment returns to its old value while the table may still hold the
/// insert; the next read-modify-write must reload before touching it. For the acceptance script.
pub fn abort_insert(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    side: Option<u8>,
    fluid: &str,
    amount: u32,
) -> Result<(u32, u32, u32), String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    ensure(host, level, &name, pos).ok_or("no fluid pipe there")?;
    let before = probe(&name, pos).and_then(|line| {
        line.split_whitespace().find_map(|word| word.strip_prefix("total=").and_then(|total| total.parse().ok()))
    }).ok_or("no fluid pipe there")?;
    let resource = PipeFluid::named(&*host, fluid).resource(&mut *host).ok_or("no such fluid")?;
    let direction = side.map(|side| fluid_util::direction(side as usize));
    let handler = level.capability(&mut *host, &FLUIDS, pos, direction).ok_or("the pipe has no fluid capability there")?;
    let mut got = 0;
    let _: Result<(), ()> = host.transaction(|host, tx| {
        got = handler.insert(host, tx, 0, &resource, amount);
        Err(())
    });
    let after = probe(&name, pos).and_then(|line| {
        line.split_whitespace().find_map(|word| word.strip_prefix("total=").and_then(|total| total.parse().ok()))
    }).unwrap_or(0);
    Ok((before, after, got))
}

/// `bc fpipe stats`: the pipes and what the last tick sent.
pub fn stats() -> String {
    let server = lock();
    let mut pipes = 0;
    let mut fluid = 0u64;
    let mut reloads = 0u64;
    let mut reload_delta = 0i64;
    let mut flushes = 0u64;
    let mut lights_on = 0u64;
    let mut lights_off = 0u64;
    let mut awake = 0u64;
    let mut pending = 0u64;
    for (_, level) in &server.levels {
        pipes += level.pipes.len();
        fluid += level.pipes.values().map(|pipe| u64::from(pipe.total())).sum::<u64>();
        awake += level.awake.len() as u64;
        pending += level.pipes.values().filter(|pipe| pipe.send_pending || pipe.force_send).count() as u64;
        reloads += level.reloads;
        reload_delta += level.reload_delta;
        flushes += level.flushes;
        lights_on += level.lights_on;
        lights_off += level.lights_off;
    }
    format!(
        "pipes={pipes} fluid={fluid}mB awake={awake} pending={pending} entries={} bytes={} total={} reloads={reloads} reload_delta={reload_delta} flushes={flushes} lights_on={lights_on} lights_off={lights_off}",
        server.last_entries, server.last_bytes, server.total_bytes
    )
}

/// A pipe's sections for the client's snapshot (a chunk's pipes as a player is sent it).
pub fn snapshot_of(name: &str, pos: Pos) -> Option<wire::Entry> {
    let mut server = lock();
    server.known(name)?.pipes.get(&pos).map(|pipe| wire::Entry::of(pos, pipe))
}


/// 门只读当前维度该管七段中的实际存量。
pub fn contains_for_gate(name: &str, pos: Pos, filter: Option<&str>) -> bool {
    let mut server = lock();
    let Some(pipe) = server.known(name).and_then(|t| t.pipes.get(&pos)) else { return false };
    pipe.has_fluid() && filter.is_none_or(|id| pipe.fluid.as_ref().is_some_and(|f| f.id == normalise(id)))
}

/// 未活跃的刻按零流量计，不唤醒管。
pub fn throughput(name: &str, pos: Pos, now: i64) -> Option<u32> {
    let mut server = lock();
    let pipe = server.known(name)?.pipes.get(&pos)?;
    let sum: u64 = pipe.moved.iter().filter(|(t, _)| (0..10).contains(&(now - t)))
        .map(|&(_, v)| u64::from(v)).sum();
    Some(((sum + 5) / 10) as u32)
}
