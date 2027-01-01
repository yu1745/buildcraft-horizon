use super::*;
use crate::core::{data, map_location};
const MAP_ITEM: &str = "buildcraftcore:map_location";
static ITEM: OnceLock<ItemKey> = OnceLock::new();
fn accepts(s: &ItemStack) -> bool {
    ITEM.get() == Some(&s.item())
}
static PLAN: AttachmentType<Compound> = AttachmentType {
    namespace: "buildcraftrobotics",
    name: "zones",
    default: Compound::new,
    codec: Some(AttachmentCodec {
        encode: |v| Ok(v.clone()),
        decode: |v| Ok(v.clone()),
    }),
    copy_on_death: false,
    sync: false,
};

pub(super) fn load(h: &mut dyn ServerHost, pos: Cell) -> (u8, Vec<ZoneData>, String, i32) {
    let n = PLAN
        .get_existing(h.attachments(), Holder::BlockEntity(pos))
        .ok()
        .flatten()
        .unwrap_or_default();
    let layer = crate::util::int(&n, "currentSelectedArea").clamp(0, 15) as u8;
    let list = (0..16)
        .filter_map(|color| {
            let Tag::ByteArray(b) = n.get(&format!("selectedArea[{color}]").as_str().into())?
            else {
                return None;
            };
            let chunks = b
                .chunks_exact(4)
                .map(|w| i32::from_le_bytes(w.try_into().unwrap()))
                .collect();
            Some(ZoneData { color, chunks })
        })
        .collect();
    let name = match n.get(&"name".into()) {
        Some(Tag::String(v)) => v.to_string_lossy(),
        _ => String::new(),
    };
    (layer, list, name, crate::util::int(&n, "revision"))
}
pub(super) fn store(
    h: &mut dyn ServerHost,
    pos: Cell,
    layer: u8,
    zones: &[ZoneData],
    name: &str,
    revision: i32,
) {
    let mut n = Compound::new();
    n.insert("name".into(), Tag::String(name.into()));
    n.insert("revision".into(), Tag::Int(revision));
    n.insert("currentSelectedArea".into(), Tag::Int(layer.into()));
    for zone in zones {
        n.insert(
            format!("selectedArea[{}]", zone.color).as_str().into(),
            Tag::ByteArray(zone.chunks.iter().flat_map(|x| x.to_le_bytes()).collect()),
        );
    }
    let _ = PLAN.set(h.attachments(), Holder::BlockEntity(pos), n);
}
pub fn inspect(h: &mut dyn ServerHost, pos: Cell) -> String {
    let (layer, zones, name, revision) = load(h, pos);
    format!(
        "layer={layer} revision={revision} name={name:?} zones={:?}",
        zones
            .into_iter()
            .map(|z| (z.color, z.chunks))
            .collect::<Vec<_>>()
    )
}
fn make(h: &mut dyn ServerHost, pos: Cell, source: &ItemStack) -> Option<ItemStack> {
    let (layer, zones, name, _) = load(h, pos);
    let chunks = zones
        .into_iter()
        .find(|z| z.color == layer)
        .map(|z| z.chunks)
        .unwrap_or_default();
    let mut tag = Compound::new();
    tag.insert("name".into(), Tag::String(name.as_str().into()));
    tag.insert("kind".into(), Tag::Byte(3));
    tag.insert(
        "chunkMapping".into(),
        Tag::Compound(Compound::from([
            ("dimension".into(), Tag::String(h.dimension().into())),
            ("cells".into(), Tag::IntArray(chunks)),
        ])),
    );
    let mut one = source.clone();
    one.set_count(1).ok()?;
    data::stack_with_data(&*h, &one, tag, Some(1))
}
fn read_map(s: &ItemStack, dim: &str) -> Option<Vec<i32>> {
    if !accepts(s) || map_location::kind(s) != map_location::Kind::Zone {
        return None;
    }
    let tag = data::custom_data(s);
    let Tag::Compound(n) = tag.get(&"chunkMapping".into())? else {
        return None;
    };
    if !matches!(n.get(&"dimension".into()),Some(Tag::String(d)) if *d==dim.into()) {
        return None;
    }
    let Tag::IntArray(v) = n.get(&"cells".into())? else {
        return None;
    };
    (v.len() <= 40960
        && v.len() % 10 == 0
        && v.chunks_exact(10)
            .all(|c| c[..2].iter().all(|i| i.unsigned_abs() <= 1875000)))
    .then(|| v.clone())
}
pub fn click(side: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> bool {
    let c = event.click;
    let h: &dyn Host = match &side {
        HostSide::Client(h) => &**h,
        HostSide::Server(h) => &**h,
    };
    let Some(l) = h.level(&c.dimension.key().id()) else {
        return false;
    };
    if c.stack.is_some()
        && h.player(c.player)
            .and_then(|p| p.is_secondary_use_active(h))
            == Some(true)
    {
        return false;
    }
    let block = l.block(h, c.pos);
    if block == h.block_key(crate::core::list::display::BLOCK)
        || block == h.block_key(MENU)
        || block == h.block_key(super::super::requester::ID)
    {
        if let HostSide::Server(h) = side {
            if block != h.block_key(MENU) {
                let display = block == h.block_key(crate::core::list::display::BLOCK);
                super::super::requester::opening(h, l, c.pos, display);
            }
            let _ = menu::open(h, c, l);
        }
    } else if block == Some(crate::transport::block_key())
        && let Some(s) = c
            .stack
            .filter(|s| accepts(s) && map_location::kind(s) == map_location::Kind::Zone)
    {
        if let HostSide::Server(h) = side {
            let dim = h.dimension();
            let Some(words) = read_map(s, dim) else { return false; };
            let zone = map::unpack(&words);
            let Some([a, b]) = map::bounds(&zone) else { return false; };
            let zone = std::sync::Arc::new(zone);
            let Some(player) = h.player(c.player) else { return false; };
            let mut applied = false;
            for robot in super::super::robots_in(h, dim) {
                if robot.docked.is_some_and(|k| k.pos == c.pos)
                    && super::super::robot_state(h, robot.entity)
                        .is_some_and(|state| super::super::entity::can_manage(&state, h, player))
                {
                    let y = c.pos[1] + 1;
                    applied |= super::super::set_work_zone(
                        h,
                        robot.entity,
                        Some([[a[0], y - 8, a[1]], [b[0], y + 8, b[1]]]),
                        Some(zone.clone()),
                    );
                }
            }
            if !applied { return false; }
        }
    } else {
        return false;
    }
    *event.cancellation_result = InteractionResult::Success;
    true
}
struct Facing;
#[mod_api::horizon_part]
impl BlockPart for Facing {
    fn has_analog_output(&self, _: &dyn LevelHost, e: &mut HasAnalogOutputEvent) {
        e.output = true;
    }
    fn analog_output(&self, _: &dyn LevelHost, e: &mut AnalogOutputEvent) {
        e.output =
            super::super::requester::signal(e.dimension.key().id(), [e.pos.x, e.pos.y, e.pos.z]);
    }

    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let side = ((event.context.yaw / 90. + 0.5).floor() as i32).rem_euclid(4) as usize;
        Some(level.state_with_property(
            event.state,
            "facing",
            ["north", "east", "south", "west"][side],
        ))
    }
}
struct Planner;
#[mod_api::horizon_part]
impl BlockPart for Planner {}
#[mod_api::horizon_part]
impl BlockEntityPart for Planner {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true
    }
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        menu::on_load(side, e)
    }
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(matches!(e.slot, 0 | 2) && accepts(e.stack))
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let be = &mut e.entity;
        // 导入只在空槽变为非空时触发。标记随同槽位保存，读档不重复覆盖手工修改。
        let present = be.items.get(2).is_some_and(Option::is_some);
        if present != (crate::util::int(&be.nbt, "imported") != 0) {
            be.nbt
                .insert("imported".into(), Tag::Int(i32::from(present)));
            *e.reply = BlockEntityTickReply::Changed;
            if let Some(s) = be.items.get(2).and_then(Option::as_ref)
                && let Some(chunks) = read_map(s, &h.dimension())
            {
                let (layer, mut list, name, rev) = load(h, e.pos);
                list.retain(|z| z.color != layer);
                if !chunks.is_empty() {
                    list.push(ZoneData {
                        color: layer,
                        chunks,
                    });
                }
                store(h, e.pos, layer, &list, &name, rev.wrapping_add(1));
                broadcast(h, e.pos, layer, &list, &name, None);
            }
        }
        let old = crate::util::int(&be.nbt, "progress");
        let mut progress = 0;
        if be.items.len() >= 3
            && be.items[1].is_none()
            && let Some(input) = be.items[0].as_ref().filter(|s| accepts(s))
        {
            if old < 120 {
                progress = old + 1
            } else if let Some(out) = make(h, e.pos, input) {
                let mut rest = input.clone();
                be.items[0] = if rest.count() > 1 {
                    let _ = rest.set_count(rest.count() - 1);
                    Some(rest)
                } else {
                    None
                };
                be.items[1] = Some(out);
                *e.reply = BlockEntityTickReply::Changed;
            }
        }
        if progress != old || be.data.first() != Some(&progress) {
            be.data = vec![progress];
            be.nbt.insert("progress".into(), Tag::Int(progress));
            *e.reply = BlockEntityTickReply::Changed;
        }
        menu::grown_if_pending(h, e)
    }
    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: WIDTH,
            height: HEIGHT,
            slots: if lock().legacy {
                vec![Some([233., 9.]), Some([233., 57.]), Some([8., 125.])]
            } else {
                vec![Some([233., 8.]), Some([233., 56.]), Some([88., 128.])]
            },
            inventory_x: 88.,
            inventory_y: 146.,
            own_background: true,
            own_labels: true,
            ..Default::default()
        })
    }
    fn screen_tooltip(&self, h: &dyn ClientHost, e: &mut ScreenTooltipEvent<'_>) {
        let key = match hit(e.at) {
            Some(Hit::Undo) => "undo",
            Some(Hit::Redo) => "redo",
            Some(Hit::Clear) => "clear",
            Some(Hit::Tool(Tool::Rect)) => "rectangle",
            Some(Hit::Tool(Tool::Oval)) => "oval",
            Some(Hit::Tool(Tool::Pen)) => "pen",
            Some(Hit::Tool(Tool::Eraser)) => "eraser",
            Some(Hit::Colour(i)) => {
                e.lines.push(format!("#{}", i + 1));
                return;
            }
            _ => return,
        };
        if !lock().legacy
            && let Some(t) =
                h.translate(&format!("buildcraftrobotics.help.zone_planner.{key}.title"))
        {
            e.lines.push(t);
        }
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        draw(h, e)
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let _ = ITEM.set(r.item_key(MAP_ITEM));
    let block = r.block_key(MENU);
    r.block_part(block, Facing);
    let req = r.block_key(super::super::requester::ID);
    r.block_part(req, Facing);
    let kind = r.block_entity_type("zone_planner").blocks(&[MENU]).build();
    r.block_entity_part(&kind, Planner)
        .map_err(|e| format!("{e:?}"))?;
    let rules = menu::Rules {
        outputs: &[1],
        filters: &[(0, accepts), (2, accepts)],
        ..Default::default()
    };
    menu::declare(MENU, MENU, rules);
    let mut container = rules.container(3, MENU);
    container.faces = Default::default();
    r.block_container(&block, container);
    let mut handlers = r.payload_handlers();
    let mut reg = handlers.registrar("1");
    let id = |name: &str| PayloadId(format!("buildcraftrobotics:{name}"));
    let _ = COLORS.set(reg.play_to_client_typed(id("zone_colors"), on_colors));
    let _ = ZONE_SET.set(reg.play_to_client_typed(id("zone_set"), on_zones));
    let _ = REQUEST.set(reg.play_to_server_typed(id("zone_request"), on_request));
    let _ = EDIT.set(reg.play_to_server_typed(id("zone_edit"), on_edit));
    Ok(())
}
