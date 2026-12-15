//! 自动工作台。物品只保存在方块实体，邻箱与本机共用事务。
use crate::{
    gui::{
        self,
        frame::{self, Menu, Ui},
        ghost,
        pos::Rect,
        widget::{Click, Id},
    },
    inventory::{
        craft::{Assembled, Grid},
        craft_host,
        stack::merge_same_items,
    },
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
    power: i64,
    dirty: bool,
}
type World = BTreeMap<Pos, Machine>;
static ALL: LazyLock<Mutex<BTreeMap<String, World>>> = LazyLock::new(Default::default);
fn load(h: &dyn ServerHost, l: LevelRef, n: &Compound) -> Option<Arc<Plan>> {
    let cells: Vec<_> = (0..9).map(|i| ghost::load(h, n, "blueprint", i)).collect();
    let g = Grid::trim(3, 3, &cells);
    let recipe = craft_host::for_grid(h, l, g.width as u32, g.height as u32, g.cells).ok()??;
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
                w.retain(|p, _| [p[0] >> 4, p[2] >> 4] != c)
            }
        } else {
            a.remove(d);
        }
    } else {
        a.clear()
    }
}
fn side(level: LevelRef, p: Pos, i: usize) -> BlockSide {
    BlockSide {
        level,
        pos: std::array::from_fn(|j| p[j] + util::NORMAL[i][j]),
        side: Some(Direction::ALL[i ^ 1]),
    }
}
fn craft(h: &mut dyn ServerHost, l: LevelRef, p: Pos, plan: &Plan) -> bool {
    h.transaction(|h, tx| {
        for s in &plan.needs {
            let k = ItemResource::of(s);
            let mut n = u64::from(s.count());
            for i in 0..5 {
                n -= l
                    .capability(h, &STORAGE, side(l, p, i).pos, side(l, p, i).side)
                    .map_or(0, |cap| cap.extract(h, tx, &k, n));
                if n == 0 {
                    break;
                }
            }
            if n != 0 {
                return Err(());
            }
        }
        let out = &plan.recipe.result;
        let n = u64::from(out.count());
        if l.capability(h, &STORAGE, side(l, p, 5).pos, side(l, p, 5).side)
            .map_or(0, |cap| cap.insert(h, tx, &ItemResource::of(out), n))
            != n
        {
            return Err(());
        }
        Ok(())
    })
    .is_ok()
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, d: &str) {
    let Some(mut w) = ALL.lock().unwrap().remove(d) else {
        return;
    };
    for (&p, m) in &mut w {
        if m.dirty {
            let Some(e) = h.block_entity(l, p) else {
                continue;
            };
            let Some(n) = e.data(h) else { continue };
            m.plan = load(h, l, &n);
            m.dirty = false;
            let mut data = vec![];
            ghost::publish(h, &n, "blueprint", 9, &mut data);
            gui::items::publish(
                h,
                m.plan.as_ref().map(|plan| &plan.recipe.result),
                &mut data,
            );
            data.resize(40, 0);
            let _ = e.set_data_slots(h, data);
        }
        if let Some(plan) = &m.plan {
            if m.power >= 40_000_000 {
                if craft(h, l, p, plan) {
                    m.power = 0
                }
            } else {
                m.power += 200_000
            }
        }
    }
    ALL.lock().unwrap().insert(d.into(), w);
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
        u.sprite(
            Rect::new(0., 0., 176., 197.),
            "buildcraftfactory:gui/autobench_item",
            [0., 0., 176., 197.],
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
        u.preview_at(Rect::at(93., 27.), 18);
    }
    fn press(&self, h: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>, id: Id, c: Click) -> bool {
        let changed =
            ghost::press(h, e, id, c, Id(1), 9, "blueprint", ghost::Count::One) == Some(true);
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
fn open(h: &mut dyn ServerHost, c: &BlockClick<'_>) -> Option<InteractionResult> {
    let l = h.player(c.player)?.level(h)?;
    let e = h.block_entity(l, c.pos)?;
    if matches!(e.item_slot(h, 9), Ok(None) | Err(_)) {
        let filler = h.item_key(&Identifier::parse("minecraft:stone").ok()?)?;
        let _ = h.transaction(|h, t| {
            e.set_item_slot(h, t, 9, ItemStack::new(filler, 1))?;
            e.set_item_slot(h, t, 9, None)
        });
    }
    gui::menu::open(h, c, l)
}
#[mod_api::horizon_part]
impl BlockPart for BenchBlock {
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        open(h, e.click)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        if h.player(e.click.player)?.is_secondary_use_active(h) == Some(true) {
            return None;
        }
        open(h, e.click)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Bench {
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(h) = side else { return };
        if let (Some(p), Some(l)) = (e.entity.position(h), e.entity.level(h)) {
            if let Some(d) = l.dimension().id(h) {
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
    let k = r
        .block_entity_type("autoworkbench_item")
        .blocks(&[BLOCK])
        .build();
    r.block_entity_part(&k, Bench)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(b, BenchBlock);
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

#[mod_api::horizon_part]
impl BlockPart for Bench {}
