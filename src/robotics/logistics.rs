//! 门在服务端每次求值刷新本站供收信号。记录只在当前或上一 tick 有效。
use super::ai::Pos;
use crate::statement::{
    core::{Parameter, StackParam},
    host::{contained_fluid, fluid_resource, stack_of_shared, stack_param},
};
use std::sync::Arc;
type Filters = Arc<[StackParam]>;
use crate::util::NORMAL;
use mod_api::*;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

pub const PROVIDE: &str = "buildcraft:station.provide_items";
pub const ACCEPT: &str = "buildcraft:station.accept_items";
pub const FILL: &str = "buildcraft:station.provide_fluids";
pub const DRAIN: &str = "buildcraft:station.accept_fluids";

#[derive(Default)]
struct Network {
    filters: BTreeMap<(Pos, usize), Filters>,
    published: BTreeMap<Pos, [Option<i64>; 4]>,
    tick: i64,
}
static NET: LazyLock<Mutex<BTreeMap<String, Network>>> = LazyLock::new(Default::default);
pub fn reset(dim: Option<&str>) {
    NET.lock()
        .unwrap()
        .retain(|d, _| dim.is_some_and(|x| x != d))
}
pub fn publish(dim: &str, pos: Pos, now: i64, op: &str, args: &[Option<Parameter>]) -> bool {
    let Some(i) = [PROVIDE, ACCEPT, FILL, DRAIN].iter().position(|&s| s == op) else {
        return false;
    };
    let mut networks = NET.lock().unwrap();
    let net = networks.entry(dim.to_owned()).or_default();
    if net.tick != now {
        net.published
            .retain(|_, t| t.iter().any(|&v| active(v, now)));
        net.filters
            .retain(|(pos, i), _| net.published.get(pos).is_some_and(|t| active(t[*i], now)));
        net.tick = now;
    }
    let incoming = args.iter().flatten().filter_map(|arg| match arg {
        Parameter::Stack(s) | Parameter::StackExact(s) if !s.is_empty() => Some(s),
        _ => None,
    });
    let old = net.filters.entry((pos, i)).or_default();
    let time = &mut net.published.entry(pos).or_default()[i];
    if *time == Some(now) {
        // 同一刻多个门行是或关系。任一行为空即允许全部。
        if incoming.clone().next().is_none() {
            *old = Arc::default();
        } else if !old.is_empty() {
            *old = old.iter().chain(incoming).cloned().collect();
        }
    } else if !old.iter().eq(incoming.clone()) {
        *old = incoming.cloned().collect();
    }
    *time = Some(now);
    true
}
fn active(t: Option<i64>, now: i64) -> bool {
    t.is_some_and(|v| v <= now && now - v <= 1)
}
pub fn sources(dim: &str, home: Pos, now: i64, fluid: bool) -> Vec<Pos> {
    let nets = NET.lock().unwrap();
    let Some(net) = nets.get(dim) else {
        return vec![];
    };
    let i = if fluid { 2 } else { 0 };
    if !net
        .published
        .get(&home)
        .is_some_and(|t| active(t[i + 1], now))
    {
        return vec![];
    }
    net.published
        .iter()
        .filter_map(|(&p, t)| (p != home && active(t[i], now)).then_some(p))
        .take(256)
        .collect()
}
trait Accepted {
    fn accepts(&self, h: &mut dyn ServerHost, filters: &[StackParam]) -> bool;
}
impl Accepted for ItemResource {
    fn accepts(&self, h: &mut dyn ServerHost, filters: &[StackParam]) -> bool {
        if filters.is_empty() {
            return true;
        }
        let item = stack_param(&*h, self.as_stack());
        filters.iter().any(|f| f.same_item(&item))
    }
}
impl Accepted for FluidResource {
    fn accepts(&self, h: &mut dyn ServerHost, filters: &[StackParam]) -> bool {
        let mut constrained = false;
        for f in filters {
            if let Some(r) = stack_of_shared(&*h, f)
                .and_then(|s| contained_fluid(h, &s))
                .and_then(|p| fluid_resource(h, &p))
            {
                constrained = true;
                if r.matches(&self.to_stack(1)) {
                    return true;
                }
            }
        }
        !constrained
    }
}
fn filters(dim: &str, now: i64, p: Pos, i: usize) -> Option<Filters> {
    let nets = NET.lock().unwrap();
    let n = nets.get(dim)?;
    active(n.published.get(&p)?[i], now).then(|| n.filters[&(p, i)].clone())
}
/// 同一事务中先试插入，再按对端实际接收量扣减来源。机器人附件由 26 在下次访问时重读。
pub fn transfer(
    dim: &str,
    home: Option<Pos>,
    h: &mut dyn ServerHost,
    l: LevelRef,
    e: EntityRef,
    pos: Pos,
    fluid: bool,
    load: bool,
) {
    let Some(now) = l.game_time(&*h) else { return };
    let i = if fluid { 2 } else { 0 };
    let (source, dest) = if let Some(station) = home {
        let Some(dest) = filters(dim, now as i64, station, i + 1) else {
            return;
        };
        let source = if load {
            let Some(f) = filters(dim, now as i64, pos, i) else {
                return;
            };
            f
        } else {
            Filters::default()
        };
        (source, dest)
    } else {
        (Filters::default(), Filters::default())
    };
    for (side, d) in NORMAL.into_iter().enumerate() {
        let other = std::array::from_fn(|i| pos[i] + d[i]);
        if !l.is_loaded(&*h, other) {
            continue;
        }
        let face = Some(Direction::ALL[side ^ 1]);
        macro_rules! move_stack {
            ($bot:expr,$storage:expr) => {
                if let (Some(bot), Some(storage)) = ($bot, $storage) {
                    let (from, to) = if load { (storage, bot) } else { (bot, storage) };
                    for slot in 0..from.size(h).min(54) {
                        let Some(r) = from.resource(h, slot) else {
                            continue;
                        };
                        if !r.accepts(h, &source) || !r.accepts(h, &dest) {
                            continue;
                        }
                        let count = from.amount(h, slot);
                        if h.transaction(|h, tx| {
                            let n = to.insert_any(h, tx, &r, count);
                            if n == 0 || from.extract(h, tx, slot, &r, n) != n {
                                return Err(());
                            }
                            Ok(())
                        })
                        .is_ok()
                        {
                            return;
                        }
                    }
                }
            };
        }
        if fluid {
            move_stack!(
                e.capability(h, &ENTITY_FLUIDS, None),
                l.capability(h, &FLUIDS, other, face)
            );
        } else {
            move_stack!(
                e.capability(h, &ENTITY_ITEMS, ()),
                l.capability(h, &ITEMS, other, face)
            );
        }
    }
}

pub fn accepting(dim: &str, pos: Pos, now: i64, fluid: bool) -> bool {
    NET.lock()
        .unwrap()
        .get(dim)
        .and_then(|n| n.published.get(&pos))
        .is_some_and(|t| active(t[if fluid { 3 } else { 1 }], now))
}
pub fn has_supply(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    now: i64,
    home: Pos,
    p: Pos,
    fluid: bool,
) -> bool {
    let i = if fluid { 2 } else { 0 };
    let (Some(source), Some(dest)) = (filters(dim, now, p, i), filters(dim, now, home, i + 1))
    else {
        return false;
    };
    for (side, d) in NORMAL.into_iter().enumerate() {
        let other = std::array::from_fn(|i| p[i] + d[i]);
        if !l.is_loaded(&*h, other) {
            continue;
        }
        let face = Some(Direction::ALL[side ^ 1]);
        if fluid {
            if let Some(cap) = l.capability(h, &FLUIDS, other, face)
                && (0..cap.size(h).min(54)).any(|i| {
                    cap.amount(h, i) > 0
                        && cap
                            .resource(h, i)
                            .is_some_and(|r| r.accepts(h, &source) && r.accepts(h, &dest))
                })
            {
                return true;
            }
        } else if let Some(cap) = l.capability(h, &ITEMS, other, face)
            && (0..cap.size(h).min(54)).any(|i| {
                cap.amount(h, i) > 0
                    && cap
                        .resource(h, i)
                        .is_some_and(|r| r.accepts(h, &source) && r.accepts(h, &dest))
            })
        {
            return true;
        }
    }
    false
}
