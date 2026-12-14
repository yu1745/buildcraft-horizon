//! Diamond pipe routing, after BCCE's `PipeBehaviourDiamondItem`: `side_check` and `split`.
#![allow(dead_code)]

/// Filter slots per side (BCCE's `FILTERS_PER_SIDE`).
pub const SLOTS: usize = 9;
/// Nine filter slots for each of the six sides.
pub type Filters<F> = [[Option<F>; SLOTS]; 6];

/// The sides of `candidates` an item may leave through: a side with no filter takes everything, one with filters
/// takes it when any is the same item (`PipeBehaviourDiamondItem.sideCheck`). `same_item` compares a filter.
pub fn side_check<F>(filters: &Filters<F>, candidates: u8, same_item: impl Fn(&F) -> bool) -> u8 {
    let mut allowed = 0;
    for (side, slots) in filters.iter().enumerate() {
        if candidates & (1 << side) != 0 {
            let mut found = false;
            let mut matched = false;
            for filter in slots.iter().flatten() {
                found = true;
                matched |= same_item(filter);
            }
            if !found || matched {
                allowed |= 1 << side;
            }
        }
    }
    allowed
}

/// For each side, the total count of its filters that are the same item: what `split` shares by.
pub fn weights<F>(filters: &Filters<F>, same_item: impl Fn(&F) -> bool, count: impl Fn(&F) -> u32) -> [u32; 6] {
    let mut weights = [0; 6];
    for (side, slots) in filters.iter().enumerate() {
        weights[side] = slots.iter().flatten().filter(|filter| same_item(filter)).map(&count).sum();
    }
    weights
}

fn highest_common_factor(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Divides `count` items among `weights.len()` sides in proportion to `weights`, BCCE's `split`: what divides by
/// the total (the common factor divided out first) goes round evenly, the rest goes where `roll(total)` says.
/// All-zero weights split evenly. Returns each side's share; they sum to `count`.
pub fn split(count: u32, weights: &[u32], mut roll: impl FnMut(u32) -> u32) -> Vec<u32> {
    let mut shares = vec![0u32; weights.len()];
    if weights.is_empty() {
        return shares;
    }
    let total_raw: u32 = weights.iter().sum();
    let (weights, total): (Vec<u32>, u32) = if total_raw == 0 {
        (vec![1; shares.len()], shares.len() as u32)
    } else {
        let factor = weights.iter().copied().reduce(highest_common_factor).unwrap_or(1);
        if factor > 1 {
            (weights.iter().map(|weight| weight / factor).collect(), total_raw / factor)
        } else {
            (weights.to_vec(), total_raw)
        }
    };
    let mut left = count;
    if count >= total {
        let rounds = count / total;
        left = count % total;
        for (share, weight) in shares.iter_mut().zip(&weights) {
            *share = weight * rounds;
        }
    }
    while left > 0 {
        let mut pick = roll(total) % total;
        let side = weights
            .iter()
            .position(|weight| {
                let inside = pick < *weight;
                if !inside {
                    pick -= weight;
                }
                inside
            })
            .unwrap_or(0);
        shares[side] += 1;
        left -= 1;
    }
    shares
}

/// BCCE's `PipeRouteWeights`: the sides a route may use, in order, with a weight each. A
/// `PipeRouteComponent` multiplies the weight of the sides it wants more of and sets one to zero to
/// close it (`applyRouteDecision`); `order` turns what is left into a random order, side by side
/// (`WeightedOrder.order`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RouteWeights {
    sides: Vec<(u8, u64)>,
}

impl RouteWeights {
    /// Every candidate at weight 1, first seen first; a side named twice is kept once.
    pub fn new(candidates: impl IntoIterator<Item = u8>) -> Self {
        let mut sides: Vec<(u8, u64)> = Vec::new();
        for side in candidates {
            if side < 6 && !sides.iter().any(|(known, _)| *known == side) {
                sides.push((side, 1));
            }
        }
        Self { sides }
    }

    /// Multiplies the weight of each side a decision names; a decision of zero closes the side.
    /// Sides not in the list are ignored, and the product saturates (`applyRouteDecision`).
    pub fn apply(&mut self, decision: &[(u8, u32)]) {
        for (side, multiplier) in decision {
            if let Some((_, weight)) = self.sides.iter_mut().find(|(known, _)| known == side) {
                *weight = if *multiplier == 0 {
                    0
                } else {
                    weight.saturating_mul(u64::from(*multiplier))
                };
            }
        }
    }

    /// The sides still open, in their order (`activeDirections`).
    pub fn active(&self) -> Vec<u8> {
        self.sides.iter().filter(|(_, weight)| *weight > 0).map(|(side, _)| *side).collect()
    }

    /// A random order of the open sides, each chosen in proportion to its weight and taken out
    /// (`WeightedOrder.order`): the first is what an item goes by. `random` gives longs.
    pub fn order(&self, mut random: impl FnMut() -> u64) -> Vec<u8> {
        let mut remaining: Vec<(u8, u64)> = self.sides.iter().copied().filter(|(_, weight)| *weight > 0).collect();
        let mut ordered = Vec::with_capacity(remaining.len());
        while !remaining.is_empty() {
            let total = remaining.iter().fold(0u64, |sum, (_, weight)| sum.saturating_add(*weight));
            if total == 0 {
                break;
            }
            let choice = random() % total;
            let mut cursor = 0u64;
            let mut selected = 0;
            for (index, (_, weight)) in remaining.iter().enumerate() {
                let next = cursor.saturating_add(*weight);
                if next == u64::MAX || choice < next {
                    selected = index;
                    break;
                }
                cursor = next;
            }
            ordered.push(remaining.remove(selected).0);
        }
        ordered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Stack = (&'static str, u32);

    fn filters(mapping: &[(usize, &'static str, u32)]) -> Filters<Stack> {
        let mut filters: Filters<Stack> = [[None; SLOTS]; 6];
        for &(side, item, count) in mapping {
            filters[side][0] = Some((item, count));
        }
        filters
    }

    fn same_item(stack: &Stack) -> impl Fn(&Stack) -> bool + '_ {
        move |filter| filter.0 == stack.0
    }

    #[test]
    fn an_unfiltered_side_takes_everything_and_a_filtered_one_only_its_items() {
        // north (2) filters iron, east (5) gold, south (3) and west (4) nothing.
        let filters = filters(&[(2, "iron", 1), (5, "gold", 1)]);
        let every = 0b111100;
        assert_eq!(side_check(&filters, every, same_item(&("iron", 10))), 0b011100);
        assert_eq!(side_check(&filters, every, same_item(&("gold", 10))), 0b111000);
        assert_eq!(side_check(&filters, every, same_item(&("coal", 10))), 0b011000);
        // Only the sides asked about are answered, whatever the others' filters say.
        assert_eq!(side_check(&filters, 0, same_item(&("iron", 10))), 0);
        assert_eq!(side_check(&filters, 0b000100, same_item(&("iron", 10))), 0b000100);
        assert_eq!(side_check(&filters, 0b000100, same_item(&("gold", 10))), 0);
    }

    #[test]
    fn a_side_is_weighed_by_the_count_of_its_matching_filters() {
        let filters = filters(&[(2, "iron", 3), (3, "iron", 1)]);
        assert_eq!(weights(&filters, same_item(&("iron", 1)), |stack| stack.1), [0, 0, 3, 1, 0, 0]);
        assert_eq!(weights(&filters, same_item(&("coal", 1)), |stack| stack.1), [0; 6]);
        let mut three: Filters<Stack> = [[None; SLOTS]; 6];
        for slot in &mut three[4][..3] {
            *slot = Some(("iron", 2));
        }
        assert_eq!(weights(&three, same_item(&("iron", 1)), |stack| stack.1)[4], 6);
    }

    #[test]
    fn shares_follow_the_filter_counts_and_always_add_up() {
        // 3:1 of 10 is 6 and 2, the other 2 go by the roll.
        assert_eq!(split(10, &[3, 1], |_| 0), [8, 2]);
        assert_eq!(split(10, &[3, 1], |_| 3), [6, 4]);
        assert_eq!(split(12, &[3, 1], |_| 0), [9, 3]);
        // A common factor is divided out first: 2:4 is 1:2.
        assert_eq!(split(9, &[2, 4], |_| 0), [3, 6]);
        // Fewer items than the total: every one goes by the roll.
        assert_eq!(split(2, &[3, 1], |_| 0), [2, 0]);
        assert_eq!(split(2, &[3, 1], |_| 3), [0, 2]);
        // No filter matches anywhere: evenly, the rest by the roll.
        assert_eq!(split(7, &[0, 0, 0], |_| 2), [2, 2, 3]);
        assert_eq!(split(5, &[], |_| 0), []);
        for count in 0..200u32 {
            for weights in [&[3u32, 1][..], &[1, 1, 1][..], &[0, 5, 10][..], &[7][..]] {
                let seed = count * 7919 + weights[0];
                let shares = split(count, weights, move |total| (seed.wrapping_mul(count + 1)) % total);
                assert_eq!(shares.iter().sum::<u32>(), count, "{count} over {weights:?}");
            }
        }
        // On average the shares keep the 3:1 ratio.
        let (mut heavy, mut light) = (0u64, 0u64);
        for seed in 0..4000u32 {
            let shares = split(10, &[3, 1], move |total| seed.wrapping_mul(2_654_435_761) % total);
            heavy += u64::from(shares[0]);
            light += u64::from(shares[1]);
        }
        let ratio = heavy as f64 / light as f64;
        assert!((2.9..3.1).contains(&ratio), "{heavy} vs {light}");
    }

    #[test]
    fn route_weights_multiply_close_and_ignore_sides_they_do_not_know() {
        let mut weights = RouteWeights::new([2, 3, 4, 3]);
        assert_eq!(weights.active(), [2, 3, 4]);
        weights.apply(&[(3, 3), (4, 0), (5, 9)]);
        assert_eq!(weights.active(), [2, 3]);
        weights.apply(&[(3, 0)]);
        assert_eq!(weights.active(), [2]);
        weights.apply(&[(2, u32::MAX), (2, u32::MAX)]);
        assert_eq!(weights.active(), [2], "a saturating product stays open");
        assert_eq!(RouteWeights::new([]).active(), Vec::<u8>::new());
    }

    #[test]
    fn a_weighted_order_keeps_every_open_side_once_and_follows_the_weights() {
        let mut weights = RouteWeights::new([0, 1, 2]);
        weights.apply(&[(0, 3), (1, 1), (2, 0)]);
        let mut seen = [0u32; 6];
        for seed in 0..10_000u64 {
            // splitmix64: a different, well-spread long each call.
            let mut state = seed;
            let order = weights.order(|| {
                state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = state;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                z ^ (z >> 31)
            });
            assert_eq!(order.len(), 2);
            assert!(order.contains(&0) && order.contains(&1), "{order:?}");
            assert!(!order.contains(&2), "a closed side never comes up");
            seen[usize::from(order[0])] += 1;
        }
        let ratio = f64::from(seen[0]) / f64::from(seen[1]);
        assert!((2.7..3.3).contains(&ratio), "3:1 first picks: {seen:?}");
        assert_eq!(RouteWeights::new([0, 1]).order(|| 0), [0, 1]);
    }
}
