//! 替换器。蓝图和实景入口互斥，真实材料只在实景提交成功后扣取。
mod map;
use super::{
    filler, items, place,
    snapshot::{
        schematic::{self, BlockKind, SchematicBlock},
        snap::{self, Kind},
    },
    storage,
};
use crate::{
    gui::{
        self,
        frame::{Button, Menu, Ui},
        pos::Rect,
        widget::{Click, Id, Look},
    },
    util::{self, Pos},
};
use mod_api::*;
pub const BLOCK: &str = "buildcraftbuilders:replacer";
// 预览缓存只保存打开期间的输入，物品组件为 Arc。重新打开必读现场。
#[derive(Default)]
struct Session {
    players: Vec<u128>,
    previous: Option<Vec<Option<ItemStack>>>,
}
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};
static OPEN: LazyLock<Mutex<BTreeMap<(String, Pos), Session>>> = LazyLock::new(Default::default);
pub fn session(dim: &str, at: Pos, player: u128, menu: &str, opened: bool) {
    if menu != BLOCK {
        return;
    }
    let mut list = OPEN.lock().unwrap();
    let key = (dim.to_owned(), at);
    if opened {
        let session = list.entry(key).or_default();
        session.previous = None;
        if !session.players.contains(&player) {
            session.players.push(player)
        }
    } else if let Some(session) = list.get_mut(&key) {
        session.players.retain(|p| *p != player);
        if session.players.is_empty() {
            list.remove(&key);
        }
    }
}
pub fn reset() {
    OPEN.lock().unwrap().clear()
}
const APPLY: Id = Id(1);
const NAME: Id = Id(2);
const NAME_START: usize = map::CELLS + 4;
fn blueprint(stack: &ItemStack) -> bool {
    matches!(items::key_of_static(stack), Some((Kind::Blueprint, _)))
}
fn single(stack: &ItemStack) -> Option<SchematicBlock> {
    if !items::is_schematic(stack) {
        return None;
    }
    let custom = crate::core::data::custom_data(stack);
    let Tag::ByteArray(b) = custom.get(&"schematic".into())? else {
        return None;
    };
    snap::decode_block(b)
}
fn icon(host: &dyn ServerHost, id: &str) -> i32 {
    if id == "minecraft:air" {
        return 0;
    }
    Identifier::parse(id)
        .ok()
        .and_then(|id| host.item_key(&id))
        .and_then(|item| gui::items::server_index(host, item))
        .map_or(0, i32::from)
}
fn block(host: &dyn Host, stack: &ItemStack) -> Option<String> {
    let id = host.item_block(stack.item())?.id(host);
    (!schematic::is_privileged(&id)).then_some(id)
}
#[derive(Default)]
struct View {
    pixels: Vec<i32>,
    matches: usize,
    enabled: bool,
    remove: bool,
    name: String,
}
impl View {
    fn pack(self) -> Vec<i32> {
        let mut v = vec![
            self.enabled as i32,
            self.remove as i32,
            self.matches.min(32767) as i32,
            0,
        ];
        v.extend(self.pixels);
        v.resize(NAME_START, 0);
        gui::data::pack_text(&self.name, 64, &mut v);
        v
    }
}
fn edit_blueprint(
    h: &mut dyn ServerHost,
    slots: &mut [Option<ItemStack>],
    name: &str,
    apply: bool,
) -> Option<View> {
    let (Kind::Blueprint, key) = items::key_of(h, slots[0].as_ref()?)? else {
        return None;
    };
    let mut header = key.header.clone()?;
    // 过大的快照不能在点击回调中一次性反序列化和重写。
    let (_, size) = storage::content_info(h, &key.hash)?;
    if snap::cells_of(size)? > 65536 {
        return None;
    }
    let mut bp = storage::get(h, &key)?;
    if bp.kind != Kind::Blueprint || bp.palette.len() > 256 {
        return None;
    }
    let mut v = View {
        name: header.name.clone(),
        ..View::default()
    };
    if let Some(from) = slots[1].as_ref().and_then(single).filter(|b| !b.is_air()) {
        let to = match &slots[2] {
            Some(s) => single(s)?,
            None => SchematicBlock::air(),
        };
        v.matches = bp
            .data
            .iter()
            .filter(|&&i| bp.palette.get(i as usize) == Some(&from))
            .count();
        v.enabled = true;
        v.remove = to.is_air();
        if from != to {
            bp.replace(&from, &to);
        }
        if apply {
            if !name.trim().is_empty() {
                header.name = name.trim().chars().take(64).collect();
            }
            header.created = h.level(h.dimension())?.game_time(h)?;
            bp.compute_key();
            bp.key.header = Some(header.clone());
            let item = items::used_stack(h, Kind::Blueprint, &bp.key, &header)?;
            if !storage::save(h, &bp) {
                return None;
            }
            slots[0] = Some(item);
            v.name = header.name;
        }
    }
    let ids: Vec<_> = bp.palette.iter().map(|b| icon(h, &b.block_id())).collect();
    v.pixels = map::project(bp.size, |p| {
        bp.palette_index(p)
            .and_then(|i| ids.get(i as usize).copied())
            .unwrap_or(0)
    })
    .to_vec();
    Some(v)
}
fn edit_world(
    h: &mut dyn ServerHost,
    l: LevelRef,
    at: Pos,
    n: &Compound,
    slots: &mut [Option<ItemStack>],
    apply: bool,
) -> Option<View> {
    let low = filler::pos(n, "Low")?;
    let high = filler::pos(n, "High")?;
    let size = std::array::from_fn(|i| high[i] - low[i] + 1);
    let count = snap::cells_of(size)? as usize;
    if count > 512 {
        return None;
    }
    let source = block(h, slots[1].as_ref()?)?;
    let target = slots[2]
        .as_ref()
        .and_then(|s| block(h, s))
        .unwrap_or_default();
    let mut cells = Vec::with_capacity(count);
    let mut hits = Vec::new();
    let mut icons = std::collections::BTreeMap::new();
    for i in 0..count {
        let local = snap::local_of(size, i)?;
        let p = std::array::from_fn(|j| low[j] + local[j]);
        if p == at || !l.is_loaded(h, p) {
            return None;
        }
        let state = l.block_state(h, p)?;
        let id = state.block().id(h);
        let hit = map::matches(&source, &id, &target)
            && place::can_excavate(h, l, p)
            && h.block_entity(l, p).is_none();
        if hit {
            hits.push((i, p, state))
        }
        let pixel = *icons.entry(id.clone()).or_insert_with(|| icon(h, &id));
        cells.push(if hit { -pixel } else { pixel });
    }
    let enabled = !hits.is_empty()
        && !target.is_empty()
        && slots[2]
            .as_ref()
            .is_some_and(|s| s.count() as usize >= hits.len());
    let mut v = View {
        enabled,
        matches: hits.len(),
        ..View::default()
    };
    if apply && enabled {
        let stack = slots[2].as_ref()?;
        let state = h.block_state_default(h.item_block(stack.item())?)?;
        let mut b = SchematicBlock::air();
        b.kind = BlockKind::Default;
        b.state = h.block_state_string(state)?;
        b.place_block = target.clone();
        if schematic::second_half(&b.state).is_some() {
            return None;
        }
        let mut used = 0;
        for (i, p, old) in hits {
            if l.block_state(h, p) != Some(old) || !place::can_survive(h, l, p, &b.state) {
                continue;
            }
            let Some(drops) = place::excavate(h, l, p) else {
                continue;
            };
            if !place::place_transaction(h, l, p, &b) {
                let _ = l.set_block(
                    h,
                    p,
                    old,
                    BlockUpdateFlags::CLIENTS
                        | BlockUpdateFlags::NEIGHBORS
                        | BlockUpdateFlags::SUPPRESS_DROPS,
                );
                continue;
            }
            used += 1;
            cells[i] = icon(h, &target);
            for drop in drops {
                let _ = l.spawn_item(
                    h,
                    at[0] as f64 + 0.5,
                    at[1] as f64 + 1.1,
                    at[2] as f64 + 0.5,
                    drop,
                    10,
                );
            }
        }
        slots[2] = stack.clone().shrink(used).filter(|s| s.count() > 0);
        v.matches -= used as usize;
        v.enabled = false;
    }
    v.pixels = map::project(size, |p| snap::index_of(size, p).map_or(0, |i| cells[i])).to_vec();
    Some(v)
}
fn update(h: &mut dyn ServerHost, at: Pos, entity: &mut ModBlockEntityView<'_>, apply: bool) {
    if entity.items.len() < 3 {
        return;
    }
    let Some(l) = h.level(h.dimension()) else {
        return;
    };
    let name = util::text(&entity.nbt, "Name").unwrap_or_default();
    let v = if entity.items[0].is_some() {
        edit_blueprint(h, &mut entity.items, &name, apply)
    } else {
        let entity = &mut **entity;
        let n = &entity.nbt;
        edit_world(h, l, at, n, &mut entity.items, apply)
    };
    entity.data = v.unwrap_or_default().pack();
}
struct Panel;
impl Menu for Panel {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [176., 241.]
    }
    fn inventory_y(&self) -> f32 {
        159.
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([8., 115.]), Some([8., 137.]), Some([56., 137.])]
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 176., 241.),
            "buildcraftbuilders:gui/replacer",
            [0., 0., 176., 241.],
        );
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let d = ui.data();
        let name = gui::data::unpack_text(d, NAME_START, 64);
        let typed = ui.field(NAME, Rect::new(30., 117., 138., 12.), 64);
        if typed.is_empty() && !name.is_empty() {
            ui.set_field(NAME, &name)
        }
        let mut b = Button::new(if d.get(1) == Some(&1) {
            ui.tr("gui.buildcraftbuilders.replacer.remove")
        } else {
            ui.tr("gui.buildcraftbuilders.replacer.replace")
        });
        if d.first() != Some(&1) {
            b = b.disabled()
        }
        ui.button(APPLY, Rect::new(80., 135., 60., 20.), Look::Vanilla, b);
        for (i, &id) in d.iter().skip(4).take(map::CELLS).enumerate() {
            if id == 0 {
                continue;
            }
            let rect = Rect::new(
                8. + 16. * (i % map::WIDTH) as f32,
                9. + 16. * (i / map::WIDTH) as f32,
                16.,
                16.,
            );
            if id < 0 {
                ui.fill(rect, 0xff558844)
            }
            if let Some(k) = gui::items::client_key(ui.host(), id.abs()) {
                ui.item(rect, &ItemStack::of(k))
            }
        }
        if let Some(&hits) = d.get(2).filter(|&&v| v > 0) {
            ui.text(
                [11., 100.],
                &ui.tr("gui.buildcraftbuilders.wp23.matches")
                    .replace("%s", &hits.to_string()),
                0xffffffff,
                true,
            );
        }
    }
    fn typed(
        &self,
        _: &mut dyn ServerHost,
        e: &mut ModBlockEntityView<'_>,
        id: Id,
        text: &str,
    ) -> bool {
        if id != NAME {
            return false;
        }
        e.nbt.insert("Name".into(), Tag::String(text.trim().into()));
        true
    }
    fn press(&self, h: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>, id: Id, _: Click) -> bool {
        if id != APPLY {
            return false;
        }
        update(h, e.context.pos, &mut e.entity, true);
        true
    }
}
struct Entity;
#[mod_api::horizon_part]
impl BlockPart for Entity {}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true
    }
    fn block_entity_on_load(&self, s: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        gui::menu::on_load(s, e)
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        gui::menu::grown_if_pending(h, e);
        if util::int(&e.entity.nbt, "Checked") == 0 {
            let Some(l) = h.level(h.dimension()) else {
                return;
            };
            filler::attach(BLOCK, h, l, e.pos, &mut e.entity.nbt);
            *e.reply = BlockEntityTickReply::Changed;
        }
        let key = (h.dimension().to_owned(), e.pos);
        let changed = {
            let mut list = OPEN.lock().unwrap();
            let Some(view) = list.get_mut(&key) else {
                return;
            };
            let changed = view.previous.as_ref() != Some(&e.entity.items);
            if changed {
                view.previous = Some(e.entity.items.clone());
            }
            changed
        };
        gui::text::drain(h, e, &Panel);
        if changed {
            update(h, e.pos, &mut e.entity, false);
            *e.reply = BlockEntityTickReply::Changed;
        }
    }
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        (e.slot == 0).then(|| blueprint(e.stack))
    }
    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&Panel))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &Panel);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &Panel)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &Panel);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &Panel);
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let b = r.block_key(BLOCK);
    let k = r.block_entity_type("replacer").blocks(&[BLOCK]).build();
    r.block_entity_part(&k, Entity)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(b, filler::Block);
    let rules = gui::menu::Rules {
        filters: &[(0, blueprint)],
        ..Default::default()
    };
    gui::menu::declare(BLOCK, BLOCK, rules);
    let mut container = rules.container(3, BLOCK);
    container.faces = std::array::from_fn(|_| vec![]);
    r.block_container(&b, container);
    Ok(())
}
