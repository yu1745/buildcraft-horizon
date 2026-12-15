//! The arithmetic of `FluidDropRuntime.addFluidDrops`: every millibucket of a fluid a block
//! held comes out again as drops. BCCE asks the registered fluid-drop providers for the stacks
//! (`BuildCraftServices.FLUID_DROPS`), and BuildCraft itself registers one: the fragile fluid
//! shard (`core/item/ItemFragileFluidContainer`, work package 01's item). This is its split; the
//! game side is `fluid::items::drops`.
//!
//! With no provider, or with `enableFragileFluidShards` off, BCCE drops nothing and the fluid is
//! gone: nothing else stands in for a shard.

/// `ItemFragileFluidContainer.MAX_FLUID_HELD`: what one shard holds.
pub const SHARD: u64 = 500;
/// `ItemFragileFluidContainer.MAX_DROP_SHARDS`: the most stacks one fluid drops as.
pub const MAX_SHARDS: usize = 64;

/// `addFluidDrops(toDrop, fluid)`: how much each shard holds. A full shard for each 500 mB while
/// fewer than 63 were made; whatever is left over, in one last shard, however much it is ("rather
/// than spawning potentially millions of entities (or silently discarding fluid)"). An empty
/// fluid gives none.
pub fn shard_amounts(amount: u64) -> Vec<u64> {
    #[cfg(not(test))]
    if !crate::config::get().shards { return Vec::new() }
    let mut out = Vec::new();
    let mut left = amount;
    while left >= SHARD && out.len() < MAX_SHARDS - 1 {
        out.push(SHARD);
        left -= SHARD;
    }
    if left > 0 {
        out.push(left);
    }
    out
}

/// Every millibucket of `amount` is in `shards`.
pub fn total(shards: &[u64]) -> u64 {
    shards.iter().fold(0u64, |sum, amount| sum.saturating_add(*amount))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shards_of_five_hundred_and_one_for_the_rest() {
        assert!(shard_amounts(0).is_empty());
        assert_eq!(shard_amounts(1), vec![1]);
        assert_eq!(shard_amounts(500), vec![500]);
        assert_eq!(shard_amounts(501), vec![500, 1]);
        assert_eq!(shard_amounts(1600), vec![500, 500, 500, 100]);
    }

    #[test]
    fn the_most_is_sixty_four_stacks_and_the_last_takes_all_that_is_left() {
        let shards = shard_amounts(100_000);
        assert_eq!(shards.len(), MAX_SHARDS);
        assert_eq!(&shards[..MAX_SHARDS - 1], &vec![SHARD; MAX_SHARDS - 1][..]);
        assert_eq!(shards[MAX_SHARDS - 1], 100_000 - SHARD * (MAX_SHARDS as u64 - 1));
        assert_eq!(total(&shards), 100_000);
        // A tank's worth: 31 full shards and one of 100.
        assert_eq!(shard_amounts(16_000).len(), 32);
        assert_eq!(total(&shard_amounts(16_000)), 16_000);
    }
}
