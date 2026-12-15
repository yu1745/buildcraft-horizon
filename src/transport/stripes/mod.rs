//! 管网解锁后执行条纹管的世界操作。未消耗的载荷走原来的掉出路径。
pub mod direction;
use super::*;
pub fn turn(name: &str, p: Pos, s: u8) {
    if s >= 6 || plug::blocking(name, p) & (1 << s) != 0 {
        return;
    }
    let _ = with_known(name, |_, v| {
        if let Some(pipe) = v.net.pipes.get_mut(&p)
            && pipe.kind == sim::STRIPES_ITEM
            && pipe.mask & (1 << s) == 0
            && pipe.dir != s as i8
        {
            pipe.dir = s as i8;
            pipe.state_dirty = true;
        }
    });
}
use crate::util::{long, put, text};
use sim::{
    offset, opposite,
    stripes::{Action, action, retract},
};

pub fn charge(h: &mut dyn ServerHost, l: LevelRef, p: Pos, m: i64, execute: bool) -> i64 {
    let Some(be) = h.block_entity(l, p) else {
        return 0;
    };
    let Some(mut data) = be.data(h) else { return 0 };
    let old = long(&data, "battery").clamp(0, 256 * MICRO);
    let got = m.clamp(0, 256 * MICRO - old);
    if execute && got > 0 {
        put(&mut data, "battery", Tag::Long(old + got));
        if !be.replace_data(h, data).unwrap_or(false) {
            return 0;
        }
    }
    got
}
fn item(h: &dyn Host, id: &str) -> Option<ItemStack> {
    Some(ItemStack::of(h.item_key(&Identifier::parse(id).ok()?)?))
}
fn send(h: &mut dyn ServerHost, l: LevelRef, p: Pos, s: u8, stack: ItemStack) {
    if inject(h, l, p, s, stack.clone(), 0.02).is_err() {
        Sink::drop(&mut world::World { host: h, level: l }, p, s, stack)
    }
}
fn entities(h: &dyn Host, l: LevelRef, p: Pos) -> Vec<EntityRef> {
    l.entities_in(h, p.map(f64::from), p.map(|x| x as f64 + 1.))
        .unwrap_or_default()
}
fn use_at(h: &mut dyn ServerHost, l: LevelRef, p: Pos, s: u8, stack: &ItemStack) -> bool {
    matches!(
        l.use_item_on_block(h, p, stack.clone(), Direction::ALL[s as usize]),
        Ok(InteractionResult::Success
            | InteractionResult::SuccessServer
            | InteractionResult::Consume)
    )
}
const FLAGS: BlockUpdateFlags = BlockUpdateFlags::CLIENTS;
fn set(h: &mut dyn ServerHost, l: LevelRef, p: Pos, state: BlockState) -> bool {
    l.set_block(
        h,
        p,
        state,
        FLAGS | BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::SUPPRESS_DROPS,
    )
    .unwrap_or(false)
}
fn handle(
    h: &mut dyn ServerHost,
    l: LevelRef,
    name: &str,
    p: Pos,
    s: u8,
    stack: &ItemStack,
) -> Option<Pos> {
    let q = offset(p, s);
    let target = l.block_state(h, q)?;
    let block = target.block().id(h);
    let id = stack.item().id(h);
    let pipe = kind_of(stack.item());
    let a = action(&id, pipe, h.item_block(stack.item()).is_some());
    let mut out = p;
    match a {
        Action::Extend | Action::Retract => {
            out = move_pipe(h, l, name, p, s, pipe?)?;
            if a == Action::Retract {
                send(h, l, out, s, stack.clone());
                return Some(out);
            }
        }
        Action::Plant => {
            if !use_at(h, l, offset(q, 0), 1, stack) && !use_at(h, l, q, 1, stack) {
                return None;
            }
        }
        Action::BoneMeal => {
            if !l.bone_meal(h, q) {
                return None;
            }
        }
        Action::Place => {
            if block != "minecraft:air" {
                return None;
            }
            // 使用支持面可以避开管道本身先消费交互。只对可放置的实心邻格点击。
            let placed = [1, 0, 2, 3, 4, 5].into_iter().any(|face| {
                let support = offset(q, opposite(face));
                if !l.is_loaded(h, support)
                    || l.block_state(h, support).is_none_or(|b| {
                        b.block() == block_key()
                            || b.block().id(h) == "minecraft:air"
                            || h.block_states().replaceable(b) != Some(false)
                            || h.block_states().has_block_entity(b) != Some(false)
                    })
                {
                    return false;
                }
                use_at(h, l, support, face, stack) && l.block_state(h, q) != Some(target)
            });
            if !placed {
                let key = h.item_block(stack.item())?;
                let state = h.block_state_default(key)?;
                if h.block_states().is_solid_render(state) != Some(true)
                    || h.block_states().has_block_entity(state) != Some(false)
                    || !set(h, l, q, state)
                {
                    return None;
                }
            }
        }
        Action::Hoe => {
            if !use_at(h, l, q, 1, stack) && (s == 1 || !use_at(h, l, offset(q, 0), 1, stack)) {
                return None;
            }
        }
        Action::Shear => {
            if block.ends_with("_leaves")
                || matches!(
                    block.as_str(),
                    "minecraft:cobweb"
                        | "minecraft:vine"
                        | "minecraft:short_grass"
                        | "minecraft:fern"
                )
            {
                for drops in l.destroy_block(h, q, true, Some(stack), true).ok()?? {
                    send(h, l, p, s, drops)
                }
            } else if !entities(h, l, q)
                .into_iter()
                .any(|e| h.mob(e).is_some_and(|m| m.shear(h)))
            {
                return None;
            }
        }
        Action::Bucket => {
            let (next, back) = match (id.as_str(), block.as_str()) {
                ("minecraft:bucket", "minecraft:water" | "minecraft:lava")
                    if target.property(&h.block_states(), "level").ok()?? == "0" =>
                {
                    ("minecraft:air", format!("{block}_bucket"))
                }
                ("minecraft:water_bucket", "minecraft:air") => {
                    ("minecraft:water", "minecraft:bucket".into())
                }
                ("minecraft:lava_bucket", "minecraft:air") => {
                    ("minecraft:lava", "minecraft:bucket".into())
                }
                _ => return None,
            };
            let rest = item(h, &back)?;
            let next = h.block_state_id(next)?;
            if !set(h, l, q, next) {
                return None;
            }
            send(h, l, p, s, rest);
        }
        Action::Drop => return None,
    }
    if matches!(a, Action::Shear | Action::Hoe) {
        let mut worn = stack.clone();
        worn.set_damage(stack.damage() + 1);
        if worn.damage() < h.max_damage(stack.item()).unwrap_or_default() {
            send(h, l, out, s, worn)
        }
    } else if stack.count() > 1
        && let Some(rest) = stack.with_count(stack.count() - 1)
    {
        send(h, l, out, s, rest)
    }
    Some(out)
}
pub fn tick(
    h: &mut dyn ServerHost,
    l: LevelRef,
    name: &str,
    actions: Vec<(Pos, u8, ItemStack)>,
    heads: Vec<(Pos, u8)>,
) {
    let valid = |h: &dyn Host, p, s| {
        l.is_loaded(h, offset(p, s))
            && kind_at_level(name, p) == Some(sim::STRIPES_ITEM)
            && plug::blocking(name, p) & (1 << s) == 0
    };
    for (p, s, stack) in actions {
        if !valid(h, p, s) || handle(h, l, name, p, s, &stack).is_none() {
            Sink::drop(&mut world::World { host: h, level: l }, p, s, stack)
        }
    }
    for (p, s) in heads {
        if valid(h, p, s) {
            mine(h, l, p, s);
        }
    }
}
fn mine(h: &mut dyn ServerHost, l: LevelRef, p: Pos, s: u8) -> Option<()> {
    let q = offset(p, s);
    let be = h.block_entity(l, p)?;
    let mut d = be.data(h)?;
    let battery = long(&d, "battery");
    let progress = long(&d, "progress");
    for e in entities(h, l, q) {
        if h.minecart(e).is_none() {
            continue;
        }
        let id = e.kind(h)?.id(h);
        let cart = item(h, &id)?;
        let inventory = e.capability(h, &ENTITY_AUTOMATION, None);
        if matches!(
            id.as_str(),
            "minecraft:chest_minecart" | "minecraft:hopper_minecart"
        ) && inventory.is_none()
        {
            return None;
        }
        if let Some(inv) = inventory {
            // 一个容器整体提交，任何一格未取空则回滚，保留矿车。
            let cargo = h
                .transaction(|h, tx| -> Result<Vec<ItemStack>, ()> {
                    let mut out = Vec::new();
                    for i in 0..inv.size(h) {
                        let count = inv.amount(h, i);
                        if count == 0 {
                            continue;
                        }
                        let res = inv.resource(h, i).ok_or(())?;
                        if inv.extract(h, tx, i, &res, count) != count || inv.amount(h, i) != 0 {
                            return Err(());
                        }
                        out.push(res.to_stack(count).ok_or(())?);
                    }
                    Ok(out)
                })
                .ok()?;
            for stack in cargo {
                send(h, l, p, s, stack)
            }
        }
        if e.discard(h) {
            send(h, l, p, s, cart);
            if progress > 0 {
                put(&mut d, "progress", Tag::Long(0));
                be.replace_data(h, d).ok()?;
            }
            return Some(());
        }
    }
    if battery <= 0 && progress <= 0 {
        return None;
    }
    let state = l.block_state(h, q)?;
    let key = format!("{q:?}/{}", h.block_state_string(state)?);
    let hard = h.block_states().destroy_speed(state)?;
    let cost = if hard < 0.
        || matches!(
            state.block().id(h).as_str(),
            "minecraft:air" | "minecraft:void_air" | "minecraft:cave_air"
        ) {
        0
    } else {
        (32_000_000.0 * (hard as f64 + 1.)) as i64
    };
    let done = if text(&d, "progressState").as_ref() == Some(&key) {
        progress
    } else {
        0
    };
    let mut spent = 0;
    let next = if cost == 0 {
        0
    } else if done >= cost {
        let pick = item(h, "minecraft:diamond_pickaxe")?;
        let drops = l.destroy_block(h, q, true, Some(&pick), true).ok()??;
        for stack in drops {
            send(h, l, p, s, stack)
        }
        0
    } else {
        spent = battery.min(10 * MICRO).min(cost - done);
        done + spent
    };
    if spent != 0 || progress != next {
        put(&mut d, "battery", Tag::Long(battery - spent));
        put(&mut d, "progress", Tag::Long(next));
        put(&mut d, "progressState", Tag::String(key.as_str().into()));
        be.replace_data(h, d).ok()?;
    }
    Some(())
}
fn move_pipe(
    h: &mut dyn ServerHost,
    l: LevelRef,
    name: &str,
    p: Pos,
    s: u8,
    kind: &str,
) -> Option<Pos> {
    let pull = kind == "void_item";
    let mut q = offset(p, s);
    let mut refund = None;
    if pull {
        let (dest, removed) = [opposite(s), 0, 1, 2, 3, 4, 5]
            .into_iter()
            .filter(|&i| i != s)
            .find_map(|i| {
                let dest = offset(p, i);
                if !l.is_loaded(h, dest) {
                    return None;
                }
                let f = plug::fittings(name, dest)?;
                if !f.kind.ends_with("_item")
                    || f.plugs.iter().any(Option::is_some)
                    || f.any_wire()
                    || !retract(
                        f.joined,
                        f.joined & !pipe_sides(name, dest, f.joined),
                        opposite(i),
                    )
                {
                    return None;
                }
                Some((dest, item(h, &format!("buildcrafttransport:{}", f.kind))?))
            })?;
        q = dest;
        refund = Some(removed);
    } else if !h
        .block_states()
        .replaceable(l.block_state(h, q)?)
        .unwrap_or(false)
    {
        return None;
    }
    let old = l.block_state(h, q)?;
    let previous = h.block_entity(l, q).and_then(|e| e.data(h));
    let restore = |h: &mut dyn ServerHost| {
        set(h, l, q, old);
        if let Some(data) = &previous
            && let Some(be) = h.block_entity(l, q)
        {
            let _ = be.replace_data(h, data.clone());
        }
        if old.block() == block_key() {
            loaded(h, l, q);
            plug::loaded(h, l, q);
            h.block_entity_sync(q)
        }
    };
    let head = h.block_state_id(&format!("{BLOCK}[kind=stripes_item]"))?;
    let body = if pull {
        h.block_state_id("minecraft:air")?
    } else {
        h.block_state_id(&format!("{BLOCK}[kind={kind}]"))?
    };
    plug::write_one(h, l, name, p);
    let mut data = h.block_entity(l, p)?.data(h)?;
    // 方块外形的插件与管线标志也要随头移动，不能只搬方块实体。
    let original = l.block_state(h, p)?;
    let mut head = head;
    for key in ["plug", "wire", "light"] {
        let states = h.block_states();
        let value = original.property(&states, key).ok()??;
        head = head.with(&states, key, value).ok()?;
    }
    put(&mut data, "progress", Tag::Long(0));
    if !set(h, l, q, head) {
        return None;
    }
    if !h
        .block_entity(l, q)
        .is_some_and(|e| e.replace_data(h, data).unwrap_or(false))
    {
        restore(h);
        return None;
    }
    let moving = with_known(name, |_, v| {
        v.net
            .pipes
            .get_mut(&p)
            .map(|a| std::mem::take(&mut a.items))
    })
    .flatten()
    .unwrap_or_default();
    if !set(h, l, p, body) {
        restore(h);
        with_known(name, |_, v| {
            if let Some(a) = v.net.pipes.get_mut(&p) {
                a.items.extend(moving)
            }
        });
        return None;
    }
    if !pull {
        if let Some(be) = h.block_entity(l, p) {
            let _ = be.replace_data(h, Compound::new());
        }
        loaded(h, l, p);
        plug::loaded(h, l, p);
        h.block_entity_sync(p);
    }
    loaded(h, l, q);
    plug::loaded(h, l, q);
    h.block_entity_sync(q);
    with_known(name, |_, v| {
        if let Some(a) = v.net.pipes.get_mut(&q) {
            a.items.extend(moving)
        }
        v.dirty = true;
    });
    if let Some(stack) = refund {
        send(h, l, q, s, stack)
    }
    Some(q)
}

/// 机器人从相邻空气格使用单件物品。限不会经管道回送余物的处理器，
/// 避免把机器人所在格当作管道执行伸缩或回送。
pub(crate) fn robot_place(
    h: &mut dyn ServerHost, l: LevelRef, dim: &str, from: Pos, target: Pos, held: &ItemStack,
) -> bool {
    if held.count() != 1 || !l.is_loaded(&*h, target)
        || !matches!(action(&held.item().id(h), kind_of(held.item()), h.item_block(held.item()).is_some()),
                     Action::Place | Action::Plant)
    {
        return false;
    }
    let Some(side) = (0..6).find(|&side| offset(from, side) == target) else { return false };
    handle(h, l, dim, from, side, held).is_some()
}
