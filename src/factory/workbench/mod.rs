//! 自动工作台。物品只保存在方块实体，邻箱与本机共用事务。
pub(crate) mod logic;
pub(crate) mod power;
use super::{hot::CRAFT, machine_recipe};
use crate::inventory::host::stack_max_of;
use crate::{
    gui::{
        self,
        frame::{self, Menu, Ui},
        ghost,
        pos::Rect,
        widget::{Click, Id},
    },
    inventory::{craft::Assembled, stack::merge_same_items},
    util::{self, Pos},
};
use mod_api::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex, OnceLock},
};
const BLOCK: &str = "buildcraftfactory:autoworkbench_item";
static KEY: OnceLock<BlockKey> = OnceLock::new();
struct Plan {
    needs: Vec<ItemStack>,
    recipe: Assembled<ItemStack>,
}
#[derive(Default)]
struct Machine {
    plan: Option<Arc<Plan>>,
    dirty: bool,
    last_tick: Option<i64>,
    signal: bool,
    data: Vec<i32>,
    publish: bool,
    owner: Option<String>,
}
type World = BTreeMap<Pos, Machine>;
static ALL: LazyLock<Mutex<BTreeMap<String, World>>> = LazyLock::new(Default::default);
fn load(h: &dyn ServerHost, l: LevelRef, n: &Compound) -> Option<Arc<Plan>> {
    let cells: Vec<_> = (0..9).map(|i| ghost::load(h, n, "blueprint", i)).collect();
    let recipe = machine_recipe::lookup(h, l, &cells)?;
    Some(Arc::new(Plan {
        needs: merge_same_items(cells.into_iter().flatten().collect()),
        recipe,
    }))
}
pub fn changed(dim: &str, p: Pos, old: BlockState, new: BlockState) {
    if old.block() == new.block() {
        return;
    }
    if Some(&old.block()) == KEY.get() {
        super::hot::remove_craft(dim, p);
        if let Some(w) = ALL.lock().unwrap().get_mut(dim) {
            w.remove(&p);
        }
    }
    if Some(&new.block()) == KEY.get() {
        ALL.lock().unwrap().entry(dim.into()).or_default().insert(
            p,
            Machine {
                dirty: true,
                ..Default::default()
            },
        );
    }
}
pub fn forget(dim: Option<&str>, chunk: Option<[i32; 2]>) {
    let mut a = ALL.lock().unwrap();
    if let Some(d) = dim {
        if let Some(c) = chunk {
            if let Some(w) = a.get_mut(d) {
                let mut counts = UNLOADS.lock().unwrap();
                for ((name, p), n) in counts.iter_mut() {
                    if name == d && [p[0] >> 4, p[2] >> 4] == c && w.contains_key(p) {
                        *n += 1;
                    }
                }
                w.retain(|p, _| [p[0] >> 4, p[2] >> 4] != c)
            }
        } else {
            a.remove(d);
        }
    } else {
        UNLOADS.lock().unwrap().clear();
        a.clear()
    }
}
pub(super) fn side(level: LevelRef, p: Pos, i: usize) -> BlockSide {
    BlockSide {
        level,
        pos: std::array::from_fn(|j| p[j] + util::NORMAL[i][j]),
        side: Some(Direction::ALL[i ^ 1]),
    }
}
fn process(h: &mut dyn ServerHost, l: LevelRef, p: Pos, plan: &Plan, commit: bool) -> bool {
    let Some(e) = h.block_entity(l, p) else {
        return false;
    };
    let Ok(before) = (0..10)
        .map(|i| e.item_slot(h, i))
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    let mut after = before.clone();
    let east = side(l, p, 5);
    if !l.is_loaded(h, east.pos) {
        return false;
    }
    let dest = l.capability(h, &STORAGE, east.pos, east.side);
    let result = &plan.recipe.result;
    let output = ItemResource::of(result);
    let count = u64::from(result.count());
    if let Some(cap) = &dest {
        if cap.space_for(h, &output).unwrap_or(0) < count {
            return false;
        }
    } else if !logic::put(&mut after[..1], result, stack_max_of(h, result)) {
        return false;
    }
    h.transaction(|h, tx| {
        if !logic::consume(&mut after[1..], &plan.needs, |i, s, n| {
            let a = side(l, p, i);
            let Some(cap) = l.capability(h, &STORAGE, a.pos, a.side) else {
                return 0;
            };
            let k = ItemResource::of(s);
            let count = u64::from(n);
            (if commit {
                cap.extract(h, tx, &k, count)
            } else {
                cap.amount(h, &k).unwrap_or(0)
            })
            .min(count) as u32
        }) {
            return Err(());
        }
        for s in plan.recipe.remainders.iter().flatten() {
            if !logic::put(&mut after[1..], s, stack_max_of(h, s)) {
                return Err(());
            }
        }
        if commit {
            if let Some(cap) = &dest
                && cap.insert(h, tx, &output, count) != count
            {
                return Err(());
            }
            for (i, (a, b)) in before.iter().zip(after).enumerate() {
                if a != &b {
                    e.set_item_slot(h, tx, i as u32, b).map_err(|_| ())?;
                }
            }
        }
        Ok(())
    })
    .is_ok()
}
pub fn reload() {
    for m in ALL
        .lock()
        .unwrap()
        .values_mut()
        .flat_map(|w| w.values_mut())
    {
        m.dirty = true
    }
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, d: &str) {
    let Some(mut w) = ALL.lock().unwrap().remove(d) else {
        return;
    };
    let open = gui::menu::open_positions();
    let now = l.game_time(h);
    let mut stale = Vec::new();
    for (&p, m) in &mut w {
        if m.dirty {
            let Some(e) = h.block_entity(l, p) else {
                if l.block(h, p) != KEY.get().copied() {
                    stale.push(p);
                }
                continue;
            };
            let Some(n) = e.data(h) else { continue };
            size_slots(h, e, 9);
            m.plan = load(h, l, &n);
            m.owner = util::text(&n, "Owner");
            m.dirty = false;
            m.signal = util::byte(&n, "RequiresSignal") != 0;
            let mut data = vec![];
            ghost::publish(h, &n, "blueprint", 9, &mut data);
            gui::items::publish(
                h,
                m.plan.as_ref().map(|plan| &plan.recipe.result),
                &mut data,
            );
            if let Some(plan) = &m.plan {
                for f in logic::filters(&plan.needs, |s| stack_max_of(h, s)) {
                    gui::items::publish(h, Some(&f), &mut data);
                }
            }
            data.resize(40, 0);
            data[39] = m.signal as i32;
            m.data = data;
            m.publish = true;
        }
        let initial = CRAFT.read(h, p);
        let mut s = *initial;
        let advance = m.last_tick != now;
        m.last_tick = now;
        if advance && !s.off && (!m.signal || l.has_neighbor_signal(h, p)) {
            let ready = m
                .plan
                .as_ref()
                .is_some_and(|plan| process(h, l, p, plan, s.power >= logic::COST));
            if s.step(ready) {
                award(h, &mut m.owner, "buildcraftfactory:lazy_crafting");
                s.power = if m
                    .plan
                    .as_ref()
                    .is_some_and(|plan| process(h, l, p, plan, false))
                {
                    1
                } else {
                    0
                };
            }
        }
        if s != *initial {
            CRAFT.put(h.dimension(), p, s);
        }
        if m.data.len() == 40 && (m.publish || open.contains(&p)) {
            let progress = (s.power * 23 / logic::COST) as i32;
            if (m.publish || m.data[38] != progress)
                && let Some(e) = h.block_entity(l, p)
            {
                m.data[38] = progress;
                m.publish = e.set_data_slots(h, m.data.clone()).is_err();
            }
        }
    }
    for p in stale {
        w.remove(&p);
    }
    if !w.is_empty() {
        ALL.lock().unwrap().insert(d.into(), w);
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
struct Bench;
struct BenchBlock;
static SCREEN: Bench = Bench;
impl Menu for Bench {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [176., 197.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        std::iter::once(Some([124., 35.]))
            .chain((0..9).map(|i| Some([8. + 18. * i as f32, 84.])))
            .collect()
    }
    fn background(&self, u: &mut Ui<'_>) {
        let [w, h] = self.size();
        u.machine_panel(w, h, self.inventory_y());
        for rect in crate::gui::pos::slots(29., 16., 3, 9)
            .chain(crate::gui::pos::slots(7., 83., 9, 9))
            .chain([Rect::at(92., 26.)])
        {
            u.slot(rect, 0xff_8b_8b_8b);
        }
        u.slot(Rect::new(119., 30., 26., 26.), 0xff_8b_8b_8b);
        u.sprite(
            Rect::new(90., 47., 23., 10.),
            "container/furnace/burn_progress",
            [0., 0., 24., 16.],
        );
    }
    fn controls(&self, u: &mut Ui<'_>) {
        for i in 0..9 {
            u.ghost_at(
                Id(1 + i as u16),
                Rect::at(30. + (i % 3) as f32 * 18., 17. + (i / 3) as f32 * 18.),
                2 * i,
            );
        }
        u.preview(
            Rect::at(93., 27.),
            machine_recipe::preview(u.host(), u.data()),
        );
        let progress = u.data().get(38).copied().unwrap_or(0) as f32;
        if progress > 0. {
            let width = progress.clamp(0., 23.);
            u.sprite_tinted(
                Rect::new(90., 47., width, 10.),
                "container/furnace/burn_progress",
                [0., 0., width * (24. / 23.), 16.],
                Some(0xff_f2_ae_60),
            );
        }
        for (r, field, color) in [
            (Rect::new(29., 16., 54., 54.), "recipe", 0xff66aaff),
            (Rect::new(7., 83., 162., 18.), "materials", 0xff88cc88),
            (Rect::at(124., 35.), "result", 0xffddcc55),
            (Rect::at(93., 27.), "preview", 0xffccaaff),
            (Rect::new(90., 47., 23., 10.), "progress", 0xffccaaff),
        ] {
            u.help(gui::help::Help::new(
                r,
                color,
                &format!("buildcraft.help.autoworkbench.{field}.title"),
                &format!("buildcraft.help.autoworkbench.{field}.desc"),
            ));
        }
        u.help_ledger();
        let switch = Rect::new(5., 33., 20., 18.);
        u.hotspot(Id(10), switch);
        u.tip(
            switch,
            if u.data().get(39) == Some(&1) {
                "Redstone required"
            } else {
                "Passive power"
            },
        );
        u.text(
            [10., 37.],
            if u.data().get(39) == Some(&1) {
                "R"
            } else {
                "A"
            },
            0xff404040,
            false,
        );
    }
    fn press(&self, h: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>, id: Id, c: Click) -> bool {
        let changed = if id == Id(10) {
            let n = &mut e.entity.nbt;
            util::put(
                n,
                "RequiresSignal",
                Tag::Byte((util::byte(n, "RequiresSignal") == 0) as i8),
            );
            true
        } else {
            ghost::press(h, e, id, c, Id(1), 9, "blueprint", ghost::Count::One) == Some(true)
        };
        if changed {
            let d = h.dimension();
            if let Some(w) = ALL.lock().unwrap().get_mut(d) {
                if let Some(m) = w.get_mut(&e.context.pos) {
                    m.dirty = true
                }
            }
        }
        changed
    }
}
// merge_data 与读档都会截去末尾空槽，必须在菜单打开前就恢复自动化可见的长度。
pub(super) fn size_slots(h: &mut dyn ServerHost, e: BlockEntityRef, last: u32) {
    if matches!(e.item_slot(h, last), Ok(None) | Err(_)) {
        let Some(filler) = Identifier::parse("minecraft:stone")
            .ok()
            .and_then(|id| h.item_key(&id))
        else {
            return;
        };
        let _ = h.transaction(|h, t| {
            e.set_item_slot(h, t, last, ItemStack::new(filler, 1))?;
            e.set_item_slot(h, t, last, None)
        });
    }
}
pub(super) fn open(
    h: &mut dyn ServerHost,
    c: &BlockClick<'_>,
    last: u32,
) -> Option<InteractionResult> {
    let l = h.player(c.player)?.level(h)?;
    let e = h.block_entity(l, c.pos)?;
    size_slots(h, e, last);
    gui::menu::open(h, c, l)
}
#[mod_api::horizon_part]
impl BlockPart for BenchBlock {
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        open(h, e.click, 9)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        if h.player(e.click.player)?.is_secondary_use_active(h) == Some(true) {
            return None;
        }
        open(h, e.click, 9)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Bench {
    // 宿主会掉落已登记容器的全部实槽，不能再次把库存追加到掉落表。
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(h) = side else { return };
        if let (Some(p), Some(l)) = (e.entity.position(h), e.entity.level(h)) {
            if let Some(d) = l.dimension().id(h) {
                super::hot::restore(h, e.entity, p);
                ALL.lock()
                    .unwrap()
                    .entry(d)
                    .or_default()
                    .entry(p)
                    .or_default()
                    .dirty = true;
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
    power::register(r, b, false);
    let k = r
        .block_entity_type("autoworkbench_item")
        .blocks(&[BLOCK])
        .build();
    r.block_entity_part(&k, Bench)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(b, BenchBlock);
    let item = r.item_key(BLOCK);
    r.item_part(item, Owner);
    let rules = gui::menu::Rules {
        outputs: &[0],
        ..Default::default()
    };
    gui::menu::declare(BLOCK, BLOCK, rules);
    let mut c = rules.container(10, BLOCK);
    c.outputs = vec![0];
    r.block_container(&b, c);
    Ok(())
}

pub(super) struct Owner;
#[mod_api::horizon_part]
impl ItemPart for Owner {
    fn on_block_placed_by(&self, h: &mut dyn ServerHost, e: &mut OnBlockPlacedByEvent<'_>) {
        let Some(name) = e.placer.and_then(|player| player.name(h)) else {
            return;
        };
        let Some(l) = h.level(h.dimension()) else {
            return;
        };
        let Some(be) = h.block_entity(l, e.pos) else {
            return;
        };
        let _ = be.merge_data(
            h,
            Compound::from([("Owner".into(), Tag::String(name.as_str().into()))]),
        );
        let last = if l.block(h, e.pos) == KEY.get().copied() {
            9
        } else {
            3
        };
        size_slots(h, be, last);
    }
}
pub(super) fn award(h: &mut dyn ServerHost, owner: &mut Option<String>, id: &str) {
    if let Some(name) = owner.as_ref()
        && crate::energy::advance::grant(h, name, id)
    {
        *owner = None;
    }
}

#[mod_api::horizon_part]
impl BlockPart for Bench {}

// 观察热状态及真正的卸载事件。供能命令只经正常 MJ 接收器，便于检查事务中止。
static UNLOADS: LazyLock<Mutex<BTreeMap<(String, Pos), u32>>> = LazyLock::new(Default::default);
pub fn inspect(h: &mut dyn ServerHost, l: LevelRef, p: Pos, mode: &str) -> Result<String, String> {
    let d = l.dimension().id(h).ok_or("dimension")?;
    let unloaded = *UNLOADS.lock().unwrap().entry((d.clone(), p)).or_default();
    let Some(_) = h.block_entity(l, p) else {
        return Ok(format!("unloaded={unloaded} missing"));
    };
    if !matches!(l.block(h,p),Some(b) if Some(&b)==KEY.get() || super::chute::matches(b)) {
        return Err("machine required".into());
    }
    if mode == "feed" || mode == "abort" {
        let cap = l
            .capability(h, &crate::energy::MJ, p, Some(Direction::Up))
            .ok_or("MJ")?;
        let _ = h.transaction(|h, t| {
            let n = cap.insert(h, t, 12_345_678);
            if mode == "abort" || n == 0 {
                Err(())
            } else {
                Ok(())
            }
        });
    }
    let state = CRAFT.read(h, p);
    let id = ALL
        .lock()
        .unwrap()
        .get(&d)
        .and_then(|w| w.get(&p))
        .and_then(|m| m.plan.as_ref())
        .map(|plan| plan.recipe.recipe.clone())
        .unwrap_or_default();

    let saved = power::STATE
        .get_existing(h, Holder::BlockEntity(p))
        .ok()
        .flatten()
        .unwrap_or_default();
    let time = l.game_time(h).unwrap_or_default();
    Ok(format!(
        "power={} progress={} off={} recipe={} unloaded={unloaded} time={time} saved_power={} saved_progress={} dimension={d} generation={}",
        state.power,
        state.progress,
        state.off,
        id,
        saved.power,
        saved.progress,
        machine_recipe::generation()
    ))
}
