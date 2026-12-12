//! BCCE's `IItemTransactor`: an inventory as something to move items into and out of, whatever
//! it is made of (a block entity's slots, a chest's, another mod's), and
//! `ItemTransferOperations`'s moves between two of them. No Horizon type is named here.

use crate::inventory::filter::{And, Rule, StackFilter};
use crate::inventory::handler::{Handler, extract_any, insert_all_at_once, insert_any, insert_list};
use crate::inventory::stack::{Stack, can_merge};

/// `IItemTransactor`.
pub trait Transactor<S: Stack> {
    /// Puts `stack` in, as much as fits (or, with `all_or_none`, all of it or none). What is
    /// left over; none when all of it went in.
    fn insert(&mut self, stack: S, all_or_none: bool, simulate: bool) -> Option<S>;
    /// Puts each stack of `stacks` in; what is left of each.
    fn insert_all(&mut self, stacks: Vec<S>, simulate: bool) -> Vec<S> {
        stacks.into_iter().filter_map(|stack| self.insert(stack, false, simulate)).collect()
    }
    /// Takes up to `max` of one kind of item that `filter` takes, and only when at least `min` of
    /// it is there (`null` is `StackFilter.ALL`).
    fn extract(&mut self, filter: &dyn StackFilter<S>, min: u32, max: u32, simulate: bool) -> Option<S>;
    /// `canFullyAccept`.
    fn can_fully_accept(&mut self, stack: &S) -> bool {
        self.insert(stack.clone(), true, true).is_none()
    }
    /// `canPartiallyAccept`: some of `stack` would go in.
    fn can_partially_accept(&mut self, stack: &S) -> bool {
        self.insert(stack.clone(), false, true).map_or(0, |left| left.count()) < stack.count()
    }
    /// `backingIdentity`: the physical inventory behind wrappers and sided views, so a move
    /// never goes from an inventory into itself.
    fn identity(&self) -> usize {
        0
    }
}

/// `AbstractInvItemTransactor` over a `Handler`: `ItemHandlerSimple`, `ItemHandlerWrapper` and
/// `ItemStorageTransactor` are all this.
pub struct Inv<'a, H: ?Sized> {
    pub handler: &'a mut H,
    /// What the handler physically is, for `identity`.
    pub backing: usize,
}

impl<S: Stack, H: Handler<S> + ?Sized> Transactor<S> for Inv<'_, H> {
    fn insert(&mut self, stack: S, all_or_none: bool, simulate: bool) -> Option<S> {
        if all_or_none { insert_all_at_once(self.handler, stack, simulate) } else { insert_any(self.handler, stack, simulate) }
    }

    fn insert_all(&mut self, stacks: Vec<S>, simulate: bool) -> Vec<S> {
        insert_list(self.handler, stacks, simulate)
    }

    fn extract(&mut self, filter: &dyn StackFilter<S>, min: u32, max: u32, simulate: bool) -> Option<S> {
        extract_any(self.handler, filter, min, max, simulate)
    }

    fn identity(&self) -> usize {
        self.backing
    }
}

/// `NoSpaceTransactor`: takes nothing, gives nothing.
pub struct NoSpace;

impl<S: Stack> Transactor<S> for NoSpace {
    fn insert(&mut self, stack: S, _all_or_none: bool, _simulate: bool) -> Option<S> {
        Some(stack)
    }

    fn insert_all(&mut self, stacks: Vec<S>, _simulate: bool) -> Vec<S> {
        stacks
    }

    fn extract(&mut self, _filter: &dyn StackFilter<S>, _min: u32, _max: u32, _simulate: bool) -> Option<S> {
        None
    }
}

/// `ItemTransactorHelper.move`: as many items as possible, up to `max_items`, that `filter` takes
/// and the destination can take some of. What moved.
pub fn move_items<S: Stack>(
    src: &mut dyn Transactor<S>,
    dst: &mut dyn Transactor<S>,
    filter: Option<&dyn StackFilter<S>>,
    max_items: u32,
) -> u32 {
    if src.identity() == dst.identity() || max_items == 0 {
        return 0;
    }
    let mut moved = 0;
    let mut rounds = 0;
    while moved < max_items && rounds < 4096 {
        rounds += 1;
        let step = move_single(src, dst, filter, max_items - moved, false, false);
        if step == 0 {
            break;
        }
        moved += step;
    }
    moved
}

/// `ItemTransactorHelper.moveSingle`: one attempt, which a caller may only simulate.
pub fn move_single<S: Stack>(
    src: &mut dyn Transactor<S>,
    dst: &mut dyn Transactor<S>,
    filter: Option<&dyn StackFilter<S>>,
    max_items: u32,
    simulate_src: bool,
    simulate_dst: bool,
) -> u32 {
    if src.identity() == dst.identity() || max_items == 0 {
        return 0;
    }
    move_one(src, dst, filter, max_items, simulate_src, simulate_dst)
}

/// `IItemTransactor.canPartiallyAccept` as a filter, for `moveSingle0`.
struct CanPartiallyAccept<'a, S: Stack> {
    dst: std::cell::RefCell<&'a mut dyn Transactor<S>>,
}

impl<S: Stack> StackFilter<S> for CanPartiallyAccept<'_, S> {
    fn matches(&self, stack: Option<&S>) -> bool {
        stack.is_some_and(|stack| self.dst.borrow_mut().can_partially_accept(stack))
    }
}

/// `ItemTransferOperations.moveSingle0`. The destination's own "can I take some of this?" is part
/// of the filter the source is asked with, so nothing is taken that the destination would refuse.
fn move_one<S: Stack>(
    src: &mut dyn Transactor<S>,
    dst: &mut dyn Transactor<S>,
    filter: Option<&dyn StackFilter<S>>,
    max_items: u32,
    simulate_src: bool,
    simulate_dst: bool,
) -> u32 {
    let potential = {
        let accept = CanPartiallyAccept { dst: std::cell::RefCell::new(dst) };
        src.extract(&And { first: &accept, second: filter }, 1, max_items, true)
    };
    let Some(potential) = potential else { return 0 };
    let to_take = potential.count() - dst.insert(potential.clone(), false, true).map_or(0, |left| left.count());
    if to_take == 0 {
        return 0;
    }
    // What is taken must be exactly what was planned: the same item, and as many as were planned.
    let exact = Rule(|stack: Option<&S>| stack.is_some_and(|stack| can_merge(stack, &potential)));
    let available = src.extract(&exact, to_take, to_take, true);
    if available.as_ref().map_or(0, Stack::count) != to_take || !available.as_ref().is_some_and(|stack| can_merge(stack, &potential)) {
        return 0;
    }
    if simulate_src || simulate_dst {
        return to_take;
    }
    let Some(taken) = src.extract(&exact, to_take, to_take, false) else { return 0 };
    if !can_merge(&taken, &potential) {
        rollback(src, taken);
        return 0;
    }
    let left = dst.insert(taken.clone(), false, false);
    let accepted = taken.count() - left.map_or(0, |left| left.count());
    if accepted < taken.count()
        && let Some(remainder) = taken.with_count(taken.count() - accepted)
    {
        rollback(src, remainder);
    }
    accepted
}

/// `ItemTransferOperations.rollbackToSource`: what the source could not take back. (BCCE logs
/// what it could not put back; here it is returned, for a caller to log.)
pub fn rollback<S: Stack>(src: &mut dyn Transactor<S>, stack: S) -> Option<S> {
    src.insert(stack, false, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::filter::{All, SameItem};
    use crate::inventory::handler::{Simple, set_stack};
    use crate::inventory::stack::fixture::TestStack;

    fn max(stack: &TestStack) -> u32 {
        stack.max
    }

    fn handler(stacks: &[Option<TestStack>]) -> Simple<TestStack> {
        let mut handler = Simple::new(stacks.len(), max);
        handler.stacks = stacks.to_vec();
        handler
    }

    #[test]
    fn a_move_takes_what_the_filter_and_the_destination_allow() {
        let mut src = handler(&[Some(TestStack::new(1, 40)), Some(TestStack::new(2, 10)), Some(TestStack::with_data(1, 5, 7))]);
        let mut dst = handler(&[None, None, None]);
        let mut src = Inv { handler: &mut src, backing: 1 };
        let mut dst = Inv { handler: &mut dst, backing: 2 };
        assert_eq!(move_items(&mut src, &mut dst, Some(&All), 100), 55);
        assert_eq!(src.handler.get(0), None);
        assert_eq!(src.handler.get(1), None);
        assert_eq!(src.handler.get(2), None);
        assert_eq!(dst.handler.get(0), Some(TestStack::new(1, 40)));
        assert_eq!(dst.handler.get(1), Some(TestStack::new(2, 10)));
        assert_eq!(dst.handler.get(2), Some(TestStack::with_data(1, 5, 7)), "the component is kept");
        // The filter keeps the rest.
        let mut dst = handler(&[None, None]);
        let mut dst = Inv { handler: &mut dst, backing: 3 };
        let mut src = handler(&[Some(TestStack::new(1, 5)), Some(TestStack::new(2, 7))]);
        let mut src = Inv { handler: &mut src, backing: 1 };
        assert_eq!(move_items(&mut src, &mut dst, Some(&SameItem(TestStack::new(2, 1))), 100), 7);
        assert_eq!(src.handler.get(0), Some(TestStack::new(1, 5)));
        assert_eq!(dst.handler.get(0), Some(TestStack::new(2, 7)));
    }

    #[test]
    fn a_move_stops_at_the_most_asked_for_and_at_a_full_destination() {
        let mut src = handler(&[Some(TestStack::new(1, 40))]);
        let mut dst = handler(&[Some(TestStack::new(1, 60)), None]);
        let (mut s, mut d) = (Inv { handler: &mut src, backing: 1 }, Inv { handler: &mut dst, backing: 2 });
        // Only four fit on top of the first slot; the rest of the space is one empty slot.
        assert_eq!(move_items(&mut s, &mut d, None, 3), 3);
        assert_eq!(s.handler.get(0), Some(TestStack::new(1, 37)));
        assert_eq!(move_items(&mut s, &mut d, None, 100), 37);
        assert_eq!(d.handler.get(0), Some(TestStack::new(1, 64)));
        assert_eq!(d.handler.get(1), Some(TestStack::new(1, 36)));
        // A destination that is full takes nothing, and the source keeps everything.
        assert_eq!(move_items(&mut s, &mut d, None, 100), 0);
        assert_eq!(s.handler.get(0), None);
        // The same inventory on both ends moves nothing.
        let mut one = handler(&[Some(TestStack::new(1, 5))]);
        let mut other = handler(&[None]);
        let (mut a, mut b) = (Inv { handler: &mut one, backing: 7 }, Inv { handler: &mut other, backing: 7 });
        assert_eq!(move_items(&mut a, &mut b, None, 10), 0);
        assert_eq!(a.handler.get(0), Some(TestStack::new(1, 5)));
    }


    #[test]
    fn a_destination_that_takes_less_than_it_said_gets_the_rest_back() {
        // The destination says it takes 30, then takes 10: the other 20 go back to the source.
        struct Liar(Simple<TestStack>, u32);
        impl Transactor<TestStack> for Liar {
            fn insert(&mut self, stack: TestStack, _all_or_none: bool, simulate: bool) -> Option<TestStack> {
                let room = if simulate { self.1 } else { 10.min(self.1) };
                let goes = stack.count().min(room);
                if !simulate {
                    set_stack(&mut self.0, 0, Some(stack.with_count(goes).unwrap_or(stack.clone())));
                }
                stack.with_count(stack.count() - goes)
            }
            fn extract(&mut self, _: &dyn StackFilter<TestStack>, _: u32, _: u32, _: bool) -> Option<TestStack> {
                None
            }
        }
        let mut src = handler(&[Some(TestStack::new(1, 30))]);
        let mut src = Inv { handler: &mut src, backing: 1 };
        let mut dst = Liar(handler(&[None]), 30);
        assert_eq!(move_single(&mut src, &mut dst, None, 30, false, false), 10);
        assert_eq!(dst.0.get(0), Some(TestStack::new(1, 10)));
        assert_eq!(src.handler.get(0), Some(TestStack::new(1, 20)), "the rest is back in the source");
    }

    #[test]
    fn a_source_that_gives_something_else_is_not_moved_from() {
        struct Other(Simple<TestStack>);
        impl Transactor<TestStack> for Other {
            fn insert(&mut self, stack: TestStack, _: bool, _: bool) -> Option<TestStack> {
                Some(stack)
            }
            fn extract(&mut self, _: &dyn StackFilter<TestStack>, min: u32, max: u32, simulate: bool) -> Option<TestStack> {
                if simulate {
                    return Some(TestStack::new(1, max.min(min)));
                }
                // The real take is another item entirely.
                set_stack(&mut self.0, 0, None);
                Some(TestStack::new(2, max.min(min)))
            }
        }
        let mut dst = handler(&[None]);
        let mut dst = Inv { handler: &mut dst, backing: 2 };
        let mut src = Other(handler(&[Some(TestStack::new(1, 30))]));
        assert_eq!(move_single(&mut src, &mut dst, None, 10, false, false), 0);
        assert_eq!(dst.handler.get(0), None);
    }


    #[test]
    fn a_simulated_move_writes_nothing_and_says_what_would_move() {
        let mut src = handler(&[Some(TestStack::new(1, 30))]);
        let mut dst = handler(&[Some(TestStack::new(1, 60))]);
        let (mut s, mut d) = (Inv { handler: &mut src, backing: 1 }, Inv { handler: &mut dst, backing: 2 });
        assert_eq!(move_single(&mut s, &mut d, None, 30, true, false), 4);
        assert_eq!(move_single(&mut s, &mut d, None, 30, false, true), 4);
        assert_eq!(s.handler.get(0), Some(TestStack::new(1, 30)));
        assert_eq!(d.handler.get(0), Some(TestStack::new(1, 60)));
        assert_eq!(move_single(&mut s, &mut d, None, 30, false, false), 4);
        assert_eq!(s.handler.get(0), Some(TestStack::new(1, 26)));
        assert_eq!(d.handler.get(0), Some(TestStack::new(1, 64)));
    }

    #[test]
    fn a_source_that_runs_dry_mid_move_gives_what_it_has() {
        // Asked for 30, the source has 5: it all moves and nothing is made.
        let mut src = handler(&[Some(TestStack::new(1, 5))]);
        let mut dst = handler(&[None]);
        let (mut s, mut d) = (Inv { handler: &mut src, backing: 1 }, Inv { handler: &mut dst, backing: 2 });
        assert_eq!(move_items(&mut s, &mut d, None, 30), 5);
        assert_eq!(s.handler.get(0), None);
        assert_eq!(d.handler.get(0), Some(TestStack::new(1, 5)));
        assert_eq!(move_items(&mut s, &mut d, None, 30), 0);
    }

    #[test]
    fn accepting_is_asked_by_simulating() {
        let mut both = handler(&[Some(TestStack::new(1, 60)), None]);
        let mut t = Inv { handler: &mut both, backing: 1 };
        assert!(t.can_partially_accept(&TestStack::new(1, 10)));
        assert!(t.can_partially_accept(&TestStack::new(2, 10)));
        assert!(t.can_fully_accept(&TestStack::new(2, 64)));
        assert!(!t.can_fully_accept(&TestStack::new(2, 65)));
        assert_eq!(both.get(0), Some(TestStack::new(1, 60)), "asking wrote nothing");
        // One slot with four free: five of the same item do not all fit, but four of them do.
        let mut one = handler(&[Some(TestStack::new(1, 60))]);
        let mut t = Inv { handler: &mut one, backing: 2 };
        assert!(t.can_fully_accept(&TestStack::new(1, 4)));
        assert!(!t.can_fully_accept(&TestStack::new(1, 5)));
        assert!(t.can_partially_accept(&TestStack::new(1, 5)), "four of the five fit");
        assert_eq!(one.get(0), Some(TestStack::new(1, 60)), "asking wrote nothing");
        // A full slot takes none of it.
        let mut full = handler(&[Some(TestStack::new(1, 64))]);
        let mut t = Inv { handler: &mut full, backing: 3 };
        assert!(!t.can_partially_accept(&TestStack::new(1, 5)));
        assert!(!t.can_fully_accept(&TestStack::new(1, 1)));
        let mut none = handler(&[]);
        let mut none = Inv { handler: &mut none, backing: 0 };
        assert!(!none.can_partially_accept(&TestStack::new(1, 1)));
        let mut no_space = NoSpace;
        assert_eq!(no_space.insert(TestStack::new(1, 1), false, false), Some(TestStack::new(1, 1)));
        let nothing: Option<TestStack> = no_space.extract(&All, 1, 1, false);
        assert_eq!(nothing, None);
    }
}
