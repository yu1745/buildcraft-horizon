use super::{
    ai::*,
    core::{MOVE_SPEED, board_by_id},
    entity::RobotState,
};
use crate::{builders::builder::construction, util::NORMAL};
use mod_api::*;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};
#[derive(Default)]
struct Fleet {
    leases: Leases,
    supply_sides: BTreeMap<Pos, u8>,
    nav: RefCell<scheduler::Navigation>,
    budget: scheduler::Budget,
    workers: BTreeMap<u32, Worker>,
    casts: BTreeMap<u32, u16>,
}
static FLEETS: LazyLock<Mutex<BTreeMap<String, Fleet>>> = LazyLock::new(Default::default);
pub fn block_changed(dim: &str, p: Pos) {
    if let Some(f) = FLEETS.lock().unwrap().get_mut(dim) {
        f.nav.get_mut().changed(p);
        if !f.supply_sides.is_empty() {
            f.supply_sides.remove(&p);
            for d in NORMAL {
                f.supply_sides.remove(&offset(p, d));
            }
        }
    }
}
pub fn forget(h: &mut dyn ServerHost, dim: &str, id: u32) {
    let mut cast = false;
    if let Some(f) = FLEETS.lock().unwrap().get_mut(dim) {
        f.workers.remove(&id);
        cast = f.casts.remove(&id).is_some();
        f.budget.remove(id);
        f.leases.release(id)
    }
    if cast && let Some(e) = h.entity(id) {
        let _ = e.reel_in_fishing_hook(h);
    }
}
pub fn clear(dim: Option<&str>) {
    FLEETS
        .lock()
        .unwrap()
        .retain(|k, _| dim.is_some_and(|d| k != d))
}
pub fn stats(dim: &str, id: u32) -> (u32, usize) {
    FLEETS
        .lock()
        .unwrap()
        .get(dim)
        .and_then(|f| f.workers.get(&id))
        .map_or((0, 0), |w| (w.failures, w.last_visited))
}
fn offset(p: Pos, d: Pos) -> Pos {
    std::array::from_fn(|i| p[i] + d[i])
}
struct Scene<'a> {
    h: &'a dyn Host,
    l: LevelRef,
    board: &'static str,
    held: Option<&'a ItemStack>,
    scan_limit: usize,
    bite: Option<u16>,
    nav: Option<&'a RefCell<scheduler::Navigation>>,
    sources: Option<Vec<Pos>>,
    zone: Option<&'a super::zone::map::Area>,
    filter: super::logistics::Filters,
}
impl Scene<'_> {
    fn block(&self, p: Pos) -> Option<String> {
        if !self.l.is_loaded(self.h, p) {
            return None;
        }
        Some(self.l.block_state(self.h, p)?.block().id(self.h))
    }
}
impl World for Scene<'_> {
    fn work_cell(&self, p: Pos) -> bool {
        self.zone.is_none_or(|area| super::zone::map::get(area, [p[0], p[2]]))
    }
    fn repeated_action(&self) -> bool {
        matches!(self.board, "knight" | "butcher")
    }
    fn path_budget(&self) -> usize {
        self.nav.map_or(0, |cache| cache.borrow_mut().grant())
    }
    fn scan_limit(&self) -> usize {
        self.scan_limit
    }
    fn candidates(&self, lo: Pos, hi: Pos) -> Option<Vec<Pos>> {
        if let Some(sources) = &self.sources {
            return Some(sources.clone());
        }
        if self.board != "picker" {
            return None;
        }
        let found = self
            .l
            .entities_in(self.h, lo.map(f64::from), hi.map(|x| f64::from(x) + 1.))
            .unwrap_or_default();
        Some(
            found
                .into_iter()
                .take(256)
                .filter_map(|e| {
                    self.h.item_entity(e)?.stack(self.h)?;
                    e.block_position(self.h)
                })
                .collect(),
        )
    }
    fn open(&self, p: Pos) -> bool {
        let read = || {
            if !self.l.is_loaded(self.h, p) {
                return false;
            }
            let Some(state) = self.l.block_state(self.h, p) else {
                return false;
            };
            let key = state.block();
            ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"]
                .iter()
                .any(|name| self.h.block_key(name) == Some(key))
        };
        match self.nav {
            Some(cache) => cache.borrow_mut().open(p, read),
            None => read(),
        }
    }
    fn candidate(&self, p: Pos) -> Option<u16> {
        if let Some(sources) = &self.sources {
            return sources
                .contains(&p)
                .then_some(if self.board == "shepherd" { crate::config::robot_work().shear } else { 11 });
        }
        if self.board == "picker" {
            return self.candidates(p, p)?.contains(&p).then_some(6);
        }
        if !self.l.is_loaded(self.h, p) {
            return None;
        }
        let state = self.l.block_state(self.h, p)?;
        let key = state.block();
        if self.board == "stripes" {
            return (self.h.block_key("minecraft:air") == Some(key)).then_some(crate::config::robot_work().stripes);
        }
        if self.h.block_key("minecraft:air") == Some(key) {
            return None;
        }
        let tag = |name| self.h.block_in_tag(key, name) == Some(true);
        let id = key.id(self.h);
        let name = id.strip_prefix("minecraft:")?;
        if !self.filter.is_empty() && !self.filter.iter().any(|f| f.id() == Some(id.as_str())) {
            return None;
        }
        match self.board {
            "lumberjack" if tag("minecraft:logs") || name.ends_with("_log") => {}
            "leave_cutter" if tag("minecraft:leaves") || name.ends_with("_leaves") => {}
            "shovelman"
                if tag("minecraft:mineable/shovel")
                    || matches!(name, "dirt" | "sand" | "gravel" | "clay") => {}
            "beekeeper" if matches!(name, "beehive" | "bee_nest") => {
                if state
                    .property(&self.h.block_states(), "honey_level")
                    .ok()
                    .flatten()
                    != Some("5")
                {
                    return None;
                }
                for depth in 1..=5 {
                    let below = offset(p, [0, -depth, 0]);
                    match self.block(below)?.as_str() {
                        "minecraft:air" | "minecraft:cave_air" => continue,
                        "minecraft:campfire" | "minecraft:soul_campfire" => {
                            return (self.l.block_property(self.h, below, "lit").as_deref()
                                == Some("true"))
                            .then_some(crate::config::robot_work().hive);
                        }
                        _ => return None,
                    }
                }
                return None;
            }
            "fisher" if name == "water" => {
                if state
                    .property(&self.h.block_states(), "level")
                    .ok()
                    .flatten()
                    != Some("0")
                    || !self.open(offset(p, NORMAL[1]))
                    || !NORMAL[2..]
                        .iter()
                        .any(|&d| self.block(offset(p, d)).as_deref() == Some("minecraft:water"))
                {
                    return None;
                }
                return Some(self.bite.unwrap_or(u16::MAX));
            }
            "pump" if matches!(name, "water" | "lava") => {
                return (state
                    .property(&self.h.block_states(), "level")
                    .ok()
                    .flatten()
                    == Some("0"))
                .then_some(41);
            }
            "miner" if name.ends_with("_ore") => {}
            "farmer"
                if matches!(
                    name,
                    "grass_block" | "dirt" | "coarse_dirt" | "rooted_dirt" | "podzol"
                ) && self.open(offset(p, NORMAL[1])) =>
            {
                return Some(crate::config::robot_work().tool);
            }
            "planter" if name == "farmland" && self.open(offset(p, NORMAL[1])) => return Some(crate::config::robot_work().plant),
            "harvester" => {
                let max = match name {
                    "wheat" | "carrots" | "potatoes" => "7",
                    "beetroots" => "3",
                    _ => return None,
                };
                return (state.property(&self.h.block_states(), "age").ok().flatten() == Some(max))
                    .then_some(crate::config::robot_work().harvest);
            }
            _ => return None,
        }
        let states = self.h.block_states();
        let hardness = states.destroy_speed(state)?;
        if hardness < 0.
            || (states.requires_correct_tool(state) == Some(true)
                && states.is_correct_tool_for_drops(state, self.held?) != Some(true))
        {
            return None;
        }
        let speed = self.l.block_break_speed(self.h, p, self.held)?;
        if speed <= 0. {
            return None;
        }
        Some(((hardness * 30. / (speed * crate::config::robot_work().break_speed)) as u16).saturating_add(1))
    }
}
fn tool(board: &str, item: &str) -> bool {
    match board {
        "stripes" => true,
        "fisher" => item == "minecraft:fishing_rod",
        "beekeeper" => matches!(item, "minecraft:shears" | "minecraft:glass_bottle"),
        "knight" | "butcher" => item.ends_with("_sword"),
        "shepherd" | "leave_cutter" => item == "minecraft:shears",
        "lumberjack" => item.ends_with("_axe"),
        "shovelman" => item.ends_with("_shovel"),
        "miner" => item.ends_with("_pickaxe"),
        "farmer" => item.ends_with("_hoe"),
        "planter" => crop(item).is_some(),
        _ => false,
    }
}
fn crop(item: &str) -> Option<&'static str> {
    Some(match item {
        "minecraft:wheat_seeds" => "minecraft:wheat",
        "minecraft:beetroot_seeds" => "minecraft:beetroots",
        "minecraft:carrot" => "minecraft:carrots",
        "minecraft:potato" => "minecraft:potatoes",
        _ => return None,
    })
}
// 只缓存哪些面不是空气或管道。库存类型、内容、权限仍经当次能力查询。
pub fn forget_sides(dim: &str) {
    if let Some(f) = FLEETS.lock().unwrap().get_mut(dim) {
        f.supply_sides.clear();
    }
}
fn supply_sides(dim: &str, h: &dyn Host, l: LevelRef, base: Pos) -> u8 {
    if let Some(mask) = FLEETS
        .lock()
        .unwrap()
        .get(dim)
        .and_then(|f| f.supply_sides.get(&base).copied())
    {
        return mask;
    }
    let mut mask = 0;
    let mut loaded = true;
    let air = h.block_key("minecraft:air");
    for (i, d) in NORMAL.into_iter().enumerate() {
        let Some(state) = l.block_state(h, offset(base, d)) else {
            loaded = false;
            continue;
        };
        if Some(state.block()) != air && state.block() != crate::transport::block_key() {
            mask |= 1 << i;
        }
    }
    if loaded {
        let mut fleets = FLEETS.lock().unwrap();
        let cache = &mut fleets.entry(dim.to_owned()).or_default().supply_sides;
        if cache.len() >= 1024 {
            cache.clear()
        }
        cache.insert(base, mask);
    }
    mask
}

pub(super) fn equip(
    dim: &str,
    now: i64,
    h: &mut dyn ServerHost,
    l: LevelRef,
    base: Pos,
    board: &str,
    plan: Option<&construction::Plan>,
) -> Option<ItemStack> {
    let filters =
        super::logistics::signal(dim, now, base, super::logistics::TOOL).unwrap_or_default();
    let sides = supply_sides(dim, &*h, l, base);
    for (i, d) in NORMAL.into_iter().enumerate() {
        if sides & (1 << i) == 0 {
            continue;
        }
        let pos = offset(base, d);
        let Some(cap) = l.capability(h, &STORAGE, pos, Some(Direction::ALL[i ^ 1])) else {
            continue;
        };
        // 一次读取整页可见物品。空桶也只跨一次 WASM 边界，提取仍在宿主事务内。
        let mut page = StoragePage::new(54).ok()?;
        if cap.page(h, 0, &mut page).is_err() {
            continue;
        }
        for (r, amount) in page.entries() {
            if *amount > 0
                && (board != "stripes" || h.item_block(r.as_stack().item()).is_some())
                && plan.map_or_else(
                    || tool(board, &r.as_stack().item().id(&*h)),
                    |p| p.accepts(&*h, r.as_stack()),
                )
                && (filters.is_empty()
                    || filters.iter().any(|f| {
                        f.same_item(&crate::statement::host::stack_param(&*h, r.as_stack()))
                    }))
                && h.transaction(|h, tx| {
                    if cap.extract(h, tx, r, 1) == 1 {
                        Ok(())
                    } else {
                        Err(())
                    }
                })
                .is_ok()
            {
                return r.to_stack(1);
            }
        }
    }
    None
}
pub enum Effect {
    Unload(Pos),
    Work(Pos, &'static str),
    Transfer(Pos, bool, bool, Option<Pos>, bool),
}
pub fn apply(h: &mut dyn ServerHost, dim: &str, e: EntityRef, effect: Effect) {
    let Some(l) = h.level(dim) else { return };
    let Some(cargo) = e.capability(h, &ENTITY_ITEMS, ()) else {
        return;
    };
    match effect {
        Effect::Transfer(p, fluid, load, home, delivery) => {
            super::logistics::transfer(delivery, dim, home, h, l, e, p, fluid, load)
        }
        Effect::Work(p, board) => {
            let Some(state) = super::entity::state_of_in(h, dim, e) else {
                return;
            };
            let held = state.item_in_use.as_ref();
            if board == "builder" {
                if let Some(home) = state.linked_station
                    && let Some(item) = held
                    && let Some(plan) = construction::plan(h, l, dim, home.pos, Some(p), |_| true)
                    && plan.accepts(&*h, item)
                    && state.battery.stored - plan.cost > crate::config::robot_costs().safety
                {
                    let cost = plan.cost;
                    if plan.place(h, l) {
                        super::entity::with_state_in(h, dim, e, |s| {
                            s.item_in_use = None;
                            s.battery.stored -= cost;
                        });
                    }
                }
                return;
            }
            if matches!(board, "shepherd" | "butcher" | "knight") {
                if let Some(mut shears) = state.item_in_use
                    && tool(board, &shears.item().id(&*h))
                    && super::living::perform(board, &shears, h, l, e, p)
                {
                    let damage = shears.damage().saturating_add(1);
                    shears.set_damage(damage);
                    let next =
                        (damage < h.max_damage(shears.item()).unwrap_or(238)).then_some(shears);
                    if next.is_none() {
                        forget(h, dim, e.id());
                    }
                    super::entity::with_state_in(h, dim, e, |s| {
                        if next.is_none() {
                            s.job.abort();
                            s.item_active = false;
                        }
                        s.item_in_use = next;
                    });
                }
                return;
            }
            let scene = Scene {
                h: &*h,
                l,
                board,
                held,
                scan_limit: 0,
                sources: None,
                zone: None,
                filter: Default::default(),
                nav: None,
                bite: None,
            };
            if scene.candidate(p).is_none() {
                return;
            }
            if board == "fisher" {
                if let Some(rod) = state.item_in_use {
                    super::fishing::reel(h, l, dim, e, p, rod);
                }
                return;
            }
            if board == "stripes" {
                if let Some(held) = held
                    && let Some(at) = e.position(&*h)
                {
                    let from = [
                        at[0].floor() as i32,
                        (at[1] + 0.25).floor() as i32,
                        at[2].floor() as i32,
                    ];
                    if crate::transport::stripes::robot_place(h, l, dim, from, p, held) {
                        super::entity::with_state_in(h, dim, e, |s| s.item_in_use = None);
                    }
                }
                return;
            }
            if board == "pump" {
                let Some(fluid) = scene.block(p).and_then(|id| h.fluid_key(&id)) else {
                    return;
                };
                let Some(air) = h
                    .block_key("minecraft:air")
                    .and_then(|k| h.block_state_default(k))
                else {
                    return;
                };
                let Some(tank) = e.capability(h, &ENTITY_FLUIDS, None) else {
                    return;
                };
                let r = FluidResource::of(&FluidStack::new(fluid, 1000));
                let _ = h.transaction(|h, tx| {
                    if tank.insert_any(h, tx, &r, 1000) != 1000
                        || l.set_block(
                            h,
                            p,
                            air,
                            BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
                        )
                        .ok()
                            != Some(true)
                    {
                        return Err(());
                    }
                    Ok(())
                });
                return;
            }
            if board == "picker" {
                let nearby = l
                    .entities_in(&*h, p.map(f64::from), p.map(|x| f64::from(x) + 1.))
                    .unwrap_or_default();
                for target in nearby.into_iter().take(256) {
                    if target.block_position(&*h) != Some(p) {
                        continue;
                    }
                    let Some(item) = h.item_entity(target) else {
                        continue;
                    };
                    let Some(stack) = item.stack(&*h) else {
                        continue;
                    };
                    let r = ItemResource::of(&stack);
                    let _ = h.transaction(|h, tx| {
                        if cargo.insert_any(h, tx, &r, stack.count()) != stack.count()
                            || !target.discard(h)
                        {
                            return Err(());
                        }
                        Ok(())
                    });
                    break;
                }
                return;
            }
            let (at, replacement, harvest) = match board {
                "farmer" => (
                    p,
                    match scene.block(p).as_deref() {
                        Some("minecraft:coarse_dirt" | "minecraft:rooted_dirt") => "minecraft:dirt",
                        _ => "minecraft:farmland",
                    },
                    false,
                ),
                "planter" => {
                    let Some(seed) = held.and_then(|s| crop(&s.item().id(&*h))) else {
                        return;
                    };
                    (offset(p, NORMAL[1]), seed, false)
                }
                _ => (p, "minecraft:air", true),
            };
            let Some(next) = h
                .block_key(replacement)
                .and_then(|k| h.block_state_default(k))
            else {
                return;
            };
            let bottling = board == "beekeeper"
                && held.is_some_and(|s| s.item().id(&*h) == "minecraft:glass_bottle");
            let (next, drops) = if board == "beekeeper" {
                let Some(hive) = l.block_state(&*h, p) else {
                    return;
                };
                let Ok(emptied) = hive.with(&h.block_states(), "honey_level", "0") else {
                    return;
                };
                let (name, count) = if bottling {
                    ("minecraft:honey_bottle", 1)
                } else {
                    ("minecraft:honeycomb", 3)
                };
                let Ok(id) = Identifier::parse(name) else {
                    return;
                };
                let Some(items) = h.item_key(&id).and_then(|key| ItemStack::new(key, count)) else {
                    return;
                };
                (emptied, vec![items])
            } else if harvest {
                let Ok(Some(drops)) = l.block_drops(h, p, held, Some(e)) else {
                    return;
                };
                (next, drops)
            } else {
                (next, Vec::new())
            };
            let done = h.transaction(|h, tx| {
                for stack in &drops {
                    let r = ItemResource::of(stack);
                    if cargo.insert_any(h, tx, &r, stack.count()) != stack.count() {
                        return Err(());
                    }
                }
                let flags = BlockUpdateFlags::CLIENTS
                    | BlockUpdateFlags::NEIGHBORS
                    | BlockUpdateFlags::SUPPRESS_DROPS;
                if l.set_block(h, at, next, flags).ok() != Some(true) {
                    return Err(());
                }
                Ok(())
            });
            if done.is_ok()
                && let Some(mut tool) = state.item_in_use
            {
                let next = if board == "planter" || bottling {
                    tool.shrink(1)
                } else {
                    let damage = tool.damage().saturating_add(1);
                    tool.set_damage(damage);
                    (damage < h.max_damage(tool.item()).unwrap_or(u32::MAX)).then_some(tool)
                };
                super::entity::with_state_in(h, dim, e, |s| s.item_in_use = next);
            }
        }
        Effect::Unload(base) => {
            for slot in 0..4 {
                let Some(r) = cargo.resource(h, slot) else {
                    continue;
                };
                for (i, d) in NORMAL.into_iter().enumerate() {
                    let pos = offset(base, d);
                    if !l.is_loaded(&*h, pos) {
                        continue;
                    }
                    let Some(dst) = l.capability(h, &ITEMS, pos, Some(Direction::ALL[i ^ 1]))
                    else {
                        continue;
                    };
                    let count = cargo.amount(h, slot);
                    let moved = h
                        .transaction(|h, tx| {
                            let n = dst.insert_any(h, tx, &r, count);
                            if n == 0 || cargo.extract(h, tx, slot, &r, n) != n {
                                return Err(());
                            }
                            Ok(n)
                        })
                        .unwrap_or(0);
                    if moved == count {
                        break;
                    }
                }
            }
        }
    }
}
pub fn tick(
    h: &mut dyn ServerHost,
    dim: &str,
    e: EntityRef,
    s: &mut RobotState,
    dirty: &mut bool,
    parked: &mut u8,
) -> Option<Effect> {
    let station = s.linked_station?;
    let board = board_by_id(&s.board_id).key;
    if !matches!(
        board,
        "lumberjack"
            | "builder"
            | "fisher"
            | "stripes"
            | "shepherd"
            | "butcher"
            | "knight"
            | "leave_cutter"
            | "shovelman"
            | "farmer"
            | "miner"
            | "harvester"
            | "planter"
            | "beekeeper"
            | "pump"
            | "picker"
            | "carrier"
            | "delivery"
            | "fluid_carrier"
    ) {
        return None;
    }
    let id = e.id();
    // 航点之间没有可选动作。恢复存档后必须先重新取得租约，低电仍逐刻核算返航。
    if s.target.is_some()
        && s.current_station.is_none()
        && (s.job.returning
            || s.job.work.is_some_and(|p| {
                let Some(side) = station.side() else {
                    return false;
                };
                let home = offset(station.pos, NORMAL[side as usize]);
                let reserve = crate::config::robot_costs()
                    .threshold(distance(home, p) + 64, s.battery.capacity);
                s.battery.stored > reserve
                    && s.job.contains(home, p)
                    && s.work_cell(p)
                    && FLEETS
                        .lock()
                        .unwrap()
                        .get(dim)
                        .is_some_and(|f| f.leases.owns(id, p))
            }))
    {
        s.battery.stored = (s.battery.stored - crate::config::robot_costs().movement).max(0);
        *dirty = true;
        return None;
    }
    let l = h.level(dim)?;
    let now = l.game_time(&*h)? as i64;
    let mut station = super::charging::destination(h, l, dim, s, now, dirty)?;
    let mut docked = s.current_station == Some(station);
    let carrier = matches!(board, "carrier" | "delivery" | "fluid_carrier");
    let fluid = board == "fluid_carrier";
    let delivery = board == "delivery";
    if s.charger.is_none()
        && let Some(args) = super::logistics::signal(dim, now, station.pos, super::logistics::GOTO)
    {
        if let Some(key) = super::logistics::point(h, &args)
            && key != station
            && l.is_loaded(&*h, key.pos)
            && super::entity::station_owner(dim, key).is_some()
            && !super::logistics::forbidden(h, dim, now, key.pos, s)
            && super::entity::with_book_in(h, dim, |b| b.take_as_main(key, s.robot_id))
        {
            s.linked_station = Some(key);
            s.last_main_station = Some(key);
            s.current_station = None;
            s.target = None;
            s.asleep = false;
            station = key;
            docked = false;
            forget(h, dim, id);
            *dirty = true;
        }
        if docked {
            return None;
        }
        if !s.job.returning {
            forget(h, dim, id);
            s.job.abort();
            s.target = None;
            s.item_active = false;
            *dirty = true;
        }
    }
    if docked
        && !s.job.returning
        && s.job.work.is_none()
        && !super::processor::permitted(dim, id, now)
    {
        return None;
    }
    let mut sources =
        carrier.then(|| super::logistics::sources(dim, station.pos, now, fluid, delivery));
    if board == "pump" && docked && s.fluid.is_some() {
        return ((now + i64::from(id)) % 20 == 0).then_some(Effect::Transfer(
            station.pos,
            true,
            false,
            None,
            false,
        ));
    }
    if carrier
        && docked
        && (if fluid {
            s.fluid.is_some()
        } else {
            s.cargo.iter().any(Option::is_some)
        })
    {
        if (if delivery {
            super::logistics::signal(dim, now, station.pos, super::logistics::REQUEST).is_some()
        } else {
            super::logistics::accepting(dim, station.pos, now, fluid)
        }) && (now + i64::from(id)) % 20 == 0
        {
            return Some(Effect::Transfer(
                station.pos,
                fluid,
                false,
                Some(station.pos),
                delivery,
            ));
        }
        return None;
    }
    if !matches!(
        board,
        "builder" | "harvester" | "pump" | "picker" | "carrier" | "delivery" | "fluid_carrier"
    ) && s.item_in_use.is_none()
        && docked
        && !s.job.returning
    {
        let phase = (now + i64::from(id)).rem_euclid(40) as u8;
        let item = (phase == 0)
            .then(|| equip(dim, now, h, l, station.pos, board, None))
            .flatten();
        if item.is_none() {
            if s.battery.stored > crate::config::robot_costs().safety
                && s.ticks_charging == 0
                && s.battery.stored <= s.battery.capacity.saturating_mul(2)
                && s.job.work.is_none()
                && s.target.is_none()
            {
                *parked = 41 - phase;
            }
            return None;
        }
        s.item_in_use = item;
        *dirty = true;
    }
    if !s.job.returning
        && !matches!(
            board,
            "builder" | "harvester" | "pump" | "picker" | "carrier" | "delivery" | "fluid_carrier"
        )
        && !tool(board, &s.item_in_use.as_ref()?.item().id(&*h))
    {
        return None;
    }
    if docked && s.job.work.is_none() && s.cargo.iter().any(Option::is_some) {
        if (now + i64::from(id)) % 20 == 0 {
            return Some(Effect::Unload(station.pos));
        }
        return None;
    }
    if docked && s.battery.stored <= crate::config::robot_costs().safety {
        return None;
    }
    if docked
        && s.job.work.is_none()
        && let Some(sources) = sources.as_mut()
    {
        if (now + i64::from(id)) % 20 != 0 {
            return None;
        }
        sources.retain(|&p| {
            !super::logistics::forbidden(&*h, dim, now, p, s)
                && super::logistics::has_supply(delivery, h, l, dim, now, station.pos, p, fluid)
        });
        if sources.is_empty() {
            return None;
        }
    }
    let home = offset(station.pos, NORMAL[station.side()? as usize]);
    let at = if docked {
        home
    } else {
        let [x, y, z] = e.position(&*h)?;
        [
            x.floor() as i32,
            (y + 0.25).floor() as i32,
            z.floor() as i32,
        ]
    };
    if board == "builder" && !s.job.returning {
        if let Some(p) = s.job.work {
            sources = Some(vec![p]);
        } else {
            if !docked || (now + i64::from(id)).rem_euclid(40) != 0 {
                return None;
            }
            let mut scope = s.job;
            let gate_area = super::logistics::area(&*h, dim, now, station.pos, false);
            if gate_area.is_some() {
                scope.area = gate_area
            }
            let plan =
                construction::plan(h, l, dim, station.pos, None, |p| {
                    scope.contains(home, p) && (gate_area.is_some() || s.work_cell(p))
                });
            let Some(plan) = plan.filter(|plan| {
                s.battery.stored - plan.cost > crate::config::robot_costs().safety
                    && s.item_in_use
                        .as_ref()
                        .is_none_or(|item| plan.accepts(&*h, item))
            }) else {
                if let Some(slot) = s.cargo.iter_mut().take(crate::config::get().robot_slots).find(|c| c.is_none())
                    && s.item_in_use.is_some()
                {
                    *slot = s.item_in_use.take();
                    *dirty = true;
                }
                return None;
            };
            if !FLEETS
                .lock()
                .unwrap()
                .entry(dim.to_owned())
                .or_default()
                .leases
                .acquire(id, plan.pos)
            {
                return None;
            }
            if s.item_in_use.is_none() {
                let Some(item) = equip(dim, now, h, l, station.pos, board, Some(&plan)) else {
                    forget(h, dim, id);
                    return None;
                };
                s.item_in_use = Some(item);
            }
            s.job.work = Some(plan.pos);
            *dirty = true;
            sources = Some(vec![plan.pos]);
        }
    }
    if matches!(board, "shepherd" | "butcher" | "knight") && !s.job.returning {
        if let Some(p) = s.job.work {
            if distance(at, p) <= 1 {
                sources = Some(super::living::candidates(board, h, l, p, p));
            }
        } else if FLEETS
            .lock()
            .unwrap()
            .get(dim)
            .is_none_or(|f| f.workers.get(&id).is_none_or(|w| w.ready(&f.leases)))
        {
            let [lo, hi] = s
                .job
                .area
                .unwrap_or([home.map(|x| x - 8), home.map(|x| x + 8)]);
            sources = Some(super::living::candidates(board, h, l, lo, hi));
        }
    }
    // 宿主读取可能重入钩子，不能持有全局锁。移出维度，无需复制路径、队列或租约。
    let mut fleet = FLEETS.lock().unwrap().remove(dim).unwrap_or_default();
    fleet.nav.get_mut().begin(now);
    // 逻辑门指定的区域整体取代机器人自己的工作区，地图涂色不再叠加限制。
    let gate_area = super::logistics::area(&*h, dim, now, station.pos, carrier);
    let mut scene = Scene {
        nav: Some(&fleet.nav),
        bite: fleet.casts.get(&id).copied(),
        filter: super::logistics::signal(&dim, now, station.pos, super::logistics::WORK)
            .unwrap_or_default(),
        sources,
        zone: if gate_area.is_some() { None } else { s.zone.as_deref() },
        scan_limit: 0,
        h: &*h,
        l,
        board,
        held: s.item_in_use.as_ref(),
    };
    // 鱼漂不随区块存盘。重载后从抛竿准备阶段开始。
    if board == "fisher" && scene.bite.is_none() && s.job.progress >= crate::config::robot_work().cast {
        s.job.progress = 0;
        *dirty = true;
    }
    let prior = s.job;
    if gate_area.is_some() {
        s.job.area = gate_area;
    }
    let input = Input {
        id,
        home,
        at,
        energy: s.battery.stored,
        return_threshold: crate::config::robot_costs().threshold(distance(at, home), s.battery.capacity),
        flying: s.target.is_some(),
        docked,
    };
    if !s.job.returning
        && s.job.work.is_none()
        && !matches!(board, "picker" | "shepherd" | "butcher" | "knight")
        && fleet
            .workers
            .get(&id)
            .is_none_or(|w| w.ready(&fleet.leases))
    {
        fleet.budget.publish(
            now,
            id,
            scheduler::Demand {
                requested: 24,
                waiting: 1,
                ..Default::default()
            },
        );
        scene.scan_limit = fleet.budget.acquire(now, id, 24);
    }
    let action =
        fleet
            .workers
            .entry(id)
            .or_default()
            .tick(&scene, &mut fleet.leases, &mut s.job, input);
    if board == "fisher" {
        if let Some(p) = s.job.work
            && s.job.progress == crate::config::robot_work().cast
        {
            if let Some(duration) = super::fishing::cast(h, l, e, p) {
                fleet.casts.insert(id, duration);
            } else {
                fleet.leases.release(id);
                s.job.abort();
            }
        }
        if s.job.progress == 0
            && fleet.casts.remove(&id).is_some()
            && !matches!(action, Action::Harvest(_))
        {
            let _ = e.reel_in_fishing_hook(h);
        }
    }
    FLEETS.lock().unwrap().insert(dim.to_owned(), fleet);
    s.job.area = prior.area;
    *dirty |= prior != s.job;
    if prior.progress != s.job.progress || matches!(action, Action::Harvest(_)) {
        s.battery.stored = (s.battery.stored - crate::config::robot_costs().work(board)).max(0);
        s.item_active = s.job.progress > 0
    }
    match action {
        Action::Wait => {}
        Action::Move(p) => {
            s.current_station = None;
            s.asleep = false;
            s.speed = MOVE_SPEED;
            s.target = Some(p.map(|x| f64::from(x) + 0.5));
            *dirty = true
        }
        Action::Stop => {
            s.target = None;
            *dirty = true
        }
        Action::Dock => {
            s.current_station = Some(station);
            s.target = None;
            *dirty = true;
            if carrier || s.charger.is_some() {
                return None;
            }
            return Some(Effect::Unload(station.pos));
        }
        Action::Harvest(p) if carrier => {
            return Some(Effect::Transfer(
                p,
                fluid,
                true,
                Some(station.pos),
                delivery,
            ));
        }
        Action::Harvest(p) => return Some(Effect::Work(p, board)),
    }
    if s.target.is_some() {
        s.battery.stored = (s.battery.stored - crate::config::robot_costs().movement).max(0);
        *dirty = true
    }
    None
}
