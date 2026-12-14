//! The server's snapshot library, in a level attachment, shared by every dimension.
//!
//! BCCE keeps one `.bcnbt` file per snapshot in the world's `buildcraft/blueprints/server`.
//! Horizon has no file system; the library is one synchronized level attachment holding a
//! length-prefixed record per content key. The first dimension that loads decodes it into a
//! process-wide cache; every other dimension merges its own saved copy into that cache and the
//! active dimension is written back when the library changes. Live, all dimensions therefore
//! share one library; after a restart, every dimension that has ever been visited carries the
//! same merged copy.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use super::snapshot::snap::{Key, Snapshot};

pub const NAME: &str = "snapshots";
/// One attachment value's cap. BCCE's server store has no such cap; 8 MiB is the snapshot
/// protocol's own compressed-size limit (and our page budget).
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

pub static SNAPSHOTS: AttachmentType<Vec<u8>> = AttachmentType {
    namespace: "buildcraftbuilders",
    name: NAME,
    default: Vec::new,
    codec: Some(AttachmentCodec {
        encode: |bytes| {
            if bytes.len() > MAX_BYTES {
                return Err(AttachmentError::Encode);
            }
            Ok([("v1".into(), Tag::ByteArray(bytes.clone().into()))].into())
        },
        decode: |data| match data.get(&"v1".into()) {
            Some(Tag::ByteArray(bytes)) if bytes.len() <= MAX_BYTES => Ok(bytes.to_vec()),
            _ => Err(AttachmentError::Decode),
        },
    }),
    copy_on_death: false,
    sync: false,
};

#[derive(Default)]
struct Library {
    snapshots: BTreeMap<[u8; 32], Snapshot>,
    dirty: bool,
    loaded: bool,
}

static LIBRARY: LazyLock<Mutex<Library>> = LazyLock::new(|| Mutex::new(Library::default()));

pub fn reset() {
    if let Ok(mut library) = LIBRARY.lock() {
        *library = Library::default();
    }
}

fn decode(bytes: &[u8]) -> BTreeMap<[u8; 32], Snapshot> {
    let mut out = BTreeMap::new();
    if bytes.len() < 8 || &bytes[..4] != b"BCL1" {
        return out;
    }
    let count = u32::from_le_bytes(bytes[4..8].try_into().unwrap_or([0; 4])) as usize;
    let mut at = 8;
    for _ in 0..count.min(1_000_000) {
        let Some(length) = bytes.get(at..at + 4).and_then(|part| part.try_into().ok()).map(u32::from_le_bytes) else {
            break;
        };
        at += 4;
        let Some(record) = bytes.get(at..at + length as usize) else { break };
        at += length as usize;
        let Some(snapshot) = Snapshot::from_bytes(record) else { continue };
        out.insert(snapshot.key.hash, snapshot);
    }
    out
}

fn encode(snapshots: &BTreeMap<[u8; 32], Snapshot>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"BCL1");
    out.extend_from_slice(&(snapshots.len() as u32).to_le_bytes());
    for snapshot in snapshots.values() {
        let bytes = snapshot.to_bytes();
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bytes);
    }
    out
}

/// Merges the current dimension's saved copy into the shared cache. The first load also picks
/// up every snapshot the copy holds.
pub fn load(host: &mut dyn ServerHost) {
    let saved = SNAPSHOTS.get(host.attachments(), Holder::Level).unwrap_or_default();
    let decoded = decode(&saved);
    let Ok(mut library) = LIBRARY.lock() else { return };
    for (hash, snapshot) in decoded {
        library.snapshots.entry(hash).or_insert(snapshot);
    }
    library.loaded = true;
    if !saved.is_empty() {
        // Another dimension may have held more; write the merged copy back on the next save.
        library.dirty |= library.snapshots.len() > 0;
    }
}

fn ensure_loaded(host: &mut dyn ServerHost) {
    if LIBRARY.lock().is_ok_and(|library| library.loaded) {
        return;
    }
    load(host);
}

/// Stores a snapshot under its content key. The caller has already validated it.
pub fn save(host: &mut dyn ServerHost, snapshot: &Snapshot) -> bool {
    ensure_loaded(host);
    let mut library = match LIBRARY.lock() {
        Ok(library) => library,
        Err(_) => return false,
    };
    let hash = snapshot.key.hash;
    match library.snapshots.get(&hash) {
        Some(existing) if existing.key.header.is_some() || snapshot.key.header.is_none() => return true,
        _ => {}
    }
    library.snapshots.insert(hash, snapshot.clone());
    library.dirty = true;
    drop(library);
    flush(host)
}

pub fn get(host: &mut dyn ServerHost, key: &Key) -> Option<Snapshot> {
    ensure_loaded(host);
    LIBRARY
        .lock()
        .ok()
        .and_then(|library| library.snapshots.get(&key.hash).cloned())
}

pub fn has(host: &mut dyn ServerHost, key: &Key) -> bool {
    ensure_loaded(host);
    LIBRARY.lock().is_ok_and(|library| library.snapshots.contains_key(&key.hash))
}

/// Every key, by name and then by hash, as BCCE's client library sorts.
pub fn list(host: &mut dyn ServerHost) -> Vec<Key> {
    ensure_loaded(host);
    let Ok(library) = LIBRARY.lock() else { return Vec::new() };
    let mut keys: Vec<Key> = library.snapshots.values().map(|snapshot| snapshot.key.clone()).collect();
    keys.sort_by(|a, b| {
        let name = |key: &Key| key.header.as_ref().map_or_else(String::new, |header| header.name.clone());
        name(a).to_lowercase().cmp(&name(b).to_lowercase()).then(a.hex().cmp(&b.hex()))
    });
    keys
}

/// Removes a snapshot; the caller checks the owner/permission first.
pub fn remove(host: &mut dyn ServerHost, key: &Key) -> bool {
    ensure_loaded(host);
    let mut library = match LIBRARY.lock() {
        Ok(library) => library,
        Err(_) => return false,
    };
    let removed = library.snapshots.remove(&key.hash).is_some();
    library.dirty |= removed;
    drop(library);
    if removed {
        flush(host);
    }
    removed
}

/// Writes the shared cache to the current dimension's attachment.
pub fn flush(host: &mut dyn ServerHost) -> bool {
    let bytes = {
        let mut library = match LIBRARY.lock() {
            Ok(library) => library,
            Err(_) => return false,
        };
        let bytes = encode(&library.snapshots);
        library.dirty = false;
        bytes
    };
    if bytes.len() > MAX_BYTES {
        return false;
    }
    SNAPSHOTS.set(host.attachments(), Holder::Level, bytes).is_ok()
}

/// A periodic write while a world runs: only when something changed.
pub fn tick(host: &mut dyn ServerHost) {
    let dirty = LIBRARY.lock().is_ok_and(|library| library.dirty);
    if dirty {
        flush(host);
    }
}
