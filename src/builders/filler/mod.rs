//! 填充器。材料始终留在宿主的 27 个真实槽里。
mod editor;
mod pattern;
pub mod planner;
mod power;
use super::builder;
use crate::inventory::{
    handler::{Access, Part},
    host::{self, HandlerSpec, Layout},
};
use pattern::Pattern;
static LAYOUT: Layout = Layout {
    slots: 27,
    handlers: &[HandlerSpec {
        name: "resources",
        first: 0,
        slots: 27,
        access: Access::Insert,
        parts: &[
            Part::Center,
            Part::Side(0),
            Part::Side(1),
            Part::Side(2),
            Part::Side(3),
            Part::Side(4),
            Part::Side(5),
        ],
        limit: u32::MAX,
        filter: None,
    }],
};
fn pattern(n: &Compound) -> Pattern {
    Pattern::decode(&["Pattern", "ParamA", "ParamB", "Inverted", "ParamC"].map(|k| int(n, k) as u8))
        .unwrap_or_default()
}
fn save(n: &mut Compound, p: Pattern) {
    for (k, v) in ["Pattern", "ParamA", "ParamB", "Inverted", "ParamC"]
        .into_iter()
        .zip(p.encode())
    {
        n.insert(k.into(), Tag::Int(v.into()));
    }
}
fn now(host: &dyn ServerHost) -> i64 {
    host.level(host.dimension())
        .and_then(|l| l.game_time(host))
        .unwrap_or(0)
}
fn cooldown(host: &dyn ServerHost, n: &Compound) -> i32 {
    let dt = crate::util::long(n, "RefreshReadyAt").saturating_sub(now(host));
    if dt > 0 {
        ((dt.min(300) + 19) / 20) as i32
    } else if int(n, "Pattern") == 0 || pos(n, "Low").is_none() {
        -1
    } else {
        0
    }
}
fn data(h: &dyn ServerHost, n: &Compound) -> Vec<i32> {
    let pattern = pattern(n);
    let mut d: Vec<i32> = pattern.encode()[..4].iter().map(|&v| i32::from(v)).collect();
    d.extend([
        int(n, "CanExcavate"),
        int(n, "Preview"),
        int(n, "Mode"),
        cooldown(h, n),
    ]);
    crate::util::words(builder::filler_stored(n), &mut d);
    d.extend([
        int(n, "Done"),
        int(n, "ToBreak").min(32767),
        int(n, "ToPlace").min(32767),
        i32::from(pattern.c),
        0,
    ]);
    d
}
pub fn claim(client: &dyn ClientHost, e: &mut RightClickBlockEvent<'_>) -> Flow {
    let Some(l) = client.level(e.click.dimension.key().id()) else {
        return Flow::Continue;
    };
    let b = l.block(client, e.click.pos);
    if b.is_none()
        || (b != client.block_key(BLOCK) && b != client.block_key(super::replacer::BLOCK))
    {
        return Flow::Continue;
    }
    if e.click.stack.is_some()
        && client
            .player(e.click.player)
            .and_then(|p| p.is_secondary_use_active(client))
            == Some(true)
    {
        return Flow::Continue;
    }
    *e.cancellation_result = InteractionResult::Success;
    Flow::Cancel
}
use crate::{
    core::marker,
    gui::{
        frame::{Menu, Ui},
        pos::Rect,
        widget::{Click, Id},
    },
    util::Pos,
};
use mod_api::*;
pub const BLOCK: &str = "buildcraftbuilders:filler";
fn int(n: &Compound, k: &str) -> i32 {
    match n.get(&k.into()) {
        Some(Tag::Int(x)) => *x,
        Some(Tag::Byte(x)) => *x as i32,
        _ => 0,
    }
}
pub(super) fn pos(n: &Compound, k: &str) -> Option<Pos> {
    if let Some(Tag::IntArray(a)) = n.get(&k.into()) {
        a.as_slice().try_into().ok()
    } else {
        None
    }
}
pub(super) fn attach(
    block: &str,
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: Pos,
    n: &mut Compound,
) {
    use marker::volume::{Lock, LockTarget};
    let mut boxes = marker::saved::boxes(host);
    n.entry("CanExcavate".into()).or_insert(Tag::Byte(1));
    let state = level.block_state(host, at);
    let prefer = state
        .and_then(|s| host.block_state_string(s))
        .map(|s| {
            match super::rules::split_state(&s)
                .1
                .get("facing")
                .map(String::as_str)
            {
                Some("west") => [1, 0, 0],
                Some("east") => [-1, 0, 0],
                Some("north") => [0, 0, 1],
                _ => [0, 0, -1],
            }
        })
        .unwrap_or([0, 0, -1]);
    for d in [
        prefer,
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
    ] {
        let p = std::array::from_fn(|i| at[i] + d[i]);
        let area = if let Some(v) = boxes.at_mut(p) {
            if v.is_editing() || v.area().contains(at) {
                continue;
            }
            let area = v.area();
            if block == BLOCK
                && let Some((slot, p)) = v
                    .addons
                    .iter()
                    .find(|(_, a)| a.kind() == planner::ID)
                    .and_then(|(slot, a)| Pattern::decode(&a.save()).map(|p| (*slot, p)))
            {
                save(n, p);
                n.insert("Planned".into(), Tag::Int(1));
                v.locks.push(Lock {
                    cause: at,
                    block: block.into(),
                    targets: vec![LockTarget::Addon(slot)],
                });
            }
            v.locks.push(Lock {
                cause: at,
                block: block.into(),
                targets: vec![
                    LockTarget::Remove,
                    LockTarget::Resize,
                    LockTarget::UsedByMachine(0),
                ],
            });
            marker::saved::store_boxes(host, &boxes);
            area
        } else if let Some(a) = marker::take_area(host, level, p) {
            a
        } else {
            continue;
        };
        n.insert("Low".into(), Tag::IntArray(area.min.to_vec()));
        n.insert("High".into(), Tag::IntArray(area.max.to_vec()));
        break;
    }
    n.insert("Checked".into(), Tag::Int(1));
}

struct Panel;
impl Menu for Panel {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [176., 241.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        (0..27)
            .map(|i| Some([8. + 18. * (i % 9) as f32, 85. + 18. * (i / 9) as f32]))
            .collect()
    }
    fn inventory_y(&self) -> f32 {
        153.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 176., 241.),
            "buildcraftbuilders:gui/filler",
            [0., 0., 176., 241.],
        );
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let d = ui.data();
        let get = |i: usize| d.get(i).copied().unwrap_or_default();
        let p = Pattern::decode(&[get(0) as u8, get(1) as u8, get(2) as u8, get(3) as u8, get(14) as u8])
            .unwrap_or_default();
        let title = ui.tr("block.buildcraftbuilders.filler");
        ui.text(
            [88. - ui.text_width(&title) / 2., 10.],
            &title,
            0xff404040,
            false,
        );
        ui.text(
            [7., 74.],
            &ui.tr("gui.filling.resources"),
            0xff404040,
            false,
        );
        ui.text([7., 141.], &ui.tr("gui.inventory"), 0xff404040, false);
        editor::draw(ui, p);
        editor::icon(
            ui,
            5,
            130.,
            40.,
            if get(4) != 0 { 48. } else { 32. },
            0.,
            &ui.tr(if get(4) != 0 {
                "tip.filler.excavate.on"
            } else {
                "tip.filler.excavate.off"
            }),
        );
        editor::icon(
            ui,
            6,
            152.,
            20.,
            if get(5) != 0 { 16. } else { 0. },
            0.,
            &ui.tr(if get(5) != 0 {
                "tip.filler.preview.on"
            } else {
                "tip.filler.preview.off"
            }),
        );
        let cooldown = get(7);
        let tip = match cooldown {
            -1 => ui.tr("tip.filler.refresh.unavailable"),
            0 => ui.tr("tip.filler.refresh"),
            s => ui
                .tr("tip.filler.refresh.cooldown")
                .replace("%s", &s.to_string()),
        };
        editor::icon(
            ui,
            7,
            130.,
            20.,
            if cooldown == 0 { 32. } else { 48. },
            32.,
            &tip,
        );
        let mode = ui.tr(match get(6) {
            1 => "gui.buildcraftbuilders.wp23.off",
            2 => "gui.buildcraftbuilders.wp23.loop",
            _ => "gui.buildcraftbuilders.wp23.on",
        });
        let r = Rect::new(32., 16., 20., 16.);
        ui.hotspot(Id(8), r);
        if get(6) != 0 {
            ui.label(r, &mode, 0xff404040, false);
        }
        ui.tip(
            r,
            crate::gui::frame::Tip::text(format!(
                "{} · {mode}",
                ui.tr("gui.buildcraftbuilders.wp23.mode")
            )),
        );
        if p.kind != 0 || get(8) != 0 || get(9) != 0 || get(10) != 0 {
            let mj = crate::util::long_of(d, 8) as f64 / 1e6;
            ui.text([54., 27.], &format!("{mj:.1} MJ"), 0xff404040, false);
            ui.text(
                [54., 60.],
                &format!(
                    "-{} +{} {}",
                    get(12),
                    get(13),
                    if get(11) != 0 { "OK" } else { "" }
                ),
                0xff404040,
                false,
            );
        }
    }
    fn press(
        &self,
        h: &mut dyn ServerHost,
        e: &mut MenuButtonEvent<'_>,
        id: Id,
        click: Click,
    ) -> bool {
        let n = &mut e.entity.nbt;
        if int(n, "Planned") != 0 && (id.0 <= 4 || id.0 == 9) {
            return false;
        }
        if let Some(p) = editor::edit(pattern(n), id, click) {
            save(n, p);
        } else {
            match id.0 {
                5 => {
                    n.insert(
                        "CanExcavate".into(),
                        Tag::Byte((int(n, "CanExcavate") == 0) as i8),
                    );
                }
                6 => {
                    n.insert("Preview".into(), Tag::Int(1 - int(n, "Preview")));
                    h.block_entity_sync(e.context.pos);
                    return true;
                }
                7 if !click.right && cooldown(h, n) == 0 => {
                    n.insert("RefreshReadyAt".into(), Tag::Long(now(h) + 300));
                }
                8 => {
                    n.insert("Mode".into(), Tag::Int((int(n, "Mode") + 1) % 3));
                }
                _ => return false,
            }
        }
        for key in ["ClientBreak", "ClientPlace"] {
            n.insert(key.into(), Tag::List(Vec::new()));
        }
        h.block_entity_sync(e.context.pos);
        builder::cancel_filler(h.dimension(), e.context.pos, n);
        e.entity.data = data(h, n);
        true
    }
}
// 仅缓存稳定注册表键。槽位过滤回调没有 Host。
static BLOCK_ITEMS: std::sync::OnceLock<Vec<ItemKey>> = std::sync::OnceLock::new();
fn resource(s: &ItemStack) -> bool {
    BLOCK_ITEMS
        .get()
        .is_some_and(|items| items.contains(&s.item()))
}
fn open(
    h: &mut dyn ServerHost,
    click: &BlockClick<'_>,
    level: LevelRef,
) -> Option<InteractionResult> {
    let at = click.pos;
    let block = if level.block(h, at) == h.block_key(BLOCK) {
        BLOCK
    } else {
        super::replacer::BLOCK
    };
    let entity = h.block_entity(level, at)?;
    let mut n = entity.data(h).unwrap_or_default();
    if pos(&n, "Low").is_none() {
        attach(block, h, level, at, &mut n);
        entity.replace_data(h, n).ok()?;
        crate::gui::menu::reloaded(h, level, at);
        h.block_entity_sync(at);
    }
    if block == super::replacer::BLOCK {
        let _ = entity.set_data_slots(h, vec![0; 118]);
    }
    crate::gui::menu::open(h, click, level)
}
pub(super) struct Block;
#[mod_api::horizon_part]
impl BlockPart for Block {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        builder::BuilderBlock.state_for_placement(level, event)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let p = h.player(e.click.player)?;
        if p.is_secondary_use_active(h) == Some(true) && e.click.stack.is_some() {
            return None;
        }
        let l = p.level(h)?;
        if l.block(h, e.click.pos) == h.block_key(BLOCK) && builder::filler_module(h, l, e.click) {
            return Some(InteractionResult::Success);
        }
        open(h, e.click, l)
    }
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(&*host)?;
        open(host, &event.click, level)
    }
    fn remove_block(&self, l: &dyn LevelHost, e: &mut RemoveBlockEvent) -> Option<BlockState> {
        builder::BuilderBlock.remove_block(l, e)
    }
}
struct Entity;
#[mod_api::horizon_part]
impl BlockPart for Entity {}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_on_load(&self, s: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        builder::BuilderEntity.block_entity_on_load(s, e);
    }
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(resource(e.stack))
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        crate::gui::menu::grown_if_pending(&*h, e);
        let entity = &mut *e.entity;
        // 维度切换和由引擎注入 MJ 都可能令宿主的空槽列表截短。
        if entity.items.len() < 27 {
            entity.items.resize(27, None);
            *e.reply = BlockEntityTickReply::Changed;
        }
        let n = &mut entity.nbt;
        BLOCK_ITEMS.get_or_init(|| {
            h.item_keys()
                .into_iter()
                .filter(|&k| h.item_block(k).is_some())
                .collect()
        });
        if int(n, "Checked") == 0 {
            let Some(l) = h.level(h.dimension()) else {
                return;
            };
            attach(BLOCK, h, l, e.pos, n);
            h.block_entity_sync(e.pos);
            *e.reply = BlockEntityTickReply::Changed;
        }
        if power::settle(h, e.pos, n) {
            *e.reply = BlockEntityTickReply::Changed;
        }
        let pat = pattern(n);
        if pat.kind != 0
            && int(n, "Mode") != 1
            && (int(n, "Done") == 0 || int(n, "Mode") == 2)
            && builder::filler_stored(n) >= 1_000_000
        {
            if let (Some(lo), Some(hi), Some(l)) =
                (pos(n, "Low"), pos(n, "High"), h.level(h.dimension()))
            {
                let size = std::array::from_fn(|i| hi[i] - lo[i] + 1);
                if super::snapshot::snap::cells_of(size).is_some()
                    && (crate::util::property(h, l, e.pos, "redstone_module").as_deref()
                        != Some("true")
                        || l.has_neighbor_signal(h, e.pos))
                {
                    let selected = pat.prepare(size);
                    builder::filler_step(h, l, e.pos, n, &mut entity.items, lo, hi, |p| {
                        selected(p).unwrap_or(false)
                    });
                    *e.reply = BlockEntityTickReply::Changed;
                }
            }
        }
        let d = data(h, n);
        if entity.data != d {
            entity.data = d;
            *e.reply = BlockEntityTickReply::Changed;
        }
    }
    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        for key in [
            "Low",
            "High",
            "Pattern",
            "ParamA",
            "ParamB",
            "ParamC",
            "Inverted",
            "Preview",
            "Done",
            "ClientBreak",
            "ClientPlace",
        ] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                tag.insert(key.into(), v.clone());
            }
        }
        Some(tag)
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        super::ghost::bounding_box(e);
    }
    fn block_entity_view_distance(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityViewDistanceEvent<'_>,
    ) {
        e.distance = 256.;
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let n = &e.entity.nbt;
        let mut cells = Vec::new();
        if !["ClientPlace", "ClientBreak"]
            .iter()
            .any(|k| matches!(n.get(&(*k).into()),Some(Tag::List(v)) if !v.is_empty()))
            && int(n, "Preview") != 0
            && int(n, "Done") == 0
            && int(n, "Pattern") != 0
            && let (Some(lo), Some(hi), Some(l), Some(air)) = (
                pos(n, "Low"),
                pos(n, "High"),
                h.local_player().and_then(|p| p.level(h)),
                h.block_key("minecraft:air"),
            )
        {
            let size = std::array::from_fn(|i| hi[i] - lo[i] + 1);
            let Some(cells_total) = super::snapshot::snap::cells_of(size) else { return; };
            let selected = pattern(n).prepare(size);
            for i in 0..cells_total.min(4096) {
                let Some(local) = super::snapshot::snap::local_of(size, i as usize) else {
                    break;
                };
                let p = std::array::from_fn(|i| lo[i] + local[i]);
                if selected(local) == Some(true) && l.block(h, p) == Some(air) {
                    cells.push(p);
                    if cells.len() == 1024 {
                        break;
                    }
                }
            }
        }
        super::ghost::submit_filler(h, e, &cells);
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
    planner::register(r);
    let b = r.block_key(BLOCK);
    let k = r.block_entity_type("filler").blocks(&[BLOCK]).build();
    r.block_entity_part(&k, Entity)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(b, Block);
    let rules = crate::gui::menu::Rules {
        filters: &const {
            let mut slots = [(0, resource as fn(&ItemStack) -> bool); 27];
            let mut i = 0;
            while i < 27 {
                slots[i].0 = i;
                i += 1;
            }
            slots
        },
        ..Default::default()
    };
    crate::gui::menu::declare(BLOCK, BLOCK, rules);
    r.block_container(&b, rules.container(27, BLOCK));
    host::expose(r, &k, &LAYOUT);
    power::register(r, b);
    Ok(())
}

/// 物品与方块同名、无放置方向和附加行为的原版建筑材料。
/// 重力方块、容器、双格和模组方块仍由建造者调用物品放置逻辑。
pub(super) fn simple_block(id: &str) -> Option<super::snapshot::schematic::SchematicBlock> {
    use super::snapshot::schematic::{BlockKind, SchematicBlock};
    let name = id.strip_prefix("minecraft:")?;
    if !matches!(
        name,
        "stone"
            | "dirt"
            | "cobblestone"
            | "granite"
            | "diorite"
            | "andesite"
            | "glass"
            | "bricks"
            | "stone_bricks"
            | "sandstone"
            | "obsidian"
            | "netherrack"
            | "end_stone"
            | "terracotta"
            | "quartz_block"
            | "smooth_stone"
    ) && !["_planks", "_wool", "_concrete", "_stained_glass"]
        .iter()
        .any(|k| name.ends_with(k))
    {
        return None;
    }
    let mut b = SchematicBlock::air();
    b.kind = BlockKind::Default;
    b.state = id.to_owned();
    b.place_block = id.to_owned();
    Some(b)
}
