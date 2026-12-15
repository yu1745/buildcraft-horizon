use super::{distiller, heat_exchange};
use crate::fluid::store::{self, Stored};
use crate::util::Pos;
use mod_api::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex};

struct Entry<T> {
    current: Arc<T>,
    pending: Vec<Arc<T>>,
}

impl<T: PartialEq> Entry<T> {
    fn resolve(&mut self, saved: Option<&T>, finish: bool) {
        if self.pending.is_empty() {
            return;
        }
        let keep = self.pending.iter().rposition(|value| Some(value.as_ref()) == saved).unwrap_or(0);
        self.current = Arc::clone(&self.pending[keep]);
        self.pending.truncate(if finish { 0 } else { keep + 1 });
    }
}

#[derive(Default)]
struct Level<T> {
    entries: BTreeMap<Pos, Entry<T>>,
    dirty: BTreeSet<Pos>,
    pending: BTreeSet<Pos>,
}

pub(crate) struct Table<T: 'static> {
    storage: &'static AttachmentType<T>,
    levels: Mutex<BTreeMap<&'static str, Level<T>>>,
}

pub(crate) static TANKS: Table<Stored> = Table::new(&store::TANKS);
pub(super) static STILLS: Table<distiller::logic::DistillerState> = Table::new(&distiller::STATE);
pub(super) static HEAT: Table<heat_exchange::TileState> = Table::new(&heat_exchange::STATE);
pub(super) static POWER: Table<distiller::Visible> = Table::new(&distiller::VISIBLE);
static REMOVED: LazyLock<Mutex<BTreeMap<Pos, Entry<Stored>>>> = LazyLock::new(Default::default);

impl<T: Clone + Default + PartialEq + Send + Sync> Table<T> {
    const fn new(storage: &'static AttachmentType<T>) -> Self {
        Self { storage, levels: Mutex::new(BTreeMap::new()) }
    }

    pub(crate) fn cached(&self, host: &mut dyn ServerHost, pos: Pos) -> Option<Arc<T>> {
        let mut levels = self.levels.lock().unwrap();
        let entry = levels.get_mut(host.dimension())?.entries.get_mut(&pos)?;
        if !entry.pending.is_empty() {
            let saved = self.storage.get_existing(host, Holder::BlockEntity(pos)).ok()?;
            entry.resolve(saved.as_ref(), false);
        }
        Some(Arc::clone(&entry.current))
    }

    pub(crate) fn read(&self, host: &mut dyn ServerHost, pos: Pos) -> Arc<T> {
        if let Some(value) = self.cached(host, pos) {
            return value;
        }
        let Ok(saved) = self.storage.get_existing(host, Holder::BlockEntity(pos)) else {
            return Arc::default();
        };
        let current = Arc::new(saved.unwrap_or_default());
        self.levels.lock().unwrap().entry(host.dimension()).or_default().entries.insert(
            pos, Entry { current: Arc::clone(&current), pending: Vec::new() },
        );
        current
    }

    pub(super) fn remember(&self, name: &'static str, pos: Pos, value: T) {
        self.levels.lock().unwrap().entry(name).or_default().entries.insert(
            pos, Entry { current: Arc::new(value), pending: Vec::new() },
        );
    }

    pub(crate) fn put(&self, name: &'static str, pos: Pos, value: T) {
        let mut levels = self.levels.lock().unwrap();
        let level = levels.entry(name).or_default();
        level.pending.remove(&pos);
        level.entries.insert(pos, Entry { current: Arc::new(value), pending: Vec::new() });
        level.dirty.insert(pos);
    }

    pub(crate) fn external(&self, host: &mut dyn ServerHost, pos: Pos, value: T) -> Option<()> {
        self.storage.set(host, Holder::BlockEntity(pos), value.clone()).ok()?;
        let mut levels = self.levels.lock().unwrap();
        if let Some(level) = levels.get_mut(host.dimension())
            && let Some(entry) = level.entries.get_mut(&pos)
        {
            if entry.pending.is_empty() {
                entry.pending.push(Arc::clone(&entry.current));
            }
            entry.current = Arc::new(value);
            entry.pending.push(Arc::clone(&entry.current));
            level.pending.insert(pos);
        }
        Some(())
    }

    fn settle(&self, host: &mut dyn ServerHost, name: &str, flush: bool) {
        let mut levels = self.levels.lock().unwrap();
        let Some(level) = levels.get_mut(name) else { return };
        for pos in std::mem::take(&mut level.pending) {
            let Some(entry) = level.entries.get_mut(&pos) else { continue };
            let Ok(saved) = self.storage.get_existing(host, Holder::BlockEntity(pos)) else {
                level.pending.insert(pos);
                continue;
            };
            entry.resolve(saved.as_ref(), true);
            if Some(entry.current.as_ref()) == saved.as_ref() {
                level.dirty.remove(&pos);
            } else {
                level.dirty.insert(pos);
            }
        }
        if flush {
            level.dirty.retain(|pos| {
                let Some(entry) = level.entries.get(pos) else { return false };
                !entry.pending.is_empty() || self.storage.set(host, Holder::BlockEntity(*pos), (*entry.current).clone()).is_err()
            });
        }
    }

    fn remove(&self, name: &str, pos: Pos) -> Option<Entry<T>> {
        let mut levels = self.levels.lock().unwrap();
        let level = levels.get_mut(name)?;
        level.pending.remove(&pos);
        level.dirty.remove(&pos);
        level.entries.remove(&pos)
    }

    fn owes(&self, name: &str, chunk: [i32; 2]) -> bool {
        self.levels.lock().unwrap().get(name).is_some_and(|level| {
            level.dirty.iter().chain(&level.pending).any(|pos| [pos[0] >> 4, pos[2] >> 4] == chunk)
        })
    }

    fn forget(&self, name: Option<&str>, chunk: Option<[i32; 2]>) {
        let mut levels = self.levels.lock().unwrap();
        let Some(name) = name else { levels.clear(); return };
        let Some(chunk) = chunk else { levels.remove(name); return };
        if let Some(level) = levels.get_mut(name) {
            let outside = |pos: &Pos| [pos[0] >> 4, pos[2] >> 4] != chunk;
            level.entries.retain(|pos, _| outside(pos));
            level.pending.retain(outside);
            level.dirty.retain(outside);
        }
    }
}

pub(super) fn changed(name: &str, pos: Pos) {
    POWER.remove(name, pos);
    STILLS.remove(name, pos);
    HEAT.remove(name, pos);
    let mut removed = REMOVED.lock().unwrap();
    removed.remove(&pos);
    if let Some(entry) = TANKS.remove(name, pos) {
        removed.insert(pos, entry);
    }
}

pub(super) fn drops(host: &mut dyn LevelRandomHost, pos: Pos) -> Option<Stored> {
    let saved = store::held_in(host, pos);
    let Some(mut entry) = REMOVED.lock().unwrap().remove(&pos) else { return saved };
    entry.resolve(saved.as_ref(), true);
    Some(Arc::unwrap_or_clone(entry.current))
}

pub(super) fn forget(name: Option<&str>, chunk: Option<[i32; 2]>) {
    POWER.forget(name, chunk);
    TANKS.forget(name, chunk);
    STILLS.forget(name, chunk);
    HEAT.forget(name, chunk);
    REMOVED.lock().unwrap().clear();
}

pub(crate) fn settle(host: &mut dyn ServerHost, name: &str, flush: bool) {
    REMOVED.lock().unwrap().clear();
    TANKS.settle(host, name, flush);
    STILLS.settle(host, name, flush);
    HEAT.settle(host, name, flush);
}

pub(crate) fn unwatch(host: &mut dyn ServerHost, chunk: ChunkRef) {
    let name = host.dimension();
    let at = chunk.pos();
    if (STILLS.owes(name, at) || HEAT.owes(name, at) || TANKS.owes(name, at))
        && chunk.level().dimension().id(host).as_deref() == Some(name)
    {
        settle(host, name, true);
    }
}

pub(crate) fn flush(host: &mut dyn ServerHost) {
    let name = host.dimension();
    settle(host, name, true);
}
