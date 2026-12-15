//! 采石场。电池和任务只写方块实体，能力事务不修改运行缓存。
mod collision;
pub mod construction;
pub mod items;
pub mod plan;
pub mod render;
pub mod world;
use std::sync::OnceLock;
static KEYS: OnceLock<[BlockKey; 2]> = OnceLock::new();
static PASS_KEYS: OnceLock<[BlockKey; 5]> = OnceLock::new();
static ITEM: OnceLock<ItemKey> = OnceLock::new();
use super::place;
use crate::{
    core::marker,
    energy::MjHandler,
    util::{self, NORMAL, SIDES, byte, long},
};
use mod_api::*;
use plan::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex};

const BLOCK: &str = "buildcraftbuilders:quarry";
const RAIL: &str = "buildcraftbuilders:frame";
const COLLISION: &str = "buildcraftbuilders:quarry_drill_collision";
struct Quarry;
struct QuarryEntity;
#[mod_api::horizon_part]
impl BlockPart for QuarryEntity {}
struct Port(BlockSide);
impl Port {
    fn data(&self, h: &dyn ServerHost) -> Compound {
        h.block_entity(self.0.level, self.0.pos)
            .and_then(|b| b.data(h))
            .unwrap_or_default()
    }
}
impl MjHandler for Port {
    fn amount(&self, h: &mut dyn ServerHost) -> i64 {
        long(&self.data(h), "Battery")
    }
    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        CAP
    }
    fn requested(&self, h: &mut dyn ServerHost) -> i64 {
        let d = self.data(h);
        if byte(&d, "Done") != 0 {
            0
        } else {
            CAP - long(&d, "Battery")
        }
    }
    fn can_insert(&self) -> bool {
        true
    }
    fn insert(&self, h: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let d = self.data(h);
        if byte(&d, "Done") != 0 {
            return 0;
        }
        let old = long(&d, "Battery");
        let add = micro.min(CAP - old);
        if add <= 0 {
            return 0;
        }
        let Some(be) = h.block_entity(self.0.level, self.0.pos) else {
            return 0;
        };
        if be
            .merge_data(
                h,
                Compound::from([
                    ("Battery".into(), Tag::Long(old + add)),
                    (
                        "Received".into(),
                        Tag::Long(long(&d, "Received").saturating_add(add)),
                    ),
                ]),
            )
            .unwrap_or(false)
        {
            add
        } else {
            0
        }
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    construction::register(r)?;
    let _ = items::CONTROL.set(r.item_key(crate::core::items::REDSTONE_CONTROL_MODULE));
    let _ = PASS_KEYS.set(
        [
            "minecraft:air",
            "minecraft:water",
            COLLISION,
            "minecraft:lava",
            "minecraft:bedrock",
        ]
        .map(|id| r.block_key(id)),
    );
    let b = r.block_key(BLOCK);
    let k = r.block_entity_type("quarry").blocks(&[BLOCK]).build();
    let _ = KEYS.set([b, r.block_key(RAIL)]);
    let item = r.item_key(BLOCK);
    let _ = ITEM.set(item);
    r.item_part(item, items::MachineItem);
    r.block_entity_capability_before_game(&ITEMS, &k, |_, _| {
        Some(Box::new(items::Outlet) as Box<dyn ResourceHandler<ItemResource>>)
    });
    r.block_part(b, Quarry);
    r.block_entity_part(&k, QuarryEntity)
        .map_err(|e| format!("{e:?}"))?;
    r.block_capability(&crate::energy::MJ, &b, |_, at, _, _| {
        Some(Box::new(Port(at)) as Box<dyn MjHandler>)
    });
    Ok(())
}
#[mod_api::horizon_part]
impl BlockPart for Quarry {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let f = super::architect::placement_facing(e.context.yaw);
        Some(l.state_with_property(e.state, "facing", SIDES[f as usize]))
    }
}
fn offset(p: P, dir: P) -> P {
    std::array::from_fn(|i| p[i] + dir[i])
}
fn init(h: &mut dyn ServerHost, l: LevelRef, at: P) -> Site {
    let f = util::property(h, l, at, "facing")
        .as_deref()
        .and_then(util::direction)
        .unwrap_or(2);
    let dir = NORMAL[f ^ 1];
    let back = offset(at, dir);
    let mut s = Site::default_at(at, dir);
    let markers = marker::saved::markers(h);
    let provider = markers
        .volume
        .connections()
        .iter()
        .find_map(|conn| {
            let area = conn.area()?;
            (area.contains(back)
                && !area.contains(at)
                && area.min[1] == at[1]
                && area.max[0] - area.min[0] >= 2
                && area.max[2] - area.min[2] >= 2)
                .then(|| conn.markers().first().copied())
                .flatten()
        })
        .unwrap_or(back);
    if let Some(a) = marker::area_at(h, provider)
        && a.max[0] - a.min[0] >= 2
        && a.max[2] - a.min[2] >= 2
        && a.min[1] == at[1]
    {
        s.lo = a.min;
        s.hi = a.max;
        s.hi[1] = s.hi[1].max(s.lo[1] + 4);
        marker::take_area(h, l, provider);
    }
    let (bottom, height) = l.height(h).unwrap_or((-64, 384));
    let top = bottom + height;
    if s.hi[1] >= top {
        let dy = s.hi[1] - s.lo[1];
        s.lo[1] -= dy;
        s.hi[1] -= dy;
    }
    s.floor = (s.hi[1] - 257).max(bottom);
    s
}
fn site(n: &Compound) -> Option<Site> {
    let Tag::IntArray(v) = n.get(&"Frame".into())? else {
        return None;
    };
    let &[x, y, z, a, b, c, floor] = v.as_slice() else {
        return None;
    };
    if !(2..=64).contains(&a.saturating_sub(x))
        || !(2..=64).contains(&c.saturating_sub(z))
        || !(4..=64).contains(&b.saturating_sub(y))
        || floor > y
        || floor < b.saturating_sub(257)
    {
        return None;
    }
    Some(Site {
        lo: [x, y, z],
        hi: [a, b, c],
        floor,
    })
}
fn output(h: &mut dyn ServerHost, l: LevelRef, at: P, stack: ItemStack) {
    if items::pipe(h, l, at, &stack) {
        return;
    }
    let mut count = stack.count();
    let resource = ItemResource::of(&stack);
    for (i, d) in NORMAL.into_iter().enumerate() {
        let Some(handler) = l.capability(h, &ITEMS, offset(at, d), Some(Direction::ALL[i ^ 1]))
        else {
            continue;
        };
        if let Ok(n) =
            h.transaction(|host, tx| Ok::<u32, ()>(handler.insert_any(host, tx, &resource, count)))
        {
            count = count.saturating_sub(n);
            if count == 0 {
                return;
            }
        }
    }
    let [x, y, z] = at.map(f64::from);
    if let Some(rest) = resource.to_stack(count) {
        let _ = l.spawn_item(h, x + 0.5, y + 1., z + 0.5, rest, 10);
    }
}
fn name(h: &dyn ServerHost, l: LevelRef, p: P) -> Option<(BlockState, String)> {
    let state = l.block_state(h, p)?;
    let mut id = h.block_state_string(state)?;
    if let Some(i) = id.find('[') {
        id.truncate(i)
    }
    Some((state, id))
}
fn pass(id: &str) -> bool {
    super::architect::is_air_name(id)
        || matches!(
            id,
            "minecraft:water" | "minecraft:bubble_column" | COLLISION
        )
}
fn set(h: &mut dyn ServerHost, l: LevelRef, p: P, id: &str) -> bool {
    let Some(state) = place::resolve_state(h, id) else {
        return false;
    };
    l.set_block(
        h,
        p,
        state,
        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::SUPPRESS_DROPS,
    )
    .unwrap_or(false)
}
#[derive(Default)]
struct Survey {
    cursor: i32,
    obstacles: BTreeSet<(i32, P)>,
}
impl Survey {
    fn next(
        &mut self,
        h: &dyn ServerHost,
        l: LevelRef,
        s: Site,
        at: P,
        limit: &mut usize,
    ) -> Option<Option<P>> {
        while let Some(p) = s.scan(self.cursor) {
            if *limit == 0 || !l.is_loaded(h, p) {
                return None;
            }
            *limit -= 1;
            let (_, id) = name(h, l, p)?;
            if !pass(&id) && id != "minecraft:lava" && !(id == RAIL && s.edge(p)) {
                let d = (0..3).map(|i| (at[i] - p[i]).pow(2)).sum();
                self.obstacles.insert((d, p));
            }
            self.cursor += 1;
        }
        Some(self.obstacles.first().map(|(_, p)| *p))
    }
}
struct Runtime {
    survey: Survey,
    frames: Arc<Vec<P>>,
    site: Site,
    repair: bool,
    rewind: Option<i32>,
    collision: Vec<P>,
}
type Key = (String, P);
static SITES: LazyLock<Mutex<BTreeMap<Key, Runtime>>> = LazyLock::new(Default::default);
fn select(
    h: &mut dyn ServerHost,
    l: LevelRef,
    at: P,
    s: Site,
    frames: &[P],
    w: &mut Work,
    limit: &mut usize,
    eff: i32,
    barriers: &mut Barriers,
    survey: &mut Survey,
) -> Option<()> {
    while *limit > 0 {
        *limit -= 1;
        let p = match w.phase {
            CLEAN => match survey.next(h, l, s, at, limit)? {
                Some(p) => p,
                None => {
                    w.phase = FRAME;
                    w.cursor = 0;
                    continue;
                }
            },
            FRAME | MINE => w.next_loaded(s, at, frames, |p| l.is_loaded(h, p))?,
            _ => return None,
        };
        if w.phase == MINE && barriers.blocked(s, p) {
            w.cursor += 1;
            continue;
        }
        let (state, id) = name(h, l, p)?;
        if w.phase == FRAME && id != RAIL && (pass(&id) || id == "minecraft:lava") {
            w.start(ADD, p, 24 * MJ);
            return Some(());
        }
        if pass(&id) || w.phase != MINE && ((id == RAIL && s.edge(p)) || id == "minecraft:lava") {
            if w.phase == CLEAN {
                survey.obstacles.pop_first();
            }
            w.cursor += 1;
            continue;
        }
        if !place::can_excavate(h, l, p) || h.block_states().destroy_speed(state)? < 0. {
            if w.phase != MINE {
                return None;
            }
            barriers.mark(s, p);
            w.cursor += 1;
            continue;
        }
        if w.phase == MINE {
            let d = distance(w.drill, p);
            if d >= 1. {
                w.start(MOVE, p, (20_000_000. * d) as i64);
                return Some(());
            }
        }
        w.start(
            BREAK,
            p,
            break_cost(h.block_states().destroy_speed(state)?, eff),
        );
        return Some(());
    }
    None
}
fn run(
    h: &mut dyn ServerHost,
    l: LevelRef,
    at: P,
    s: Site,
    frames: &[P],
    w: &mut Work,
    b: &mut i64,
    ench: Option<&Compound>,
    barriers: &mut Barriers,
    survey: &mut Survey,
) {
    let refund = w.refund.min(CAP - *b);
    w.refund -= refund;
    *b += refund;
    let mut left = budget(*b);
    let mut limit = 128;
    for i in 0..(4 * left / MAX).max(1) {
        if w.kind != 0 {
            let Some(p) = w.next_loaded(s, at, frames, |p| l.is_loaded(h, p)) else {
                return;
            };
            if w.kind == BREAK {
                let Some((state, id)) = name(h, l, p) else {
                    return;
                };
                if pass(&id)
                    || !place::can_excavate(h, l, p)
                    || h.block_states().destroy_speed(state).is_none_or(|d| d < 0.)
                {
                    w.finish(false);
                    return;
                }
                w.target = break_cost(
                    h.block_states().destroy_speed(state).unwrap_or(0.),
                    items::efficiency(ench),
                );
            }
            if !w.charge(b, &mut left, i) {
                return;
            }
            let ok = match w.kind {
                ADD => name(h, l, p).is_some_and(|(_, id)| {
                    let rail = if id == "minecraft:water" {
                        "buildcraftbuilders:frame[waterlogged=true]"
                    } else {
                        RAIL
                    };
                    (pass(&id) || id == "minecraft:lava") && set(h, l, p, rail)
                }),
                MOVE => {
                    w.drill = p;
                    true
                }
                _ => {
                    if let Some(drops) = items::excavate(h, l, p, ench) {
                        if w.phase == MINE {
                            for item in drops {
                                output(h, l, at, item)
                            }
                            w.mined += 1
                        }
                        true
                    } else {
                        false
                    }
                }
            };
            if ok && w.phase == CLEAN && survey.obstacles.first().is_some_and(|(_, q)| *q == p) {
                survey.obstacles.pop_first();
            }
            if ok && w.kind != MOVE && !(w.phase == FRAME && w.kind == BREAK) {
                w.cursor += 1
            }
            w.finish(ok);
        }
        if select(
            h,
            l,
            at,
            s,
            frames,
            w,
            &mut limit,
            items::efficiency(ench),
            barriers,
            survey,
        )
        .is_none()
        {
            break;
        }
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for QuarryEntity {
    fn pre_remove_side_effects(
        &self,
        l: &mut dyn LevelRandomHost,
        e: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        if l.state_property(e.state, "redstone_module") == Some("true")
            && let Some(key) = items::CONTROL.get()
        {
            e.drops.push(ItemStack::of(*key));
        }
    }
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(h) = side
            && let Some(l) = e.entity.level(&*h)
            && let Some(dim) = l.dimension().id(&*h)
            && let Some(at) = e.entity.position(&*h)
            && let Some(n) = e.entity.data(&*h)
            && byte(&n, "Done") == 0
            && let Some(s) = site(&n)
        {
            crate::chunkload::request(h, l, &dim, at, s.chunks());
        }
    }
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let at = e.pos;
        let n = &mut e.entity.nbt;
        let dim = h.dimension().to_owned();
        let mut w = match n.get(&"Work".into()) {
            Some(Tag::LongArray(v)) => {
                let Some(w) = Work::decode(v) else { return };
                w
            }
            _ => Work::default(),
        };
        let mut b = long(n, "Battery").clamp(0, CAP);
        // 尚未放下钻头时，没有碰撞需要跟随玩家。保留首次加载的申请、
        // 退款和缺架处理，普通断电刻不再进入宿主查世界、时钟、框架或属性。
        if w.phase < MINE
            && w.kind != 0
            && b == 0
            && w.refund == 0
            && SITES
                .lock()
                .is_ok_and(|sites| sites.get(&(dim.clone(), at)).is_some_and(|r| !r.repair))
        {
            return;
        }
        let Some(l) = h.level(&dim) else { return };
        let s = site(n).unwrap_or_else(|| init(h, l, at));
        let (frames, repair, first, rewind) = {
            let Ok(mut sites) = SITES.lock() else { return };
            let first = !sites.contains_key(&(dim.clone(), at));
            let r = sites.entry((dim.clone(), at)).or_insert_with(|| Runtime {
                site: s,
                survey: Survey::default(),
                repair: false,
                rewind: None,
                collision: collision::previous(n).collect(),
                frames: Arc::new(s.frames(at)),
            });
            if r.site != s {
                r.site = s;
                r.frames = Arc::new(s.frames(at));
            }
            (
                r.frames.clone(),
                std::mem::take(&mut r.repair),
                first,
                r.rewind.take(),
            )
        };
        if first {
            world::watch(&dim, at, s);
        }
        let before = w.clone();
        let rescan = w.phase >= MINE && rewind.is_some_and(|i| i < w.cursor);
        if rescan {
            w.finish(false);
            w.phase = MINE;
            let i = rewind.unwrap_or_default();
            // 遮挡位不含高度。已完工的列可能在新方块下方才遇到基岩。
            w.cursor = if n.contains_key(&"Barriers".into()) {
                0
            } else {
                i
            };
        }
        if repair && w.phase >= FRAME {
            w.finish(false);
            w.phase = FRAME;
            w.cursor = 0;
        }
        if (first || repair || rescan && before.phase == DONE) && w.phase != DONE {
            crate::chunkload::request(h, l, &dim, at, s.chunks());
        }
        let reconcile = first || (w.phase >= MINE && l.game_time(h).unwrap_or(0) % 5 == 0);
        if w.kind != 0 && b == 0 && w.refund == 0 || w.phase == DONE {
            if reconcile && w.phase >= MINE && collision::update(h, l, at, n, s, &w) {
                *e.reply = BlockEntityTickReply::Changed;
            }
            return;
        }
        let powered = util::property(h, l, at, "redstone_module").as_deref() != Some("true")
            || l.has_neighbor_signal(h, at);
        let start = b;
        let mut barriers = match n.remove(&"Barriers".into()) {
            Some(Tag::LongArray(v)) if !repair && !(rescan && w.cursor == 0) && v.len() <= 64 => {
                Barriers(v)
            }
            _ => Barriers::default(),
        };
        let key = (dim.clone(), at);
        let mut survey = if w.phase == CLEAN {
            SITES
                .lock()
                .ok()
                .and_then(|mut map| map.get_mut(&key).map(|r| std::mem::take(&mut r.survey)))
                .unwrap_or_default()
        } else {
            Survey::default()
        };
        // 即使近期目标在主机旁，远端掉出驻留区也要保持整台机器的游标。
        if powered && s.first_missing(|p| l.is_loaded(h, p)).is_none() {
            run(
                h,
                l,
                at,
                s,
                &frames,
                &mut w,
                &mut b,
                items::enchant(n),
                &mut barriers,
                &mut survey,
            );
        }
        if w.phase == CLEAN
            && let Ok(mut map) = SITES.lock()
            && let Some(r) = map.get_mut(&key)
        {
            r.survey = survey;
        }
        items::achievements(
            h,
            l,
            n,
            s,
            at,
            w.phase == DONE && before.phase != DONE,
            budget(start) == MAX && b < start,
        );
        if w.phase == DONE && (before.phase != DONE || rescan || repair) {
            crate::chunkload::release(h, &dim, at);
        }
        if !barriers.0.is_empty() {
            n.insert("Barriers".into(), Tag::LongArray(barriers.0));
        }
        let moved = w.head().map(|x| x.floor() as i32) != before.head().map(|x| x.floor() as i32);
        let hitboxes = (w.phase >= MINE || before.phase >= MINE)
            && (moved || reconcile || before.phase != w.phase)
            && collision::update(h, l, at, n, s, &w);
        if w != before || hitboxes || !n.contains_key(&"Work".into()) {
            n.insert(
                "Frame".into(),
                Tag::IntArray([s.lo.to_vec(), s.hi.to_vec(), vec![s.floor]].concat()),
            );
            n.insert("Work".into(), Tag::LongArray(w.encode()));
            n.insert("Battery".into(), Tag::Long(b));
            n.insert("Done".into(), Tag::Byte((w.phase == DONE) as i8));
            *e.reply = BlockEntityTickReply::Changed;
            let view = Tag::LongArray(render::snapshot(&w));
            if n.get(&"View".into()) != Some(&view) {
                n.insert("View".into(), view);
                h.block_entity_sync(at);
            }
        }
    }
    fn block_entity_client_ticks(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityClientTicksEvent<'_>,
    ) {
        e.ticks = true;
    }
    fn block_entity_client_tick(
        &self,
        _: &mut dyn ClientHost,
        e: &mut BlockEntityClientTickEvent<'_>,
    ) {
        render::tick(e)
    }
    fn block_entity_submit(&self, _: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        render::submit(e)
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        render::bounds(e)
    }
    fn block_entity_view_distance(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityViewDistanceEvent<'_>,
    ) {
        e.distance = 256.;
    }
    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        for key in ["Frame", "View"] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                tag.insert(key.into(), v.clone());
            }
        }
        Some(tag)
    }
}

/// 只读验收接口，所有数值来自已落盘格式，不从运行缓存推断。
pub fn report(h: &dyn ServerHost, at: P) -> String {
    let Some(l) = h.level(h.dimension()) else {
        return "no-level".into();
    };
    if !l.is_loaded(h, at) {
        return "unloaded".into();
    }
    let Some(n) = h.block_entity(l, at).and_then(|b| b.data(h)) else {
        return "absent".into();
    };
    let Some(s) = site(&n) else {
        return "no-site".into();
    };
    let Some(Tag::LongArray(a)) = n.get(&"Work".into()) else {
        return "no-task".into();
    };
    let Some(w) = Work::decode(a) else {
        return "invalid".into();
    };
    let missing = s
        .first_missing(|p| l.is_loaded(h, p))
        .map(|c| c.to_vec())
        .unwrap_or_default();
    format!(
        "missing={missing:?} lo={:?} hi={:?} floor={} phase={} cursor={} kind={} drill={:?} dest={:?} power={} target={} reserved={} spent={} refund={} battery={} received={} mined={} efficiency={} collision={}",
        s.lo,
        s.hi,
        s.floor,
        w.phase,
        w.cursor,
        w.kind,
        w.drill,
        w.dest,
        w.power,
        w.target,
        w.reserved,
        w.spent,
        w.refund,
        long(&n, "Battery"),
        long(&n, "Received"),
        w.mined,
        items::efficiency(items::enchant(&n)),
        collision::previous(&n).count()
    )
}

/// 仅用于实机制造强制加载失败。只释放本机的 WP19 认领，不触碰工作状态和世界方块。
pub fn debug_release(h: &mut dyn ServerHost, at: P) -> Result<String, String> {
    let dim = h.dimension().to_owned();
    let level = h.level(&dim).ok_or("no level")?;
    if !level.is_loaded(h, at)
        || !level
            .block_state(h, at)
            .is_some_and(|b| KEYS.get().is_some_and(|keys| keys[0] == b.block()))
    {
        return Err("not a loaded quarry".into());
    }
    crate::chunkload::release(h, &dim, at);
    Ok("released quarry claims".into())
}
