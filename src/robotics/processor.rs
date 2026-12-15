use crate::gui::{
    frame::{Menu, Ui},
    menu,
    pos::Rect,
};
use mod_api::*;
use std::sync::OnceLock;
pub const BLOCK: &str = "buildcraftrobotics:robot_processor";
const DISK: &str = "buildcraftrobotics:hard_disk";
const BOARD: &str = "buildcraftrobotics:redstone_board";
pub const CONTROL: &str = "buildcraftrobotics:controller";
static HDD: OnceLock<ItemKey> = OnceLock::new();
fn disk(stack: &ItemStack) -> bool {
    HDD.get() == Some(&stack.item()) && stack.count() == 1
}
struct Panel;
static SCREEN: Panel = Panel;
impl Menu for Panel {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [331., 272.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([229., 22.])]
    }
    fn inventory_y(&self) -> f32 {
        191.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 331., 272.),
            "buildcraftrobotics:gui/robot_processor",
            [0., 0., 331., 272.],
        );
        let title = ui.tr("block.buildcraftrobotics.robot_processor");
        let pixels = ui.data().get(1).copied().unwrap_or(0).clamp(0, 88) as f32;
        if pixels > 0. {
            ui.sprite(
                Rect::new(320., 265. - pixels, 6., pixels),
                "buildcraftrobotics:gui/robot_processor",
                [476., 60. - pixels * 60. / 88., 16., pixels * 60. / 88.],
            );
        }
        let hint = ui.tr(match ui.data().first().copied().unwrap_or(0) {
            -1 => "gui.buildcraftrobotics.robot_processor.disk.invalid",
            0 => "gui.buildcraftrobotics.robot_processor.disk.required",
            1 => "gui.buildcraftrobotics.robot_processor.disk.power",
            _ => "gui.buildcraftrobotics.robot_processor.no_robot_selected",
        });
        ui.text(
            [157. - (ui.text_width(&title) / 2.).floor(), 6.],
            &title,
            0xff404040,
            false,
        );
        ui.text([215., 44.], &hint, 0xffa02424, false);
    }
}
struct Machine;
#[mod_api::horizon_part]
impl BlockPart for Machine {
    fn use_item_on(
        &self,
        _: &mut dyn ServerHost,
        _: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        Some(InteractionResult::TryWithEmptyHand)
    }
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        menu::open(host, event.click, level)
    }
}
struct Contents;
#[mod_api::horizon_part]
impl BlockPart for Contents {}
#[mod_api::horizon_part]
impl BlockEntityPart for Contents {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true
    }
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        menu::on_load(side, event)
    }
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(event.slot == 0 && disk(event.stack))
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let cfg = crate::config::get();
        let mut stored = match event.entity.nbt.get(&BATTERY.into()) {
            Some(Tag::Compound(b)) => crate::util::long(b, "stored").clamp(0, cfg.processor_capacity),
            _ => 0,
        };
        let status = if cfg.robot_panel && let Some(stack) = event
            .entity
            .items
            .first_mut()
            .and_then(Option::as_mut)
            .filter(|s| disk(s))
        {
            match mount(&*h, event.pos, stack) {
                None => -1,
                Some(changed) => {
                    if changed {
                        *event.reply = BlockEntityTickReply::Changed
                    }
                    let dim = h.dimension();
                    let links = linked(stack, &dim);
                    let jobs = super::entity::linked_jobs(&dim, &links);
                    let count = jobs.len() as i64;
                    let need = cfg.processor_base + count * cfg.processor_per_robot;
                    if count > 0
                        && let Some(now) = h.level(&dim).and_then(|l| l.game_time(&*h))
                    {
                        let tag = crate::core::data::custom_data(stack);
                        let limit = match tag.get(&DISK_DATA.into()) {
                            Some(Tag::Compound(m)) => {
                                crate::util::long(m, "maxExecutionQueue").clamp(1, 8) as usize
                            }
                            _ => 5,
                        };
                        publish(&dim, event.pos, now, &jobs, limit, stored >= need);
                    }
                    if stored >= need {
                        if count > 0 {
                            stored -= need;
                            if let Some(Tag::Compound(battery)) =
                                event.entity.nbt.get_mut(&BATTERY.into())
                            {
                                battery.insert("stored".into(), Tag::Long(stored));
                                *event.reply = BlockEntityTickReply::Changed;
                            }
                        }
                        2
                    } else {
                        1
                    }
                }
            }
        } else {
            0
        };
        let was_active = event.entity.data.first() == Some(&2);
        if was_active != (status == 2)
            && let Some(l) = h.level(&h.dimension())
            && let Some(state) = l.block_state(&*h, event.pos)
            && let Ok(next) = state.with(
                &h.block_states(),
                "active",
                if status == 2 { "true" } else { "false" },
            )
        {
            let _ = l.set_block(
                h,
                event.pos,
                next,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE,
            );
        }
        let data = [status, (stored * 88 / cfg.processor_capacity) as i32];
        if event.entity.data.as_slice() != data {
            event.entity.data = data.to_vec();
            *event.reply = BlockEntityTickReply::Changed;
        }
        menu::grown(h, event);
    }
    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &SCREEN);
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let _ = HDD.set(r.item_key(DISK));
    let block = r.block_key(BLOCK);
    let board = r.item_key(BOARD);
    r.item_part(board, Install);
    let controller = r.item_key(CONTROL);
    r.item_part(controller, Controller);
    r.block_capability(&crate::energy::MJ, &block, |_, at, _, _| {
        Some(Box::new(crate::energy::mj::MjBatteryReceiver::new(
            at, BATTERY, crate::config::get().processor_capacity,
        )) as Box<dyn crate::energy::MjHandler>)
    });
    let kind = r
        .block_entity_type("robot_processor")
        .blocks(&[BLOCK])
        .build();
    r.block_entity_part(&kind, Contents)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(block, Machine);
    let rules = menu::Rules {
        filters: &[(0, disk)],
        ..Default::default()
    };
    menu::declare(BLOCK, BLOCK, rules);
    r.block_container(&block, rules.container(1, BLOCK));
    Ok(())
}
pub fn creative(h: &dyn ClientHost, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "buildcraftrobotics:boards" {
        return;
    }
    let stack = |name: &str| Some(ItemStack::of(h.item_key(&Identifier::parse(name).ok()?)?));
    if let Some(item) = stack(BOARD) {
        for board in super::core::BOARDS {
            let mut custom = Compound::new();
            for (key, value) in [
                ("id", board.id),
                ("board_key", board.key),
                ("board_color", board.color),
            ] {
                custom.insert(key.into(), Tag::String(value.into()));
            }
            if let Some(s) = crate::core::data::stack_with_data(
                h,
                &item,
                custom,
                Some(if board.key == "empty" { 16 } else { 1 }),
            ) {
                let key = format!("item.buildcraftrobotics.redstone_board.{}", board.key);
                if let Some(named) = super::item::named(h, s, &key) {
                    event.items.push(named)
                }
            }
        }
    }
    for id in [BLOCK, CONTROL, DISK] {
        if let Some(s) = stack(id) {
            event.items.push(s)
        }
    }
}

const DISK_DATA: &str = "bc_processor_disk";
const BATTERY: &str = "processorBattery";
fn mount(h: &dyn ServerHost, pos: [i32; 3], stack: &mut ItemStack) -> Option<bool> {
    let mut tag = crate::core::data::custom_data(stack);
    if let Some(media) = tag.get(&DISK_DATA.into()) {
        let Tag::Compound(data) = media else {
            return None;
        };
        if crate::util::long(data, "format") != 1
            || !matches!(data.get(&"paint".into()),Some(Tag::ByteArray(b)) if b.len()<=25088)
            || ["offsetX", "offsetZ"]
                .into_iter()
                .any(|key| !(-63..=-48).contains(&crate::util::long(data, key)))
        {
            return None;
        }
        return Some(false);
    }
    let dim = h.dimension();
    let now = h.level(&dim)?.game_time(h)? as u128;
    let identity = super::item::uuid_string((now << 64) | packed(pos) as u64 as u128);
    let mut data = Compound::new();
    data.insert("dimension".into(), Tag::String(dim.into()));
    data.insert("diskIdentity".into(), Tag::String(identity.as_str().into()));
    data.insert("paint".into(), Tag::ByteArray(Vec::<u8>::new().into()));
    for (name, value) in [
        ("format", 1),
        ("offsetX", -48 - pos[0].rem_euclid(16)),
        ("offsetZ", -48 - pos[2].rem_euclid(16)),
        ("maxExecutionQueue", 5),
        ("selectedLayer", 0),
    ] {
        data.insert(name.into(), Tag::Int(value));
    }
    tag.insert(DISK_DATA.into(), Tag::Compound(data));
    *stack = crate::core::data::stack_with_data(h, stack, tag, None)?;
    Some(true)
}
fn packed([x, y, z]: [i32; 3]) -> i64 {
    ((i64::from(x) & 0x3ffffff) << 38) | ((i64::from(z) & 0x3ffffff) << 12) | (i64::from(y) & 0xfff)
}
fn unpack(n: i64) -> [i32; 3] {
    [
        (n >> 38) as i32,
        ((n << 52) >> 52) as i32,
        ((n << 26) >> 38) as i32,
    ]
}
struct Controller;
#[mod_api::horizon_part]
impl ItemPart for Controller {
    fn on_item_use_first(
        &self,
        h: &mut dyn ServerHost,
        event: &mut OnItemUseFirstEvent<'_>,
    ) -> Option<InteractionResult> {
        let click = event.click;
        let player = h.player(click.player)?;
        if player.is_secondary_use_active(&*h) != Some(true) {
            return None;
        }
        let level = player.level(&*h)?;
        if level.block_state(&*h, click.pos)?.block().id(&*h) != BLOCK {
            let face = crate::transport::plug::face_of(click.hit.face)?;
            let fittings = crate::transport::plug::fittings(&h.dimension(), click.pos)?;
            if fittings.plugs[face].as_ref()?.def.id() != super::station::ID {
                return None;
            }
            return Some(link(
                h,
                event.stack,
                Link::Station(packed(click.pos), face as i32),
            ));
        }
        let mut data = crate::core::data::custom_data(event.stack);
        data.insert("dimension".into(), Tag::String(h.dimension().into()));
        data.insert("block".into(), Tag::Long(packed(click.pos)));
        let stack = crate::core::data::stack_with_data(&*h, event.stack, data, None)?;
        h.living(player.entity())?
            .set_hand_item(h, click.hand, Some(stack))
            .ok()?;
        Some(InteractionResult::Success)
    }
    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(h) = host else {
            return Some(InteractionResult::Success);
        };
        let data = crate::core::data::custom_data(event.stack);
        let Tag::String(dim) = data.get(&"dimension".into())? else {
            return None;
        };
        if dim.to_string_lossy() != h.dimension() {
            return Some(InteractionResult::Fail);
        }
        let Tag::Long(n) = data.get(&"block".into())? else {
            return None;
        };
        let pos = unpack(*n);
        let player = h.player(event.player)?;
        let level = player.level(&*h)?;
        if !level.is_loaded(&*h, pos) || level.block_state(&*h, pos)?.block().id(&*h) != BLOCK {
            return Some(InteractionResult::Fail);
        }
        let be = h.block_entity(level, pos)?;
        (player.open_menu(h, be) == Ok(true)).then_some(InteractionResult::Success)
    }
}

/// 手持已编程板，副手放未封装的空机器人。保留物品已有组件及电量。
struct Install;
#[mod_api::horizon_part]
impl ItemPart for Install {
    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        if event.hand != Hand::Main {
            return None;
        }
        let custom = crate::core::data::custom_data(event.stack);
        let Tag::String(id) = custom.get(&"id".into())? else {
            return None;
        };
        let board = super::core::board_by_id(&id.to_string_lossy());
        if board.key == "empty" {
            return None;
        }
        let HostSide::Server(h) = host else {
            return Some(InteractionResult::Success);
        };
        let player = h.player(event.player)?;
        let living = h.living(player.entity())?;
        let robot = living.hand_item(&*h, Hand::Off)?;
        if robot.count() != 1 || !super::item::is_robot_item(&*h, &robot) {
            return None;
        }
        let old = super::item::read_data(&robot);
        let mut data = crate::core::data::custom_data(&robot);
        if old.board().key != "empty"
            || old.packed.is_some()
            || data.contains_key(&"bc_robot_state".into())
        {
            return None;
        }
        let mut slot = Compound::new();
        slot.insert("id".into(), Tag::String(board.id.into()));
        data.insert("board".into(), Tag::Compound(slot));
        data.insert("robot_key".into(), Tag::String(board.key.into()));
        let assembled = crate::core::data::stack_with_data(&*h, &robot, data, None)?;
        let assembled = super::item::named(&*h, assembled, &super::item::name_key(board))?;
        living.set_hand_item(h, Hand::Off, Some(assembled)).ok()?;
        if player.is_creative(&*h) != Some(true)
            && living
                .set_hand_item(h, Hand::Main, event.stack.clone().shrink(1))
                .is_err()
        {
            let _ = living.set_hand_item(h, Hand::Off, Some(robot));
            return Some(InteractionResult::Fail);
        }
        Some(InteractionResult::Success)
    }
}

fn linked(stack: &ItemStack, dim: &str) -> Vec<i64> {
    let tag = crate::core::data::custom_data(stack);
    if let Some(Tag::Compound(media)) = tag.get(&DISK_DATA.into())
        && matches!(media.get(&"dimension".into()),Some(Tag::String(s)) if s.to_string_lossy()==dim)
        && let Some(Tag::LongArray(ids)) = media.get(&"linkedRobots".into())
    {
        return ids.iter().take(16).copied().collect();
    }
    Vec::new()
}
pub enum Link {
    Robot(i64),
    Station(i64, i32),
}
pub fn link(h: &mut dyn ServerHost, control: &ItemStack, link: Link) -> InteractionResult {
    if try_link(h, control, link).is_some() {
        InteractionResult::Success
    } else {
        InteractionResult::Fail
    }
}
fn try_link(h: &mut dyn ServerHost, control: &ItemStack, link: Link) -> Option<()> {
    let dim = h.dimension();
    let data = crate::core::data::custom_data(control);
    let Tag::String(d) = data.get(&"dimension".into())? else {
        return None;
    };
    let Tag::Long(n) = data.get(&"block".into())? else {
        return None;
    };
    let pos = unpack(*n);
    let level = h.level(&dim)?;
    if d.to_string_lossy() != dim
        || !level.is_loaded(&*h, pos)
        || level.block_state(&*h, pos)?.block().id(&*h) != BLOCK
    {
        return None;
    }
    let entity = h.block_entity(level, pos)?;
    let saved = entity.data(&*h)?;
    let Tag::Compound(battery) = saved.get(&BATTERY.into())? else {
        return None;
    };
    let cap = level.capability(h, &ITEMS, pos, None)?;
    let original = cap.resource(h, 0)?;
    let stack = original.to_stack(1)?;
    let cfg = crate::config::get();
    if !cfg.robot_panel || !disk(&stack) || crate::util::long(battery, "stored") < cfg.processor_base {
        return None;
    }
    let mut tag = crate::core::data::custom_data(&stack);
    let Tag::Compound(media) = tag.get_mut(&DISK_DATA.into())? else {
        return None;
    };
    if crate::util::long(media, "format") != 1
        || !matches!(media.get(&"dimension".into()),Some(Tag::String(s)) if s.to_string_lossy()==dim)
    {
        return None;
    }
    match link {
        Link::Robot(id) => {
            let mut ids = linked(&stack, &dim);
            if id <= 0 || id == i64::MAX || ids.len() >= 16 || ids.contains(&id) {
                return None;
            }
            ids.push(id);
            media.insert("linkedRobots".into(), Tag::LongArray(ids));
        }
        Link::Station(pos, side) => {
            let mut stations = match media.get(&"linkedStations".into()) {
                Some(Tag::LongArray(v)) => v.clone(),
                None => vec![],
                _ => return None,
            };
            let mut sides = match media.get(&"linkedStationSides".into()) {
                Some(Tag::IntArray(v)) => v.clone(),
                None => vec![],
                _ => return None,
            };
            if stations.len() != sides.len()
                || stations.len() >= 64
                || stations
                    .iter()
                    .zip(&sides)
                    .any(|(&p, &s)| (p, s) == (pos, side))
            {
                return None;
            }
            stations.push(pos);
            sides.push(side);
            media.insert("linkedStations".into(), Tag::LongArray(stations));
            media.insert("linkedStationSides".into(), Tag::IntArray(sides));
        }
    }
    let next = crate::core::data::stack_with_data(&*h, &stack, tag, None)?;
    let next = ItemResource::of(&next);
    h.transaction(|h, tx| {
        if cap.extract(h, tx, 0, &original, 1) != 1 || cap.insert(h, tx, 0, &next, 1) != 1 {
            return Err(());
        }
        Ok(())
    })
    .ok()
}

use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};
type Pos = [i32; 3];
#[derive(Default)]
struct Dispatch {
    queues: BTreeMap<Pos, (i64, super::ai::scheduler::Queue)>,
    permits: BTreeMap<u32, (i64, bool)>,
    last: Option<i64>,
}
static PANELS: LazyLock<Mutex<BTreeMap<String, Dispatch>>> = LazyLock::new(Default::default);
fn publish(dim: &str, pos: Pos, now: i64, jobs: &[(u32, bool)], limit: usize, powered: bool) {
    let mut all = PANELS.lock().unwrap();
    let d = all.entry(dim.to_owned()).or_default();
    if d.last != Some(now) {
        d.queues.retain(|_, (tick, _)| *tick >= now - 1);
        d.permits.retain(|_, (tick, _)| *tick >= now - 1);
        d.last = Some(now);
    }
    let (tick, q) = d.queues.entry(pos).or_default();
    *tick = now;
    let active = q.schedule(jobs, limit);
    for &(id, _) in jobs {
        d.permits.insert(id, (now, powered && active.contains(&id)));
    }
}
pub fn permitted(dim: &str, id: u32, now: i64) -> bool {
    PANELS
        .lock()
        .unwrap()
        .get(dim)
        .and_then(|d| d.permits.get(&id))
        .is_none_or(|&(tick, allowed)| tick < now - 1 || allowed)
}
pub fn clear(dim: Option<&str>) {
    PANELS
        .lock()
        .unwrap()
        .retain(|d, _| dim.is_some_and(|s| s != d))
}
