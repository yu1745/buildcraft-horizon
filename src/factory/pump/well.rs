//! 和 WP22 共用钻石镐挖掘入口，机器本身不传递附魔。
use super::shaft::{Layer, classify, target};
use super::*;
use crate::{
    builders::place,
    transport::{self, sim},
    util::NORMAL,
};
pub(super) const WELL: &str = "buildcraftfactory:mining_well";
pub(super) struct Block;
#[mod_api::horizon_part]
impl BlockPart for Block {
    fn state_for_placement(
        &self,
        l: &dyn LevelHost,
        e: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        Some(l.state_with_property(
            e.state,
            "facing",
            crate::factory::distiller::facing_for_yaw(e.context.yaw),
        ))
    }
}
/// `TileMiningWell.canBreak`: a fluid other than standalone water is broken like a block when its
/// viscosity is at most 1000 (BC's light fuels, another mod's default); thicker ones end the shaft.
fn thin(fluid: &str) -> bool {
    let viscosity = crate::fluid::table::by_id(fluid)
        .map(|f| f.viscosity())
        .unwrap_or(if fluid == "minecraft:lava" { 6000 } else { 1000 });
    viscosity <= 1000
}
fn layer(h: &dyn ServerHost, l: LevelRef, q: Pos) -> Layer {
    let c = cell(h, l, q);
    let c = match c {
        Cell::Flow(f) | Cell::Source(f) if f != super::logic::WATER && thin(f) => Cell::Soft,
        c => c,
    };
    if !matches!(c, Cell::Solid | Cell::Soft) {
        return classify(c, 0., false);
    }
    let hard = l
        .block_state(h, q)
        .and_then(|b| h.block_states().destroy_speed(b))
        .unwrap_or(-1.);
    classify(c, hard, place::can_excavate(h, l, q))
}
fn cracks(h: &mut dyn ServerHost, l: LevelRef, p: Pos, q: Pos, n: i32) {
    let id = (p[0].wrapping_mul(73471) ^ p[2].wrapping_mul(7349) ^ p[1]) | i32::MIN;
    let _ = l.set_break_progress(h, id, q, n);
}
pub(super) fn step(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: Pos,
    j: &mut Job,
    s: &mut State,
    time: i64,
) {
    if let Some(q) = s.target {
        if let Layer::Mine(cost) = layer(h, l, q) {
            if !s.work(cost) {
                if s.progress > 0 {
                    cracks(
                        h,
                        l,
                        p,
                        q,
                        (s.progress.saturating_mul(9) / cost.max(1)) as i32,
                    );
                }
                return;
            }
            cracks(h, l, p, q, -1);
            let Some(drops) = place::excavate(h, l, q) else {
                return;
            };
            for stack in drops {
                output(h, l, p, stack)
            }
            s.finish();
            j.record(time, q);
        } else {
            cracks(h, l, p, q, -1);
        }
    } else if j.started && time < j.retry {
        return;
    }
    j.started = true;
    j.retry = time + 256;
    let bottom = l.height(h).unwrap_or((-64, 384)).0;
    s.target = target(p, bottom, |q| layer(h, l, q));
    let len = s.target.map_or(0, |q| p[1] - q[1]);
    if !resize(h, l, p, s, len) {
        s.target = None;
        j.started = false;
    }
}
pub(super) fn pipe(h: &mut dyn ServerHost, l: LevelRef, at: Pos, stack: &ItemStack) -> bool {
    for (i, d) in NORMAL.into_iter().enumerate() {
        let p = std::array::from_fn(|a| at[a] + d[a]);
        let side = (i ^ 1) as u8;
        if let Some(kind) = transport::kind_at_level(h.dimension(), p)
            && kind < sim::STRUCTURE
            && sim::MATERIALS[kind as usize].to_inventory
            && transport::plug::blocking(h.dimension(), p) & (1 << side) == 0
            && transport::inject(h, l, p, side, stack.clone(), sim::EXTRACT_SPEED).is_ok()
        {
            return true;
        }
    }
    false
}
fn output(h: &mut dyn ServerHost, l: LevelRef, at: Pos, stack: ItemStack) {
    if pipe(h, l, at, &stack) {
        return;
    }
    let mut count = stack.count();
    let resource = ItemResource::of(&stack);
    for (i, d) in NORMAL.into_iter().enumerate() {
        let Some(handler) = l.capability(
            h,
            &ITEMS,
            std::array::from_fn(|a| at[a] + d[a]),
            Some(Direction::ALL[i ^ 1]),
        ) else {
            continue;
        };
        if let Ok(n) =
            h.transaction(|host, tx| Ok::<u32, ()>(handler.insert_any(host, tx, &resource, count)))
        {
            count = count.saturating_sub(n);
            if count == 0 {
                return;
            }
        }
    }
    let [x, y, z] = at.map(f64::from);
    if let Some(rest) = resource.to_stack(count) {
        let _ = l.spawn_item(h, x + 0.5, y + 1., z + 0.5, rest, 10);
    }
}
