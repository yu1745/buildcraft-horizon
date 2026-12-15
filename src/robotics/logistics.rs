//! 门在服务端每次求值刷新本站供收信号。记录只在当前或上一 tick 有效。
use super::ai::Pos;
use crate::statement::{
    core::{Parameter, StackParam},
    host::{contained_fluid, fluid_resource, stack_of_shared, stack_param},
};
use std::sync::Arc;
pub type Filters = Arc<[StackParam]>;
use crate::util::NORMAL;
use mod_api::*;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

pub const PROVIDE: &str = "buildcraft:station.provide_items";
pub const ACCEPT: &str = "buildcraft:station.accept_items";
pub const FILL: &str = "buildcraft:station.provide_fluids";
pub const DRAIN: &str = "buildcraft:station.accept_fluids";

pub const REQUEST: &str = "buildcraft:station.request_items";
pub const TOOL: &str = "buildcraft:robot.work_filter_tool";
pub const FORBID: &str = "buildcraft:station.forbid_robot";
pub const FORCE: &str = "buildcraft:station.force_robot";
pub const WORK: &str = "buildcraft:robot.work_filter";
pub const AREA: &str = "buildcraft:robot.work_in_area";
pub const LOAD_AREA: &str = "buildcraft:robot.load_unload_area";
pub const GOTO: &str = "buildcraft:robot.goto_station";
pub const MACHINE: &str = "buildcraft:station.provide_machine_request";
const OPS: [&str; 13] = [
    PROVIDE, ACCEPT, FILL, DRAIN, REQUEST, TOOL, FORBID, FORCE, WORK, AREA, LOAD_AREA, GOTO,
    MACHINE,
];

#[derive(Default)]
struct Network {
    filters: BTreeMap<(Pos, usize), Filters>,
    published: BTreeMap<Pos, [Option<i64>; OPS.len()]>,
    tick: i64,
}
static NET: LazyLock<Mutex<BTreeMap<String, Network>>> = LazyLock::new(Default::default);
pub fn reset(dim: Option<&str>) {
    NET.lock()
        .unwrap()
        .retain(|d, _| dim.is_some_and(|x| x != d))
}
pub fn publish(dim: &str, pos: Pos, now: i64, op: &str, args: &[Option<Parameter>]) -> bool {
    let Some(i) = OPS.iter().position(|&s| s == op) else {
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
pub fn sources(dim: &str, home: Pos, now: i64, fluid: bool, delivery: bool) -> Vec<Pos> {
    let nets = NET.lock().unwrap();
    let Some(net) = nets.get(dim) else {
        return vec![];
    };
    let i = if fluid { 2 } else { 0 };
    let dest = if delivery { 4 } else { i + 1 };
    if delivery && net.filters.get(&(home, dest)).is_none_or(|f| f.is_empty()) {
        return vec![];
    }
    if !net
        .published
        .get(&home)
        .is_some_and(|t| active(t[dest], now))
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
    fn requested(&self, _h: &dyn Host, _filters: &[StackParam]) -> u32 {
        0
    }
}
impl Accepted for ItemResource {
    fn requested(&self, h: &dyn Host, filters: &[StackParam]) -> u32 {
        let stack = stack_param(h, self.as_stack());
        filters
            .iter()
            .find(|f| f.same_item(&stack))
            .map_or(0, StackParam::count)
    }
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
    delivery: bool,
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
        let Some(dest) = filters(dim, now as i64, station, if delivery { 4 } else { i + 1 }) else {
            return;
        };
        if delivery && dest.is_empty() {
            return;
        }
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
    let machine = if delivery && !load && signal(dim, now as i64, pos, MACHINE).is_some() {
        let Some((p, _)) = super::requests::machine(h, l, pos) else {
            return;
        };
        Some(p)
    } else {
        None
    };
    for (side, d) in NORMAL.into_iter().enumerate() {
        let other = std::array::from_fn(|i| pos[i] + d[i]);
        if machine.is_some_and(|p| p != other) || !l.is_loaded(&*h, other) {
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
                        let mut count = from.amount(h, slot);
                        if delivery {
                            count = count.min(r.requested(&*h, &dest));
                        }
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
    delivery: bool,
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    now: i64,
    home: Pos,
    p: Pos,
    fluid: bool,
) -> bool {
    let i = if fluid { 2 } else { 0 };
    let (Some(source), Some(dest)) = (
        filters(dim, now, p, i),
        filters(dim, now, home, if delivery { 4 } else { i + 1 }),
    ) else {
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

pub fn signal(dim: &str, now: i64, p: Pos, op: &str) -> Option<Filters> {
    filters(dim, now, p, OPS.iter().position(|&s| s == op)?)
}

pub fn forbidden(h: &dyn Host, dim: &str, now: i64, p: Pos, s: &super::entity::RobotState) -> bool {
    for op in [FORBID, FORCE] {
        let Some(args) = signal(dim, now, p, op) else {
            continue;
        };
        let matches = args.iter().any(|f| {
            if f.id() == Some(super::item::ROBOT_ITEM) {
                stack_of_shared(h, f)
                    .is_some_and(|item| super::item::read_data(&item).board().id == s.board_id)
            } else {
                s.wearables
                    .iter()
                    .any(|item| f.same_item(&stack_param(h, item)))
            }
        });
        if matches != (op == FORCE) {
            return true;
        }
    }
    false
}

pub fn area(h: &dyn Host, dim: &str, now: i64, p: Pos, loading: bool) -> Option<[Pos; 2]> {
    use crate::core::{data, map_location};
    let args = signal(dim, now, p, if loading { LOAD_AREA } else { AREA })?;
    let filter = args.first()?;
    if filter.id() != Some("buildcraftcore:map_location") {
        return None;
    }
    let stack = stack_of_shared(h, filter)?;
    if map_location::kind(&stack) != map_location::Kind::Area {
        return None;
    }
    let n = data::custom_data(&stack);
    let lo = ["xMin", "yMin", "zMin"].map(|k| data::int(&n, k));
    let hi = ["xMax", "yMax", "zMax"].map(|k| data::int(&n, k));
    (0..3)
        .all(|i| lo[i] <= hi[i] && lo[i].abs_diff(hi[i]) < 256)
        .then_some([lo, hi])
}

pub fn point(h: &dyn Host, args: &[StackParam]) -> Option<super::core::StationKey> {
    use crate::core::{data, map_location};
    let f = args.first()?;
    if f.id() != Some("buildcraftcore:map_location") {
        return None;
    }
    let item = stack_of_shared(h, f)?;
    if map_location::kind(&item) != map_location::Kind::Spot {
        return None;
    }
    let n = data::custom_data(&item);
    let pos = ["x", "y", "z"].map(|k| data::int(&n, k));
    let side = match n.get(&"side".into()) {
        Some(Tag::Byte(v)) if (0..6).contains(v) => *v,
        _ => 1,
    };
    Some(super::core::StationKey { pos, side })
}
