//! Power pipes (`buildcrafttransport:*_power`, `*_fe`): the server's per-level table of six-face
//! pipes, the MJ and FE capabilities of each face, the two-phase tick, the saved buffers and
//! what clients are told.
//!
//! The arithmetic and tick order are `sim`'s. This file is what needs the world. BCCE keeps a
//! pipe's buffers in the block entity, so they are saved, unloaded and rolled back with it; the
//! level's table is a runtime view. A capability call made inside another mod's transaction
//! writes the attachment at once, so an aborted transaction leaves the buffers as the host has
//! them, and the next read or write reloads from what the attachment actually holds.

pub mod client;
pub mod render;
pub mod sim;
pub mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::energy::mj::MjToFeAutoConverter;
use crate::energy::{MjHandler, MJ};
use mod_api::{EnergyHandler, ENERGY};
use crate::mj::MICRO_PER_FE;
use crate::transport::{kind_of_state, plug, sim as items_sim};
use crate::util::Pos;

pub use sim::{params_named, Params, PowerPipe};

/// The pipe block entity's attachment, BCCE's `PipeFlowPower.writeToNbt` /
/// `PipeFlowForgeEnergy.writeToNbt`: `isReceiver`, `lossRemainder` (FE), and six `energyBuffers`.
pub static SECTIONS: AttachmentType<Stored> = AttachmentType {
    namespace: "buildcrafttransport",
    name: "power_sections",
    default: Stored::default,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};

/// `pipes.energyLossEnabled` (default false). `bc ppipe loss` toggles it for the acceptance.
static LOSS_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn loss_enabled() -> bool {
    LOSS_ENABLED.load(Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Stored {
    pub fe: bool,
    pub is_receiver: bool,
    pub loss_remainder: i32,
    pub buffers: [(i64, i64); 6],
}

impl Default for Stored {
    fn default() -> Self {
        Self { fe: false, is_receiver: false, loss_remainder: 0, buffers: [(0, 0); 6] }
    }
}

impl Stored {
    fn encode(&self) -> Compound {
        let mut out = Compound::new();
        out.insert("isReceiver".into(), Tag::Byte(i8::from(self.is_receiver)));
        let mut energy = Compound::new();
        for (index, (power, next)) in self.buffers.iter().enumerate() {
            let mut section = Compound::new();
            if self.fe {
                section.insert("power".into(), Tag::Int((*power).clamp(0, i32::MAX as i64) as i32));
                section.insert("nextPower".into(), Tag::Int((*next).clamp(0, i32::MAX as i64) as i32));
            } else {
                section.insert("power".into(), Tag::Long(*power));
                section.insert("nextPower".into(), Tag::Long(*next));
            }
            energy.insert(index.to_string().as_str().into(), Tag::Compound(section));
        }
        out.insert("energyBuffers".into(), Tag::Compound(energy));
        if self.fe {
            out.insert("lossRemainder".into(), Tag::Int(sim::sanitize_remainder(self.loss_remainder)));
        }
        out
    }

    fn decode(data: &Compound) -> Option<Self> {
        let is_receiver = matches!(data.get(&"isReceiver".into()), Some(Tag::Byte(value)) if *value != 0);
        let loss_remainder = match data.get(&"lossRemainder".into()) {
            Some(Tag::Int(value)) => sim::sanitize_remainder(*value),
            _ => 0,
        };
        let mut buffers = [(0i64, 0i64); 6];
        let mut fe = false;
        if let Some(Tag::Compound(energy)) = data.get(&"energyBuffers".into()) {
            for index in 0..6usize {
                let Some(Tag::Compound(section)) = energy.get(&index.to_string().as_str().into()) else { continue };
                let power = match section.get(&"power".into()) {
                    Some(Tag::Long(value)) => *value,
                    Some(Tag::Int(value)) => {
                        fe = true;
                        i64::from(*value)
                    }
                    _ => 0,
                };
                let next = match section.get(&"nextPower".into()) {
                    Some(Tag::Long(value)) => *value,
                    Some(Tag::Int(value)) => i64::from(*value),
                    _ => 0,
                };
                buffers[index] = (power.max(0), next.max(0));
            }
        }
        // `lossRemainder` is only written by the FE flow.
        if data.get(&"lossRemainder".into()).is_some() {
            fe = true;
        }
        Some(Self { fe, is_receiver, loss_remainder, buffers })
    }
}

fn encode(stored: &Stored) -> Result<Compound, AttachmentError> {
    Ok(stored.encode())
}

fn decode(data: &Compound) -> Result<Stored, AttachmentError> {
    Stored::decode(data).ok_or(AttachmentError::Decode)
}

fn stored_of(pipe: &PowerPipe) -> Stored {
    match pipe {
        PowerPipe::Mj(pipe) => {
            let saved = pipe.saved();
            Stored { fe: false, is_receiver: saved.is_receiver, loss_remainder: 0, buffers: saved.buffers }
        }
        PowerPipe::Fe(pipe) => {
            let saved = pipe.saved();
            Stored {
                fe: true,
                is_receiver: saved.is_receiver,
                loss_remainder: saved.loss_remainder,
                buffers: saved.buffers.map(|(power, next)| (i64::from(power), i64::from(next))),
            }
        }
    }
}

fn apply_stored(pipe: &mut PowerPipe, stored: &Stored) {
    match pipe {
        PowerPipe::Mj(pipe) => {
            pipe.apply_saved(&sim::SavedMj { is_receiver: stored.is_receiver, buffers: stored.buffers });
        }
        PowerPipe::Fe(pipe) => {
            let buffers = stored.buffers.map(|(power, next)| {
                (
                    power.clamp(0, i32::MAX as i64) as i32,
                    next.clamp(0, i32::MAX as i64) as i32,
                )
            });
            pipe.apply_saved(&sim::SavedFe {
                is_receiver: stored.is_receiver,
                loss_remainder: sim::sanitize_remainder(stored.loss_remainder),
                buffers,
            });
        }
    }
}

fn save_hash(pipe: &PowerPipe) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    stored_of(pipe).hash(&mut hasher);
    pipe.limit_shift().hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Neighbour {
    None,
    Pipe(&'static Params),
    Mj,
    Fe,
    Other,
}

#[derive(Clone, Debug)]
struct Entry {
    pipe: PowerPipe,
    connected: u8,
    neighbours: [Neighbour; 6],
    neighbours_valid: bool,
    filled: Option<u8>,
    sinks: u8,
    dirty_save: bool,
}

impl Entry {
    fn new(pipe: PowerPipe, connected: u8) -> Self {
        Self { pipe, connected, neighbours: [Neighbour::None; 6], neighbours_valid: false, filled: None, sinks: 0, dirty_save: false }
    }
}

#[derive(Default)]
struct Level {
    pipes: BTreeMap<Pos, Entry>,
    awake: BTreeSet<Pos>,
    reload: BTreeMap<Pos, Vec<PowerPipe>>,
    last_hash: BTreeMap<Pos, u64>,
    save_dirty: bool,
    save_in: u32,
    /// Diagnostics for the acceptance report.
    reloads: u64,
    flushes: u64,
}

struct Feed {
    level: String,
    pos: Pos,
    side: u8,
    amount: i64,
    until: i64,
}

#[derive(Default)]
struct Server {
    levels: Vec<(String, Level)>,
    feeds: Vec<Feed>,
    gone: BTreeSet<(String, Pos)>,
    removed: BTreeSet<(String, Pos)>,
    fresh: BTreeSet<(String, Pos)>,
    pub last_entries: usize,
    pub last_bytes: usize,
    pub total_bytes: usize,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(|| Mutex::new(Server::default()));
static NEWS: OnceLock<ToClient<wire::Message>> = OnceLock::new();
/// A diagnostic switch: `bc ppipe save 0` stops attachment writes.
pub static SAVE_ENABLED: AtomicBool = AtomicBool::new(true);
static LAST_LOSS_SENT: AtomicBool = AtomicBool::new(false);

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

fn params_at(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<&'static Params> {
    let state = level.block_state(host, pos)?;
    sim::params_named(kind_of_state(host, state))
}

fn mask_of_state(host: &dyn Host, state: BlockState) -> u8 {
    let states = host.block_states();
    crate::transport::mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned))
}

fn limit_of_host(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> u8 {
    host.block_entity(level, pos)
        .and_then(|entity| entity.data(&*host))
        .map_or(0, |nbt| match nbt.get(&"limitShift".into()) {
            Some(Tag::Int(value)) => (*value).clamp(0, i64::from(sim::MAX_SHIFT) as i32) as u8,
            Some(Tag::Byte(value)) => (*value).clamp(0, sim::MAX_SHIFT as i8) as u8,
            _ => 0,
        })
}

fn store_limit(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, shift: u8) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some(mut nbt) = entity.data(&*host) else { return };
    crate::util::put(&mut nbt, "limitShift", Tag::Int(i32::from(shift.min(sim::MAX_SHIFT))));
    let _ = entity.replace_data(host, nbt);
    host.block_entity_sync(pos);
}

fn load_sections(host: &mut dyn ServerHost, pos: Pos, pipe: &mut PowerPipe) {
    if let Some(stored) = SECTIONS.get_existing(host, holder(pos)).ok().flatten() {
        if stored.fe != (pipe.medium() == sim::Medium::Fe) {
            // A save whose journey changed medium is not this pipe's.
            return;
        }
        apply_stored(pipe, &stored);
    }
}

fn save_sections(host: &mut dyn ServerHost, pos: Pos, pipe: &PowerPipe) {
    let _ = SECTIONS.set(host, holder(pos), stored_of(pipe));
}

fn make_pipe(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, params: &'static Params) -> Entry {
    let mut pipe = match params.medium {
        sim::Medium::Mj => PowerPipe::Mj(sim::MjPipe::new(params)),
        sim::Medium::Fe => PowerPipe::Fe(sim::FePipe::new(params)),
    };
    pipe.set_loss_enabled(LOSS_ENABLED.load(Ordering::Relaxed));
    if params.limiter {
        pipe.set_limit_shift(limit_of_host(host, level, pos));
    }
    load_sections(host, pos, &mut pipe);
    let connected = level.block_state(&*host, pos).map_or(0, |state| mask_of_state(&*host, state));
    Entry::new(pipe, connected)
}

fn ensure(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) -> Option<()> {
    let params = params_at(&*host, level, pos)?;
    let (missing, fresh) = {
        let mut server = lock();
        let fresh = server.fresh.remove(&(name.to_owned(), pos));
        (!server.level(name).pipes.contains_key(&pos), fresh)
    };
    if !missing {
        return Some(());
    }
    if fresh {
        let _ = SECTIONS.remove(host, holder(pos));
    }
    let entry = make_pipe(host, level, pos, params);
    let mut server = lock();
    let table = server.level(name);
    table.last_hash.insert(pos, save_hash(&entry.pipe));
    table.pipes.insert(pos, entry);
    table.awake.insert(pos);
    Some(())
}

fn refresh_neighbours(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, entry: &mut Entry) {
    let connected = entry.connected;
    entry.sinks = 0;
    for side in 0..6usize {
        if entry.pipe.medium() == sim::Medium::Mj && plug::mj_handler(plug_at(level, pos, side)).is_some() {
            entry.sinks |= 1 << side;
        }
        entry.neighbours[side] = if connected & (1 << side) == 0 {
            Neighbour::None
        } else {
            let at = items_sim::offset(pos, side as u8);
            let face = Some(crate::fluid::util::direction(side ^ 1));
            match level.block_state(&*host, at) {
                None => Neighbour::None,
                Some(state) if state.block() == crate::transport::block_key() => {
                    sim::params_named(kind_of_state(&*host, state)).map_or(Neighbour::Other, |params| {
                        (params.medium == entry.pipe.medium()).then_some(Neighbour::Pipe(params)).unwrap_or(Neighbour::Other)
                    })
                }
                Some(_) => {
                    if entry.pipe.medium() == sim::Medium::Mj
                        && level.capability(&mut *host, &MJ, at, face).is_some()
                    {
                        Neighbour::Mj
                    } else if level.capability(&mut *host, &ENERGY, at, face).is_some() {
                        Neighbour::Fe
                    } else {
                        Neighbour::Other
                    }
                }
            }
        };
    }
    entry.neighbours_valid = true;
}

/// Settles a handler-written pipe before anyone reads or changes it; see `fluid::reload_pending`.
fn reload_pending(host: &mut dyn ServerHost, table: &mut Level, pos: Pos, entry: &mut Entry, last: bool) {
    let Some(mut states) = table.reload.remove(&pos) else { return };
    let held = SECTIONS.get_existing(host, holder(pos)).ok().flatten();
    let keep = if SAVE_ENABLED.load(Ordering::Relaxed) {
        states.iter().rposition(|state| held.as_ref() == Some(&stored_of(state))).unwrap_or(0)
    } else {
        states.len() - 1
    };
    states.truncate(keep + 1);
    entry.pipe = states[keep].clone();
    if held.as_ref() != Some(&stored_of(&entry.pipe)) {
        entry.dirty_save = true;
        table.save_dirty = true;
    }
    table.last_hash.insert(pos, save_hash(&entry.pipe));
    table.reloads += 1;
    if !last {
        table.reload.insert(pos, states);
    }
}

fn edit_pipe<R>(
    host: &mut dyn ServerHost,
    server: &mut Server,
    name: &str,
    pos: Pos,
    watch: bool,
    edit: impl FnOnce(&mut PowerPipe) -> R,
) -> Option<R> {
    let table = server.level(name);
    if table.reload.contains_key(&pos) {
        let mut entry = table.pipes.remove(&pos)?;
        reload_pending(host, table, pos, &mut entry, !watch);
        table.pipes.insert(pos, entry);
    }
    let entry = table.pipes.get_mut(&pos)?;
    let base = watch.then(|| entry.pipe.clone());
    let before = save_hash(&entry.pipe);
    let out = edit(&mut entry.pipe);
    let now = save_hash(&entry.pipe);
    if now != before {
        if let Some(base) = base {
            if SAVE_ENABLED.load(Ordering::Relaxed) {
                save_sections(host, pos, &entry.pipe);
            }
            entry.dirty_save = false;
            table.last_hash.insert(pos, now);
            table.flushes += 1;
            // Record the states for rollback detection.
            let states = table.reload.entry(pos).or_insert_with(Vec::new);
            if states.is_empty() {
                states.push(base);
            }
            states.push(entry.pipe.clone());
        } else {
            entry.dirty_save = true;
            table.save_dirty = true;
        }
        table.awake.insert(pos);
    }
    Some(out)
}

fn flush(table: &mut Level, pos: Pos, entry: &mut Entry) {
    let now = save_hash(&entry.pipe);
    if table.last_hash.get(&pos) != Some(&now) {
        table.last_hash.insert(pos, now);
        table.flushes += 1;
        entry.dirty_save = true;
        table.save_dirty = true;
    }
}

fn write_at(host: &mut dyn ServerHost, table: &mut Level, pos: Pos) {
    let Some(entry) = table.pipes.get_mut(&pos) else { return };
    if !entry.dirty_save {
        return;
    }
    if SAVE_ENABLED.load(Ordering::Relaxed) {
        save_sections(host, pos, &entry.pipe);
    }
    entry.dirty_save = false;
}

fn write_all(host: &mut dyn ServerHost, table: &mut Level) {
    let owed: Vec<Pos> = table.pipes.iter().filter(|(_, entry)| entry.dirty_save).map(|(pos, _)| *pos).collect();
    for pos in owed {
        write_at(host, table, pos);
    }
}

fn fresh_pipe(host: &mut dyn ServerHost, server: &mut Server, name: &str, pos: Pos) -> Option<PowerPipe> {
    let mut entry = server.level(name).pipes.remove(&pos)?;
    reload_pending(host, server.level(name), pos, &mut entry, false);
    let copy = entry.pipe.clone();
    server.level(name).pipes.insert(pos, entry);
    Some(copy)
}

// ---------------------------------------------------------------------------------------
// Hooks and world steps
// ---------------------------------------------------------------------------------------

pub fn loaded(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(name) = level.dimension().id(&*host) else { return };
    let Some(params) = params_at(&*host, level, pos) else { return };
    let fresh = lock().fresh.remove(&(name.clone(), pos));
    if fresh {
        let _ = SECTIONS.remove(host, holder(pos));
    }
    let entry = make_pipe(host, level, pos, params);
    let mut entry = entry;
    if let Some(state) = level.block_state(&*host, pos) {
        entry.connected = mask_of_state(&*host, state);
    }
    entry.neighbours_valid = false;
    // A limiter pipe always carries `limitShift`, so a client's update tag can say zero as well as
    // any other shift (a missing key would leave the old texture in place).
    if params.limiter {
        let missing = host
            .block_entity(level, pos)
            .and_then(|entity| entity.data(&*host))
            .is_none_or(|nbt| nbt.get(&"limitShift".into()).is_none());
        if missing {
            store_limit(host, level, pos, entry.pipe.limit_shift());
        }
    }
    let mut server = lock();
    let table = server.level(&name);
    table.last_hash.insert(pos, save_hash(&entry.pipe));
    table.pipes.insert(pos, entry);
    table.awake.insert(pos);
}

pub fn set_connections(name: &str, pos: Pos, mask: u8) {
    let mut server = lock();
    let table = server.level(name);
    if let Some(entry) = table.pipes.get_mut(&pos) {
        entry.connected = mask;
        entry.neighbours_valid = false;
        table.awake.insert(pos);
    }
}

pub fn block_changed(name: &str, pos: Pos, kind: Option<&'static str>) {
    let mut server = lock();
    {
        let table = server.level(name);
        for at in std::iter::once(pos).chain((0..6u8).map(|side| items_sim::offset(pos, side))) {
            if let Some(entry) = table.pipes.get_mut(&at) {
                entry.neighbours_valid = false;
            }
            if table.pipes.contains_key(&at) {
                table.awake.insert(at);
            }
        }
    }
    match kind.and_then(sim::params_named) {
        Some(params) => {
            server.gone.remove(&(name.to_owned(), pos));
            let same = server.level(name).pipes.get(&pos).is_some_and(|entry| entry.pipe.params().name == params.name);
            if same {
                if let Some(entry) = server.level(name).pipes.get_mut(&pos) {
                    entry.neighbours_valid = false;
                }
            } else {
                server.fresh.insert((name.to_owned(), pos));
                let pipe = match params.medium {
                    sim::Medium::Mj => PowerPipe::Mj(sim::MjPipe::new(params)),
                    sim::Medium::Fe => PowerPipe::Fe(sim::FePipe::new(params)),
                };
                let table = server.level(name);
                let mut entry = Entry::new(pipe, 0);
                entry.pipe.set_loss_enabled(LOSS_ENABLED.load(Ordering::Relaxed));
                table.last_hash.insert(pos, save_hash(&entry.pipe));
                table.pipes.insert(pos, entry);
                table.awake.insert(pos);
            }
        }
        None => {
            if server.level(name).pipes.contains_key(&pos) {
                server.gone.insert((name.to_owned(), pos));
                server.removed.insert((name.to_owned(), pos));
            }
        }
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

pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    let mut server = lock();
    if let Some(table) = server.known(name) {
        table.pipes.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
        table.awake.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
        table.reload.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
        table.last_hash.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    }
}

pub fn level_unload(name: &str) {
    let mut server = lock();
    server.levels.retain(|(known, _)| known != name);
}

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
    server.feeds.clear();
    server.gone.clear();
    server.removed.clear();
    server.fresh.clear();
    server.last_entries = 0;
    server.last_bytes = 0;
    server.total_bytes = 0;
}

// ---------------------------------------------------------------------------------------
// The tick
// ---------------------------------------------------------------------------------------

fn plug_at(level: LevelRef, pos: Pos, side: usize) -> BlockSide {
    BlockSide { level, pos, side: Some(Direction::ALL[side]) }
}

fn simulate_fe_insert(host: &mut dyn ServerHost, handler: &Capability<dyn EnergyHandler>, amount: u32) -> u32 {
    let simulated: Result<u32, u32> = host.transaction(|host, tx| {
        let got = handler.insert(host, tx, amount);
        Err(got)
    });
    match simulated {
        Ok(value) | Err(value) => value.min(amount),
    }
}

fn simulate_fe_extract(host: &mut dyn ServerHost, handler: &Capability<dyn EnergyHandler>, amount: u32) -> u32 {
    let simulated: Result<u32, u32> = host.transaction(|host, tx| {
        let got = handler.extract(host, tx, amount);
        Err(got)
    });
    match simulated {
        Ok(value) | Err(value) => value.min(amount),
    }
}

fn simulate_mj_extract(host: &mut dyn ServerHost, handler: &Capability<dyn MjHandler>, amount: i64) -> i64 {
    let simulated: Result<i64, i64> = host.transaction(|host, tx| {
        let got = handler.extract(host, tx, amount);
        Err(got)
    });
    match simulated {
        Ok(value) | Err(value) => value.max(0).min(amount),
    }
}

/// One level's tick, in two phases: every pipe steps (so nothing a pipe receives this tick can be
/// sent on this tick), then every pipe distributes, updates its display, polls its neighbours and
/// propagates its requests. See `docs/wp11.md` 1.7.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let now = level.game_time(host).unwrap_or(0);
    {
        let mut server = lock();
        server.feeds.retain(|feed| feed.until > now);
        let active: Vec<(Pos, u8, i64)> = server
            .feeds
            .iter()
            .filter(|feed| feed.level == name)
            .map(|feed| (feed.pos, feed.side, feed.amount))
            .collect();
        for (pos, side, amount) in active {
            if let Some(entry) = server.level(name).pipes.get_mut(&pos) {
                let side = (side as usize).min(5);
                match &mut entry.pipe {
                    PowerPipe::Mj(pipe) => {
                        let free = (pipe.max_power - pipe.sections[side].internal_next_power).max(0);
                        let add = amount.min(free).max(0);
                        pipe.sections[side].internal_next_power += add;
                    }
                    PowerPipe::Fe(pipe) => {
                        let free = (pipe.max_power - pipe.sections[side].internal_next_power).max(0);
                        let add = amount.clamp(0, i64::from(free)) as i32;
                        pipe.sections[side].internal_next_power += add;
                    }
                }
                server.level(name).awake.insert(pos);
            }
        }
    }
    let mut entries: Vec<wire::Entry> = Vec::new();
    let mut spill: Vec<Pos> = Vec::new();
    {
        let mut server = lock();
        let removed: Vec<Pos> = {
            let mine: Vec<(String, Pos)> =
                server.removed.iter().filter(|(level, _)| level == name).cloned().collect();
            for item in &mine {
                server.removed.remove(item);
            }
            mine.into_iter().map(|(_, pos)| pos).collect()
        };
        for pos in removed {
            entries.push(wire::Entry::gone(pos));
        }
        let gone: Vec<Pos> = {
            let mine: Vec<(String, Pos)> =
                server.gone.iter().filter(|(level, _)| level == name).cloned().collect();
            for item in &mine {
                server.gone.remove(item);
            }
            mine.into_iter().map(|(_, pos)| pos).collect()
        };
        for pos in gone {
            server.level(name).awake.remove(&pos);
            if let Some(entry) = server.level(name).pipes.remove(&pos) {
                let held = match &entry.pipe {
                    PowerPipe::Mj(pipe) => pipe.sections.iter().map(|s| s.internal_power + s.internal_next_power).sum::<i64>(),
                    PowerPipe::Fe(pipe) => pipe.sections.iter().map(|s| i64::from(s.internal_power + s.internal_next_power)).sum::<i64>(),
                };
                if held > 0 {
                    spill.push(pos);
                }
            }
            server.level(name).reload.remove(&pos);
            server.level(name).last_hash.remove(&pos);
        }
        let positions: Vec<Pos> = server.level(name).awake.iter().copied().collect();
        if positions.is_empty() {
            // Still run the periodic save check below.
        }
        // Phase A: step every awake pipe (sorted by position, from the BTreeSet) and settle any
        // handler write. A rolled-back transaction is noticed here before anything reads it.
        for pos in &positions {
            let Some(mut entry) = server.level(name).pipes.remove(pos) else { continue };
            reload_pending(host, server.level(name), *pos, &mut entry, true);
            if !entry.neighbours_valid {
                refresh_neighbours(host, level, *pos, &mut entry);
            }
            entry.pipe.step(now);
            server.level(name).pipes.insert(*pos, entry);
        }
        // Phase B: distribute, display, poll, propagate, sync — one pipe at a time in order.
        for pos in &positions {
            let Some(mut entry) = server.level(name).pipes.remove(pos) else { continue };
            let idle = entry.pipe.is_idle();
            if !idle {
                let connected = entry.connected;
                let sinks = entry.sinks;
                let neighbours = entry.neighbours;
                match &mut entry.pipe {
                    PowerPipe::Mj(pipe) => {
                        let mut send = |face: usize, offered: i64| -> i64 {
                            if sinks & (1 << face) != 0 {
                                let Some(handler) = plug::mj_handler(plug_at(level, *pos, face)) else { return 0 };
                                if !handler.can_insert() {
                                    return 0;
                                }
                                return host.transaction(|host, tx| Ok::<i64, ()>(handler.insert(host, tx, offered)))
                                    .unwrap_or(0).clamp(0, offered);
                            }
                            if connected & (1 << face) == 0 || offered <= 0 {
                                return 0;
                            }
                            match neighbours[face] {
                                Neighbour::Pipe(_) => {
                                    let at = items_sim::offset(*pos, face as u8);
                                    let Some(mut target) = server.level(name).pipes.remove(&at) else { return 0 };
                                    let delivered = match &mut target.pipe {
                                        PowerPipe::Mj(other) => {
                                            let leftover = other.receive_power_internal(face ^ 1, offered);
                                            offered - leftover
                                        }
                                        PowerPipe::Fe(_) => 0,
                                    };
                                    server.level(name).pipes.insert(at, target);
                                    delivered
                                }
                                Neighbour::Mj | Neighbour::Fe => {
                                    if plug::blocking(name, *pos) >> face & 1 != 0 {
                                        return 0;
                                    }
                                    let at = items_sim::offset(*pos, face as u8);
                                    let dir = Some(crate::fluid::util::direction(face ^ 1));
                                    if neighbours[face] == Neighbour::Mj
                                        && let Some(handler) = level.capability(host, &MJ, at, dir)
                                    {
                                        if !handler.can_insert() {
                                            return 0;
                                        }
                                        return host
                                            .transaction(|host, tx| Ok::<i64, ()>(handler.insert(host, tx, offered)))
                                            .unwrap_or(0)
                                            .clamp(0, offered);
                                    }
                                    if let Some(handler) = level.capability(host, &ENERGY, at, dir) {
                                        let converter = MjToFeAutoConverter::new(handler);
                                        return host
                                            .transaction(|host, tx| Ok::<i64, ()>(converter.insert(host, tx, offered)))
                                            .unwrap_or(0)
                                            .clamp(0, offered);
                                    }
                                    0
                                }
                                _ => 0,
                            }
                        };
                        pipe.distribute_power(&mut send);
                    }
                    PowerPipe::Fe(pipe) => {
                        let mut send = |face: usize, offered: i32| -> (i32, bool) {
                            if connected & (1 << face) == 0 {
                                return (0, false);
                            }
                            match neighbours[face] {
                                Neighbour::Pipe(_) => {
                                    let at = items_sim::offset(*pos, face as u8);
                                    let Some(mut target) = server.level(name).pipes.remove(&at) else { return (0, false) };
                                    let result = match &mut target.pipe {
                                        PowerPipe::Fe(other) => {
                                            if offered <= 0 {
                                                let stored = other.energy_stored(face ^ 1);
                                                (0, !other.disabled && stored < other.max_power)
                                            } else {
                                                let leftover = other.receive_power_internal(now, face ^ 1, offered);
                                                (offered - leftover, false)
                                            }
                                        }
                                        PowerPipe::Mj(_) => (0, false),
                                    };
                                    server.level(name).pipes.insert(at, target);
                                    result
                                }
                                Neighbour::Fe | Neighbour::Mj => {
                                    let at = items_sim::offset(*pos, face as u8);
                                    let dir = Some(crate::fluid::util::direction(face ^ 1));
                                    let Some(handler) = level.capability(host, &ENERGY, at, dir) else {
                                        return (0, false);
                                    };
                                    if offered <= 0 {
                                        return (0, simulate_fe_insert(host, &handler, 1) > 0);
                                    }
                                    let got = host
                                        .transaction(|host, tx| Ok::<u32, ()>(handler.insert(host, tx, offered as u32)))
                                        .unwrap_or(0);
                                    (got.min(offered as u32) as i32, false)
                                }
                                _ => (0, false),
                            }
                        };
                        pipe.distribute_power(&mut send);
                    }
                }
                entry.pipe.update_power_display();
            }
            // Poll local consumers, even while idle.
            poll_local_consumers(host, level, name, *pos, now, &mut entry);
            let still_idle = entry.pipe.is_idle();
            if !(idle && still_idle) {
                propagate_power_requests(host, level, name, *pos, now, &mut entry, &mut server);
            }
            let filled = filled_mask(host, level, name, *pos, &entry);
            if entry.pipe.sync_network(now) || entry.filled != Some(filled) {
                entry.filled = Some(filled);
                let mut wire_entry = wire::Entry::of(*pos, &entry.pipe);
                wire_entry.filled = filled;
                entries.push(wire_entry);
            }
            flush(server.level(name), *pos, &mut entry);
            let wants = !entry.pipe.is_idle() || entry.connected != 0 || entry.sinks != 0;
            server.level(name).pipes.insert(*pos, entry);
            if wants {
                server.level(name).awake.insert(*pos);
            } else {
                server.level(name).awake.remove(pos);
            }
        }
        // Write every owed attachment on the item-pipe cadence.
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
    let _ = spill;
    let loss = LOSS_ENABLED.load(Ordering::Relaxed);
    if LAST_LOSS_SENT.swap(loss, Ordering::Relaxed) != loss && entries.is_empty() {
        // Tell the clients the setting changed: an empty (non-snapshot) message carries the flag.
        let messages = wire::Message::pack(false, loss, &[]);
        if let Some(token) = NEWS.get() {
            for player in level.online_players(host).unwrap_or_default() {
                for message in &messages {
                    let _ = token.send(host, player, message);
                }
            }
        }
    }
    if !entries.is_empty() {
        send(host, level, &entries, false);
    }
}

/// The wooden pipe's per-face `_filled` bits: a connected tile that cannot receive (`PipeBehaviourWoodPower.getTextureIndex`).
fn filled_mask(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, entry: &Entry) -> u8 {
    let params = entry.pipe.params();
    if !params.extracts {
        return 0;
    }
    let mut mask = 0u8;
    for face in 0..6usize {
        if entry.connected & (1 << face) == 0 {
            continue;
        }
        if matches!(entry.neighbours[face], Neighbour::Pipe(_) | Neighbour::None | Neighbour::Other) {
            continue;
        }
        if plug::blocking(name, pos) >> face & 1 != 0 {
            mask |= 1 << face;
            continue;
        }
        let at = items_sim::offset(pos, face as u8);
        let dir = Some(crate::fluid::util::direction(face ^ 1));
        let receives = match params.medium {
            sim::Medium::Mj => {
                if let Some(handler) = level.capability(host, &MJ, at, dir) {
                    handler.can_insert()
                } else if let Some(handler) = level.capability(host, &ENERGY, at, dir) {
                    simulate_fe_insert(host, &handler, 1) > 0
                } else {
                    false
                }
            }
            sim::Medium::Fe => match level.capability(host, &ENERGY, at, dir) {
                Some(handler) => simulate_fe_insert(host, &handler, 1) > 0,
                None => false,
            },
        };
        if !receives {
            mask |= 1 << face;
        }
    }
    mask
}

fn poll_local_consumers(
    host: &mut dyn ServerHost,
    level: LevelRef,
    name: &str,
    pos: Pos,
    now: i64,
    entry: &mut Entry,
) {
    let connected = entry.connected;
    let neighbours = entry.neighbours;
    for face in 0..6usize {
        if entry.sinks & (1 << face) != 0 {
            if let PowerPipe::Mj(pipe) = &mut entry.pipe
                && let Some(handler) = plug::mj_handler(plug_at(level, pos, face))
                && handler.can_insert()
            {
                pipe.request_power(now, face, handler.requested(host));
            }
            continue;
        }
        if connected & (1 << face) == 0 {
            continue;
        }
        let neighbour = neighbours[face];
        if matches!(neighbour, Neighbour::Pipe(_)) {
            continue;
        }
        let at = items_sim::offset(pos, face as u8);
        let dir = Some(crate::fluid::util::direction(face ^ 1));
        match &mut entry.pipe {
            PowerPipe::Mj(pipe) => {
                let requested = if plug::blocking(name, pos) >> face & 1 != 0 {
                    0
                } else if neighbour == Neighbour::Mj {
                    match level.capability(host, &MJ, at, dir) {
                        Some(handler) if handler.can_insert() => {
                            handler.requested(host)
                        }
                        _ => 0,
                    }
                } else if neighbour == Neighbour::Fe {
                    match level.capability(host, &ENERGY, at, dir) {
                        Some(handler) => {
                            let simulated = simulate_fe_insert(host, &handler, u32::try_from(pipe.max_power).unwrap_or(u32::MAX));
                            let fe = if simulated > 0 {
                                i64::from(simulated)
                            } else {
                                i64::from(handler.capacity(host).saturating_sub(handler.amount(host)))
                            };
                            fe.saturating_mul(MICRO_PER_FE)
                        }
                        None => 0,
                    }
                } else {
                    0
                };
                if requested > 0 {
                    pipe.request_power(now, face, requested);
                }
            }
            PowerPipe::Fe(pipe) => {
                if neighbour != Neighbour::Fe && neighbour != Neighbour::Mj {
                    continue;
                }
                let Some(handler) = level.capability(host, &ENERGY, at, dir) else { continue };
                let simulated = simulate_fe_insert(host, &handler, u32::try_from(pipe.max_power).unwrap_or(u32::MAX));
                let requested = i32::try_from(simulated).unwrap_or(i32::MAX).min(pipe.max_power);
                if requested > 0 {
                    pipe.request_power(now, face, requested);
                }
            }
        }
    }
}

fn propagate_power_requests(
    host: &mut dyn ServerHost,
    level: LevelRef,
    name: &str,
    pos: Pos,
    now: i64,
    entry: &mut Entry,
    server: &mut Server,
) {
    let connected = entry.connected;
    let neighbours = entry.neighbours;
    match &mut entry.pipe {
        PowerPipe::Mj(pipe) => {
            let queries = pipe.transfer_queries(connected);
            for face in 0..6usize {
                let query = queries[face];
                if query <= 0 || connected & (1 << face) == 0 {
                    continue;
                }
                match neighbours[face] {
                    Neighbour::Pipe(_) => {
                        let at = items_sim::offset(pos, face as u8);
                        let Some(mut target) = server.level(name).pipes.remove(&at) else { continue };
                        if let PowerPipe::Mj(other) = &mut target.pipe {
                            other.request_power(now, face ^ 1, query);
                        }
                        server.level(name).pipes.insert(at, target);
                    }
                    Neighbour::Mj if pipe.is_receiver && !pipe.disabled => {
                        let Some(handler) = level.capability(host, &MJ, at_of(pos, face), Some(crate::fluid::util::direction(face ^ 1))) else { continue };
                        let requested = pipe.extract_request(now, face, query);
                        if requested <= 0 {
                            continue;
                        }
                        let simulated = simulate_mj_extract(host, &handler, requested);
                        if simulated <= 0 {
                            continue;
                        }
                        let extracted = host
                            .transaction(|host, tx| Ok::<i64, ()>(handler.extract(host, tx, simulated)))
                            .unwrap_or(0)
                            .clamp(0, simulated);
                        if extracted > 0 {
                            pipe.receive_extracted(now, face, extracted);
                        }
                    }
                    Neighbour::Fe if pipe.is_receiver && !pipe.disabled => {
                        let Some(handler) = level.capability(host, &ENERGY, at_of(pos, face), Some(crate::fluid::util::direction(face ^ 1))) else { continue };
                        let micro = pipe.extract_request(now, face, query);
                        let fe = (micro / crate::mj::MICRO_PER_FE).clamp(0, i64::from(i32::MAX)) as i32;
                        if fe <= 0 {
                            continue;
                        }
                        let simulated = simulate_fe_extract(host, &handler, fe as u32) as i32;
                        if simulated <= 0 {
                            continue;
                        }
                        let extracted = host
                            .transaction(|host, tx| Ok::<u32, ()>(handler.extract(host, tx, simulated as u32)))
                            .unwrap_or(0) as i32;
                        if extracted > 0 {
                            let micro = i64::from(extracted).saturating_mul(crate::mj::MICRO_PER_FE);
                            pipe.receive_extracted(now, face, micro);
                        }
                    }
                    _ => {}
                }
            }
        }
        PowerPipe::Fe(pipe) => {
            let queries = pipe.transfer_queries(connected);
            for face in 0..6usize {
                let query = queries[face];
                if query <= 0 || connected & (1 << face) == 0 {
                    continue;
                }
                match neighbours[face] {
                    Neighbour::Pipe(_) => {
                        let at = items_sim::offset(pos, face as u8);
                        let Some(mut target) = server.level(name).pipes.remove(&at) else { continue };
                        if let PowerPipe::Fe(other) = &mut target.pipe {
                            other.request_power(now, face ^ 1, query);
                        }
                        server.level(name).pipes.insert(at, target);
                    }
                    Neighbour::Fe if pipe.is_receiver && !pipe.disabled => {
                        let Some(handler) = level.capability(host, &ENERGY, at_of(pos, face), Some(crate::fluid::util::direction(face ^ 1))) else { continue };
                        let requested = pipe.extract_request(now, face, query);
                        if requested <= 0 {
                            continue;
                        }
                        let simulated = simulate_fe_extract(host, &handler, requested as u32) as i32;
                        if simulated <= 0 {
                            continue;
                        }
                        let extracted = host
                            .transaction(|host, tx| Ok::<u32, ()>(handler.extract(host, tx, simulated as u32)))
                            .unwrap_or(0) as i32;
                        if extracted > 0 {
                            pipe.receive_extracted(now, face, extracted);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn at_of(pos: Pos, face: usize) -> Pos {
    items_sim::offset(pos, face as u8)
}

fn send(host: &mut dyn ServerHost, level: LevelRef, entries: &[wire::Entry], snapshot: bool) {
    let Some(token) = NEWS.get() else { return };
    let messages = wire::Message::pack(snapshot, LOSS_ENABLED.load(Ordering::Relaxed), entries);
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

/// A player is sent `chunk`: the power pipes in it, in full (`NET_ID_FULL_STATE`).
pub fn chunk_sent(host: &mut dyn ServerHost, level: LevelRef, name: &str, chunk: [i32; 2], player: PlayerRef) {
    let entries: Vec<wire::Entry> = {
        let mut server = lock();
        let Some(table) = server.known(name) else { return };
        table
            .pipes
            .iter()
            .filter(|(pos, _)| pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1])
            .map(|(pos, entry)| {
                let mut state = wire::Entry::of(*pos, &entry.pipe);
                state.filled = entry.filled.unwrap_or_else(|| filled_mask(host, level, name, *pos, entry));
                state
            })
            .collect()
    };
    if entries.is_empty() {
        return;
    }
    let Some(token) = NEWS.get() else { return };
    for message in wire::Message::pack(true, LOSS_ENABLED.load(Ordering::Relaxed), &entries) {
        let _ = token.send(host, player, &message);
    }
}

// ---------------------------------------------------------------------------------------
// Capabilities on the pipe's faces
// ---------------------------------------------------------------------------------------

struct MjFace {
    at: BlockSide,
    extracts: bool,
}

impl MjHandler for MjFace {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        let side = self.at.side.map_or(0, |side| side as usize);
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let mut server = lock();
        fresh_pipe(host, &mut server, &name, self.at.pos)
            .and_then(|pipe| match pipe {
                PowerPipe::Mj(pipe) => Some(
                    (pipe.sections[side].internal_power + pipe.sections[side].internal_next_power)
                        .clamp(0, pipe.max_power),
                ),
                PowerPipe::Fe(_) => None,
            })
            .unwrap_or(0)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let mut server = lock();
        fresh_pipe(host, &mut server, &name, self.at.pos)
            .map_or(0, |pipe| match pipe {
                PowerPipe::Mj(pipe) => pipe.max_power,
                PowerPipe::Fe(_) => 0,
            })
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, micro: i64) -> i64 {
        if micro <= 0 || self.at.side.is_none() {
            return 0;
        }
        let side = self.at.side.map_or(0, |side| side as usize);
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        if ensure(host, self.at.level, &name, self.at.pos).is_none() {
            return 0;
        }
        let now = self.at.level.game_time(host).unwrap_or(0);
        let mut server = lock();
        edit_pipe(host, &mut server, &name, self.at.pos, true, |pipe| match pipe {
            PowerPipe::Mj(pipe) => pipe.external_receive(now, side, micro, false),
            PowerPipe::Fe(_) => 0,
        })
        .unwrap_or(0)
        .clamp(0, micro)
    }

    fn requested(&self, host: &mut dyn ServerHost) -> i64 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let now = self.at.level.game_time(host).unwrap_or(0);
        let mut server = lock();
        fresh_pipe(host, &mut server, &name, self.at.pos)
            .and_then(|pipe| match pipe {
                PowerPipe::Mj(pipe) => Some(pipe.get_power_requested(None, now)),
                PowerPipe::Fe(_) => None,
            })
            .unwrap_or(0)
    }

    fn can_insert(&self) -> bool {
        self.extracts
    }

    fn pulsed(&self) -> bool {
        self.extracts
    }
}

struct FeFace {
    at: BlockSide,
}

impl EnergyHandler for FeFace {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        let side = self.at.side.map_or(0, |side| side as usize);
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let mut server = lock();
        fresh_pipe(host, &mut server, &name, self.at.pos)
            .and_then(|pipe| match pipe {
                PowerPipe::Fe(pipe) => Some(pipe.energy_stored(side).max(0) as u32),
                PowerPipe::Mj(_) => None,
            })
            .unwrap_or(0)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        let now = self.at.level.game_time(host).unwrap_or(0);
        let mut server = lock();
        fresh_pipe(host, &mut server, &name, self.at.pos)
            .map_or(0, |pipe| match pipe {
                PowerPipe::Fe(pipe) => {
                    // Horizon's engines ask `capacity > amount` where BCCE asks
                    // `receiveEnergy(m, SIMULATE)`: with no demand the pipe says it has no room.
                    if pipe.get_power_requested(None, now) > 0 { pipe.capacity().max(0) as u32 } else { pipe.energy_stored(self.at.side.map_or(0, |s| s as usize)).max(0) as u32 }
                }
                PowerPipe::Mj(_) => 0,
            })
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        if amount == 0 || self.at.side.is_none() {
            return 0;
        }
        let side = self.at.side.map_or(0, |side| side as usize);
        let Some(name) = self.at.level.dimension().id(&*host) else { return 0 };
        if ensure(host, self.at.level, &name, self.at.pos).is_none() {
            return 0;
        }
        let now = self.at.level.game_time(host).unwrap_or(0);
        let mut server = lock();
        let got = edit_pipe(host, &mut server, &name, self.at.pos, true, |pipe| match pipe {
            PowerPipe::Fe(pipe) => pipe.receive_energy(now, side, amount.min(i32::MAX as u32) as i32, false),
            PowerPipe::Mj(_) => 0,
        })
        .unwrap_or(0);
        got.clamp(0, amount.min(i32::MAX as u32) as i32) as u32
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: u32) -> u32 {
        0
    }
}

pub fn register_capability(r: &mut dyn Registrar) {
    let pipe = crate::transport::block_key();
    r.block_capability(&MJ, &pipe, |host, at, state, _| {
        let params = sim::params_named(kind_of_state(host, state))?;
        if params.medium != sim::Medium::Mj {
            return None;
        }
        Some(Box::new(MjFace { at, extracts: params.extracts }) as Box<dyn MjHandler>)
    });
    r.block_capability(&ENERGY, &pipe, |host, at, state, _| {
        let params = sim::params_named(kind_of_state(host, state))?;
        if params.medium != sim::Medium::Fe || !params.extracts {
            return None;
        }
        Some(Box::new(FeFace { at }) as Box<dyn EnergyHandler>)
    });
}

fn receive(message: wire::Message, context: &mut dyn IPayloadContext) -> Result<(), String> {
    let host = context.client_host().map_err(|error| format!("{error:?}"))?;
    client::received(&*host, &message);
    Ok(())
}

pub fn register_payload(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut registrar = handlers.registrar("1");
    let _ = NEWS.set(registrar.play_to_client_typed(PayloadId(wire::ID.to_owned()), receive));
}

// ---------------------------------------------------------------------------------------
// Wrench, limits, config
// ---------------------------------------------------------------------------------------

/// A wrench right-click on a limiter pipe: the next of the seven shifts, written to the block
/// entity, synced and announced on the action bar (`PipeBehaviourLimiter.onPipeActivate`).
pub fn wrench(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, _side: Option<usize>, player: Option<PlayerRef>) -> bool {
    let Some(state) = level.block_state(&*host, pos) else { return false };
    let Some(params) = sim::params_named(kind_of_state(&*host, state)) else { return false };
    if !params.limiter {
        return false;
    }
    let Some(name) = level.dimension().id(&*host) else { return false };
    if ensure(host, level, &name, pos).is_none() {
        return false;
    }
    let shift = {
        let mut server = lock();
        let Some(entry) = server.level(&name).pipes.get(&pos) else { return false };
        sim::next_shift(entry.pipe.limit_shift())
    };
    let mut server = lock();
    let _ = edit_pipe(host, &mut server, &name, pos, false, |pipe| pipe.set_limit_shift(shift));
    drop(server);
    store_limit(host, level, pos, shift);
    let value = match params.medium {
        sim::Medium::Mj => (params.base_rate >> shift.min(sim::MAX_SHIFT)) / sim::MICRO,
        sim::Medium::Fe => params.base_rate >> shift.min(sim::MAX_SHIFT),
    };
    let key = match params.medium {
        sim::Medium::Mj => "chat.pipe.power.iron.mode",
        sim::Medium::Fe => "chat.pipe.fe.iron.mode",
    };
    let value = if shift == sim::MAX_SHIFT { 0 } else { value };
    if let Some(player) = player {
        let _ = player.action_bar(host, Text::translate(key, vec![Text::literal(value.to_string())]));
    }
    true
}

/// The client's claim for a wrench click on a limiter pipe: the server answers it, so the item's
/// own use must not run after it (`RightClickBlockEvent`, `use_block`/`use_item` off).
pub fn claim_wrench(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> bool {
    let HostSide::Client(host) = host else { return false };
    let click = *event.click;
    let Some(stack) = click.stack else { return false };
    if !crate::core::wrench::is_wrench(&*host, stack) {
        return false;
    }
    let Some(level) = host.level(click.dimension.key().id()) else { return false };
    let Some(state) = level.block_state(&*host, click.pos) else { return false };
    let Some(params) = sim::params_named(kind_of_state(&*host, state)) else { return false };
    if !params.limiter {
        return false;
    }
    *event.use_block = TriState::False;
    *event.use_item = TriState::False;
    *event.cancellation_result = InteractionResult::Success;
    true
}

/// `ActionPowerLimit`'s entry for the gate package (WP 12): set a limiter pipe's shift.
pub fn apply_action_limit(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, shift: u8) -> bool {
    let Some(state) = level.block_state(&*host, pos) else { return false };
    let Some(params) = sim::params_named(kind_of_state(&*host, state)) else { return false };
    if !params.limiter {
        return false;
    }
    let Some(name) = level.dimension().id(&*host) else { return false };
    if ensure(host, level, &name, pos).is_none() {
        return false;
    }
    let shift = shift.min(sim::MAX_SHIFT);
    let done = {
        let mut server = lock();
        edit_pipe(host, &mut server, &name, pos, false, |pipe| pipe.set_limit_shift(shift)).is_some()
    };
    if done {
        store_limit(host, level, pos, shift);
    }
    done
}

/// `pipes.energyLossEnabled`: reconfigures every loaded pipe and stores the setting for new ones.
pub fn set_loss(host: &mut dyn ServerHost, enabled: bool) {
    LOSS_ENABLED.store(enabled, Ordering::Relaxed);
    let mut server = lock();
    for (_, table) in &mut server.levels {
        for (pos, entry) in &mut table.pipes {
            entry.pipe.set_loss_enabled(enabled);
            entry.dirty_save = true;
            table.awake.insert(*pos);
        }
        table.save_dirty = true;
    }
    let _ = host;
}

/// `PipeTooltipKeys.canonical`: kinds that share another kind's description line.
pub fn canonical_tip(kind: &str) -> String {
    let canonical = match kind {
        "clay_item" => "clay_fluid",
        "diamond_wood_fluid" | "wood_fluid" => "wood_item",
        "quartz_fe" | "stone_fe" => "cobblestone_fe",
        "quartz_fluid" | "stone_fluid" => "cobblestone_fluid",
        "quartz_item" | "stone_item" => "cobblestone_item",
        "quartz_power" | "stone_power" => "cobblestone_power",
        "sandstone_fe" | "sandstone_fluid" | "sandstone_power" => "sandstone_item",
        "wood_fe" => "diamond_wood_fe",
        "wood_power" => "diamond_wood_power",
        other => other,
    };
    format!("tip.pipe.buildcrafttransport.{canonical}")
}

/// The loss in parts per ten thousand, for the tooltip (`20000 ppm -> "2"`).
pub fn loss_text(kind: &str) -> Option<String> {
    sim::params_named(kind).map(|params| sim::format_loss_ppm(params.resistance_ppm))
}

// ---------------------------------------------------------------------------------------
// Diagnostics and test hooks (`bc ppipe`)
// ---------------------------------------------------------------------------------------

pub fn region(name: &str, start: Pos, end: Pos) -> String {
    let mut server = lock();
    let mut count = 0;
    let mut micro = 0i64;
    let mut fe = 0i64;
    if let Some(table) = server.known(name) {
        for (pos, entry) in &table.pipes {
            if (0..3).any(|axis| !(start[axis]..=end[axis]).contains(&pos[axis])) {
                continue;
            }
            count += 1;
            match &entry.pipe {
                PowerPipe::Mj(pipe) => micro += pipe.sections.iter().map(|section| {
                    section.internal_power + section.internal_next_power
                }).sum::<i64>(),
                PowerPipe::Fe(pipe) => fe += pipe.sections.iter().map(|section| {
                    i64::from(section.internal_power) + i64::from(section.internal_next_power)
                }).sum::<i64>(),
            }
        }
    }
    format!("count={count} micro={micro} fe={fe}")
}

pub fn probe(name: &str, pos: Pos) -> Option<String> {
    let mut server = lock();
    let entry = server.known(name)?.pipes.get(&pos)?;
    let mut sections = String::new();
    for (index, side) in items_sim::SIDES.iter().enumerate() {
        let (power, next, display, flow) = match &entry.pipe {
            PowerPipe::Mj(pipe) => {
                let s = &pipe.sections[index];
                (s.internal_power, s.internal_next_power, s.display_power, s.display_flow)
            }
            PowerPipe::Fe(pipe) => {
                let s = &pipe.sections[index];
                (i64::from(s.internal_power), i64::from(s.internal_next_power), s.display_power, s.display_flow)
            }
        };
        sections.push_str(&format!("{side}={power}/{next} d={display} f={flow} "));
    }
    let rem = match &entry.pipe {
        PowerPipe::Mj(_) => 0,
        PowerPipe::Fe(pipe) => pipe.loss_remainder,
    };
    Some(format!(
        "kind={} max={} shift={} disabled={} conn={:#08b} idle={} rem={} {sections}",
        entry.pipe.params().name,
        entry.pipe.max_power(),
        entry.pipe.limit_shift(),
        entry.pipe.disabled(),
        entry.connected,
        entry.pipe.is_idle(),
        rem
    ))
}

pub fn seed(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: u8, amount: i64) -> Result<i64, String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    if ensure(host, level, &name, pos).is_none() {
        return Err("no power pipe there".to_owned());
    }
    let mut server = lock();
    let got = edit_pipe(host, &mut server, &name, pos, true, |pipe| {
        let side = (side as usize).min(5);
        let max = pipe.max_power();
        let amount = amount.min(max);
        match pipe {
            PowerPipe::Mj(pipe) => {
                pipe.sections[side].internal_next_power = amount.max(0);
                amount.max(0)
            }
            PowerPipe::Fe(pipe) => {
                pipe.sections[side].internal_next_power = amount.clamp(0, i32::MAX as i64) as i32;
                amount.clamp(0, i32::MAX as i64)
            }
        }
    });
    got.ok_or_else(|| "no power pipe there".to_owned())
}

/// `bc ppipe feed`: setup only — push `amount` into the pipe's `side` every tick for `ticks`
/// ticks, as a source that never runs dry would.
pub fn feed(now: i64, name: &str, pos: Pos, side: u8, amount: i64, ticks: i64) -> Result<(), String> {
    let mut server = lock();
    server.feeds.retain(|feed| feed.level != name || feed.pos != pos);
    server.feeds.push(Feed { level: name.to_owned(), pos, side, amount, until: now + ticks + 1 });
    Ok(())
}

pub fn load_region(now: i64, name: &str, start: Pos, end: Pos, side: u8, percent: i64, ticks: i64) -> usize {
    let mut server = lock();
    let Some(table) = server.known(name) else { return 0 };
    let inside = |pos: Pos| (0..3).all(|axis| (start[axis]..=end[axis]).contains(&pos[axis]));
    let feeds: Vec<_> = table.pipes.iter()
        .filter(|(pos, _)| inside(**pos))
        .map(|(&pos, entry)| Feed {
            level: name.to_owned(), pos, side,
            amount: entry.pipe.max_power() * percent.clamp(0, 100) / 100,
            until: now + ticks + 1,
        }).collect();
    let count = feeds.len();
    server.feeds.retain(|feed| feed.level != name || !inside(feed.pos));
    server.feeds.extend(feeds);
    count
}

pub fn force_shift(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, shift: u8) -> Result<(), String> {
    if apply_action_limit(host, level, pos, shift) {
        Ok(())
    } else {
        Err("no limiter pipe there".to_owned())
    }
}

pub fn abort_insert(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: u8, amount: i64) -> Result<(String, String, i64), String> {
    let name = level.dimension().id(&*host).ok_or("no level")?;
    if ensure(host, level, &name, pos).is_none() {
        return Err("no power pipe there".to_owned());
    }
    let before = probe(&name, pos).ok_or("no power pipe there")?;
    let params = params_at(&*host, level, pos).ok_or("no power pipe there")?;
    let mut got = 0i64;
    match params.medium {
        sim::Medium::Mj => {
            if let Some(handler) = level.capability(&mut *host, &MJ, pos, Some(crate::fluid::util::direction(side as usize))) {
                let _: Result<(), ()> = host.transaction(|host, tx| {
                    got = handler.insert(host, tx, amount);
                    Err(())
                });
            }
        }
        sim::Medium::Fe => {
            if let Some(handler) = level.capability(&mut *host, &ENERGY, pos, Some(crate::fluid::util::direction(side as usize))) {
                let _: Result<(), ()> = host.transaction(|host, tx| {
                    got = i64::from(handler.insert(host, tx, amount.clamp(0, i32::MAX as i64) as u32));
                    Err(())
                });
            }
        }
    }
    let after = probe(&name, pos).unwrap_or_default();
    Ok((before, after, got))
}

pub fn stats() -> String {
    let server = lock();
    let mut pipes = 0;
    let mut awake = 0;
    let mut reloads = 0u64;
    let mut flushes = 0u64;
    for (_, table) in &server.levels {
        pipes += table.pipes.len();
        awake += table.awake.len();
        reloads += table.reloads;
        flushes += table.flushes;
    }
    format!(
        "pipes={pipes} awake={awake} entries={} bytes={} total={} reloads={reloads} flushes={flushes}",
        server.last_entries, server.last_bytes, server.total_bytes
    )
}

pub fn snapshot_of(name: &str, pos: Pos) -> Option<wire::Entry> {
    let mut server = lock();
    server.known(name)?.pipes.get(&pos).map(|entry| wire::Entry::of(pos, &entry.pipe))
}

/// The block entity's update tag keys a client needs for a power pipe: its limit shift.
pub fn update_tag(nbt: &Compound) -> Option<Compound> {
    let shift = match nbt.get(&"limitShift".into()) {
        Some(Tag::Int(value)) => (*value).clamp(0, i64::from(sim::MAX_SHIFT) as i32) as u8,
        Some(Tag::Byte(value)) => (*value).clamp(0, sim::MAX_SHIFT as i8) as u8,
        _ => return None,
    };
    let mut tag = Compound::new();
    crate::util::put(&mut tag, "ls", Tag::Byte(shift as i8));
    Some(tag)
}

pub fn data_received(pos: Pos, tag: &Compound) {
    if let Some(Tag::Compound(inner)) = tag.get(&"p".into())
        && let Some(Tag::Byte(shift)) = inner.get(&"ls".into())
    {
        client::received_limit(pos, (*shift).max(0) as u8);
    }
}
