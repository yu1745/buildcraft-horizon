//! The marker graph and the volume boxes as level attachments.
//!
//! BCCE keeps them in dimension `SavedData` (`buildcraft_marker_volume`,
//! `buildcraft_marker_path`, `buildcraft_volume_boxes`) and streams updates with its own
//! packets. Horizon has level attachments with a codec and optional synchronization; this
//! package uses two `sync: true` level attachments:
//!
//! - `buildcraftcore:markers` — both graphs in one byte blob;
//! - `buildcraftcore:volume_boxes` — the volume boxes, add-ons, locks and editing state.
//!
//! The host sends a synchronized level attachment to everyone in the level, on join and on
//! every change. That is the direct replacement for BCCE's marker messages and
//! `MessageVolumeBoxes`, chosen because the values are small (a 64-marker path is about 1 KiB)
//! and the whole value is what both sides need anyway.

use mod_api::*;

use super::graph::{Graph, Kind};
use super::volume::VolumeData;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

/// A level attachment's encoded size cap. A graph beyond this is not saved or sent; the marker
/// limits (64 blocks between volume markers) keep normal values far below it.
pub const MAX_BYTES: usize = 1024 * 1024;

pub const MARKERS_NAME: &str = "markers";
pub const BOXES_NAME: &str = "volume_boxes";

pub static MARKERS: AttachmentType<Vec<u8>> = AttachmentType {
    namespace: "buildcraftcore",
    name: MARKERS_NAME,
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
    sync: true,
};

pub static BOXES: AttachmentType<Vec<u8>> = AttachmentType {
    namespace: "buildcraftcore",
    name: BOXES_NAME,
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
    sync: true,
};

/// The server's live copy per dimension. Read-only hooks (the map location's provider reader)
/// cannot call `attachments()`; the cache is loaded in `level_load` and by each marker's
/// `on_load`, and every write updates it before the attachment.
static SERVER_MARKERS: LazyLock<Mutex<BTreeMap<String, SavedMarkers>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
static SERVER_BOXES: LazyLock<Mutex<BTreeMap<String, VolumeData>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// Both marker graphs of the level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedMarkers {
    pub volume: Graph,
    pub path: Graph,
}

impl Default for SavedMarkers {
    fn default() -> Self {
        Self { volume: Graph::new(Kind::Volume), path: Graph::new(Kind::Path) }
    }
}

impl SavedMarkers {
    pub fn graph(&self, kind: Kind) -> &Graph {
        match kind {
            Kind::Volume => &self.volume,
            Kind::Path => &self.path,
        }
    }

    pub fn graph_mut(&mut self, kind: Kind) -> &mut Graph {
        match kind {
            Kind::Volume => &mut self.volume,
            Kind::Path => &mut self.path,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BCM2");
        let volume = self.volume.encode();
        let path = self.path.encode();
        out.extend_from_slice(&(volume.len() as u32).to_le_bytes());
        out.extend_from_slice(&volume);
        out.extend_from_slice(&(path.len() as u32).to_le_bytes());
        out.extend_from_slice(&path);
        out
    }

    pub fn decode(bytes: &[u8]) -> Self {
        if bytes.len() < 4 || &bytes[..4] != b"BCM2" {
            return Self::default();
        }
        let mut at = 4;
        let mut decoded = Self::default();
        for kind in [Kind::Volume, Kind::Path] {
            let Some(length) = bytes.get(at..at + 4).and_then(|part| part.try_into().ok()).map(u32::from_le_bytes) else {
                return Self::default();
            };
            at += 4;
            let length = length as usize;
            let Some(part) = bytes.get(at..at + length) else { return Self::default() };
            at += length;
            if let Some(graph) = Graph::decode(kind, part) {
                *decoded.graph_mut(kind) = graph;
            }
        }
        decoded
    }
}

/// Read the level's two attachments into the server cache. Called from `level_load` and by the
/// first marker that loads in a dimension.
pub fn load(host: &mut dyn ServerHost, dimension: &str) {
    if SERVER_MARKERS.lock().is_ok_and(|cache| cache.contains_key(dimension)) {
        return;
    }
    let marker_bytes = MARKERS.get(host.attachments(), Holder::Level).unwrap_or_default();
    let box_bytes = BOXES.get(host.attachments(), Holder::Level).unwrap_or_default();
    let markers = SavedMarkers::decode(&marker_bytes);
    let boxes = VolumeData::decode(&box_bytes).unwrap_or_default();
    if let Ok(mut cache) = SERVER_MARKERS.lock() {
        cache.insert(dimension.to_owned(), markers);
    }
    if let Ok(mut cache) = SERVER_BOXES.lock() {
        cache.insert(dimension.to_owned(), boxes);
    }
}

pub fn ensure(host: &mut dyn ServerHost) {
    let dimension = host.dimension().to_owned();
    load(host, &dimension);
}

pub fn reset() {
    if let Ok(mut cache) = SERVER_MARKERS.lock() {
        cache.clear();
    }
    if let Ok(mut cache) = SERVER_BOXES.lock() {
        cache.clear();
    }
}

/// The marker graphs stored for the level (its live cache).
pub fn markers(host: &dyn Host) -> SavedMarkers {
    SERVER_MARKERS
        .lock()
        .ok()
        .and_then(|cache| cache.get(host.dimension()).cloned())
        .unwrap_or_default()
}

/// Store the marker graphs. False when the attachment could not be encoded (too large) or the
/// level behind the current handle is gone.
pub fn store_markers(host: &mut dyn ServerHost, markers: &SavedMarkers) -> bool {
    let dimension = host.dimension().to_owned();
    if let Ok(mut cache) = SERVER_MARKERS.lock() {
        cache.insert(dimension, markers.clone());
    }
    MARKERS.set(host.attachments(), Holder::Level, markers.encode()).is_ok()
}

/// The volume boxes stored for the level.
pub fn boxes(host: &dyn Host) -> VolumeData {
    SERVER_BOXES
        .lock()
        .ok()
        .and_then(|cache| cache.get(host.dimension()).cloned())
        .unwrap_or_default()
}

/// Whether `volume_tick` has anything to do. It runs every level tick, so it asks this instead of
/// cloning every box and walking them for an empty editor and lock list.
pub fn boxes_active(host: &dyn Host) -> bool {
    SERVER_BOXES
        .lock()
        .ok()
        .and_then(|cache| {
            cache.get(host.dimension()).map(|data| {
                data.boxes.iter().any(|volume_box| {
                    volume_box.editing.is_some() || volume_box.paused.is_some() || !volume_box.locks.is_empty()
                })
            })
        })
        .unwrap_or(false)
}

pub fn store_boxes(host: &mut dyn ServerHost, boxes: &VolumeData) -> bool {
    let dimension = host.dimension().to_owned();
    if let Ok(mut cache) = SERVER_BOXES.lock() {
        cache.insert(dimension, boxes.clone());
    }
    BOXES.set(host.attachments(), Holder::Level, boxes.encode()).is_ok()
}
