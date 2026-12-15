//! 施工标记独立于体积标记。蓝图位置沿放置者视向平移，避免覆盖标记。
use super::*;
use crate::{
    builders::{items as blue, storage, task},
    core::laser,
    inventory::nbt,
};
const ID: &str = "buildcraftbuilders:marker_construction";
static KEY: OnceLock<BlockKey> = OnceLock::new();
static BLUE: OnceLock<ItemKey> = OnceLock::new();
struct Marker;
struct MarkerItem;
#[mod_api::horizon_part]
impl BlockPart for Marker {}
pub(super) fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let _ = BLUE.set(r.item_key(blue::BLUEPRINT));
    let b = r.block_key(ID);
    let _ = KEY.set(b);
    let k = r
        .block_entity_type("marker_construction")
        .blocks(&[ID])
        .build();
    r.block_entity_part(&k, Marker)
        .map_err(|e| format!("{e:?}"))?;
    let i = r.item_key(ID);
    r.item_part(i, MarkerItem);
    Ok(())
}
#[mod_api::horizon_part]
impl ItemPart for MarkerItem {
    fn on_block_placed_by(&self, h: &mut dyn ServerHost, e: &mut OnBlockPlacedByEvent<'_>) {
        let dir = e
            .placer
            .and_then(|p| p.entity().rotation(h))
            .map_or(2, |r| super::super::architect::placement_facing(r[0]) ^ 1);
        let face = match e.face {
            BlockFace::Down => "down",
            BlockFace::North => "north",
            BlockFace::South => "south",
            BlockFace::West => "west",
            BlockFace::East => "east",
            _ => "up",
        };
        let _ = h.set_block_property(e.pos, "facing", face);
        if let Some(l) = h.level(h.dimension())
            && let Some(be) = h.block_entity(l, e.pos)
        {
            let _ = be.merge_data(
                h,
                Compound::from([("Direction".into(), Tag::Int(dir as i32))]),
            );
            h.block_entity_sync(e.pos);
        }
    }
}
fn dir(n: &Compound) -> u8 {
    util::int(n, "Direction").clamp(2, 5) as u8
}
pub fn area(n: &Compound) -> Option<(P, P)> {
    let Tag::IntArray(v) = n.get(&"Box".into())? else {
        return None;
    };
    let &[x, y, z, a, b, c] = v.as_slice() else {
        return None;
    };
    Some(([x, y, z], [a, b, c]))
}
pub fn click(side: HostSide<'_>, e: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = e.click;
    let pos = click.pos;
    let dim = click.dimension.key().id();
    let h: &dyn Host = match &side {
        HostSide::Client(c) => &**c,
        HostSide::Server(s) => &**s,
    };
    let Some(l) = h.level(&dim) else {
        return Flow::Continue;
    };
    if l.block_state(h, pos)
        .is_none_or(|s| Some(&s.block()) != KEY.get())
    {
        return Flow::Continue;
    }
    let Some(player) = h.player(click.player) else {
        return Flow::Continue;
    };
    let crouch = player.is_secondary_use_active(h) == Some(true);
    let eject = crouch
        && click
            .stack
            .is_none_or(|s| crate::core::wrench::is_wrench(h, s));
    let blueprint = click
        .stack
        .and_then(blue::key_of_static)
        .filter(|(kind, k)| *kind == blue::Kind::Blueprint && k.header.is_some());
    if !eject && (crouch || blueprint.is_none()) {
        return Flow::Continue;
    }
    *e.use_item = TriState::False;
    *e.use_block = TriState::False;
    *e.cancellation_result = InteractionResult::Success;
    e.cancelled = true;
    let HostSide::Server(h) = side else {
        return Flow::Cancel;
    };
    let Some(be) = h.block_entity(l, pos) else {
        return Flow::Cancel;
    };
    let Some(mut n) = be.data(h) else {
        return Flow::Cancel;
    };
    if eject {
        if let Some(stack) = nbt::get_stack(h, &n, "Blueprint") {
            n.remove(&"Blueprint".into());
            n.insert("Box".into(), Tag::IntArray(vec![]));
            if be.replace_data(h, n).unwrap_or(false) {
                let [x, y, z] = pos.map(|a| a as f64 + 0.5);
                let _ = l.spawn_item(h, x, y, z, stack, 10);
            }
        }
    } else if !n.contains_key(&"Blueprint".into())
        && let Some((_, key)) = blueprint
        && let Some(header) = &key.header
        && let Some(s) = storage::get(h, &key)
        && let Some(held) = click.stack
        && let Some(slot) = crate::core::hand_slot(h, &player, click.hand)
    {
        let d = dir(&n);
        let step = NORMAL[d as usize];
        let turns = if header.can_rotate { s.turns_for(d) } else { 0 };
        let size = s.turned_size(turns);
        let low = task::shift_off_builder(s.offset_pos(offset(pos, step), turns), size, pos, step);
        let high: P = std::array::from_fn(|i| low[i] + size[i] - 1);
        let mut one = held.clone();
        let _ = one.set_count(1);
        nbt::put_stack(h, &mut n, "Blueprint", &one);
        n.insert("Box".into(), Tag::IntArray([low, high].concat()));
        n.insert("Rotation".into(), Tag::Int(turns as i32));
        let creative = player.is_creative(h) == Some(true);
        n.insert(
            "NeedMaterial".into(),
            Tag::Byte((!creative || !header.allow_creative) as i8),
        );
        n.insert("CanExcavate".into(), Tag::Byte(header.can_excavate as i8));
        if be.replace_data(h, n).unwrap_or(false) && !creative {
            let _ = player.set_inventory_slot(h, slot, held.clone().shrink(1));
        }
    }
    h.block_entity_sync(pos);
    Flow::Cancel
}
#[mod_api::horizon_part]
impl BlockEntityPart for Marker {
    fn pre_remove_side_effects(
        &self,
        _: &mut dyn LevelRandomHost,
        e: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        if let Some(Tag::Compound(stack)) = e.entity.nbt.get(&"Blueprint".into())
            && let Some(Tag::Compound(patch)) = stack.get(&"components".into())
            && let Some(key) = BLUE.get()
        {
            let mut item = ItemStack::of(*key);
            if item.apply_components(patch).is_ok() {
                e.drops.push(item)
            }
        }
    }
    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let n = &e.entity.nbt;
        Some(Compound::from([
            ("Direction".into(), Tag::Int(dir(n) as i32)),
            (
                "Box".into(),
                n.get(&"Box".into())
                    .cloned()
                    .unwrap_or(Tag::IntArray(vec![])),
            ),
        ]))
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        if let Some((lo, hi)) = area(&e.entity.nbt) {
            *e.bounds = std::array::from_fn(|i| {
                if i < 3 {
                    (lo[i] - e.pos[i]).min(0) as f32
                } else {
                    (hi[i - 3] - e.pos[i - 3]).max(0) as f32 + 1.
                }
            });
        }
    }
    fn block_entity_view_distance(
        &self,
        _: &dyn ClientHost,
        e: &mut BlockEntityViewDistanceEvent<'_>,
    ) {
        e.distance = 256.;
    }
    fn block_entity_submit(&self, _: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let n = &e.entity.nbt;
        let step = NORMAL[dir(n) as usize];
        let d = &mut *e.draw;
        let light = d.light();
        laser::draw(
            d,
            laser::Beam::new(
                &laser::STRIPES_WRITE_DIRECTION,
                [0.5; 3],
                step.map(|x| 0.5 + 0.5 * x as f32),
            )
            .scaled(1. / 32.),
        );
        if let Some((lo, hi)) = area(n) {
            render::outline(d, e.pos, lo, hi);
            let points = [
                [0.125, 0.075, 0.5],
                [0.875, 0.075, 0.5],
                [0.875, 0.825, 0.5],
                [0.125, 0.825, 0.5],
            ];
            d.quad(
                "buildcraftbuilders:item/blueprint/used",
                points,
                [0., 0., 16., 16.],
                0xffffff,
            );
        }
        d.set_light(light);
        d.keep();
    }
}
