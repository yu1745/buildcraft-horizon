use super::{distiller, heat_exchange};
use crate::fluid::store::{self, Stored};
use crate::util::Pos;
use mod_api::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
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

const STOP: &str = "BcFactoryStop";
type Backups = BTreeMap<(&'static str, Pos), Compound>;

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

    // 非当前维度不能直接访问附件。未决事务的最终结果要等加载时与附件对账。
    fn collect(&self, current: &str, backups: &mut Backups) {
        let Some(codec) = &self.storage.codec else { return };
        let levels = self.levels.lock().unwrap();
        for (&name, level) in levels.iter() {
            if name == current { continue }
            for pos in &level.dirty {
                let Some(entry) = level.entries.get(pos) else { continue };
                let values = if entry.pending.is_empty() {
                    std::slice::from_ref(&entry.current)
                } else {
                    &entry.pending[..]
                };
                let encoded = values.iter().map(|v| (codec.encode)(v).map(Tag::Compound)).collect::<Result<Vec<_>, _>>();
                if let Ok(values) = encoded {
                    backups.entry((name, *pos)).or_default().insert(self.storage.name.into(), Tag::List(values));
                }
            }
        }
    }

    fn restore(&self, host: &mut dyn ServerHost, pos: Pos, data: &Compound) -> Result<(), ()> {
        let Some(Tag::List(values)) = data.get(&self.storage.name.into()) else { return Ok(()) };
        let codec = self.storage.codec.as_ref().ok_or(())?;
        let holder = Holder::BlockEntity(pos);
        let saved = self.storage.get_existing(host, holder).map_err(|_| ())?;
        let mut pending = Vec::new();
        for value in values {
            let Tag::Compound(nbt) = value else { return Err(()) };
            pending.push(Arc::new((codec.decode)(nbt).map_err(|_| ())?));
        }
        let mut entry = Entry { current: Arc::clone(pending.first().ok_or(())?), pending };
        entry.resolve(saved.as_ref(), true);
        if saved.as_ref() != Some(entry.current.as_ref()) {
            self.storage.set(host, holder, Arc::unwrap_or_clone(entry.current)).map_err(|_| ())?;
        }
        self.remove(host.dimension(), pos);
        Ok(())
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
    CRAFT.forget(name, chunk);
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
    CRAFT.settle(host, name, flush);
}

pub(crate) fn unwatch(host: &mut dyn ServerHost, chunk: ChunkRef) {
    let name = host.dimension();
    let at = chunk.pos();
    if CRAFT.owes(name, at) && chunk.level().dimension().id(host).as_deref() == Some(name) {
        CRAFT.settle(host, name, true);
    }
    if (STILLS.owes(name, at) || HEAT.owes(name, at) || TANKS.owes(name, at))
        && chunk.level().dimension().id(host).as_deref() == Some(name)
    {
        settle(host, name, true);
    }
}

pub(crate) fn flush(host: &mut dyn ServerHost) {
    let name = host.dimension();
    settle(host, name, true);
    let mut backups = Backups::new();
    TANKS.collect(name, &mut backups);
    STILLS.collect(name, &mut backups);
    HEAT.collect(name, &mut backups);
    POWER.collect(name, &mut backups);
    CRAFT.collect(name, &mut backups);
    // native_block_entity_write_key 要求 level_in_place。让原版 data 在目标维度写入，
    // 用网络 NBT 字节数组完整保留组件类型，同时避免把流体名等内容拼进命令。
    for ((dimension, pos @ [x, y, z]), data) in backups {
        let Some(level) = host.level(dimension) else { continue };
        if host.block_entity(level, pos).is_none() { continue }
        let Ok(bytes) = Tag::Compound(data).to_network_bytes() else { continue };
        let mut command = format!("execute in {dimension} run data merge block {x} {y} {z} {{{STOP}:[B;");
        for (i, byte) in bytes.iter().enumerate() {
            if i != 0 { command.push(','); }
            let _ = write!(command, "{}b", *byte as i8);
        }
        command.push_str("]}");
        let ok = host.commands().run_command(&command);
        crate::util::log(host, format_args!("WP17 停服写回 {dimension} {pos:?} 成功={ok}"));
    }
}

// 只在机器加载时消费一次。清除标记和恢复附件在同一事务内完成。
pub(super) fn restore(host: &mut dyn ServerHost, entity: BlockEntityRef, pos: Pos) {
    let Some(data) = entity.data(host) else { return };
    let Some(Tag::ByteArray(bytes)) = data.get(&STOP.into()) else { return };
    let Ok((Tag::Compound(backup), used)) = Tag::from_network_bytes(bytes, Some(64 * 1024 * 1024)) else { return };
    if used != bytes.len() { return }
    let result = host.transaction(|host, _| -> Result<(), ()> {
        TANKS.restore(host, pos, &backup)?;
        STILLS.restore(host, pos, &backup)?;
        HEAT.restore(host, pos, &backup)?;
        POWER.restore(host, pos, &backup)?;
        CRAFT.restore(host, pos, &backup)?;
        let clear = Compound::from([(STOP.into(), Tag::Byte(0))]);
        if entity.merge_data(host, clear) != Ok(true) { return Err(()) }
        Ok(())
    });
    crate::util::log(host, format_args!("WP17 停服恢复 {} {pos:?} 成功={}", host.dimension(), result.is_ok()));
}

// WP15 单独管理工作进度，流体仍由共用 TANKS 对账。
pub(super) static MINERS: Table<super::pump::State> = Table::new(&super::pump::STATE);
pub(super) fn miner_removed(name: &str, p: Pos) {
    MINERS.remove(name, p);
    TANKS.remove(name, p);
}
pub(super) fn miner_forget(name: Option<&str>, c: Option<[i32; 2]>) {
    MINERS.forget(name, c);
}
pub(crate) fn miner_save(h: &mut dyn ServerHost, flush: bool) {
    let name = h.dimension();
    MINERS.settle(h, name, flush);
}
pub(crate) fn miner_stop(h: &mut dyn ServerHost) {
    miner_save(h, true);
    let mut pending = Backups::new();
    MINERS.collect(h.dimension(), &mut pending);
    for ((dim, pos @ [x, y, z]), nbt) in pending {
        let Some(level) = h.level(dim) else { continue };
        if h.block_entity(level, pos).is_none() {
            continue;
        }
        let Ok(bytes) = Tag::Compound(nbt).to_network_bytes() else {
            continue;
        };
        let mut command =
            format!("execute in {dim} run data merge block {x} {y} {z} {{BcMinerStop:[B;");
        for (i, b) in bytes.iter().enumerate() {
            if i > 0 {
                command.push(',');
            }
            let _ = write!(command, "{}b", *b as i8);
        }
        command.push_str("]}");
        let ok = h.commands().run_command(&command);
        crate::util::log(h, format_args!("WP15 停服写回 {dim} {pos:?} 成功={ok}"));
    }
}
pub(super) fn miner_restore(h: &mut dyn ServerHost, e: BlockEntityRef, p: Pos) {
    restore(h, e, p);
    let Some(n) = e.data(h) else { return };
    let Some(Tag::ByteArray(b)) = n.get(&"BcMinerStop".into()) else {
        return;
    };
    let Ok((Tag::Compound(backup), used)) = Tag::from_network_bytes(b, Some(65536)) else {
        return;
    };
    if used != b.len() {
        return;
    }
    let ok = h
        .transaction(|h, _| -> Result<(), ()> {
            MINERS.restore(h, p, &backup)?;
            if e.merge_data(h, Compound::from([("BcMinerStop".into(), Tag::Byte(0))])) != Ok(true) {
                return Err(());
            }
            Ok(())
        })
        .is_ok();
    crate::util::log(h, format_args!("WP15 恢复 {p:?} 成功={ok}"));
}

pub(crate) fn miner_unwatch(h: &mut dyn ServerHost, chunk: ChunkRef) {
    let name = h.dimension();
    if MINERS.owes(name, chunk.pos())
        && chunk.level().dimension().id(h).as_deref() == Some(name)
    {
        miner_save(h, true);
    }
}

pub(super) static CRAFT: Table<super::workbench::logic::Charge> =
    Table::new(&super::workbench::power::STATE);

pub(super) fn remove_craft(name: &str, pos: Pos) {
    CRAFT.remove(name, pos);
}
