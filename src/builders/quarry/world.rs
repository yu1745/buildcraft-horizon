//! 只读方块变化钩子只排队，实际写方块时不持锁。
use super::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(Default)]
struct Pending {
    joins: BTreeSet<P>,
    remove: VecDeque<P>,
    collision: VecDeque<P>,
}
static QUEUE: LazyLock<Mutex<BTreeMap<String, Pending>>> = LazyLock::new(Default::default);
pub fn changed(dim: &str, p: P, old: BlockState, new: BlockState) {
    let Some(&[machine, rail]) = KEYS.get() else {
        return;
    };
    if old.block() == new.block() {
        return;
    }
    let removed = old.block() == machine;
    let broken = old.block() == rail;
    if !(removed || broken || new.block() == rail || new.block() == machine) {
        return;
    }
    let mut cleanup = None;
    if let Ok(mut map) = SITES.lock() {
        if removed {
            cleanup = map.remove(&(dim.to_owned(), p));
        }
        if broken {
            for ((d, _), r) in map.iter_mut() {
                if d == dim && r.site.edge(p) {
                    r.repair = true;
                }
            }
        }
    }
    if removed {
        crate::chunkload::queue_release(dim, p)
    }
    if let Ok(mut all) = QUEUE.lock() {
        let q = all.entry(dim.to_owned()).or_default();
        if let Some(r) = cleanup {
            q.collision.extend(r.collision);
            q.remove.extend(r.frames.iter().copied());
        }
        if new.block() == rail {
            q.joins.insert(p);
        }
        for d in NORMAL {
            q.joins.insert(offset(p, d));
        }
    }
}
fn join(h: &mut dyn ServerHost, l: LevelRef, p: P) {
    let Some(keys) = KEYS.get() else { return };
    let Some(state) = l.block_state(h, p).filter(|s| s.block() == keys[1]) else {
        return;
    };
    let mut props = Vec::new();
    for (i, d) in NORMAL.into_iter().enumerate() {
        let a = offset(p, d);
        let joined = l
            .block_state(h, a)
            .is_some_and(|s| keys.contains(&s.block()));
        props.push(StateConstraint::new(
            format!("connected_{}", SIDES[i]),
            joined.to_string(),
        ));
    }
    let wet = state
        .property(&h.block_states(), "waterlogged")
        .ok()
        .flatten()
        .unwrap_or("false")
        .to_string();
    props.push(StateConstraint::new("waterlogged", wet));
    if let Ok(next) = h.block_states().of(keys[1], &props) {
        let next: BlockState = next.into();
        if next != state {
            let _ = l.set_block(
                h,
                p,
                next,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
        }
    }
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let (remove, joins, collision) = {
        let Ok(mut all) = QUEUE.lock() else { return };
        let Some(q) = all.get_mut(dim) else { return };
        let remove: Vec<_> = q.remove.drain(..32.min(q.remove.len())).collect();
        let joins: Vec<_> = (0..32).map_while(|_| q.joins.pop_first()).collect();
        let collision: Vec<_> = q.collision.drain(..32.min(q.collision.len())).collect();
        if q.remove.is_empty() && q.joins.is_empty() && q.collision.is_empty() {
            all.remove(dim);
        }
        (remove, joins, collision)
    };
    for p in collision {
        collision::clear(h, l, p);
    }
    for p in remove {
        if l.is_loaded(h, p)
            && l.block_state(h, p)
                .is_some_and(|s| KEYS.get().is_some_and(|k| k[1] == s.block()))
        {
            let _ = set(h, l, p, "minecraft:air");
        }
    }
    for p in joins {
        join(h, l, p)
    }
}
pub fn unload(dim: &str, chunk: Option<[i32; 2]>) {
    if let Ok(mut sites) = SITES.lock() {
        sites.retain(|(d, p), _| d != dim || chunk.is_some_and(|c| c != [p[0] >> 4, p[2] >> 4]));
    }
    if chunk.is_none()
        && let Ok(mut all) = QUEUE.lock()
    {
        all.remove(dim);
    }
}
pub fn reset() {
    items::reset();
    if let Ok(mut sites) = SITES.lock() {
        sites.clear()
    }
    if let Ok(mut all) = QUEUE.lock() {
        all.clear()
    }
}
