//! 井管机器共用注册、分维度工作队列及状态附件。工作队列只保留可重建的搜索图、
//! 上次显示值和只读跟踪记录。服务端 tick 期间移出整棵位置索引，避免宿主写方块重入死锁。
mod fill;
mod gate;
use gate::GATE;
mod shaft;
mod well;
use well::WELL;
mod click;
pub use click::click;
pub mod logic;
pub mod render;
use super::hot::{self, MINERS};
use crate::{
    energy::MjHandler,
    fluid::store::{self, GameStack, MachineSpec, TankSpec},
    util::Pos,
};
pub(super) use logic::{Cell, Fluid, Graph, State, WATER, near, renewable};
use mod_api::*;
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex, OnceLock},
};
const PUMP: &str = "buildcraftfactory:pump";
const TUBE: &str = "buildcraftfactory:tube";
const AIR: &str = "minecraft:air";

static KEYS: OnceLock<[BlockKey; 5]> = OnceLock::new();
pub(super) static STATE: AttachmentType<State> = AttachmentType {
    namespace: "buildcraftfactory",
    name: "miner_state",
    default: State::default,
    copy_on_death: false,
    sync: false,
    codec: Some(AttachmentCodec {
        encode: |s| Ok(Compound::from([("Work".into(), Tag::LongArray(s.pack()))])),
        decode: |d| {
            Ok(match d.get(&"Work".into()) {
                Some(Tag::LongArray(v)) => State::unpack(v),
                _ => State::default(),
            })
        },
    }),
};
struct Receiver(Pos, bool);
impl MjHandler for Receiver {
    fn amount(&self, h: &mut dyn ServerHost) -> i64 {
        MINERS.read(h, self.0).energy
    }
    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        if self.1 { 500_000_000 } else { 50_000_000 }
    }
    fn pulsed(&self) -> bool {
        !self.1
    }
    fn insert(&self, h: &mut dyn ServerHost, _: &Transaction, n: i64) -> i64 {
        let mut s = (*MINERS.read(h, self.0)).clone();
        let got = s.receive(self.capacity(h), n);
        if got > 0 && MINERS.external(h, self.0, s).is_some() {
            got
        } else {
            0
        }
    }
}
#[derive(Default)]
struct Job {
    awarded: u8,
    cleared: u16,
    controlled: Option<bool>,
    outlets: Option<u8>,
    well: bool,
    gate: bool,
    fill: fill::Fill,
    graph: Graph,
    started: bool,
    retry: i64,
    visual: Option<(i32, i32)>,
    trace: std::collections::VecDeque<(i64, Pos)>,
}
impl Job {
    fn record(&mut self, t: i64, q: Pos) {
        if self.trace.len() == 16 {
            self.trace.pop_front();
        }
        self.trace.push_back((t, q));
    }
}
type Jobs = BTreeMap<Pos, Job>;
static CLEANUP: LazyLock<Mutex<BTreeMap<String, Vec<(Pos, bool)>>>> = LazyLock::new(Default::default);
static UNLOADS: LazyLock<Mutex<BTreeMap<String, ([i32; 2], u64)>>> =
    LazyLock::new(Default::default);
static JOBS: LazyLock<Mutex<BTreeMap<String, Jobs>>> = LazyLock::new(Default::default);
fn add(name: &str, p: Pos, b: BlockKey) {
    let mut jobs = JOBS.lock().unwrap();
    let job = jobs.entry(name.into()).or_default().entry(p).or_default();
    let k = KEYS.get().unwrap();
    job.well = b == k[3];
    job.gate = b == k[4];
}
struct Entity;
#[mod_api::horizon_part]
impl BlockPart for Entity {}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(h) = side
            && let Some(p) = e.entity.position(h)
            && let Some(name) = e.entity.level(h).and_then(|l| l.dimension().id(h))
        {
            hot::miner_restore(h, e.entity, p);
            if let Some(l) = e.entity.level(h) {
                if let Some(b) = l.block(h, p) {
                    add(&name, p, b);
                }
            }
        }
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        if e.state.block() == KEYS.get().unwrap()[4] {
            gate::draw(e)
        } else {
            render::submit(h, e)
        }
    }
    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut n = Compound::new();
        for key in ["Len", "Power", "Closed"] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                n.insert(key.into(), v.clone());
            }
        }
        (!n.is_empty()).then_some(n)
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        e.bounds[3..].fill(f32::INFINITY);
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let b = r.block_key(PUMP);
    for id in [PUMP, WELL, GATE] {
        let item = r.item_key(id);
        r.item_part(item, Placed);
    }
    for id in [PUMP, WELL] {
        let key = r.block_key(id);
        r.block_capability(&crate::statement::HAS_WORK, &key, |_, at, _, _| {
            Some(Box::new(Work(at.pos)) as Box<dyn crate::statement::Work>)
        });
    }
    let _ = KEYS.set([
        b,
        r.block_key(TUBE),
        r.block_key(AIR),
        r.block_key(WELL),
        r.block_key(GATE),
    ]);
    let mut fluids = vec![
        (r.block_key(WATER), WATER),
        (r.block_key("minecraft:lava"), "minecraft:lava"),
    ];
    for f in crate::fluid::table::FLUIDS {
        let id: Fluid = Box::leak(f.id().into_boxed_str());
        // 喷柱油与井下原油同属一种 FluidType。分开记会在第一桶归一为原油后卡住液泵。
        fluids.push((r.block_key(id), crate::fluid::table::stored_id(id)));
    }
    let _ = FLUIDS_BY_BLOCK.set(fluids);
    let g = r.block_key(GATE);
    let kg = r.block_entity_type("flood_gate").blocks(&[GATE]).build();
    r.block_entity_part(&kg, Entity)
        .map_err(|e| format!("{e:?}"))?;
    store::declare(
        r,
        kg,
        g,
        MachineSpec::new(vec![TankSpec::new("tank", 2000)]),
    );
    let w = r.block_key(WELL);
    let kw = r.block_entity_type("mining_well").blocks(&[WELL]).build();
    r.block_entity_part(&kw, Entity)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(w, well::Block);
    r.block_capability(&crate::energy::MJ, &w, |_, at, _, _| {
        Some(Box::new(Receiver(at.pos, true)) as Box<dyn MjHandler>)
    });
    let k = r.block_entity_type("pump").blocks(&[PUMP]).build();
    r.block_entity_part(&k, Entity)
        .map_err(|e| format!("{e:?}"))?;
    store::declare(
        r,
        k,
        b,
        MachineSpec::new(vec![TankSpec::new("tank", 16000).io(false, true)]),
    );
    r.block_capability(&crate::energy::MJ, &b, |_, at, _, _| {
        Some(Box::new(Receiver(at.pos, false)) as Box<dyn MjHandler>)
    });
    Ok(())
}
pub fn changed(name: &str, p: Pos, old: BlockState, new: BlockState) {
    let Some(&[b, _, _, w, g]) = KEYS.get() else {
        return;
    };
    if let Some(level) = JOBS.lock().unwrap().get_mut(name)
        && !level.is_empty()
    {
        if let Some(job) = level.get_mut(&p) {
            job.controlled = None;
        }
        if old.block() != new.block() {
            for side in 0..6 {
                if let Some(job) = level.get_mut(&near(p, side)) {
                    job.outlets = None;
                }
            }
            // 同列事件只唤醒已停止的井。正在做功时以目标格的实时读取为准。
            for (at, job) in
                level.range_mut([p[0], p[1] + 1, i32::MIN]..=[p[0], p[1] + 256, i32::MAX])
            {
                if at[2] == p[2] && job.well {
                    job.retry = 0;
                }
            }
        }
    }
    if old.block() == new.block() {
        return;
    }
    // 先铺管、后放机器时，管原来的连接掩码还不包含新机器所在面。
    if [b, w, g].contains(&old.block()) || [b, w, g].contains(&new.block()) {
        for side in 0..6 {
            let q = near(p, side);
            if crate::transport::kind_at_level(name, q).is_some() {
                crate::transport::recheck(name, q);
            }
        }
    }
    if [b, w, g].contains(&old.block()) {
        hot::miner_removed(name, p);
        CLEANUP
            .lock()
            .unwrap()
            .entry(name.into())
            .or_default()
            .push((p, old.block() != g));
        if let Some(m) = JOBS.lock().unwrap().get_mut(name) {
            m.remove(&p);
        }
    }
    if [b, w, g].contains(&new.block()) {
        add(name, p, new.block())
    }
}
pub fn forget(name: Option<&str>, c: Option<[i32; 2]>) {
    hot::miner_forget(name, c);
    if c.is_none() {
        let mut m = UNLOADS.lock().unwrap();
        if let Some(n) = name {
            m.remove(n);
        } else {
            m.clear()
        }
    }
    let mut cleanup = CLEANUP.lock().unwrap();
    match name {
        None => cleanup.clear(),
        Some(n) => {
            if let Some(v) = cleanup.get_mut(n) {
                v.retain(|(p, _)| c.is_some_and(|c| c != [p[0] >> 4, p[2] >> 4]))
            }
        }
    }
    let mut all = JOBS.lock().unwrap();
    let Some(n) = name else {
        all.clear();
        return;
    };
    let Some(c) = c else {
        all.remove(n);
        return;
    };
    if let Some(m) = all.get_mut(n) {
        let before = m.len();
        m.retain(|p, _| [p[0] >> 4, p[2] >> 4] != c);
        if m.len() < before {
            let mut map = UNLOADS.lock().unwrap();
            let e = map.entry(n.into()).or_default();
            e.0 = c;
            e.1 += 1;
        }
    }
}
fn set(h: &mut dyn ServerHost, l: LevelRef, p: Pos, id: &str) -> bool {
    let Some(s) = crate::builders::place::resolve_state(h, id) else {
        return false;
    };
    l.set_block(
        h,
        p,
        s,
        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::SUPPRESS_DROPS,
    )
    .unwrap_or(false)
}
static FLUIDS_BY_BLOCK: OnceLock<Vec<(BlockKey, Fluid)>> = OnceLock::new();
fn cell(h: &dyn ServerHost, l: LevelRef, p: Pos) -> Cell {
    if !l.is_loaded(h, p) {
        return Cell::Missing;
    }
    let Some(st) = l.block_state(h, p) else {
        return Cell::Missing;
    };
    let b = st.block();
    let keys = KEYS.get().unwrap();
    if b == keys[1] {
        return Cell::Tube;
    }
    if b == keys[2] {
        return Cell::Air;
    }
    if let Some(&(_, f)) = FLUIDS_BY_BLOCK
        .get()
        .unwrap()
        .iter()
        .find(|(key, _)| *key == b)
    {
        return if st
            .property(&h.block_states(), "level")
            .ok()
            .flatten()
            .is_some_and(|s| s != "0")
        {
            Cell::Flow(f)
        } else {
            Cell::Source(f)
        };
    }
    if h.block_states().replaceable(st) == Some(true) {
        Cell::Soft
    } else {
        Cell::Solid
    }
}
fn resize(h: &mut dyn ServerHost, l: LevelRef, p: Pos, s: &mut State, len: i32) -> bool {
    let (remove, add) = logic::tubes(s.len, len);
    for depth in remove {
        let q = [p[0], p[1] - depth, p[2]];
        if cell(h, l, q) == Cell::Tube {
            set(h, l, q, AIR);
        }
    }
    for depth in add {
        let q = [p[0], p[1] - depth, p[2]];
        let c = cell(h, l, q);
        if !c.pass() || (c != Cell::Tube && !set(h, l, q, TUBE)) {
            s.len = depth - 1;
            return false;
        }
    }
    s.len = len;
    true
}
fn stack(h: &mut dyn ServerHost, p: Pos) -> Option<GameStack> {
    hot::TANKS
        .read(h, p)
        .tanks
        .first()
        .and_then(|(_, v)| v.clone())
}
fn step(h: &mut dyn ServerHost, l: LevelRef, p: Pos, j: &mut Job, s: &mut State, time: i64) {
    let held = stack(h, p);
    if j.graph.ready && j.graph.sources.is_empty() && time < j.retry && held.is_none() {
        return;
    }
    let amount = held.as_ref().map_or(0, |v| v.amount);
    let g = &mut j.graph;
    if !j.started || (g.ready && g.sources.is_empty() && time >= j.retry) {
        let previous = held
            .as_ref()
            .and_then(|v| {
                FLUIDS_BY_BLOCK
                    .get()?
                    .iter()
                    .find(|(_, id)| *id == v.fluid.0)
                    .map(|a| a.1)
            })
            .unwrap_or(g.fluid);
        g.begin(p, previous);
        j.started = true;
        j.retry = time + 30;
    }
    if !g.ready {
        let bottom = l.height(h).unwrap_or((-64, 384)).0;
        g.advance(bottom, &|q| cell(h, l, q), crate::fluid::table::is_gas);
    }
    let mut produced = false;
    if g.ready {
        s.target = g.sources.last().copied();
        let len = if s.target.is_some() {
            p[1] - g.shaft[1]
        } else {
            0
        };
        if resize(h, l, p, s, len)
            && amount <= 8000
            && (s.energy > 0 || s.progress >= 10_000_000)
            && let Some(q) = s.target
            && l.is_loaded(h, q)
            && s.work(10_000_000)
        {
            let read = |q| cell(h, l, q);
            if read(q) != Cell::Source(g.fluid) || !g.connected(q, &read) {
                g.sources.pop();
            } else if held.as_ref().is_none_or(|v| v.fluid.0 == g.fluid) {
                let keep = logic::replacement(
                    Cell::Source(g.fluid),
                    g.infinite,
                    g.infinite && renewable(q, &read),
                ) == Some(Cell::Source(WATER));
                if keep || set(h, l, q, AIR) {
                    let liquid = GameStack {
                        fluid: store::FluidId::new(g.fluid),
                        amount: amount + 1000,
                        components: None,
                    };
                    store::produced(
                        h,
                        p,
                        store::Stored {
                            tanks: vec![("tank".into(), Some(liquid))],
                        },
                    );
                    grant(
                        h,
                        l,
                        p,
                        &mut j.awarded,
                        1,
                        "buildcraftfactory:draining_the_world",
                    );
                    if g.fluid == "buildcraftenergy:oil" {
                        grant(h, l, p, &mut j.awarded, 2, "buildcraftfactory:oil_platform");
                    }
                    produced = true;
                    s.finish();
                    // 与 trace 同步移位。在世界下一次流体更新前读取真实方块。
                    let air = l.block(h, q) == Some(KEYS.get().unwrap()[2]);
                    j.cleared = (j.cleared << 1) | u16::from(air);
                    if j.trace.len() == 16 {
                        j.trace.pop_front();
                    }
                    j.trace.push_back((time, q));
                    if !keep {
                        g.sources.pop();
                    }
                }
            } else if time >= j.retry {
                j.started = false;
            }
            s.target = g.sources.last().copied();
            if s.target.is_none() {
                resize(h, l, p, s, 0);
            }
        }
    }
    if !(produced || held.is_some()) {
        return;
    }
    // 仅缓存邻居存在流体能力的面。每次传输重新取能力，保留事务回滚语义。
    if j.outlets.is_none() || (time + p[0] as i64 + 7 * p[2] as i64).rem_euclid(64) == 0 {
        let mut mask = 0;
        for i in 0..6 {
            // 相邻泵也会暴露流体能力，但其罐只能排出，永远不能接收。
            let q = near(p, i);
            if l.block(h, q) == Some(KEYS.get().unwrap()[0]) {
                continue;
            }
            if l.capability(h, &FLUIDS, q, Some(Direction::ALL[i ^ 1]))
                .is_some()
            {
                mask |= 1 << i
            }
        }
        j.outlets = Some(mask);
    }
    let mask = j.outlets.unwrap_or_default();
    if mask == 0 {
        return;
    }
    let Some(from) = l.capability(h, &FLUIDS, p, None) else {
        return;
    };
    for i in 0..6 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let n = from.amount(h, 0);
        if n == 0 {
            break;
        }
        if let Some(to) = l.capability(h, &FLUIDS, near(p, i), Some(Direction::ALL[i ^ 1])) {
            let _ = h.transaction(|h, tx| move_resources(h, &from, &to, |_| true, n, tx));
        }
    }
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, name: &str) {
    let remove = CLEANUP.lock().unwrap().remove(name).unwrap_or_default();
    for (mut p, shaft) in remove {
        if !shaft {
            continue;
        }
        for _ in 0..384 {
            p = near(p, 0);
            if cell(h, l, p) != Cell::Tube || !set(h, l, p, AIR) {
                break;
            }
        }
    }
    let Some(mut jobs) = JOBS.lock().unwrap().remove(name) else {
        return;
    };
    let time = l.game_time(h).unwrap_or(0);
    hot::miner_save(h, false);
    for (&p, j) in &mut jobs {
        let before = MINERS.read(h, p);
        let mut s = (*before).clone();
        if !j.gate
            && *j.controlled.get_or_insert_with(|| {
                crate::util::property(h, l, p, "redstone_module").as_deref() == Some("true")
            })
            && !l.has_neighbor_signal(h, p)
        {
            continue;
        }
        if j.gate {
            gate::step(h, l, p, j, &mut s, time);
            if j.visual != Some((0, s.closed as i32))
                && let Some(be) = h.block_entity(l, p)
                && be.merge_data(
                    h,
                    Compound::from([("Closed".into(), Tag::Int(s.closed as i32))]),
                ) == Ok(true)
            {
                j.visual = Some((0, s.closed as i32));
            }
            if s != *before {
                MINERS.put(h.dimension(), p, s);
            }
            continue;
        }
        if j.well {
            well::step(h, l, p, j, &mut s, time);
        } else {
            step(h, l, p, j, &mut s, time);
        }
        let key = (
            s.len,
            (s.energy * 15 / if j.well { 500_000_000 } else { 50_000_000 }) as i32,
        );
        if j.visual != Some(key)
            && (time % 10 == 0 || j.visual.map(|v| v.0) != Some(s.len))
            && let Some(be) = h.block_entity(l, p)
        {
            let n = Compound::from([
                ("Len".into(), Tag::Int(key.0)),
                ("Power".into(), Tag::Int(key.1)),
            ]);
            if be.merge_data(h, n) == Ok(true) {
                j.visual = Some(key);
            }
        }
        if s != *before {
            MINERS.put(h.dimension(), p, s);
        }
    }
    // 本轮挖掘可能拆掉同维度另一台机器，不能把刚删除的工作项重新插回。
    if let Some(dead) = CLEANUP.lock().unwrap().get(name) {
        for (q, _) in dead {
            jobs.remove(q);
            hot::miner_removed(name, *q);
        }
    }
    let flush = time % 20 == 0;
    hot::miner_save(h, flush);
    if !jobs.is_empty() {
        JOBS.lock()
            .unwrap()
            .entry(name.into())
            .or_default()
            .append(&mut jobs);
    }
}
pub fn debug(h: &mut dyn ServerHost, p: Pos) -> Result<String, String> {
    let l = h.level(h.dimension()).ok_or("维度")?;
    if !l.block(h, p).is_some_and(|b| {
        KEYS.get()
            .is_some_and(|k| b == k[0] || b == k[3] || b == k[4])
    }) {
        return Err("未找到机器".into());
    }
    let s = MINERS.read(h, p);
    let [x, y, z] = s.target.unwrap_or(p);
    let (cleared, trace) = JOBS
        .lock()
        .unwrap()
        .get(h.dimension())
        .and_then(|m| m.get(&p))
        .map(|j| {
            let trace = j.trace
                .iter()
                .map(|(t, [x, y, z])| format!("{t}:{x},{y},{z}"))
                .collect::<Vec<_>>()
                .join("/");
            (j.cleared, trace)
        })
        .unwrap_or_default();
    let saved = STATE
        .get_existing(h, Holder::BlockEntity(p))
        .ok()
        .flatten()
        .unwrap_or_default();
    let unloaded = UNLOADS
        .lock()
        .unwrap()
        .get(h.dimension())
        .filter(|v| v.0 == [p[0] >> 4, p[2] >> 4])
        .map_or(0, |v| v.1);
    Ok(format!(
        "saved={} unloads={unloaded} energy={} progress={} paid={} received={} operations={} len={} target={x},{y},{z} time={} open={} cleared={cleared} trace={trace}",
        saved.progress,
        s.energy,
        s.progress,
        s.paid,
        s.received,
        s.operations,
        s.len,
        l.game_time(h).unwrap_or(0),
        fill::OPEN ^ s.closed
    ))
}
struct Placed;
#[mod_api::horizon_part]
impl ItemPart for Placed {
    fn on_block_placed_by(&self, h: &mut dyn ServerHost, e: &mut OnBlockPlacedByEvent<'_>) {
        if let Some(owner) = e.placer.and_then(|pl| pl.name(h))
            && let Some(l) = h.level(h.dimension())
            && let Some(be) = h.block_entity(l, e.pos)
        {
            let _ = be.merge_data(
                h,
                Compound::from([("Owner".into(), Tag::String(owner.as_str().into()))]),
            );
        }
    }
}
struct Work(Pos);
impl crate::statement::Work for Work {
    fn has_work(&self, h: &mut dyn ServerHost) -> bool {
        MINERS.read(h, self.0).target.is_some()
    }
}
pub fn protect(h: &dyn ServerHost, mut p: Pos) -> Flow {
    let Some(l) = h.level(h.dimension()) else {
        return Flow::Continue;
    };
    let Some(&[b, tube, _, well, _]) = KEYS.get() else {
        return Flow::Continue;
    };
    if l.block(h, p) != Some(tube) {
        return Flow::Continue;
    }
    for _ in 0..384 {
        p[1] += 1;
        let Some(key) = l.block(h, p) else { break };
        if key == b || key == well {
            return Flow::Cancel;
        }
        if key != tube {
            break;
        }
    }
    Flow::Continue
}
fn grant(h: &mut dyn ServerHost, l: LevelRef, p: Pos, done: &mut u8, bit: u8, id: &str) {
    if *done & bit != 0 {
        return;
    }
    let Some(owner) = h
        .block_entity(l, p)
        .and_then(|e| e.data(h))
        .and_then(|n| crate::util::text(&n, "Owner"))
    else {
        *done |= bit;
        return;
    };
    if crate::energy::advance::grant(h, &owner, id) {
        *done |= bit;
    }
}
