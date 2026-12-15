//! 采石场。电池和任务只写方块实体，能力事务不修改运行缓存。
pub mod plan;
use super::place;
use crate::{
    core::marker,
    energy::MjHandler,
    util::{self, NORMAL, SIDES, byte, long},
};
use mod_api::*;
use plan::*;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

const BLOCK: &str = "buildcraftbuilders:quarry";
const RAIL: &str = "buildcraftbuilders:frame";
const COLLISION: &str = "buildcraftbuilders:quarry_drill_collision";
struct Quarry;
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
    let b = r.block_key(BLOCK);
    let k = r.block_entity_type("quarry").blocks(&[BLOCK]).build();
    r.block_part(b, Quarry);
    r.block_entity_part(&k, Quarry)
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
    if let Some(a) = marker::area_at(h, back)
        && a.max[0] - a.min[0] >= 2
        && a.max[2] - a.min[2] >= 2
        && a.min[1] == at[1]
    {
        s.lo = a.min;
        s.hi = a.max;
        s.hi[1] = s.hi[1].max(s.lo[1] + 4);
        marker::take_area(h, l, back);
    }
    let (bottom, top) = if h.dimension() == "minecraft:overworld" {
        (-64, 320)
    } else {
        (0, 256)
    };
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
struct Runtime {
    frames: Arc<Vec<P>>,
    site: Site,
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
) -> Option<()> {
    while *limit > 0 {
        *limit -= 1;
        let p = match w.phase {
            CLEAN => match s.scan(w.cursor) {
                Some(p) => p,
                None => {
                    w.phase = FRAME;
                    w.cursor = 0;
                    continue;
                }
            },
            FRAME => match frames.get(w.cursor as usize) {
                Some(p) => *p,
                None => {
                    w.phase = MINE;
                    w.cursor = 0;
                    w.drill = s.initial(at);
                    continue;
                }
            },
            MINE => match s.cell(at, w.cursor) {
                Some(p) => p,
                None => {
                    w.phase = DONE;
                    return None;
                }
            },
            _ => return None,
        };
        if !l.is_loaded(h, p) {
            return None;
        }
        let (state, id) = name(h, l, p)?;
        if w.phase == FRAME && id != RAIL && (pass(&id) || id == "minecraft:lava") {
            w.start(ADD, p, 24 * MJ);
            return Some(());
        }
        if pass(&id) || w.phase != MINE && ((id == RAIL && s.edge(p)) || id == "minecraft:lava") {
            w.cursor += 1;
            continue;
        }
        if !place::can_excavate(h, l, p) || h.block_states().destroy_speed(state)? < 0. {
            if w.phase != MINE {
                return None;
            }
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
            break_cost(h.block_states().destroy_speed(state)?, 0),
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
) {
    let refund = w.refund.min(CAP - *b);
    w.refund -= refund;
    *b += refund;
    let mut left = budget(*b);
    let mut limit = 128;
    for i in 0..(4 * left / MAX).max(1) {
        if w.kind != 0 {
            let p = w.dest;
            if !l.is_loaded(h, p) {
                return;
            }
            if !w.charge(b, &mut left, i) {
                return;
            }
            let ok = match w.kind {
                ADD => {
                    name(h, l, p).is_some_and(|(_, id)| pass(&id) || id == "minecraft:lava")
                        && set(h, l, p, RAIL)
                }
                MOVE => {
                    w.drill = p;
                    true
                }
                _ => {
                    if let Some(drops) = place::excavate(h, l, p) {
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
            if ok && w.kind != MOVE && !(w.phase == FRAME && w.kind == BREAK) {
                w.cursor += 1
            }
            w.finish(ok);
        }
        if select(h, l, at, s, frames, w, &mut limit).is_none() {
            break;
        }
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Quarry {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let at = e.pos;
        let n = &mut e.entity.nbt;
        let dim = h.dimension().to_owned();
        let Some(l) = h.level(&dim) else { return };
        let s = site(n).unwrap_or_else(|| init(h, l, at));
        let frames = {
            let Ok(mut sites) = SITES.lock() else { return };
            let r = sites.entry((dim, at)).or_insert_with(|| Runtime {
                site: s,
                frames: Arc::new(s.frames(at)),
            });
            if r.site != s {
                r.site = s;
                r.frames = Arc::new(s.frames(at));
            }
            r.frames.clone()
        };
        let mut w = match n.get(&"Work".into()) {
            Some(Tag::LongArray(v)) => {
                let Some(w) = Work::decode(v) else { return };
                w
            }
            _ => Work::default(),
        };
        let mut b = long(n, "Battery").clamp(0, CAP);
        let before = w.clone();
        if w.kind != 0 && b == 0 && w.refund == 0 {
            return;
        }
        run(h, l, at, s, &frames, &mut w, &mut b);
        if w != before || !n.contains_key(&"Work".into()) {
            n.insert(
                "Frame".into(),
                Tag::IntArray([s.lo.to_vec(), s.hi.to_vec(), vec![s.floor]].concat()),
            );
            n.insert("Work".into(), Tag::LongArray(w.encode()));
            n.insert("Battery".into(), Tag::Long(b));
            n.insert("Done".into(), Tag::Byte((w.phase == DONE) as i8));
            *e.reply = BlockEntityTickReply::Changed;
            h.block_entity_sync(at);
        }
    }
    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        for key in ["Frame", "Work"] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                tag.insert(key.into(), v.clone());
            }
        }
        Some(tag)
    }
}
