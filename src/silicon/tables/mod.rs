//! 四种激光台共用 WP24 的能量、位置索引、写回与休眠。
use super::*;
use table_base::RESERVED_TABLES as IDS;
mod craft;
mod logic;
mod menu;
pub mod recipes;
mod slots;
static BOARD_KEY: OnceLock<ItemKey> = OnceLock::new();
fn is_board(s: &ItemStack) -> bool {
    BOARD_KEY.get() == Some(&s.item())
}
const fn spec(name: &'static str, first: usize, slots: usize, access: Access) -> HandlerSpec {
    HandlerSpec {
        name,
        first,
        slots,
        access,
        parts: &PARTS,
        limit: u32::MAX,
        filter: None,
    }
}
static INTEGRATE: Layout = Layout {
    slots: 10,
    handlers: &[
        spec("target", 0, 1, Access::Both),
        spec("toIntegrate", 1, 8, Access::Both),
        spec("result", 9, 1, Access::Extract),
    ],
};
static PROGRAM: Layout = Layout {
    slots: 2,
    handlers: &[
        spec("input", 0, 1, Access::Insert),
        spec("output", 1, 1, Access::Extract),
    ],
};
static CRAFT: Layout = Layout {
    slots: 24,
    handlers: &[
        spec("materials", 0, 15, Access::Insert),
        spec("result", 15, 9, Access::Extract),
    ],
};
static LAYOUTS: [&Layout; 4] = [&CHARGE, &INTEGRATE, &CRAFT, &PROGRAM];

pub const CELL: &str = "buildcraftcompat:test_cell";
static KEYS: OnceLock<Vec<BlockKey>> = OnceLock::new();
static CHARGE: Layout = Layout {
    slots: 1,
    handlers: &[HandlerSpec {
        name: "charge",
        first: 0,
        slots: 1,
        access: Access::Both,
        parts: &PARTS,
        limit: 1,
        filter: None,
    }],
};
pub(super) fn registered(block: BlockKey) -> bool {
    KEYS.get().is_some_and(|v| v.contains(&block))
}
pub(super) fn kind(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<usize> {
    let block = level.block_state(host, pos)?.block();
    KEYS.get()?.iter().position(|k| *k == block)
}
#[derive(Clone, Default)]
pub(super) struct Machine {
    kind: usize,
    selected: i32,
    page: i32,
    recipe: String,
    owner: String,
    pattern: Vec<Option<ItemStack>>,
    preview: Option<ItemStack>,
    missing: Option<ItemStack>,
    side: usize,
    after: Option<Vec<Option<ItemStack>>>,
    loaded: bool,
    // 仅测试组件保留最近的逐刻实收记录，供只读命令核对。
    samples: Vec<(i64, u32, u32, i64)>,
}
impl Machine {
    pub(super) fn describe(&self, items: &[Option<ItemStack>]) -> String {
        let robot = items
            .iter()
            .flatten()
            .find(|s| Some(s.item()) == crate::robotics::item::robot_item_key())
            .map(crate::robotics::item::read_data)
            .map(|d| d.board().key)
            .unwrap_or("-");
        format!(
            "recipe={} selected={} page={} robot={} samples={:?}",
            self.recipe, self.selected, self.page, robot, self.samples
        )
    }
    pub(super) fn save(&self, _: &dyn Host, data: &mut Compound) {
        match self.kind {
            1 | 2 => util::put(
                data,
                if self.kind == 1 {
                    "recipe"
                } else {
                    "selectedCraftingRecipe"
                },
                Tag::String(self.recipe.as_str().into()),
            ),
            3 => {
                let (page, slot) = logic::program_state(self.page, Some(self.selected));
                util::put(data, "selectedOption", Tag::Int(slot));
                util::put(data, "selectedPage", Tag::Int(page));
                util::put(data, "program", Tag::String(self.recipe.as_str().into()));
            }
            _ => {}
        }
    }
}
pub(super) fn load(host: &dyn ServerHost, kind: usize, nbt: &Compound) -> TableRuntime {
    let mut r = TableRuntime::new();
    let mut m = Machine {
        kind,
        selected: -1,
        owner: util::text(nbt, "Owner").unwrap_or_default(),
        ..Default::default()
    };
    if kind == 2 {
        m.pattern = (0..9)
            .map(|i| crate::gui::ghost::load(host, nbt, "blueprint", i))
            .collect()
    }
    if kind == 3 {
        (m.page, m.selected) = logic::program_state(
            util::int(nbt, "selectedPage"),
            nbt.contains_key(&"selectedOption".into())
                .then(|| util::int(nbt, "selectedOption")),
        );
        m.recipe = util::text(nbt, "program").unwrap_or_default();
    }
    r.other = Some(m);
    r.items = vec![None; LAYOUTS[kind].slots];
    r.base = LaserTableBase::from_power(util::long(nbt, "power"));
    r.inventory_dirty = true;
    r.nbt_states_dirty = false;
    r
}
pub(super) fn open(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, r: &TableRuntime) {
    let Some(entity) = host.block_entity(level, pos) else {
        return;
    };
    let last = r.items.len() as u32 - 1;
    if matches!(entity.item_slot(host, last), Ok(None))
        && let Some(key) = identifier("minecraft:stone").and_then(|id| host.item_key(&id))
    {
        let _ = host.transaction(|h, tx| {
            entity
                .set_item_slot(h, tx, last, ItemStack::new(key, 1))
                .map_err(|_| ())?;
            entity.set_item_slot(h, tx, last, None).map_err(|_| ())?;
            Ok::<(), ()>(())
        });
    }
    let data = menu::data(host, r);
    let _ = entity.set_data_slots(host, data);
}
fn charge(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, r: &mut TableRuntime) {
    let place = ItemPlace::BlockEntity {
        level,
        pos,
        slot: 0,
        side: None,
    };
    let Some(cell) = place.capability(host, &ITEM_ENERGY) else {
        r.base.set_target(0);
        return;
    };
    let capacity = cell.capacity(host);
    let stored = cell.amount(host);
    let need = logic::demand(capacity, stored);
    r.base.set_target(need);
    let offer = logic::available(r.base.power.min(need));
    if offer > 0 {
        let accepted = host
            .transaction(|h, tx| {
                let got = cell.insert(h, tx, offer);
                if got > offer || got == 0 {
                    Err(())
                } else {
                    Ok(got)
                }
            })
            .unwrap_or(0);
        let spent = i64::from(accepted) * logic::COST;
        r.base.power -= spent;
        r.base.set_target(need - spent);
        r.nbt_power_dirty |= spent > 0;
        // 电池已在物品事务中变化，余量同刻写回，避免卸载后重复消费。
        r.nbt_force |= spent > 0;
        if r.items[0]
            .as_ref()
            .is_some_and(|s| crate::core::data::component(s, CELL).is_some())
        {
            let samples = &mut r.other.as_mut().unwrap().samples;
            if samples.len() == 32 {
                samples.remove(0);
            }
            samples.push((
                level.game_time(host).unwrap_or_default(),
                stored,
                accepted,
                r.base.power,
            ));
        }
    }
}
fn read(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    size: usize,
) -> Option<Vec<Option<ItemStack>>> {
    let e = host.block_entity(level, pos)?;
    (0..size as u32)
        .map(|i| e.item_slot(host, i).ok())
        .collect()
}
pub(super) fn tick(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    r: &mut TableRuntime,
    open: bool,
) -> TableOutcome {
    let old = r.base.power;
    let Some(m) = r.other.as_mut() else {
        return TableOutcome::Gone;
    };
    if r.inventory_dirty {
        if m.owner.is_empty() {
            m.owner = host
                .block_entity(level, pos)
                .and_then(|e| e.data(host))
                .and_then(|nbt| util::text(&nbt, "Owner"))
                .unwrap_or_default();
        }
        let Some(items) = read(host, level, pos, r.items.len()) else {
            return if host.block_entity(level, pos).is_some() {
                TableOutcome::Active
            } else {
                TableOutcome::Gone
            };
        };
        if m.loaded && m.kind == 3 && items[0] != r.items[0] {
            m.selected = -1;
        }
        if items != r.items {
            r.states_dirty = true;
            r.menu_force = true;
        }
        r.items = items;
        r.inventory_dirty = false;
    }
    if m.kind == 0 {
        charge(host, level, pos, r);
    } else {
        if r.states_dirty || r.recipes_dirty {
            // 新进程第一次同步标签也会通知重载，仅当选项实际失效时才清除。
            let saved = ((!m.loaded || r.recipes_dirty) && m.kind == 3 && m.selected >= 0)
                .then(|| m.recipe.clone());
            let mut plan = craft::plan(host, level, m, &r.items);
            if saved.is_some_and(|id| !id.is_empty() && m.recipe != id) {
                m.selected = -1;
                plan = None;
            }
            r.base.set_target(plan.as_ref().map_or(0, |p| p.0));
            m.after = plan.map(|p| p.1);
            m.loaded = true;
            r.states_dirty = false;
            r.recipes_dirty = false;
            r.menu_force = true;
            r.nbt_states_dirty = true;
            if m.kind == 3 {
                r.base.power = r.base.power.min(r.base.target)
            }
        }
        if m.missing.is_some() && craft::pull(host, level, pos, m) {
            r.inventory_dirty = true
        }
        if r.base.target > 0
            && r.base.power >= r.base.target
            && let Some(after) = m.after.as_ref()
        {
            let Some(entity) = host.block_entity(level, pos) else {
                return TableOutcome::Gone;
            };
            if read(host, level, pos, r.items.len()).as_ref() == Some(&r.items)
                && write_table_items(host, entity, &r.items, after)
            {
                r.base.power -= r.base.target;
                r.items = m.after.take().unwrap();
                r.base.set_target(0);
                m.selected = -1;
                r.states_dirty = true;
                r.nbt_force = true;
                r.nbt_states_dirty = true;
                r.menu_force = true;
            } else {
                r.inventory_dirty = true
            }
        }
    }
    r.base.tick();
    r.gui_timer = r.gui_timer.wrapping_add(1);
    r.nbt_power_dirty |= r.base.power != old;
    if r.nbt_power_dirty || r.nbt_states_dirty {
        r.nbt_write_timer = r.nbt_write_timer.saturating_add(1);
        if r.base.target == 0 || r.nbt_write_timer >= NBT_SAVE_TICKS || r.nbt_force {
            write_table_nbt(host, level, pos, r);
        }
    }
    if open
        && (r.menu_force || r.gui_timer % 4 == 0 || r.last_gui_target != r.base.target)
        && let Some(entity) = host.block_entity(level, pos)
    {
        let data = menu::data(host, r);
        let _ = entity.set_data_slots(host, data);
        r.last_gui_target = r.base.target;
        r.menu_force = false;
    }
    if r.base.target > 0
        || r.nbt_power_dirty
        || r.nbt_states_dirty
        || r.inventory_dirty
        || r.other
            .as_ref()
            .is_some_and(|m| m.missing.is_some() || (m.kind != 0 && r.states_dirty))
    {
        TableOutcome::Active
    } else {
        TableOutcome::Idle
    }
}

struct Entity(usize);
#[mod_api::horizon_part]
impl BlockPart for Entity {
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        TableEntity.contents_changed(host, event);
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(host) = side else { return };
        let (Some(level), Some(pos)) = (event.entity.level(host), event.entity.position(host))
        else {
            return;
        };
        let Some(name) = level.dimension().id(host) else {
            return;
        };
        let Some(nbt) = event.entity.data(host) else {
            return;
        };
        let runtime = load(host, self.0, &nbt);
        if let Some(lasers) = LASERS.lock().unwrap().get_mut(&name) {
            lasers.changed(pos)
        }
        let mut map = TABLES.lock().unwrap();
        let entry = map.entry(name).or_default();
        entry.tables.insert(pos, runtime);
        entry.active.insert(pos);
    }
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        if self.0 == 3 {
            let _ = event.draw.quad(
                "minecraft:block/white_stained_glass",
                [
                    [0.25, 0.5625, 0.25],
                    [0.25, 0.5625, 0.75],
                    [0.75, 0.5625, 0.75],
                    [0.75, 0.5625, 0.25],
                ],
                [4., 4., 12., 12.],
                0xffffffff,
            );
        }
        event.draw.keep();
    }
    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == IDS[self.0]).then(|| crate::gui::screen(&menu::PANELS[self.0]))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(
            host,
            event.draw,
            event.origin,
            event.data,
            &menu::PANELS[self.0],
        );
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &menu::PANELS[self.0])
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &menu::PANELS[self.0]);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &menu::PANELS[self.0]);
    }
}

pub(super) fn register(r: &mut dyn Registrar) -> Result<(), String> {
    // 仅带显式测试组件的转换器物品提供测试电池。普通转换器不受影响。
    r.item_capability(&ITEM_ENERGY, crate::compat::BLOCK, |host, place| {
        crate::core::data::component(&place.stack(host)?, CELL)?;
        Some(Box::new(ItemComponentEnergy::new(
            place.clone(),
            ComponentId::new(CELL)?,
            32,
            4,
            3,
        )) as Box<dyn EnergyHandler>)
    });
    let _ = BOARD_KEY.set(r.item_key(recipes::BOARD));
    for ty in recipes::TYPES {
        r.register_recipe_type(ty);
        r.register_raw_recipe_serializer(ty, ty);
    }
    let mut keys = vec![];
    for (i, layout) in LAYOUTS.into_iter().enumerate() {
        let id = IDS[i];
        let key = r.block_key(id);
        keys.push(key);
        let entity = r
            .block_entity_type(id.split_once(':').unwrap().1)
            .blocks(&[id])
            .build();
        r.block_entity_part(&entity, Entity(i))
            .map_err(|e| format!("{e:?}"))?;
        r.block_part(key, TableBlock);
        let item = r.item_key(id);
        r.item_part(item, TableItem);
        let mut rules = crate::gui::menu::Rules::default();
        rules.outputs = match i {
            1 => &[9],
            2 => &[15, 16, 17, 18, 19, 20, 21, 22, 23],
            3 => &[1],
            _ => &[],
        };
        if i == 3 {
            rules.filters = &[(0, is_board)]
        }
        crate::gui::menu::declare(id, id, rules);
        let mut container = layout.container();
        container.menu = Some(id.into());
        r.block_container(&key, container);
        slots::expose(r, &entity, i);
        r.block_capability(&energy::MJ, &key, |_, at, _, _| {
            Some(Box::new(TablePort { at }) as Box<dyn MjHandler>)
        });
        r.block_capability(&HAS_WORK, &key, |_, at, _, _| {
            Some(Box::new(TableWorkAt { at }) as Box<dyn Work>)
        });
    }
    let _ = KEYS.set(keys);
    Ok(())
}

/// 跨维度直接 merge_data 会被宿主拒绝。配方选择与蓝图在交互时即存盘，
/// 只有最近十刻的激光输入可能仍在内存。只把数值写进目标维度。
pub(super) fn flush_power(
    host: &mut dyn ServerHost,
    name: &str,
    level: LevelRef,
    pos: Pos,
    r: &TableRuntime,
) {
    if name == host.dimension() || r.other.is_none() || !r.nbt_power_dirty {
        return;
    }
    if kind(host, level, pos) != r.other.as_ref().map(|m| m.kind)
        || host.block_entity(level, pos).is_none()
    {
        return;
    }
    let [x, y, z] = pos;
    let power = r.base.power;
    let cmd = format!("execute in {name} run data merge block {x} {y} {z} {{power:{power}L}}");
    let ok = host.commands().run_command(&cmd);
    util::log(
        host,
        format_args!("WP25 停服写回 {name} {pos:?} 能量={power} 成功={ok}"),
    );
}
