//! Work package 19's chunk loading service (BCCE's `ChunkLoaderManager`,
//! `IChunkLoadingTile` and `lib.platform.chunk.BCChunkTickets`).
//!
//! Horizon's chunk tickets are unusable in WASM (spike-04: touching a `TicketController` stops
//! the whole dependency group), so machines ask this service instead. It calls
//! `ChunkRef::set_forced`, which is vanilla's `/forceload` state, and keeps the ownership that
//! `set_forced` lacks in [`core::Registry`].
//!
//! **Machine contract.** A block entity calls [`request`] whenever the chunks it needs change
//! (at least in `block_entity_on_load` and after resizing), and [`release`] from its removal
//! path. This package's debug block `buildcraftcore:chunk_probe` is one such machine; the
//! quarry and pump are packages 22 and 15.
//!
//! **Lifecycle.** `level_load` loads the saved registry, clears the live owners and schedules
//! reconciliation 40 ticks later: a record no machine reclaimed by then is an orphan and is
//! released (unless the chunk was already `/forceload`ed before this mod claimed it). Releases
//! run from the level tick, at most [`RELEASES_A_TICK`] at a time.

pub mod core;

use mod_api::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex, OnceLock};

use core::{Chunk, Owner, Pos, Registry};

/// 每刻只处理有限个申请。未加载的区块先异步预取，不能在持有 WASM 组锁时等待生成。
pub const RELEASES_A_TICK: usize = 2;
pub const FORCES_A_TICK: usize = 2;
/// The load-time reconciliation waits for chunks and block entities to come back.
pub const RECONCILE_AFTER_TICKS: i64 = 40;

const PROBE_BLOCK: &str = "buildcraftcore:chunk_probe";
static PROBE_KEY: OnceLock<BlockKey> = OnceLock::new();

static SERVICE: LazyLock<Mutex<BTreeMap<String, Level>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
static RELEASE_QUEUE: LazyLock<Mutex<Vec<(String, Owner)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

pub static REGISTRY: AttachmentType<Vec<u8>> = AttachmentType {
    namespace: "buildcraftcore",
    name: "chunk_loader",
    default: Vec::new,
    codec: Some(AttachmentCodec {
        encode: |bytes| {
            if bytes.len() > 1024 * 1024 {
                return Err(AttachmentError::Encode);
            }
            Ok([("v1".into(), Tag::ByteArray(bytes.clone().into()))].into())
        },
        decode: |data| match data.get(&"v1".into()) {
            Some(Tag::ByteArray(bytes)) if bytes.len() <= 1024 * 1024 => Ok(bytes.to_vec()),
            _ => Err(AttachmentError::Decode),
        },
    }),
    copy_on_death: false,
    sync: false,
};

#[derive(Default)]
struct Level {
    registry: Registry,
    force: VecDeque<Chunk>,
    preload: Vec<ChunkArea>,
    reconcile_at: Option<i64>,
}

pub fn probe_block() -> BlockKey {
    *PROBE_KEY.get().expect("the chunk probe is registered before any hook asks")
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let key = r.block_key(PROBE_BLOCK);
    let _ = PROBE_KEY.set(key);
    let kind = r.block_entity_type("chunk_probe").blocks(&[PROBE_BLOCK]).build();
    r.block_entity_part(&kind, Probe).map_err(|error| format!("{error:?}"))?;
    Ok(())
}

/// `level_load`: read the saved ownership and arrange the reconciliation.
pub fn loaded(host: &mut dyn ServerHost, dimension: &str) {
    let bytes = REGISTRY.get(host.attachments(), Holder::Level).unwrap_or_default();
    let registry = Registry::decode(&bytes);
    let now = host
        .level(dimension)
        .and_then(|level| level.game_time(host))
        .unwrap_or(0);
    if let Ok(mut levels) = SERVICE.lock() {
        levels.insert(
            dimension.to_owned(),
            Level {
                registry,
                force: VecDeque::new(),
                preload: Vec::new(),
                reconcile_at: Some(if crate::config::allow_ticket(true) { now + RECONCILE_AFTER_TICKS } else { now }),
            },
        );
    }
}

pub fn unloaded(host: &mut dyn ServerHost, dimension: &str) {
    let removed = SERVICE.lock().ok().and_then(|mut levels| levels.remove(dimension));
    if removed.is_some_and(|entry| !entry.preload.is_empty()) {
        publish_preload(host);
    }
}

pub fn reset() {
    if let Ok(mut levels) = SERVICE.lock() {
        levels.clear();
    }
    if let Ok(mut queue) = RELEASE_QUEUE.lock() {
        queue.clear();
    }
}

/// A machine's current demand. Idempotent: the same call every tick costs a map lookup and no
/// host writes once the chunks are forced.
pub fn request(host: &mut dyn ServerHost, level: LevelRef, dimension: &str, owner: Pos, wanted: Vec<Chunk>) {
    if !crate::config::allow_ticket(true) { return; }
    let wanted: BTreeSet<Chunk> = wanted.into_iter().collect();
    let owner = core::owner_of(owner);
    {
        // The same demand as last time, already forced: nothing to write. This is the call a
        // machine makes every tick, so it must not read the attachment or `forced_chunks`.
        let Ok(levels) = SERVICE.lock() else { return };
        if let Some(entry) = levels.get(dimension)
            && entry.registry.wants(owner) == Some(&wanted)
            && entry.force.is_empty()
        {
            return;
        }
    }
    let forced = forced_now(host, level);
    let now = level.game_time(host);
    let saved = REGISTRY.get(host.attachments(), Holder::Level).unwrap_or_default();
    let snapshot = {
        let Ok(mut levels) = SERVICE.lock() else { return };
        let entry = levels.entry(dimension.to_owned()).or_insert_with(|| Level {
            registry: Registry::decode(&saved),
            force: VecDeque::new(),
            preload: Vec::new(),
            reconcile_at: now.map(|now| now + RECONCILE_AFTER_TICKS),
        });
        let (force, changed) = entry.registry.claim(owner, &wanted, &forced);
        if !changed {
            return;
        }
        for chunk in force {
            if !entry.force.contains(&chunk) {
                entry.force.push_back(chunk);
            }
        }
        entry.registry.encode()
    };
    store(host, &snapshot);
}

/// A release from a read-only hook (`block_changed`): the next level tick takes the owner away.
pub fn queue_release(dimension: &str, owner: Pos) {
    if let Ok(mut queue) = RELEASE_QUEUE.lock()
        && queue.len() < 4096
        && !queue.contains(&(dimension.to_owned(), core::owner_of(owner)))
    {
        queue.push((dimension.to_owned(), core::owner_of(owner)));
    }
}

pub fn release(host: &mut dyn ServerHost, dimension: &str, owner: Pos) {
    let owner = core::owner_of(owner);
    let snapshot = {
        let Ok(mut levels) = SERVICE.lock() else { return };
        let Some(entry) = levels.get_mut(dimension) else { return };
        entry.registry.release(owner);
        entry.registry.encode()
    };
    store(host, &snapshot);
}

/// `block_changed`: a probe (or machine) has gone. The release itself waits for the level tick.
pub fn block_changed(dimension: &str, pos: Pos, old: BlockState, new: BlockState) {
    if old.block() == probe_block() && new.block() != probe_block() {
        queue_release(dimension, pos);
    }
}

/// One level tick: process queued releases, run the load reconciliation and drain the queues.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    let releases: Vec<Owner> = {
        let Ok(mut queue) = RELEASE_QUEUE.lock() else { return };
        let mut mine = Vec::new();
        let mut rest = Vec::new();
        for (dim, owner) in queue.drain(..) {
            if dim == dimension {
                mine.push(owner);
            } else {
                rest.push((dim, owner));
            }
        }
        *queue = rest;
        mine
    };
    // Nothing queued, no reconciliation due, no pending force: the tick costs two lock probes.
    let due = {
        let Ok(levels) = SERVICE.lock() else { return };
        match levels.get(dimension) {
            Some(entry) => {
                !releases.is_empty()
                    || !entry.force.is_empty()
                    || entry.reconcile_at.is_some()
                    || entry.registry.has_releases()
            }
            None => !releases.is_empty(),
        }
    };
    if !due {
        return;
    }
    let now = level.game_time(host).unwrap_or(0);
    let forced = forced_now(host, level);
    let (force, unforce, changed) = {
        let Ok(mut levels) = SERVICE.lock() else { return };
        let Some(entry) = levels.get_mut(dimension) else { return };
        for owner in releases {
            entry.registry.release(owner);
        }
        let mut changed = false;
        if entry.reconcile_at.is_some_and(|at| now >= at) {
            entry.reconcile_at = None;
            entry.registry.reconcile();
            changed = true;
        }
        let mut force = Vec::new();
        for _ in 0..FORCES_A_TICK {
            let Some(chunk) = entry.force.pop_front() else { break };
            if !entry.registry.needs_force(chunk) {
                continue;
            }
            if !forced.contains(&chunk) {
                force.push(chunk);
            } else {
                entry.registry.forced(chunk, true);
            }
        }
        let unforce = entry.registry.take_releases(RELEASES_A_TICK);
        (force, unforce, changed)
    };
    let (ready, waiting): (Vec<_>, Vec<_>) = force.into_iter()
        .partition(|&chunk| ChunkRef::new(level, chunk).loaded(host));
    update_preload(host, level, dimension, &waiting);
    if !ready.is_empty() || !unforce.is_empty() || changed {
        let mut forced_ok = Vec::new();
        for chunk in ready {
            let ok = ChunkRef::new(level, chunk).set_forced(host, true);
            if ok {
                forced_ok.push(chunk);
            } else if let Ok(mut levels) = SERVICE.lock()
                && let Some(entry) = levels.get_mut(dimension)
            {
                entry.force.push_front(chunk);
            }
        }
        let mut released = Vec::new();
        for chunk in unforce {
            // 预取时拆机可能还没建立强制。宿主对重复解除返回 false，已清空也算完成。
            let target = ChunkRef::new(level, chunk);
            let ok = target.set_forced(host, false) || target.forced(host) == Some(false);
            released.push((chunk, ok));
        }
        // The snapshot is written after the host has taken the change: encoding it before the
        // release leaves a dead record that the next join would reconcile as an orphan.
        let snapshot = {
            let Ok(mut levels) = SERVICE.lock() else { return };
            let Some(entry) = levels.get_mut(dimension) else { return };
            for chunk in forced_ok {
                entry.registry.forced(chunk, true);
            }
            for (chunk, ok) in released {
                entry.registry.released(chunk, ok);
            }
            entry.registry.encode()
        };
        store(host, &snapshot);
    }
}

// set_forced(true) 在宿主里同步等到 FULL。新区块的油田结构回调需要同一把
// WASM 组锁，因此先用 Loaded 区域启动生成，返回宿主后等下一刻再查。
// set_chunk_areas 会替换该玩家在本模组的全部区域，各维度必须合并提交。
fn update_preload(host: &mut dyn ServerHost, level: LevelRef, dimension: &str, waiting: &[Chunk]) {
    {
        let Ok(mut levels) = SERVICE.lock() else { return };
        let Some(entry) = levels.get_mut(dimension) else { return };
        if waiting.is_empty() && entry.preload.is_empty() {
            return;
        }
        // 仅本轮取出的申请能重新入队。没有在线玩家或宿主拒绝预取时也不丢申请。
        entry.force.extend(waiting);
        entry.preload = waiting.iter().map(|&[x, z]| {
            ChunkArea::new(level, ChunkPos::new(x, z), 0, ChunkAreaMode::Loaded)
        }).collect();
    }
    publish_preload(host);
}

fn publish_preload(host: &mut dyn ServerHost) {
    // 宿主按加入顺序列出玩家，离线自动撤销该玩家的区域。区域只用于生成，不负责持久强制。
    let Some(player) = host.players().server_players().first().copied() else { return };
    let areas = {
        let Ok(levels) = SERVICE.lock() else { return };
        levels.values().flat_map(|l| l.preload.iter().copied()).collect::<Vec<_>>()
    };
    let _ = player.set_chunk_areas(host, &areas);
}

fn forced_now(host: &mut dyn ServerHost, level: LevelRef) -> BTreeSet<Chunk> {
    level
        .forced_chunks(host)
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn store(host: &mut dyn ServerHost, bytes: &[u8]) {
    let _ = REGISTRY.set(host.attachments(), Holder::Level, bytes.to_vec());
}

/// Chunks for a square radius around `pos`, including its own chunk.
pub fn around(pos: Pos, radius: i32) -> Vec<Chunk> {
    let center = [pos[0] >> 4, pos[2] >> 4];
    let mut out = Vec::new();
    for x in center[0] - radius..=center[0] + radius {
        for z in center[1] - radius..=center[1] + radius {
            out.push([x, z]);
        }
    }
    out
}

/// `/bc chunk list`: the dimension's records.
pub fn describe(dimension: &str) -> String {
    let Ok(levels) = SERVICE.lock() else { return "chunkloader busy".into() };
    let Some(entry) = levels.get(dimension) else { return "chunkloader not loaded".into() };
    let rows: Vec<String> = entry
        .registry
        .chunks()
        .into_iter()
        .map(|(chunk, held, owners)| format!("[{},{}] held_before={held} owners={owners}", chunk[0], chunk[1]))
        .collect();
    format!("chunks=[{}]", rows.join("; "))
}

/// Test hook: make a forced chunk with no owner, as a crash between claiming and the next save
/// would leave it. Rejoining must release it at reconciliation.
pub fn debug_orphan(host: &mut dyn ServerHost, level: LevelRef, dimension: &str, chunk: Chunk) -> bool {
    let saved = REGISTRY.get(host.attachments(), Holder::Level).unwrap_or_default();
    let snapshot = {
        let Ok(mut levels) = SERVICE.lock() else { return false };
        let entry = levels.entry(dimension.to_owned()).or_insert_with(|| Level {
            registry: Registry::decode(&saved),
            force: VecDeque::new(),
            preload: Vec::new(),
            reconcile_at: None,
        });
        entry.registry.add_orphan(chunk);
        // The force itself goes through the bounded tick queue: a chunk that is not loaded can
        // make `set_forced` slow enough to overrun a command hook's budget.
        if !entry.force.contains(&chunk) {
            entry.force.push_back(chunk);
        }
        entry.registry.encode()
    };
    store(host, &snapshot);
    let _ = level;
    true
}

/// The debug chunk probe: a machine that needs its own chunk, with a persisted tick counter.
pub struct Probe;

#[mod_api::horizon_part]
impl BlockPart for Probe {}

#[mod_api::horizon_part]
impl BlockEntityPart for Probe {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(host) = side else { return };
        let Some(pos) = event.entity.position(&*host) else { return };
        let Some(level) = event.entity.level(&*host) else { return };
        let Some(dimension) = level.dimension().id(&*host) else { return };
        if !event.entity.data(&*host).is_some_and(|data| data.contains_key(&"Ticks".into())) {
            let _ = event.entity.merge_data(&mut *host, Compound::from([("Ticks".into(), Tag::Int(0))]));
        }
        request(&mut *host, level, &dimension, pos, vec![[pos[0] >> 4, pos[2] >> 4]]);
    }

    fn block_entity_tick(&self, _: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let ticks = match event.entity.nbt.get(&"Ticks".into()) {
            Some(Tag::Int(value)) => *value,
            _ => 0,
        };
        event.entity.nbt.insert("Ticks".into(), Tag::Int(ticks.saturating_add(1)));
        *event.reply = BlockEntityTickReply::Changed;
    }
}

/// A probe's counter, read by `/bc chunk`.
pub fn probe_ticks(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<i32> {
    let entity = host.block_entity(level, pos)?;
    match entity.data(host)?.get(&"Ticks".into()) {
        Some(Tag::Int(value)) => Some(*value),
        _ => None,
    }
}
