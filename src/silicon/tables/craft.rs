use super::*;
use crate::inventory::{
    craft::Grid,
    craft_host,
    filter::SameItem,
    host::{End, Route, move_between},
};

/// 在副本中尝试放下全部产物。满槽时整步撤销。
fn insert(host: &dyn ServerHost, slots: &mut [Option<ItemStack>], stack: ItemStack) -> bool {
    let limit = host::stack_max_of(host, &stack);
    let mut left = stack.count();
    for slot in slots.iter_mut().flatten() {
        if slot.is_stackable_with(&stack) {
            let take = left.min(limit.saturating_sub(slot.count()));
            if take > 0 && slot.set_count(slot.count() + take).is_ok() {
                left -= take;
            }
            if left == 0 {
                return true;
            }
        }
    }
    for slot in slots.iter_mut().filter(|s| s.is_none()) {
        let take = limit.min(left);
        if take == 0 {
            return false;
        }
        *slot = ItemResource::of(&stack).to_stack(take);
        if slot.is_none() {
            return false;
        }
        left -= take;
        if left == 0 {
            return true;
        }
    }
    false
}

pub(super) fn plan(
    host: &mut dyn ServerHost,
    level: LevelRef,
    m: &mut Machine,
    items: &[Option<ItemStack>],
) -> Option<(i64, Vec<Option<ItemStack>>)> {
    m.preview = None;
    m.missing = None;
    m.recipe.clear();
    let mut next = items.to_vec();
    let c = recipes::catalog(host);
    match m.kind {
        1 => {
            let (id, energy, output, count) = recipes::integration(host, items, &c)?;
            m.recipe = id;
            m.preview = Some(output.clone());
            if !insert(host, &mut next[9..], output) {
                return None;
            }
            next[0] = items[0].clone()?.shrink(count);
            next[1..9].fill(None);
            Some((energy, next))
        }
        2 => {
            let grid = Grid::trim(3, 3, &m.pattern);
            let answer = craft_host::for_grid(
                host,
                level,
                grid.width as u32,
                grid.height as u32,
                grid.cells,
            )
            .ok()??;
            if c.blacklist
                .is_denied("advanced_crafting_table", &answer.recipe)
            {
                return None;
            }
            m.recipe = answer.recipe;
            m.preview = Some(answer.result.clone());
            if !insert(host, &mut next[15..], answer.result) {
                return None;
            }
            let used = match logic::allocate(
                &m.pattern,
                &items[..15],
                ItemStack::is_stackable_with,
                ItemStack::count,
            ) {
                Ok(used) => used,
                Err(i) => {
                    m.missing = m.pattern[i].clone();
                    return None;
                }
            };
            for (slot, n) in next.iter_mut().zip(used) {
                if n > 0 {
                    *slot = slot.take()?.shrink(n)
                }
            }
            for remainder in answer.remainders.into_iter().flatten() {
                if !insert(host, &mut next[..15], remainder) {
                    return None;
                }
            }
            Some((logic::CRAFT, next))
        }
        3 => {
            let input = items[0].as_ref()?;
            if !is_board(input) {
                return None;
            }
            let index = logic::selection(m.page, m.selected, c.programs.len())?;
            let (cost, key) = &c.programs[index];
            let output = recipes::board_stack(host, crate::robotics::item::board_named(key))?;
            if !insert(host, &mut next[1..], output) {
                return None;
            }
            next[0] = input.clone().shrink(1);
            m.recipe = key.clone();
            Some((*cost, next))
        }
        _ => None,
    }
}

/// 每次只问一个面，扫描游标轮转。按蓝图缺少的样品精确匹配组件。
pub(super) fn pull(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, m: &mut Machine) -> bool {
    let Some(want) = &m.missing else { return false };
    let side = m.side;
    m.side = (side + 1) % 6;
    let other = std::array::from_fn(|i| pos[i] + util::NORMAL[side][i]);
    let filter = SameItem(want.clone());
    host.transaction(|host, tx| {
        move_between(
            host,
            tx,
            End::any(level, other, Some((side ^ 1) as u8)),
            End::own(level, pos, &CRAFT, Part::Side(side as u8)),
            Some(&filter),
            1,
            Route::Items,
        )
    })
    .is_ok_and(|m| m.items == 1)
}
