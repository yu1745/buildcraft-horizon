//! On-demand snapshot transfer: the client asks for a content key, the server checks who may
//! have it and sends it in 4 KiB chunks, and the client keeps a bounded decoded cache.
//!
//! Horizon has no client file system: BCCE's client reads `.bcnbt` from its own directory.
//! Here the client only holds the used item's content key and asks for the contents when it
//! needs them (carrying the item now; package 21's ghost preview will use the same cache). One
//! request per key is in flight at a time; a refused key (no access, or deleted) is answered with
//! an empty chunk and not asked again until the item has left the inventory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use mod_api::*;

use super::items;
use super::snapshot::snap::{self, Key, Snapshot};
use super::storage;

pub const CHUNK: usize = 4096;
pub const MAX_SNAPSHOT: usize = 8 * 1024 * 1024;
pub const MAX_CACHE: usize = 8 * 1024 * 1024;
/// At most this many distinct keys wait for a reply at once.
const MAX_PENDING: usize = 2;

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct SnapshotRequest {
    pub hash: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct SnapshotChunk {
    pub hash: Vec<u8>,
    pub total: i32,
    pub offset: i32,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct SnapshotAck {
    pub hash: Vec<u8>,
    pub size: i32,
    pub ok: u8,
}

static REQUEST: OnceLock<ToServer<SnapshotRequest>> = OnceLock::new();
static RESPONSE: OnceLock<ToClient<SnapshotChunk>> = OnceLock::new();
static ACK: OnceLock<ToServer<SnapshotAck>> = OnceLock::new();

struct Cached {
    hash: [u8; 32],
    snapshot: Arc<Snapshot>,
    bytes: usize,
}

#[derive(Default)]
struct Partial {
    total: usize,
    received: usize,
    chunks: BTreeMap<usize, Vec<u8>>,
}

#[derive(Default)]
struct ClientState {
    cache: Vec<Cached>,
    bytes: usize,
    pending: BTreeSet<[u8; 32]>,
    partials: BTreeMap<[u8; 32], Partial>,
    refused: BTreeSet<[u8; 32]>,
}

static CLIENT: LazyLock<Mutex<ClientState>> = LazyLock::new(|| Mutex::new(ClientState::default()));
/// The last snapshot the client decoded and acknowledged: (hash hex, cell count, ok).
static LAST_ACK: LazyLock<Mutex<Option<(String, usize, u8)>>> = LazyLock::new(|| Mutex::new(None));
static REQUESTS: AtomicU32 = AtomicU32::new(0);
static GRANTS: AtomicU32 = AtomicU32::new(0);

/// The client left a world: what it asked of that server says nothing about the next.
pub fn client_reset() {
    if let Ok(mut client) = CLIENT.lock() {
        *client = ClientState::default();
    }
}

pub fn reset() {
    if let Ok(mut client) = CLIENT.lock() {
        *client = ClientState::default();
    }
    if let Ok(mut ack) = LAST_ACK.lock() {
        *ack = None;
    }
    REQUESTS.store(0, Ordering::Relaxed);
    GRANTS.store(0, Ordering::Relaxed);
}

pub fn register_payloads(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = REQUEST.set(payloads.play_to_server_typed(
        PayloadId("buildcraftbuilders:snapshot_request".into()),
        receive_request,
    ));
    let _ = RESPONSE.set(payloads.play_to_client_typed(
        PayloadId("buildcraftbuilders:snapshot_chunk".into()),
        receive_chunk,
    ));
    let _ = ACK.set(payloads.play_to_server_typed(
        PayloadId("buildcraftbuilders:snapshot_ack".into()),
        receive_ack,
    ));
}

fn hash_of(bytes: &[u8]) -> Option<[u8; 32]> {
    bytes.try_into().ok()
}

/// Whether `player` may receive the snapshot of `key`: operator permission 2, its owner, or a used item
/// with the same content key in the inventory, an open menu or the cursor.
pub fn can_fetch(host: &dyn Host, player: PlayerRef, key: &Key) -> bool {
    let holds_key = holds_key(host, player, &key.hash);
    snap::FetchAccess {
        permission: player.permission_level(host).unwrap_or(0),
        owner: key.header.as_ref().map(|header| header.owner),
        player: player.uuid(),
        holds_key,
    }
    .allows()
}

fn holds_key(host: &dyn Host, player: PlayerRef, hash: &[u8; 32]) -> bool {
    let matches = |stack: &ItemStack| items::key_of(host, stack).is_some_and(|(_, key)| key.hash == *hash);
    if player.inventory_slots(host).is_some_and(|slots| slots.iter().any(|(_, stack)| matches(stack))) {
        return true;
    }
    let Some(menu) = player.container_menu(host) else { return false };
    if menu.carried(host).flatten().is_some_and(|stack| matches(&stack)) {
        return true;
    }
    let count = menu.slot_count(host).unwrap_or(0);
    (0..count).any(|index| menu.slot(host, index).flatten().is_some_and(|stack| matches(&stack)))
}

fn receive_request(payload: SnapshotRequest, context: &mut dyn IPayloadContext) -> Result<(), String> {
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    let Ok(player) = context.player() else { return Ok(()) };
    let Some(hash) = hash_of(&payload.hash) else { return Err("a 32-byte snapshot hash is wanted".into()) };
    let Ok(host) = context.server_host() else { return Ok(()) };
    let Some(token) = RESPONSE.get() else { return Ok(()) };
    let bytes = storage::key(host, &hash)
        .filter(|key| can_fetch(&*host, player, key))
        .and_then(|_| storage::record(host, &hash))
        .filter(|bytes| bytes.len() <= MAX_SNAPSHOT);
    let Some(bytes) = bytes else {
        let _ = token.send(host, player, &SnapshotChunk { hash: payload.hash, total: 0, offset: 0, data: Vec::new() });
        return Ok(());
    };
    GRANTS.fetch_add(1, Ordering::Relaxed);
    for (index, chunk) in bytes.chunks(CHUNK).enumerate() {
        let _ = token.send(
            host,
            player,
            &SnapshotChunk {
                hash: payload.hash.clone(),
                total: bytes.len() as i32,
                offset: (index * CHUNK) as i32,
                data: chunk.to_vec(),
            },
        );
    }
    Ok(())
}

fn receive_chunk(payload: SnapshotChunk, context: &mut dyn IPayloadContext) -> Result<(), String> {
    let Some(hash) = hash_of(&payload.hash) else { return Err("a 32-byte snapshot hash is wanted".into()) };
    let total = usize::try_from(payload.total).map_err(|_| "negative snapshot size")?;
    let offset = usize::try_from(payload.offset).map_err(|_| "negative chunk offset")?;
    if total > MAX_SNAPSHOT || payload.data.len() > CHUNK || offset.checked_add(payload.data.len()).is_none_or(|end| end > total) {
        return Err("bad snapshot chunk".into());
    }
    let complete = {
        let mut client = CLIENT.lock().map_err(|_| "snapshot cache poisoned")?;
        if !client.pending.contains(&hash) {
            return Ok(());
        }
        if total == 0 {
            client.pending.remove(&hash);
            client.refused.insert(hash);
            return Ok(());
        }
        let partial = client.partials.entry(hash).or_default();
        if partial.total == 0 {
            partial.total = total;
        }
        if partial.total != total {
            return Err("snapshot chunks disagree on the size".into());
        }
        if let Some(previous) = partial.chunks.get(&offset) {
            if previous.len() != payload.data.len() {
                return Err("snapshot chunk repeated with another length".into());
            }
        } else {
            partial.received += payload.data.len();
            partial.chunks.insert(offset, payload.data);
        }
        if partial.received == partial.total {
            let mut bytes = vec![0u8; partial.total];
            let mut cursor = 0;
            for chunk in partial.chunks.values() {
                let end = cursor + chunk.len();
                bytes[cursor..end].copy_from_slice(chunk);
                cursor = end;
            }
            Some(bytes)
        } else {
            None
        }
    };
    let Some(bytes) = complete else { return Ok(()) };
    let ok = {
        let mut client = CLIENT.lock().map_err(|_| "snapshot cache poisoned")?;
        client.partials.remove(&hash);
        client.pending.remove(&hash);
        match Snapshot::from_bytes(&bytes).filter(|snapshot| snapshot.key.hash == hash) {
            Some(snapshot) => {
                let size = snapshot.cells();
                insert_cache(&mut client, Cached { hash, snapshot: Arc::new(snapshot), bytes: bytes.len() });
                (size, true)
            }
            None => (0, false),
        }
    };
    if let Ok(host) = context.client_host()
        && let Some(token) = ACK.get()
    {
        let _ = token.send(
            host,
            &SnapshotAck {
                hash: payload.hash.clone(),
                size: ok.0 as i32,
                ok: u8::from(ok.1),
            },
        );
    }
    Ok(())
}

fn insert_cache(client: &mut ClientState, entry: Cached) {
    if let Some(index) = client.cache.iter().position(|known| known.hash == entry.hash) {
        client.bytes = client.bytes.saturating_sub(client.cache[index].bytes);
        client.cache.remove(index);
    }
    if entry.bytes > MAX_CACHE {
        return;
    }
    while client.bytes + entry.bytes > MAX_CACHE && !client.cache.is_empty() {
        let oldest = client.cache.remove(0);
        client.bytes = client.bytes.saturating_sub(oldest.bytes);
    }
    client.bytes += entry.bytes;
    client.cache.push(entry);
}

fn receive_ack(payload: SnapshotAck, _: &mut dyn IPayloadContext) -> Result<(), String> {
    let Some(hash) = hash_of(&payload.hash) else { return Ok(()) };
    if let Ok(mut ack) = LAST_ACK.lock() {
        *ack = Some((super::snapshot::sha256::hex(&hash), usize::try_from(payload.size).unwrap_or(0), payload.ok));
    }
    Ok(())
}

/// The client's cached snapshot for `hash`, if it has arrived. The decoded copy is shared, so a
/// renderer can hold it between frames without cloning a 64³ blueprint every frame.
pub fn cached(hash: &[u8; 32]) -> Option<Arc<Snapshot>> {
    CLIENT
        .lock()
        .ok()
        .and_then(|client| client.cache.iter().find(|entry| entry.hash == *hash).map(|entry| entry.snapshot.clone()))
}

/// The content keys currently decoded on this client, oldest first.
pub fn cached_hashes() -> Vec<[u8; 32]> {
    CLIENT.lock().map(|client| client.cache.iter().map(|entry| entry.hash).collect()).unwrap_or_default()
}

/// Whether the server refused `hash` (missing, or the player may not read it). A refused key is
/// not requested again until the item that asked for it has left the inventory.
pub fn is_refused(hash: &[u8; 32]) -> bool {
    CLIENT.lock().map(|client| client.refused.contains(hash)).unwrap_or(false)
}

/// Asks the server for `hash` once: a cached or already-requested key sends nothing.
pub fn request(host: &mut dyn ClientHost, hash: [u8; 32]) {
    let Some(token) = REQUEST.get() else { return };
    let send = {
        let Ok(mut client) = CLIENT.lock() else { return };
        if client.cache.iter().any(|entry| entry.hash == hash) || client.pending.contains(&hash) || client.refused.contains(&hash) {
            return;
        }
        if client.pending.len() >= MAX_PENDING {
            return;
        }
        client.pending.insert(hash);
        true
    };
    if send {
        let sent = token.send(host, &SnapshotRequest { hash: hash.to_vec() });
        if sent.is_err() {
            if let Ok(mut client) = CLIENT.lock() {
                client.pending.remove(&hash);
            }
        }
    }
}

/// `client_tick_post`: ask for the snapshot of every used item the player carries.
pub fn client_tick(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else { return };
    // A client's own inventory is the readable side; its slot numbers are server-only.
    let Some(stacks) = player.inventory(host) else { return };
    let held: BTreeSet<[u8; 32]> = stacks.iter().filter_map(|stack| items::key_of(host, stack)).map(|(_, key)| key.hash).collect();
    let machines = super::ghost::machine_hashes();
    if let Ok(mut client) = CLIENT.lock() {
        client.refused.retain(|hash| held.contains(hash) || machines.contains(hash));
    }
    for hash in held {
        request(host, hash);
    }
}

/// `bc snapshot client`: what the client last decoded and acknowledged.
pub fn last_ack() -> String {
    let requests = REQUESTS.load(Ordering::Relaxed);
    let grants = GRANTS.load(Ordering::Relaxed);
    match LAST_ACK.lock().ok().and_then(|ack| ack.clone()) {
        Some((hash, size, ok)) => format!("client_snapshot={hash} cells={size} ok={ok} requests={requests} grants={grants}"),
        None => format!("client_snapshot=none requests={requests} grants={grants}"),
    }
}
