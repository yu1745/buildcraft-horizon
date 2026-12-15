//! 只在玩家能碰到的范围物化不可见碰撞格，远处龙门仍整根绘制。
//! 掩码由整数钻头位置推导。机器记录实际放下的格，清理时只动本机占用。
use super::*;
use std::collections::BTreeSet;

pub(super) fn previous(n: &Compound) -> impl Iterator<Item = P> + '_ {
    let a = match n.get(&"Collision".into()) {
        Some(Tag::IntArray(v)) => v.as_slice(),
        _ => &[],
    };
    a.chunks_exact(3).map(|p| [p[0], p[1], p[2]])
}
pub(super) fn clear(h: &mut dyn ServerHost, l: LevelRef, p: P) {
    if let Some(state) = l.block_state(h, p)
        && Some(state.block()) == h.block_key(COLLISION)
    {
        let wet = state
            .property(&h.block_states(), "waterlogged")
            .ok()
            .flatten()
            == Some("true");
        set(
            h,
            l,
            p,
            if wet {
                "minecraft:water"
            } else {
                "minecraft:air"
            },
        );
    }
}
fn wanted(h: &dyn ServerHost, l: LevelRef, s: Site, w: &Work) -> BTreeSet<P> {
    let mut points = BTreeSet::new();
    if w.phase < MINE {
        return points;
    }
    let head = w.head().map(|x| x.floor() as i32);
    let mut center = head;
    center[1] = s.hi[1];
    for player in l.online_players(h).unwrap_or_default() {
        let Some(eye) = player.entity().eye_position(h) else {
            continue;
        };
        let eye = eye.map(|x| x.floor() as i32);
        for axis in 0..3 {
            if (0..3).any(|i| i != axis && (eye[i] - center[i]).abs() > 6) {
                continue;
            }
            for a in -6..=6 {
                let mut p = center;
                p[axis] = eye[axis] + a;
                if mask(s, head, p) != 0 && !s.edge(p) {
                    points.insert(p);
                }
            }
        }
    }
    points
}
pub(super) fn update(
    h: &mut dyn ServerHost,
    l: LevelRef,
    at: P,
    n: &mut Compound,
    s: Site,
    w: &Work,
) -> bool {
    let old: BTreeSet<_> = previous(n).collect();
    let mut next = BTreeSet::new();
    let head = w.head().map(|x| x.floor() as i32);
    let need = wanted(h, l, s, w);
    for &p in old.difference(&need) {
        if !l.is_loaded(h, p) {
            next.insert(p);
            continue;
        }
        clear(h, l, p);
    }
    for p in need {
        if !l.is_loaded(h, p) {
            continue;
        }
        let Some((state, id)) = name(h, l, p) else {
            continue;
        };
        if !(super::super::architect::is_air_name(&id)
            || id == "minecraft:water"
            || id == COLLISION && old.contains(&p))
        {
            continue;
        }
        let wet = id == "minecraft:water"
            || id == COLLISION
                && state
                    .property(&h.block_states(), "waterlogged")
                    .ok()
                    .flatten()
                    == Some("true");
        let m = mask(s, head, p);
        let Some(new) = h.block_state_id(&format!("{COLLISION}[mask={m},waterlogged={wet}]"))
        else {
            continue;
        };
        if state == new
            || l.set_block(
                h,
                p,
                new,
                BlockUpdateFlags::CLIENTS
                    | BlockUpdateFlags::KNOWN_SHAPE
                    | BlockUpdateFlags::SUPPRESS_DROPS,
            )
            .unwrap_or(false)
        {
            next.insert(p);
        }
    }
    if old == next {
        return false;
    }
    let dimension = h.dimension().to_owned();
    if let Ok(mut map) = SITES.lock()
        && let Some(r) = map.get_mut(&(dimension, at))
    {
        r.collision = next.iter().copied().collect();
    }
    n.insert(
        "Collision".into(),
        Tag::IntArray(next.into_iter().flatten().collect()),
    );
    true
}
