//! 滑槽的吸入口取自方块状态。接收、分发和实体扣件均使用宿主事务。
mod logic;
use super::{
    hot::CRAFT,
    workbench::{self, side},
};
use crate::{
    gui::{
        self,
        frame::{self, Menu, Ui},
        ghost,
        pos::Rect,
        widget::{Click, Id},
    },
    inventory::{host::stack_max_of, stack::Stack},
    util::{self, Pos},
};
use mod_api::*;
use std::{cell::RefCell, collections::BTreeMap, sync::OnceLock};
const BLOCK: &str = "buildcraftfactory:chute";
static KEY: OnceLock<BlockKey> = OnceLock::new();
#[derive(Default)]
struct Chute {
    dirty: bool,
    last_tick: Option<i64>,
    face: usize,
    mask: u8,
    entity: Option<BlockEntityRef>,
    ports: [Option<Capability<dyn ItemStorage>>; 6],
    filter: Option<ItemStack>,
    owner: Option<String>,
}
type World = BTreeMap<Pos, Chute>;
// 宿主库存能力不是 Send。仅在服务端线程保存，离开维度或卸载区块时丢弃。
thread_local! {
    static ALL: RefCell<BTreeMap<String, World>> = const { RefCell::new(BTreeMap::new()) };
}
fn track(d: &str, p: Pos) {
    ALL.with_borrow_mut(|a| a.entry(d.into()).or_default().entry(p).or_default().dirty = true);
}
pub fn changed(d: &str, p: Pos, old: BlockState, new: BlockState) {
    if Some(&old.block()) == KEY.get() && old.block() != new.block() {
        super::hot::remove_craft(d, p);
        ALL.with_borrow_mut(|a| {
            if let Some(w) = a.get_mut(d) {
                w.remove(&p);
            }
        });
    }
    if Some(&new.block()) == KEY.get() {
        track(d, p)
    }
    ALL.with_borrow_mut(|a| {
        if let Some(w) = a.get_mut(d)
            && !w.is_empty()
        {
            for v in util::NORMAL {
                let at = std::array::from_fn(|i| p[i] + v[i]);
                if let Some(m) = w.get_mut(&at) {
                    m.dirty = true
                }
            }
        }
    });
}
pub fn forget(d: Option<&str>, chunk: Option<[i32; 2]>) {
    ALL.with_borrow_mut(|a| match (d, chunk) {
        (Some(d), Some(c)) => {
            if let Some(w) = a.get_mut(d) {
                w.retain(|p, _| [p[0] >> 4, p[2] >> 4] != c)
            }
        }
        (Some(d), None) => {
            a.remove(d);
        }
        _ => a.clear(),
    });
}
fn collect(h: &mut dyn ServerHost, l: LevelRef, p: Pos, m: &Chute, e: BlockEntityRef) {
    let mut low = p.map(f64::from);
    let mut high = low.map(|v| v + 1.);
    for (i, n) in util::NORMAL[m.face].iter().enumerate() {
        if *n > 0 {
            low[i] = high[i];
            high[i] += 0.25
        }
        if *n < 0 {
            high[i] = low[i];
            low[i] -= 0.25
        }
    }
    let Some(found) = l.entities_in(h, low, high) else {
        return;
    };
    let mut limit = 3;
    for entity in found {
        let place = ItemPlace::ItemEntity { id: entity.id() };
        let Some(stack) = h.item_entity(entity).and_then(|it| it.stack(h)) else {
            continue;
        };
        if m.filter.as_ref().is_some_and(|s| !s.same_item(&stack)) {
            continue;
        }
        let size = stack_max_of(h, &stack);
        let key = ItemResource::of(&stack);
        let mut remaining = limit.min(stack.count());
        for i in 0..4 {
            let Ok(slot) = e.item_slot(h, i) else {
                continue;
            };
            if slot.as_ref().is_some_and(|s| !s.same_item(&stack)) {
                continue;
            }
            let old = slot.as_ref().map_or(0, ItemStack::count);
            let n = remaining.min(size.saturating_sub(old));
            if n > 0
                && h.transaction(|h, t| {
                    if place.extract(h, t, &key, n) != n {
                        return Err(());
                    }
                    e.set_item_slot(h, t, i, stack.with_count(n + old))
                        .map_err(|_| ())?;
                    Ok(())
                })
                .is_ok()
            {
                remaining -= n;
                limit -= n;
            }
            if remaining == 0 {
                break;
            }
        }
        if limit == 0 {
            break;
        }
    }
}
fn distribute(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: Pos,
    m: &Chute,
    e: BlockEntityRef,
    seed: u64,
    t: &Transaction,
    nearby: &mut BTreeMap<Pos, bool>,
) -> Result<bool, ()> {
    // 同一刻先尝试所有方块，再按同样的顺序尝试实体。只读到首个可出货的槽。
    let order = logic::order(63 ^ (1 << m.face), seed);
    let mut slot = 0;
    let mut held = None;
    let mut work = false;
    let mut visited = Vec::new();
    for entities in [false, true] {
        if entities {
            // 一个区段共用本刻的粗筛结果，边界向外扩一格，仍按每个相邻方块精查。
            let origin = p.map(|x| x & !15);
            let possible = nearby.entry(origin).or_insert_with(|| {
                l.entities_in(
                    h,
                    origin.map(|x| f64::from(x) - 1.),
                    origin.map(|x| f64::from(x) + 17.),
                )
                .is_some_and(|list| list.into_iter().any(|e| h.living(e).is_none()))
            });
            if !*possible {
                break;
            }
        }
        for &i in &order {
            if !entities && m.mask & (1 << i) == 0 {
                continue;
            }
            let a = side(l, p, i);
            let low = a.pos.map(f64::from);
            let targets = if entities {
                l.entities_in(h, low, low.map(|v| v + 1.))
                    .unwrap_or_default()
            } else {
                vec![]
            };
            for index in 0..if entities { targets.len() } else { 1 } {
                while held.is_none() {
                    if slot >= 4 {
                        return Ok(work);
                    }
                    let Ok(stack) = e.item_slot(h, slot) else {
                        return Ok(work);
                    };
                    if logic::next(std::slice::from_ref(&stack), m.filter.as_ref()).is_some() {
                        held = stack;
                    } else {
                        slot += 1;
                    }
                }
                let Some(stack) = held.as_ref() else {
                    return Ok(work);
                };
                let resource = ItemResource::of(stack);
                let inserted = if entities {
                    let entity = targets[index];
                    if visited.contains(&entity.id()) || h.living(entity).is_some() {
                        continue;
                    }
                    visited.push(entity.id());
                    let Some(cap) = entity.capability(h, &ENTITY_AUTOMATION, a.side) else {
                        continue;
                    };
                    cap.insert_any(h, t, &resource, 1) == 1
                } else {
                    let temporary;
                    let cap = if let Some(c) = &m.ports[i] {
                        c
                    } else {
                        temporary = l.capability(h, &STORAGE, a.pos, a.side);
                        let Some(c) = temporary.as_ref() else {
                            continue;
                        };
                        c
                    };
                    cap.insert(h, t, &resource, 1) == 1
                };
                if inserted {
                    let rest = stack.with_count(stack.count() - 1);
                    e.set_item_slot(h, t, slot, rest.clone()).map_err(|_| ())?;
                    held = rest;
                    if held.is_none() {
                        slot += 1;
                    }
                    work = true
                }
            }
        }
    }
    Ok(work)
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, d: &str) {
    let Some(mut w) = ALL.with_borrow_mut(|a| a.remove(d)) else {
        return;
    };
    let now = l.game_time(h);
    let mut stale = Vec::new();
    let mut active = Vec::new();
    for (&p, m) in &mut w {
        if m.dirty {
            let Some(e) = h.block_entity(l, p) else {
                if l.block(h, p) != KEY.get().copied() {
                    stale.push(p);
                }
                continue;
            };
            let Some(n) = e.data(h) else { continue };
            m.entity = Some(e);
            workbench::size_slots(h, e, 3);
            m.owner = util::text(&n, "Owner");
            m.filter = ghost::load(h, &n, "Filter", 0);
            let mut data = vec![];
            gui::items::publish(h, m.filter.as_ref(), &mut data);
            let _ = e.set_data_slots(h, data);
            m.face = util::property(h, l, p, "facing")
                .and_then(|v| util::direction(&v))
                .unwrap_or(0);
            m.mask = 0;
            for i in 0..6 {
                let a = side(l, p, i);
                let port = (i != m.face)
                    .then(|| l.capability(h, &STORAGE, a.pos, a.side))
                    .flatten();
                let connected = port.is_some();
                // 原生 GameStorage 每次按坐标重新解析当前槽，邻居变化时更新连接。
                m.ports[i] = port.filter(|cap| cap.owner() == "the game");
                if connected {
                    m.mask |= 1 << i
                }
                let key = format!("connected_{}", util::SIDES[i]);
                let value = if connected { "true" } else { "false" };
                if util::property(h, l, p, &key).as_deref() != Some(value) {
                    let _ = h.set_block_property(p, &key, value);
                }
            }
            m.dirty = false;
        }
        // 即使 /tick freeze，宿主仍会派发 level_tick_post。
        if m.last_tick == now {
            continue;
        }
        m.last_tick = now;
        let initial = CRAFT.read(h, p);
        if initial.off || l.has_neighbor_signal(h, p) {
            continue;
        }
        let mut s = *initial;
        let pickup = logic::pickup(&mut s.progress, &mut s.power, m.face == 1);
        if s != *initial {
            CRAFT.put(h.dimension(), p, s);
        }
        if let Some(e) = m.entity {
            if pickup {
                collect(h, l, p, m, e);
            }
            active.push((p, e));
        }
    }
    // 同一维度本刻的所有出货共享事务，避免逐件建立和提交事务。
    // 源槽写回失败会回滚整批，再分开执行，避免一个失效容器拖住其他滑槽。
    let mut nearby = BTreeMap::new();
    let mut send =
        |h: &mut dyn ServerHost, t: &Transaction, p: Pos, e: BlockEntityRef, m: &Chute| {
            let seed = now.unwrap_or_default() as u64 ^ (p[0] as u64).rotate_left(17) ^ p[2] as u64;
            distribute(h, l, p, m, e, seed, t, &mut nearby)
        };
    let mut done = Vec::new();
    if !active.is_empty()
        && h.transaction(|h, t| {
            for &(p, e) in &active {
                if send(h, t, p, e, &w[&p])? {
                    done.push(p);
                }
            }
            Ok::<_, ()>(())
        })
        .is_err()
    {
        done.clear();
        for (p, e) in active {
            if h.transaction(|h, t| send(h, t, p, e, &w[&p])) == Ok(true) {
                done.push(p);
            }
        }
    }
    for p in done {
        if let Some(m) = w.get_mut(&p) {
            workbench::award(h, &mut m.owner, "buildcraftfactory:retired_hopper");
        }
    }
    for p in stale {
        w.remove(&p);
    }
    if !w.is_empty() {
        ALL.with_borrow_mut(|a| a.insert(d.into(), w));
    }
}
pub fn claim(h: &dyn ClientHost, e: &mut RightClickBlockEvent<'_>) -> bool {
    let Some(l) = h.level(&e.click.dimension.key().id()) else {
        return false;
    };
    if l.block(h, e.click.pos) != KEY.get().copied()
        || (e.click.stack.is_some()
            && h.player(e.click.player)
                .and_then(|p| p.is_secondary_use_active(h))
                == Some(true))
    {
        return false;
    }
    *e.cancellation_result = InteractionResult::Success;
    true
}
struct ScreenPart;
struct ChuteBlock;
static SCREEN: ScreenPart = ScreenPart;
impl Menu for ScreenPart {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [176., 153.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![
            Some([62., 18.]),
            Some([80., 18.]),
            Some([98., 18.]),
            Some([80., 36.]),
        ]
    }
    fn background(&self, u: &mut Ui<'_>) {
        u.sprite(
            Rect::size(176., 153.),
            "buildcraftfactory:gui/chute",
            [0., 0., 176., 153.],
        );
    }
    fn controls(&self, u: &mut Ui<'_>) {
        let rect = Rect::at(125., 25.);
        u.slot(rect, 0xff8b8b8b);
        u.ghost_at(Id(1), rect, 0);
        u.tip(rect, "Filter");
        u.help(gui::help::Help::new(
            Rect::new(61., 17., 54., 18.),
            0xff88cc88,
            "buildcraft.help.chute.inventory.title",
            "buildcraft.help.chute.inventory.desc",
        ));
        u.help(gui::help::Help::new(
            Rect::at(80., 36.),
            0xff66aaff,
            "buildcraft.help.chute.buffer.title",
            "buildcraft.help.chute.buffer.desc",
        ));
        u.help_ledger();
    }
    fn press(&self, h: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>, id: Id, c: Click) -> bool {
        let changed =
            ghost::press(h, e, id, c, Id(1), 1, "Filter", ghost::Count::One) == Some(true);
        if changed {
            track(h.dimension(), e.context.pos)
        }
        changed
    }
}
#[mod_api::horizon_part]
impl BlockPart for ChuteBlock {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let f = if e.context.pitch > 45. {
            1
        } else if e.context.pitch < -45. {
            0
        } else {
            [2, 5, 3, 4][((e.context.yaw / 90. + 0.5).floor() as i32).rem_euclid(4) as usize]
        };
        l.state_with_property(e.state, "facing", util::SIDES[f])
            .map(Some)
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        workbench::open(h, e.click, 3)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        if h.player(e.click.player)?.is_secondary_use_active(h) == Some(true) {
            return None;
        }
        workbench::open(h, e.click, 3)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for ScreenPart {
    fn pre_remove_side_effects(
        &self,
        _: &mut dyn LevelRandomHost,
        e: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        e.drops.extend(e.entity.items.iter().flatten().cloned());
    }
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(h) = side else { return };
        if let (Some(p), Some(l)) = (e.entity.position(h), e.entity.level(h)) {
            if let Some(d) = l.dimension().id(h) {
                super::hot::restore(h, e.entity, p);
                track(&d, p);
            }
        }
    }
    fn screen(&self, _: &dyn Host, e: &mut ScreenEvent<'_>) -> Option<Screen> {
        (e.block == BLOCK).then(|| gui::screen(&SCREEN))
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        frame::draw(h, e.draw, e.origin, e.data, &SCREEN);
    }
    fn screen_click(&self, h: &dyn ClientHost, e: &mut ScreenClickEvent<'_>) -> Option<i32> {
        frame::click(h, e.at, e.right, &SCREEN)
    }
    fn screen_tooltip(&self, h: &dyn ClientHost, e: &mut ScreenTooltipEvent<'_>) {
        frame::tooltip(h, e.at, e.lines, &SCREEN);
    }
    fn menu_button(&self, h: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>) {
        frame::press(h, e, &SCREEN);
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let b = r.block_key(BLOCK);
    let _ = KEY.set(b);
    let k = r.block_entity_type("chute").blocks(&[BLOCK]).build();
    r.block_entity_part(&k, ScreenPart)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(b, ChuteBlock);
    let item = r.item_key(BLOCK);
    r.item_part(item, workbench::Owner);
    let rules = gui::menu::Rules::default();
    gui::menu::declare(BLOCK, BLOCK, rules);
    let mut c = rules.container(4, BLOCK);
    c.outputs.clear();
    r.block_container(&b, c);
    workbench::power::register(r, b, true);
    Ok(())
}

#[mod_api::horizon_part]
impl BlockPart for ScreenPart {}
pub(super) fn matches(b: BlockKey) -> bool {
    KEY.get() == Some(&b)
}
