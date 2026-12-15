//! WP21 建造任务的机器人端适配。仅接受无附带库存、无流体的单件普通方块。
use super::*;

pub(crate) struct Plan {
    pub pos: Pos,
    pub cost: i64,
    material: rules::Stack,
    block: SchematicBlock,
}
impl Plan {
    pub fn accepts(&self, h: &dyn Host, stack: &ItemStack) -> bool {
        same_stack(h, stack, &self.material)
    }
    pub fn place(self, h: &mut dyn ServerHost, l: LevelRef) -> bool {
        place::place_transaction(h, l, self.pos, &self.block)
    }
}

// 出发和提交时都查询当前蓝图。锁内只查询，世界写入发生在锁释放之后。
pub(crate) fn plan(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    home: Pos,
    target: Option<Pos>,
    allowed: impl Fn(Pos) -> bool,
) -> Option<Plan> {
    let mut runtimes = RUNTIMES.lock().ok()?;
    let mut builders: Vec<_> = runtimes
        .values_mut()
        .filter_map(|r| {
            if r.dimension != dim
                || r.kind != Kind::Blueprint
                || !r.need_material
                || r.done
                || r.paused
                || !r.orders_ready
                || r.to_place == 0
                || !r.break_tasks.is_empty()
            {
                return None;
            }
            let d = (0..3)
                .map(|i| i64::from(home[i] - r.pos[i]).pow(2))
                .sum::<i64>();
            (d <= 12288 && l.is_loaded(&*h, r.pos)).then_some((d, r))
        })
        .collect();
    builders.sort_by_key(|(d, _)| *d);
    for (_, r) in builders {
        let active = r.active_place_indices();
        let indices = if let Some(p) = target {
            let Some(i) = r.index_of_world(p) else {
                continue;
            };
            if active.contains(&i) || r.check_results.get(i) != Some(&task::CHECK_TO_PLACE) {
                continue;
            }
            vec![i]
        } else {
            let Some(order) = r.orders.as_ref() else {
                continue;
            };
            task::pending_slice(
                &order.place_order,
                r.place_cursor,
                &r.check_results,
                task::CHECK_TO_PLACE,
                &active,
            )
            .0
        };
        for i in indices.into_iter().take(8) {
            let Some(pos) = r.world_of(i) else { continue };
            if !allowed(pos)
                || !l.is_loaded(&*h, pos)
                || !is_ready_to_place(h, l, r, i)
                || block_correct(h, l, r, i)
                || !can_place_index(h, l, r, i)
            {
                continue;
            }
            let palette = r.snapshot.palette_index(r.local_of(i)?)?;
            let cost = crate::builders::robot::placement_cost_100(r.pos, pos);
            let turned = turned_block(h, r, palette)?;
            let [item] = turned.place_items.as_slice() else {
                continue;
            };
            if item.count != 1
                || !turned.fluids.is_empty()
                || turned.block.kind != BlockKind::Default
                || turned.block.tile_nbt.is_some()
                || !turned.block.deferred.is_empty()
            {
                continue;
            }
            return Some(Plan {
                pos,
                cost,
                material: item.clone(),
                block: turned.block.clone(),
            });
        }
    }
    None
}
