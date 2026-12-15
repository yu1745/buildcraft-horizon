//! 二十行模板与同编号实槽。运输、主动派送和手动放入都受同一缺额限制。
use crate::{
    gui::{
        self,
        frame::{Menu, Ui},
        ghost, menu,
        pos::Rect,
        widget::{Click, Id},
    },
    util::Pos,
};
use mod_api::*;
pub const ID: &str = "buildcraftrobotics:requester";
const REQUESTS: &str = "requests";
const N: usize = 20;
struct Requests;
fn xy(i: usize) -> [f32; 2] {
    [9. + 18. * (i / 5) as f32, 7. + 18. * (i % 5) as f32]
}
fn matching(h: &dyn ServerHost, template: &ItemStack, s: &ItemStack) -> bool {
    if template.item().id(h) == "buildcraftcore:list" {
        crate::core::list::matches(h, template, s)
    } else {
        ItemResource::of(template).matches(s)
    }
}
fn missing(h: &dyn ServerHost, template: &ItemStack, existing: Option<&ItemStack>) -> u32 {
    match existing {
        Some(s) if !matching(h, template, s) => 0,
        Some(s) => template.count().saturating_sub(s.count()),
        None => template.count(),
    }
}
fn request(h: &mut dyn ServerHost, l: LevelRef, pos: Pos) -> Option<(i32, ItemStack)> {
    if l.block(&*h, pos) != h.block_key(ID) {
        return None;
    }
    let be = h.block_entity(l, pos)?;
    let n = be.data(h)?;
    for i in 0..N {
        let Some(mut t) = ghost::load(h, &n, REQUESTS, i).or_else(|| {
            (i == 19)
                .then(|| crate::core::list::display::above(h, l, pos))
                .flatten()
        }) else {
            continue;
        };
        let s = be.item_slot(h, i as u32).ok()?;
        let need = missing(h, &t, s.as_ref());
        if need > 0 {
            if t.item().id(&*h) == "buildcraftcore:list" {
                let Some(sample) = crate::core::list::first(h, &t) else {
                    continue;
                };
                t = sample
            }
            t.set_count(need).ok()?;
            return Some(((N - i) as i32, t));
        }
    }
    None
}
struct Storage(BlockSide);
impl Storage {
    fn entity(&self, h: &dyn Host) -> Option<BlockEntityRef> {
        h.block_entity(self.0.level, self.0.pos)
    }
    fn held(&self, h: &dyn Host, i: usize) -> Option<ItemStack> {
        if i >= N {
            return None;
        }
        self.entity(h)?.item_slot(h, i as u32).ok().flatten()
    }
    fn allowed(&self, h: &dyn ServerHost, i: usize, r: &ItemResource) -> u32 {
        if i >= N {
            return 0;
        }
        let Some(t) = self
            .entity(h)
            .and_then(|b| b.data(h))
            .and_then(|n| ghost::load(h, &n, REQUESTS, i))
            .or_else(|| {
                (i == 19)
                    .then(|| crate::core::list::display::above(h, self.0.level, self.0.pos))
                    .flatten()
            })
        else {
            return 0;
        };
        if !matching(h, &t, r.as_stack()) {
            return 0;
        }
        let s = self.held(h, i);
        if s.as_ref().is_some_and(|s| !r.matches(s)) {
            return 0;
        }
        missing(h, &t, s.as_ref()).min(
            crate::inventory::host::stack_max_of(h, r.as_stack())
                .saturating_sub(s.as_ref().map_or(0, ItemStack::count)),
        )
    }
}
impl ResourceHandler<ItemResource> for Storage {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        N
    }
    fn resource(&self, h: &mut dyn ServerHost, i: usize) -> Option<ItemResource> {
        self.held(h, i).as_ref().map(ItemResource::of)
    }
    fn amount(&self, h: &mut dyn ServerHost, i: usize) -> u32 {
        self.held(h, i).map_or(0, |s| s.count())
    }
    fn capacity(&self, h: &mut dyn ServerHost, i: usize, r: &ItemResource) -> u32 {
        self.allowed(h, i, r)
            + self
                .held(h, i)
                .filter(|s| r.matches(s))
                .map_or(0, |s| s.count())
    }
    fn is_valid(&self, h: &mut dyn ServerHost, i: usize, r: &ItemResource) -> bool {
        self.allowed(h, i, r) > 0
    }
    fn insert(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        i: usize,
        r: &ItemResource,
        n: u32,
    ) -> u32 {
        let take = n.min(self.allowed(h, i, r));
        if take == 0 {
            return 0;
        }
        let Some(be) = self.entity(h) else { return 0 };
        let Some(stack) = r.to_stack(self.amount(h, i) + take) else {
            return 0;
        };
        if be.set_item_slot(h, tx, i as u32, Some(stack)).is_ok() {
            watch(&h.dimension(), self.0.pos);
            take
        } else {
            0
        }
    }
    fn extract(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        i: usize,
        r: &ItemResource,
        n: u32,
    ) -> u32 {
        let Some(s) = self.held(h, i).filter(|s| r.matches(s)) else {
            return 0;
        };
        let Some(be) = self.entity(h) else { return 0 };
        let take = n.min(s.count());
        if take == 0 {
            return 0;
        }
        if be
            .set_item_slot(h, tx, i as u32, s.shrink(take).filter(|s| s.count() > 0))
            .is_ok()
        {
            watch(&h.dimension(), self.0.pos);
            take
        } else {
            0
        }
    }
}
fn publish(h: &dyn ServerHost, be: &mut ModBlockEntityView<'_>) {
    let mut data = Vec::with_capacity(N * 2);
    ghost::publish(h, &be.nbt, REQUESTS, N, &mut data);
    be.data = data;
}
impl Menu for Requests {
    fn name(&self) -> &'static str {
        ID
    }
    fn size(&self) -> [f32; 2] {
        [196., 181.]
    }
    fn inventory_y(&self) -> f32 {
        101.
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        (0..N)
            .map(|i| {
                let [x, y] = xy(i);
                Some([108. + x, y])
            })
            .collect()
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 196., 181.),
            "buildcraftrobotics:gui/requester_gui",
            [0., 0., 196., 181.],
        );
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        for i in 0..N {
            let [x, y] = xy(i);
            ui.ghost_at(Id(1 + i as u16), Rect::at(x, y), 2 * i);
        }
    }
    fn press(
        &self,
        h: &mut dyn ServerHost,
        e: &mut MenuButtonEvent<'_>,
        id: Id,
        click: Click,
    ) -> bool {
        if !(1..=20).contains(&id.0) {
            return false;
        }
        let i = usize::from(id.0 - 1);
        let old = ghost::load(h, &e.entity.nbt, REQUESTS, i);
        if click.middle {
            if e.carried.is_none()
                && h.player(e.context.player)
                    .is_some_and(|p| p.is_creative(&*h) == Some(true))
            {
                *e.carried = old;
            }
            return false;
        }
        let mut sample = e.carried.clone().filter(|_| !click.shift);
        if let Some(t) = sample.as_mut() {
            let _ = t.set_count(
                t.count()
                    .min(crate::inventory::host::stack_max_of(h, t))
                    .clamp(1, 64),
            );
        }
        if sample == old {
            return false;
        }
        ghost::store(h, &mut e.entity.nbt, REQUESTS, i, sample.as_ref());
        publish(h, &mut e.entity);
        true
    }
}
#[mod_api::horizon_part]
impl BlockPart for Requests {}
#[mod_api::horizon_part]
impl BlockEntityPart for Requests {
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(h) = side
            && let Some(pos) = e.entity.position(h)
        {
            watch(&h.dimension(), pos)
        }
    }
    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            inventory_x: 19.,
            ..gui::screen(&Requests)
        })
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        gui::frame::draw(h, e.draw, e.origin, e.data, &Requests)
    }
    fn screen_click(&self, h: &dyn ClientHost, e: &mut ScreenClickEvent<'_>) -> Option<i32> {
        gui::click(h, e.at, e.right, &Requests)
    }
    fn screen_tooltip(&self, h: &dyn ClientHost, e: &mut ScreenTooltipEvent<'_>) {
        gui::tooltip(h, e.at, e.lines, &Requests)
    }
    fn menu_button(&self, h: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>) {
        gui::press(h, e, &Requests)
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(ID);
    let kind = r.block_entity_type("requester").blocks(&[ID]).build();
    r.block_entity_part(&kind, Requests)
        .map_err(|e| format!("{e:?}"))?;
    let rules = menu::Rules {
        outputs: &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
        ],
        ..Default::default()
    };
    menu::declare(ID, ID, rules);
    r.block_container(&block, rules.container(N, ID));
    r.block_entity_capability_before_game(&ITEMS, &kind, |_, at| {
        Some(Box::new(Storage(at)) as Box<dyn ResourceHandler<ItemResource>>)
    });
    super::requests::register_provider(request);
    Ok(())
}

type SignalTable = std::collections::HashMap<(String, Pos), i32>;
static SIGNAL: std::sync::LazyLock<std::sync::Mutex<SignalTable>> =
    std::sync::LazyLock::new(Default::default);
pub fn forget(dim: Option<&str>, chunk: Option<[i32; 2]>) {
    if dim.is_none() {
        ACTIVE.lock().unwrap().clear();
    }
    SIGNAL.lock().unwrap().retain(|(d, p), _| {
        dim.is_some_and(|id| id != d || chunk.is_some_and(|c| c != [p[0] >> 4, p[2] >> 4]))
    });
}
pub fn signal(dim: &str, pos: Pos) -> i32 {
    SIGNAL
        .lock()
        .unwrap()
        .get(&(dim.to_owned(), pos))
        .copied()
        .unwrap_or_default()
}
fn update_signal(h: &mut dyn ServerHost, be: BlockEntityRef, dim: &str, pos: Pos, n: &Compound) {
    let mut total = 0.;
    let mut count = 0;
    for i in 0..N {
        let Some(t) = ghost::load(h, n, REQUESTS, i) else {
            continue;
        };
        count += 1;
        if let Ok(Some(s)) = be.item_slot(h, i as u32)
            && matching(h, &t, &s)
        {
            total += f64::from(s.count().min(t.count())) / f64::from(t.count().max(1));
        }
    }
    let next = if total > 0. {
        1 + (14. * total / f64::from(count)).floor() as i32
    } else {
        0
    };
    let mut table = SIGNAL.lock().unwrap();
    if next == 0 && table.is_empty() {
        return;
    }
    let key = (dim.to_owned(), pos);
    if table.get(&key).copied().unwrap_or_default() != next {
        if next == 0 {
            table.remove(&key);
        } else {
            table.insert(key, next);
        }
        drop(table);
        let _ = be.set_changed(h);
    }
}
// 显示器和请求器无常驻 BE tick。仅在首次加载、库存写入或菜单正在查看时刷新。
type Active = std::collections::HashMap<String, std::collections::HashSet<Pos>>;
static ACTIVE: std::sync::LazyLock<std::sync::Mutex<Active>> =
    std::sync::LazyLock::new(Default::default);
fn watch(dim: &str, pos: Pos) {
    ACTIVE
        .lock()
        .unwrap()
        .entry(dim.to_owned())
        .or_default()
        .insert(pos);
}
pub fn opening(h: &mut dyn ServerHost, l: LevelRef, pos: Pos, display: bool) {
    let Some(be) = h.block_entity(l, pos) else {
        return;
    };
    let last = if display { 0 } else { 19 };
    // 与 tank::size_items 同理，在同一事务内扩展裁尾的库存，不改非空末槽。
    if let Ok(None) = be.item_slot(h, last) {
        let Some(key) = h.item_key(&Identifier::parse(crate::core::list::ID).unwrap()) else {
            return;
        };
        let _ = h.transaction(|h, tx| -> Result<(), ()> {
            if be.set_item_slot(h, tx, last, Some(ItemStack::of(key))) != Ok(true)
                || be.set_item_slot(h, tx, last, None) != Ok(true)
            {
                return Err(());
            }
            Ok(())
        });
    }
    if display {
        crate::core::list::display::refresh(h, l, pos, be);
    } else if let Some(n) = be.data(h) {
        let mut data = Vec::with_capacity(40);
        ghost::publish(h, &n, REQUESTS, N, &mut data);
        let _ = be.set_data_slots(h, data);
    }
    watch(&h.dimension(), pos);
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let Some(work) = ACTIVE.lock().unwrap().remove(dim) else {
        return;
    };
    for pos in work {
        let Some(be) = h.block_entity(l, pos) else {
            continue;
        };
        let block = l.block(h, pos);
        let viewed = be.viewers(h).is_some_and(|v| !v.is_empty());
        if block == h.block_key(ID) {
            if let Some(n) = be.data(h) {
                update_signal(h, be, dim, pos, &n)
            }
        } else if block == h.block_key(crate::core::list::display::BLOCK) && viewed {
            crate::core::list::display::refresh(h, l, pos, be);
        } else {
            continue;
        }
        if viewed {
            watch(dim, pos)
        }
    }
}
