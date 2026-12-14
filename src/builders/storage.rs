//! The server's snapshot library, in one level attachment, shared by every dimension.
//!
//! BCCE keeps one `.bcnbt` file per snapshot in the world's `buildcraft/blueprints/server`.
//! Horizon has no file system, so the library is stored in pages of at most 128 KiB under the
//! **overworld's** level attachment: `snapshots_meta` names the page count and
//! `snapshots_page_N` holds up to [`PAGE_BYTES`] of length-prefixed records per content key.
//! Other dimensions never keep a copy. They only see the process-wide cache; when the library
//! changes there the write is left pending and the overworld's `level_tick_post` or
//! `server_stopping` flushes it.
//!
//! Only pages whose records changed are written again, so adding a snapshot never re-encodes
//! the whole library.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::snapshot::snap::{Info, Key, Snapshot};

pub const PAGE_BYTES: usize = 128 * 1024;
const NAMESPACE: &str = "buildcraftbuilders";
const META_NAME: &str = "snapshots_meta";
const PAGE_PREFIX: &str = "snapshots_page_";
const VERSION: i32 = 2;
/// Keys, length prefixes and the compound wrapper that a page carries per record.
const RECORD_OVERHEAD: usize = 64;

pub const OVERWORLD: &str = "minecraft:overworld";

#[derive(Default)]
struct Page {
    records: BTreeMap<[u8; 32], Vec<u8>>,
    used: usize,
    dirty: bool,
}

impl Page {
    fn can_hold(&self, record: usize) -> bool {
        self.records.is_empty() || self.used + record <= PAGE_BYTES
    }

    fn insert(&mut self, hash: [u8; 32], bytes: Vec<u8>) {
        self.used += bytes.len() + RECORD_OVERHEAD;
        self.records.insert(hash, bytes);
        self.dirty = true;
    }

    fn remove(&mut self, hash: &[u8; 32]) -> bool {
        match self.records.remove(hash) {
            Some(bytes) => {
                self.used = self.used.saturating_sub(bytes.len() + RECORD_OVERHEAD);
                self.dirty = true;
                true
            }
            None => false,
        }
    }

    fn encode(&self) -> Compound {
        let records = self
            .records
            .iter()
            .map(|(hash, bytes)| {
                Tag::Compound(
                    [
                        ("h".into(), Tag::ByteArray(hash.to_vec().into())),
                        ("b".into(), Tag::ByteArray(bytes.clone().into())),
                    ]
                    .into(),
                )
            })
            .collect();
        Compound::from([("records".into(), Tag::List(records))])
    }

    fn decode(data: &Compound) -> Option<Self> {
        let Tag::List(records) = data.get(&"records".into())? else {
            return None;
        };
        let mut page = Page::default();
        for record in records {
            let Tag::Compound(record) = record else { return None };
            let Some(Tag::ByteArray(hash)) = record.get(&"h".into()) else { return None };
            let Some(Tag::ByteArray(bytes)) = record.get(&"b".into()) else { return None };
            let hash: [u8; 32] = hash.as_slice().try_into().ok()?;
            page.used += bytes.len() + RECORD_OVERHEAD;
            page.records.insert(hash, bytes.to_vec());
        }
        Some(page)
    }
}

#[derive(Default)]
struct Library {
    /// What each record holds. The contents stay encoded in `pages` and are decoded by [`get`].
    snapshots: BTreeMap<[u8; 32], Info>,
    pages: Vec<Page>,
    /// Pages the last successful write left on disk (to clear ones no longer used).
    written_pages: usize,
    /// Some record is in `pages` but not on disk.
    dirty: bool,
    /// A change happened where the overworld attachment could not be written.
    pending: bool,
    loaded: bool,
    /// Content changes; the sorted list and its row numbers are only rebuilt when it moves.
    generation: u64,
    sorted_generation: u64,
    sorted: Vec<[u8; 32]>,
    rows: BTreeMap<[u8; 32], usize>,
}

impl Library {
    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Sort by name and hash once per content change, keeping each row's content key.
    fn ensure_sorted(&mut self) {
        if self.sorted_generation == self.generation {
            return;
        }
        let mut keys: Vec<([u8; 32], String)> = self
            .snapshots
            .iter()
            .map(|(hash, snapshot)| {
                let name = snapshot.key.header.as_ref().map_or_else(String::new, |header| header.name.clone());
                (*hash, name.to_lowercase())
            })
            .collect();
        keys.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        self.rows = keys.iter().enumerate().map(|(index, (hash, _))| (*hash, index)).collect();
        self.sorted = keys.into_iter().map(|(hash, _)| hash).collect();
        self.sorted_generation = self.generation;
    }
}

static LIBRARY: LazyLock<Mutex<Library>> = LazyLock::new(|| Mutex::new(Library::default()));

pub fn reset() {
    if let Ok(mut library) = LIBRARY.lock() {
        *library = Library::default();
    }
}

fn get_raw(host: &mut dyn ServerHost, name: &str) -> Option<Compound> {
    let store = host.attachments();
    if let Ok(Some(value)) = store.decoded(Holder::Level, NAMESPACE, name)
        && let Some(compound) = value.downcast_ref::<Compound>()
    {
        return Some(compound.clone());
    }
    store.saved(Holder::Level, NAMESPACE, name).ok().flatten()
}

fn put_raw(host: &mut dyn ServerHost, name: &str, data: Compound) -> bool {
    host.attachments()
        .store(
            Holder::Level,
            NAMESPACE,
            name,
            Arc::new(data.clone()),
            AttachmentForm {
                encoded: Some(data),
                policy: AttachmentPolicy {
                    copy_on_death: false,
                    sync: false,
                },
                write: AttachmentWrite::Set,
            },
        )
        .is_ok()
}

fn page_name(index: usize) -> String {
    format!("{PAGE_PREFIX}{index}")
}

/// Decodes the library from the overworld attachment. Other dimensions never store a copy, so
/// they wait for the overworld rather than merging a stale second one.
pub fn load(host: &mut dyn ServerHost, dimension: &str) {
    if LIBRARY.lock().is_ok_and(|library| library.loaded) {
        return;
    }
    if dimension != OVERWORLD {
        return;
    }
    let mut library = match LIBRARY.lock() {
        Ok(library) => library,
        Err(_) => return,
    };
    if library.loaded {
        return;
    }
    if let Some(meta) = get_raw(host, META_NAME) {
        let pages = match meta.get(&"pages".into()) {
            Some(Tag::Int(pages)) if *pages >= 0 => *pages as usize,
            _ => 0,
        };
        for index in 0..pages {
            // A page that does not read keeps its place: the later pages are written by number.
            let page = get_raw(host, &page_name(index)).and_then(|data| Page::decode(&data)).unwrap_or_default();
            for (hash, bytes) in &page.records {
                if let Some(info) = Snapshot::info(bytes).filter(|info| info.key.hash == *hash) {
                    library.snapshots.insert(*hash, info);
                }
            }
            library.pages.push(page);
        }
        library.written_pages = pages;
    }
    library.bump();
    library.loaded = true;
}

fn ensure_loaded(host: &mut dyn ServerHost) {
    if LIBRARY.lock().is_ok_and(|library| library.loaded) {
        return;
    }
    let dimension = host.dimension().to_owned();
    load(host, &dimension);
}

/// Puts `bytes` under `hash`, replacing an older record, and reports whether a page changed.
fn store_record(pages: &mut Vec<Page>, hash: [u8; 32], bytes: Vec<u8>) -> bool {
    let size = bytes.len() + RECORD_OVERHEAD;
    if let Some(page) = pages.iter_mut().find(|page| page.records.contains_key(&hash)) {
        if page.records.get(&hash) == Some(&bytes) {
            return false;
        }
        page.remove(&hash);
        if page.can_hold(size) {
            page.insert(hash, bytes);
            return true;
        }
    }
    if let Some(page) = pages.iter_mut().rev().find(|page| page.can_hold(size)) {
        page.insert(hash, bytes);
        return true;
    }
    let mut page = Page::default();
    page.insert(hash, bytes);
    pages.push(page);
    true
}

fn remove_record(pages: &mut [Page], hash: &[u8; 32]) -> bool {
    pages.iter_mut().any(|page| page.remove(hash))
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
    library.snapshots.insert(hash, Info { key: snapshot.key.clone(), kind: snapshot.kind, size: snapshot.size });
    library.bump();
    if store_record(&mut library.pages, hash, snapshot.to_bytes()) {
        library.dirty = true;
    }
    drop(library);
    flush(host)
}

/// Decodes and checks one snapshot: a caller that needs it every tick keeps it.
pub fn get(host: &mut dyn ServerHost, key: &Key) -> Option<Snapshot> {
    let bytes = record(host, &key.hash)?;
    Snapshot::from_bytes(&bytes)
}

/// The stored bytes of a snapshot, as they are sent to a client.
pub fn record(host: &mut dyn ServerHost, hash: &[u8; 32]) -> Option<Vec<u8>> {
    ensure_loaded(host);
    let library = LIBRARY.lock().ok()?;
    library.pages.iter().find_map(|page| page.records.get(hash)).cloned()
}

/// The key as it was saved, with its header.
pub fn key(host: &mut dyn ServerHost, hash: &[u8; 32]) -> Option<Key> {
    ensure_loaded(host);
    LIBRARY.lock().ok()?.snapshots.get(hash).map(|info| info.key.clone())
}

pub fn has(host: &mut dyn ServerHost, key: &Key) -> bool {
    ensure_loaded(host);
    LIBRARY.lock().is_ok_and(|library| library.snapshots.contains_key(&key.hash))
}

/// Every key, by name and then by hash, as BCCE's client library sorts.
pub fn list(host: &mut dyn ServerHost) -> Vec<Key> {
    ensure_loaded(host);
    let Ok(mut library) = LIBRARY.lock() else { return Vec::new() };
    library.ensure_sorted();
    let hashes = library.sorted.clone();
    hashes
        .iter()
        .filter_map(|hash| library.snapshots.get(hash).map(|snapshot| snapshot.key.clone()))
        .collect()
}

/// The row of a content key in [`list`], without cloning the list: the library screen asks this
/// every tick and the sorted order only changes when the library does.
pub fn row_of(host: &mut dyn ServerHost, hash: &[u8; 32]) -> Option<usize> {
    ensure_loaded(host);
    let mut library = LIBRARY.lock().ok()?;
    library.ensure_sorted();
    library.rows.get(hash).copied()
}

/// A snapshot's kind and size for a list row, without cloning its contents.
pub fn content_info(host: &mut dyn ServerHost, hash: &[u8; 32]) -> Option<(u8, [i32; 3])> {
    ensure_loaded(host);
    let library = LIBRARY.lock().ok()?;
    library.snapshots.get(hash).map(|snapshot| (snapshot.kind as u8, snapshot.size))
}

/// Removes a snapshot; the caller checks the owner/permission first.
pub fn remove(host: &mut dyn ServerHost, key: &Key) -> bool {
    ensure_loaded(host);
    let mut library = match LIBRARY.lock() {
        Ok(library) => library,
        Err(_) => return false,
    };
    let removed = library.snapshots.remove(&key.hash).is_some();
    if removed {
        library.bump();
        remove_record(&mut library.pages, &key.hash);
        library.dirty = true;
    }
    drop(library);
    if removed {
        flush(host);
    }
    removed
}

/// Writes the pages whose records changed to the overworld's attachment. Called from another
/// dimension the write is only marked pending: its `Holder::Level` names that dimension.
pub fn flush(host: &mut dyn ServerHost) -> bool {
    if host.dimension() != OVERWORLD {
        if let Ok(mut library) = LIBRARY.lock() {
            library.pending = true;
        }
        return true;
    }
    let mut library = match LIBRARY.lock() {
        Ok(library) => library,
        Err(_) => return false,
    };
    if !library.dirty && !library.pending {
        return true;
    }
    let pages = library.pages.len();
    let mut meta = Compound::new();
    meta.insert("version".into(), Tag::Int(VERSION));
    meta.insert("pages".into(), Tag::Int(pages as i32));
    if !put_raw(host, META_NAME, meta) {
        return false;
    }
    for (index, page) in library.pages.iter_mut().enumerate() {
        if !page.dirty {
            continue;
        }
        if !put_raw(host, &page_name(index), page.encode()) {
            return false;
        }
        page.dirty = false;
    }
    for index in pages..library.written_pages {
        let _ = host.attachments().discard(Holder::Level, NAMESPACE, &page_name(index), false);
    }
    library.written_pages = pages;
    library.dirty = false;
    library.pending = false;
    true
}

/// A periodic write while a world runs. Only the overworld may write the shared attachment.
pub fn tick(host: &mut dyn ServerHost) {
    let write = host.dimension() == OVERWORLD
        && LIBRARY.lock().is_ok_and(|library| library.dirty || library.pending);
    if write {
        flush(host);
    }
}
