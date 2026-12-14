//! The rules of one vertical tank column, with no Horizon type in them: how neighbouring tanks
//! decide whether they join (`TileTank.canTanksConnect` and `findColumnFluid`), the one-pass
//! compaction of `balanceTankFluids`, the fill/drain orders, and the comparator's formula.
//!
//! A column is recomputed on every call from the tanks' own contents. Nothing here keeps a
//! snapshot across calls: a direct tank write, a transaction rollback, a replacement or a chunk
//! unload can change connectivity between two calls. Each call is linear in the column's height,
//! including the half-column descriptors at both sides of every boundary (BCCE's boundary check
//! scans each half column; doing that once per boundary would be quadratic on a tall column).

/// One tank's part of a column: what it holds, how much, and its capacity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot<F> {
    pub fluid: Option<F>,
    pub amount: u64,
    pub capacity: u64,
}

impl<F> Slot<F> {
    pub fn new(fluid: Option<F>, amount: u64, capacity: u64) -> Self {
        Self { fluid, amount: amount.min(capacity), capacity }
    }
}

/// `TileTank.getComparatorLevel`: 0 for empty, then 1..15 as the tank fills, in fifteen equal
/// bands. The multiplication is done in 64 bits: an `int` overflow used to turn a nearly full
/// large tank into a weak signal.
pub fn comparator(amount: u64, capacity: u64) -> u8 {
    if amount == 0 || capacity == 0 {
        return 0;
    }
    let bands = amount.saturating_mul(14) / capacity;
    (1 + bands.min(14)).min(15) as u8
}

/// What a half column holds: nothing, one fluid, or two incompatible fluids with an empty tank
/// between them. The last is BCCE's `null` from `findColumnFluid`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Desc<F> {
    Empty,
    Held(F),
    Mixed,
}

fn merge<F: Clone + PartialEq>(below: &Desc<F>, current: Option<&F>, eq: &mut dyn FnMut(&F, &F) -> bool) -> Desc<F> {
    match current {
        None => below.clone(),
        Some(current) => match below {
            Desc::Empty => Desc::Held(current.clone()),
            Desc::Held(held) if eq(held, current) => Desc::Held(held.clone()),
            Desc::Held(_) => Desc::Mixed,
            Desc::Mixed => Desc::Mixed,
        },
    }
}

fn pair_compatible<F>(first: &Slot<F>, second: &Slot<F>, eq: &mut dyn FnMut(&F, &F) -> bool) -> bool {
    match (&first.fluid, &second.fluid) {
        (None, _) | (_, None) => true,
        (Some(first), Some(second)) => eq(first, second),
    }
}

fn share<F>(first: &Desc<F>, second: &Desc<F>, eq: &mut dyn FnMut(&F, &F) -> bool) -> bool {
    match (first, second) {
        (Desc::Mixed, _) | (_, Desc::Mixed) => false,
        (Desc::Empty, _) | (_, Desc::Empty) => true,
        (Desc::Held(first), Desc::Held(second)) => eq(first, second),
    }
}

fn descs<F: Clone + PartialEq>(slots: &[Slot<F>], eq: &mut dyn FnMut(&F, &F) -> bool) -> (Vec<Desc<F>>, Vec<Desc<F>>) {
    let n = slots.len();
    let mut down = vec![Desc::Empty; n];
    let mut up = vec![Desc::Empty; n];
    for index in 0..n {
        down[index] = if index == 0 || !pair_compatible(&slots[index - 1], &slots[index], eq) {
            merge(&Desc::Empty, slots[index].fluid.as_ref(), eq)
        } else {
            merge(&down[index - 1], slots[index].fluid.as_ref(), eq)
        };
    }
    for index in (0..n).rev() {
        up[index] = if index + 1 == n || !pair_compatible(&slots[index], &slots[index + 1], eq) {
            merge(&Desc::Empty, slots[index].fluid.as_ref(), eq)
        } else {
            merge(&up[index + 1], slots[index].fluid.as_ref(), eq)
        };
    }
    (down, up)
}

/// The tanks connected to `this`, as an inclusive range of `slots` in bottom-to-top order.
/// `eq` is `FluidCompatRegistry.areEquivalent`.
pub fn connected<F: Clone + PartialEq>(
    slots: &[Slot<F>],
    this: usize,
    eq: &mut dyn FnMut(&F, &F) -> bool,
) -> (usize, usize) {
    if slots.is_empty() {
        return (0, 0);
    }
    let this = this.min(slots.len() - 1);
    let (down, up) = descs(slots, eq);
    let mut low = this;
    while low > 0 && share(&down[low - 1], &up[low], eq) {
        low -= 1;
    }
    let mut high = this;
    while high + 1 < slots.len() && share(&down[high], &up[high + 1], eq) {
        high += 1;
    }
    (low, high)
}

/// `TileTank.fill`: the members in order and how much each takes. `None` when any member holds
/// another fluid: BCCE refuses the whole fill before filling the first tank. Liquids go in from
/// the bottom, gases from the top (`Collections.reverse`).
pub fn fill_plan<F: Clone + PartialEq>(
    slots: &[Slot<F>],
    this: usize,
    fluid: &F,
    amount: u64,
    gas: bool,
    eq: &mut dyn FnMut(&F, &F) -> bool,
) -> Option<Vec<(usize, u64)>> {
    if amount == 0 || slots.is_empty() {
        return Some(Vec::new());
    }
    let (low, high) = connected(slots, this, eq);
    for slot in &slots[low..=high] {
        if slot.fluid.as_ref().is_some_and(|held| !eq(held, fluid)) {
            return None;
        }
    }
    let mut order: Vec<usize> = (low..=high).collect();
    if gas {
        order.reverse();
    }
    let mut left = amount;
    let mut plan = Vec::new();
    for index in order {
        let room = slots[index].capacity.saturating_sub(slots[index].amount);
        let take = room.min(left);
        if take > 0 {
            plan.push((index, take));
            left -= take;
            if left == 0 {
                break;
            }
        }
    }
    Some(plan)
}

/// `TileTank.drain`: the members in order and how much each gives. Liquids come out from the top,
/// gases from the bottom. Members holding another fluid are skipped, as BCCE's filter does.
pub fn extract_plan<F: Clone + PartialEq>(
    slots: &[Slot<F>],
    this: usize,
    fluid: &F,
    amount: u64,
    gas: bool,
    eq: &mut dyn FnMut(&F, &F) -> bool,
) -> Vec<(usize, u64)> {
    if amount == 0 || slots.is_empty() {
        return Vec::new();
    }
    let (low, high) = connected(slots, this, eq);
    let mut order: Vec<usize> = (low..=high).collect();
    if !gas {
        order.reverse();
    }
    let mut left = amount;
    let mut plan = Vec::new();
    for index in order {
        if slots[index].amount == 0 || !slots[index].fluid.as_ref().is_some_and(|held| eq(held, fluid)) {
            continue;
        }
        let take = slots[index].amount.min(left);
        if take > 0 {
            plan.push((index, take));
            left -= take;
            if left == 0 {
                break;
            }
        }
    }
    plan
}

/// `TileTank.balanceTankFluids`: one pass that compacts the whole column towards its preferred
/// end. Liquids settle at the bottom, gases at the top (`Collections.reverse`). `None` when the
/// column is internally inconsistent (BCCE returns without moving anything). The moves are
/// `(from, to, amount)` in bottom-to-top indices.
pub fn balance_plan<F: Clone + PartialEq>(
    slots: &[Slot<F>],
    this: usize,
    gas: bool,
    eq: &mut dyn FnMut(&F, &F) -> bool,
) -> Option<Vec<(usize, usize, u64)>> {
    if slots.is_empty() {
        return Some(Vec::new());
    }
    let (low, high) = connected(slots, this, eq);
    let mut members: Vec<usize> = (low..=high).collect();
    let mut fluid: Option<F> = None;
    for index in &members {
        if let Some(held) = &slots[*index].fluid {
            match &fluid {
                None => fluid = Some(held.clone()),
                Some(found) if eq(found, held) => {}
                Some(_) => return None,
            }
        }
    }
    if fluid.is_none() {
        return Some(Vec::new());
    }
    if gas {
        members.reverse();
    }
    let mut amounts: Vec<u64> = members.iter().map(|index| slots[*index].amount).collect();
    let capacities: Vec<u64> = members.iter().map(|index| slots[*index].capacity).collect();
    let mut moves = Vec::new();
    let mut source = 1usize;
    for target in 0..members.len() {
        source = source.max(target + 1);
        while source < members.len() && amounts[target] < capacities[target] {
            let before = amounts[source];
            if before == 0 {
                source += 1;
                continue;
            }
            let room = capacities[target] - amounts[target];
            let moved = before.min(room);
            if moved > 0 {
                amounts[source] -= moved;
                amounts[target] += moved;
                moves.push((members[source], members[target], moved));
            }
            if amounts[source] == 0 || amounts[source] == before {
                source += 1;
            }
        }
    }
    Some(moves)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(fluid: Option<&'static str>, amount: u64) -> Slot<&'static str> {
        Slot::new(fluid, amount, 16_000)
    }

    fn same(a: &&'static str, b: &&'static str) -> bool {
        a == b
    }

    #[test]
    fn the_comparator_has_fifteen_equal_bands() {
        assert_eq!(comparator(0, 16_000), 0);
        assert_eq!(comparator(1, 16_000), 1);
        assert_eq!(comparator(1_142, 16_000), 1);
        assert_eq!(comparator(1_143, 16_000), 2);
        assert_eq!(comparator(8_000, 16_000), 8);
        assert_eq!(comparator(16_000, 16_000), 15);
        assert_eq!(comparator(u64::MAX, 16_000), 15, "the 64-bit product must not wrap");
        assert_eq!(comparator(5, 0), 0);
    }

    #[test]
    fn an_empty_tank_cannot_bridge_two_incompatible_fluids() {
        let slots = [slot(Some("oil"), 16_000), slot(None, 0), slot(Some("fuel"), 8_000)];
        assert_eq!(connected(&slots, 0, &mut same), (0, 0));
        assert_eq!(connected(&slots, 1, &mut same), (1, 1));
        assert_eq!(connected(&slots, 2, &mut same), (2, 2));
    }

    #[test]
    fn an_empty_tank_between_one_fluid_joins_that_column() {
        let slots = [slot(Some("oil"), 16_000), slot(None, 0), slot(Some("oil"), 8_000)];
        assert_eq!(connected(&slots, 0, &mut same), (0, 2));
        assert_eq!(connected(&slots, 1, &mut same), (0, 2));
        assert_eq!(connected(&slots, 2, &mut same), (0, 2));
    }

    #[test]
    fn neighbouring_different_fluids_break_the_column() {
        let slots = [slot(Some("oil"), 16_000), slot(Some("fuel"), 16_000), slot(Some("fuel"), 1_000)];
        assert_eq!(connected(&slots, 0, &mut same), (0, 0));
        assert_eq!(connected(&slots, 1, &mut same), (1, 2));
    }

    #[test]
    fn a_liquid_fills_from_the_bottom_and_a_gas_from_the_top() {
        let slots = [slot(None, 0), slot(None, 0), slot(None, 0), slot(None, 0)];
        let liquid = fill_plan(&slots, 3, &"water", 40_000, false, &mut same).unwrap();
        assert_eq!(liquid, vec![(0, 16_000), (1, 16_000), (2, 8_000)]);
        let gas = fill_plan(&slots, 0, &"fuel_gaseous", 40_000, true, &mut same).unwrap();
        assert_eq!(gas, vec![(3, 16_000), (2, 16_000), (1, 8_000)]);
    }

    #[test]
    fn a_fill_refuses_the_whole_column_when_one_tank_holds_another_fluid() {
        let slots = [slot(Some("oil"), 4_000), slot(None, 0), slot(Some("fuel"), 1)];
        assert!(fill_plan(&slots, 0, &"water", 1_000, false, &mut same).is_none());
    }

    #[test]
    fn a_liquid_drains_from_the_top_and_a_gas_from_the_bottom() {
        let slots = [slot(Some("water"), 16_000), slot(Some("water"), 16_000), slot(Some("water"), 8_000), slot(None, 0)];
        assert_eq!(
            extract_plan(&slots, 0, &"water", 20_000, false, &mut same),
            vec![(2, 8_000), (1, 12_000)]
        );
        let gas = [slot(None, 0), slot(None, 0), slot(Some("gas"), 8_000), slot(Some("gas"), 16_000)];
        assert_eq!(
            extract_plan(&gas, 0, &"gas", 20_000, true, &mut same),
            vec![(2, 8_000), (3, 12_000)]
        );
    }

    #[test]
    fn one_pass_compacts_the_whole_column_and_keeps_every_millibucket() {
        let slots = [slot(None, 0), slot(Some("water"), 16_000), slot(None, 0), slot(Some("water"), 8_000), slot(Some("water"), 16_000)];
        let moves = balance_plan(&slots, 0, false, &mut same).unwrap();
        let mut amounts: Vec<u64> = slots.iter().map(|slot| slot.amount).collect();
        let before: u64 = amounts.iter().sum();
        for (from, to, amount) in &moves {
            amounts[*from] -= *amount;
            amounts[*to] += *amount;
        }
        assert_eq!(amounts, vec![16_000, 16_000, 8_000, 0, 0]);
        assert_eq!(amounts.iter().sum::<u64>(), before);
    }

    #[test]
    fn a_gas_column_compacts_upwards() {
        let slots = [slot(Some("gas"), 4_000), slot(None, 0), slot(Some("gas"), 16_000), slot(None, 0)];
        let moves = balance_plan(&slots, 0, true, &mut same).unwrap();
        let mut amounts: Vec<u64> = slots.iter().map(|slot| slot.amount).collect();
        for (from, to, amount) in &moves {
            amounts[*from] -= *amount;
            amounts[*to] += *amount;
        }
        assert_eq!(amounts, vec![0, 0, 4_000, 16_000]);
    }

    #[test]
    fn an_empty_tank_between_two_fluids_is_its_own_column_and_is_left_alone() {
        let slots = [slot(Some("oil"), 1_000), slot(None, 0), slot(Some("fuel"), 1_000)];
        assert_eq!(balance_plan(&slots, 1, false, &mut same), Some(Vec::new()));
    }
}
