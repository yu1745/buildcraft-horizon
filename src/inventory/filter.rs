//! What takes a stack, and what takes a fluid: BCCE's `IStackFilter` and `IFluidFilter` and the
//! filters built on them. No Horizon type is named here.
//!
//! BCCE's filters are asked with a stack that is never empty (`IStackFilter.matches`: "stack.isEmpty
//! will always return false"), and the ones that check for an empty stack anyway (`InvertedStackFilter`,
//! `PassThroughStackFilter`) are written here as BCCE has them: a filter is given `Option<&S>`, and
//! `None` is the empty stack. A fluid filter is given `Option<&FluidStack>`, where `None` is BCCE's
//! `null`, which is not the same as a stack of the empty fluid.
//!
//! Not ported: BCCE's item lists (`BuildCraftApi.ITEM_LISTS`), which `ArrayStackOrListFilter` asks
//! first and Horizon has no counterpart of, and the `StackMatchingPredicate`s an item may register
//! (BCCE itself registers none).

use crate::inventory::fluid::{Fluid, FluidCompat, FluidStack};
use crate::inventory::handler::Handler;
use crate::inventory::stack::{Damage, Stack, can_merge, is_matching_item_or_list};

/// `IStackFilter`: whether a stack matches. `None` is the empty stack.
pub trait StackFilter<S> {
    fn matches(&self, stack: Option<&S>) -> bool;

    /// `IStackFilter.getExamples`: stacks a list shows for this filter; none by default.
    fn examples(&self) -> Vec<S> {
        Vec::new()
    }
}

/// `StackFilter.ALL`: everything.
pub struct All;

impl<S> StackFilter<S> for All {
    fn matches(&self, _stack: Option<&S>) -> bool {
        true
    }
}

/// A filter of a closure, for a machine's own rule.
pub struct Rule<F>(pub F);

impl<S, F: Fn(Option<&S>) -> bool> StackFilter<S> for Rule<F> {
    fn matches(&self, stack: Option<&S>) -> bool {
        (self.0)(stack)
    }
}

/// `IStackFilter.and`: both.
pub struct And<'a, S> {
    pub first: &'a dyn StackFilter<S>,
    pub second: Option<&'a dyn StackFilter<S>>,
}

impl<S> StackFilter<S> for And<'_, S> {
    fn matches(&self, stack: Option<&S>) -> bool {
        self.first.matches(stack) && self.second.is_none_or(|second| second.matches(stack))
    }
}

/// One item with its components, however many: the stack `SameItem` was made of. This is what
/// `ArrayStackFilter` of one stack and `ItemTransferOperations`'s exact filter are.
pub struct SameItem<S>(pub S);

impl<S: Stack> StackFilter<S> for SameItem<S> {
    fn matches(&self, stack: Option<&S>) -> bool {
        stack.is_some_and(|stack| can_merge(&self.0, stack))
    }
}

/// `StackFilter.FUEL`: a stack that burns. What burns is the game's to say, so the filter is made
/// of the game's answer (`host::fuel`).
pub struct Fuel<P>(pub P);

impl<S, P: Fn(&S) -> bool> StackFilter<S> for Fuel<P> {
    fn matches(&self, stack: Option<&S>) -> bool {
        stack.is_some_and(|stack| (self.0)(stack))
    }
}


/// `ArrayStackFilter`: any one of the filter stacks, the same item with the same components. No
/// filter stack at all, or none that holds anything, takes everything.
pub struct ArrayStack<S> {
    stacks: Vec<Option<S>>,
}

impl<S: Stack> ArrayStack<S> {
    /// `ArrayStackFilter(ItemStack...)`: the filter stacks, empty ones included.
    pub fn new(stacks: Vec<Option<S>>) -> Self {
        Self { stacks }
    }

    /// `getStacks`.
    pub fn stacks(&self) -> &[Option<S>] {
        &self.stacks
    }

    /// `hasFilter`: whether any filter stack holds something.
    pub fn has_filter(&self) -> bool {
        self.stacks.iter().any(Option::is_some)
    }

    /// `matches(IStackFilter)`: whether any filter stack, empty ones included, is taken by `other`.
    pub fn matches_filter(&self, other: &dyn StackFilter<S>) -> bool {
        self.stacks.iter().any(|stack| other.matches(stack.as_ref()))
    }
}

impl<S: Stack> StackFilter<S> for ArrayStack<S> {
    fn matches(&self, stack: Option<&S>) -> bool {
        if self.stacks.is_empty() || !self.has_filter() {
            return true;
        }
        stack.is_some_and(|stack| self.stacks.iter().flatten().any(|filter| can_merge(filter, stack)))
    }

    fn examples(&self) -> Vec<S> {
        self.stacks.iter().flatten().cloned().collect()
    }
}

/// `ArrayStackOrListFilter`: as `ArrayStackFilter`, but each filter stack is matched as
/// `StackUtil.isMatchingItemOrList` does: the same item and, for an item that can be damaged, the
/// same damage; no other component is compared. BCCE's item lists are not ported.
pub struct ArrayStackOrList<S, D> {
    stacks: Vec<Option<S>>,
    damage: D,
}

impl<S: Stack, D: Damage<S>> ArrayStackOrList<S, D> {
    /// The filter stacks, empty ones included, and what the game answers about damage.
    pub fn new(stacks: Vec<Option<S>>, damage: D) -> Self {
        Self { stacks, damage }
    }

    /// `getStacks`.
    pub fn stacks(&self) -> &[Option<S>] {
        &self.stacks
    }

    /// `hasFilter`: whether any filter stack holds something.
    pub fn has_filter(&self) -> bool {
        self.stacks.iter().any(Option::is_some)
    }

    /// `matches(IStackFilter)`, as `ArrayStackFilter` has it: every filter stack is asked of
    /// `other`, empty ones included.
    pub fn matches_filter(&self, other: &dyn StackFilter<S>) -> bool {
        self.stacks.iter().any(|stack| other.matches(stack.as_ref()))
    }
}

impl<S: Stack, D: Damage<S>> StackFilter<S> for ArrayStackOrList<S, D> {
    fn matches(&self, stack: Option<&S>) -> bool {
        if self.stacks.is_empty() || !self.has_filter() {
            return true;
        }
        let Some(stack) = stack else {
            return false;
        };
        self.stacks.iter().flatten().any(|filter| is_matching_item_or_list(&self.damage, filter, stack))
    }

    fn examples(&self) -> Vec<S> {
        self.stacks.iter().flatten().cloned().collect()
    }
}

/// `AggregateFilter`: every one of the filters takes the stack; none at all takes everything.
pub struct Aggregate<'a, S> {
    pub filters: Vec<&'a dyn StackFilter<S>>,
}

impl<S> StackFilter<S> for Aggregate<'_, S> {
    fn matches(&self, stack: Option<&S>) -> bool {
        self.filters.iter().all(|filter| filter.matches(stack))
    }
}

/// `InvertedStackFilter`: anything that is not empty and that the filter does not take.
pub struct Inverted<'a, S> {
    pub filter: &'a dyn StackFilter<S>,
}

impl<S> StackFilter<S> for Inverted<'_, S> {
    fn matches(&self, stack: Option<&S>) -> bool {
        stack.is_some() && !self.filter.matches(stack)
    }
}

/// `PassThroughStackFilter`: anything that is not empty and holds at least one.
pub struct PassThrough;

impl<S: Stack> StackFilter<S> for PassThrough {
    fn matches(&self, stack: Option<&S>) -> bool {
        stack.is_some_and(|stack| stack.count() > 0)
    }
}


/// `ISingleStackFilter`: whether `to_test` matches `target`, one stack against another.
pub trait SingleStackFilter<S> {
    fn matches(&self, target: Option<&S>, to_test: Option<&S>) -> bool;
}

impl<S, F: Fn(Option<&S>, Option<&S>) -> bool> SingleStackFilter<S> for F {
    fn matches(&self, target: Option<&S>, to_test: Option<&S>) -> bool {
        (self)(target, to_test)
    }
}

/// `DelegatingItemHandlerFilter`: any slot of the handler that the per-stack filter matches the
/// stack against. An empty slot is asked as the empty stack, as BCCE passes it.
pub struct Delegating<'a, H: ?Sized, F> {
    pub per_stack: F,
    pub handler: &'a H,
}

impl<S: Stack, H: Handler<S> + ?Sized, F: SingleStackFilter<S>> StackFilter<S> for Delegating<'_, H, F> {
    fn matches(&self, stack: Option<&S>) -> bool {
        (0..self.handler.slots()).any(|slot| self.per_stack.matches(self.handler.get(slot).as_ref(), stack))
    }
}

/// `IFluidFilter`: whether a fluid stack matches. `None` is BCCE's `null`; a stack of the empty
/// fluid is not `None`.
pub trait FluidFilter<F> {
    fn matches(&self, fluid: Option<&F>) -> bool;
}

/// `InvertedFluidFilter`: whatever the filter does not take, `null` included.
pub struct InvertedFluid<'a, F> {
    pub delegate: &'a dyn FluidFilter<F>,
}

impl<F> FluidFilter<F> for InvertedFluid<'_, F> {
    fn matches(&self, fluid: Option<&F>) -> bool {
        !self.delegate.matches(fluid)
    }
}

/// `PassThroughFluidFilter`: anything that is not `null`. A stack of the empty fluid is not
/// `null`, so it passes, as it does in BCCE.
pub struct PassThroughFluid;

impl<F> FluidFilter<F> for PassThroughFluid {
    fn matches(&self, fluid: Option<&F>) -> bool {
        fluid.is_some()
    }
}

/// `ArrayFluidFilter`: any one of the filter fluids that is equivalent to the fluid. Unlike
/// `ArrayStackFilter`, no filter at all takes nothing.
pub struct ArrayFluid<'a, K, C> {
    pub fluids: Vec<Option<FluidStack<K, C>>>,
    pub compat: &'a FluidCompat<K>,
}

impl<'a, K: Fluid, C: PartialEq> ArrayFluid<'a, K, C> {
    /// `ArrayFluidFilter(FluidStack...)`: the filter fluids, `null` ones included.
    pub fn new(fluids: Vec<Option<FluidStack<K, C>>>, compat: &'a FluidCompat<K>) -> Self {
        Self { fluids, compat }
    }

    /// `ArrayFluidFilter(NonNullList<ItemStack>)`: the fluid each container holds, where it holds
    /// a fluid that is not empty and of which there is some; `null` for every other stack.
    pub fn from_containers<S>(
        stacks: &[Option<S>],
        compat: &'a FluidCompat<K>,
        fluid_of: impl Fn(&S) -> Option<FluidStack<K, C>>,
    ) -> Self {
        let fluids = stacks
            .iter()
            .map(|stack| {
                let fluid = stack.as_ref().and_then(&fluid_of)?;
                (!fluid.fluid.is_empty() && fluid.amount > 0).then_some(fluid)
            })
            .collect();
        Self { fluids, compat }
    }

    /// `hasFilter`: whether any filter fluid is there at all.
    pub fn has_filter(&self) -> bool {
        self.fluids.iter().any(Option::is_some)
    }
}

impl<K: Fluid, C: PartialEq> FluidFilter<FluidStack<K, C>> for ArrayFluid<'_, K, C> {
    fn matches(&self, fluid: Option<&FluidStack<K, C>>) -> bool {
        self.fluids.iter().flatten().any(|filter| self.compat.equivalent(Some(filter), fluid))
    }
}

/// `SimpleFluidFilter`: the one fluid that is equivalent to the fluid checked; where the filter
/// was made of `null`, `null` alone.
pub struct SimpleFluid<'a, K, C> {
    pub checked: Option<FluidStack<K, C>>,
    pub compat: &'a FluidCompat<K>,
}

impl<'a, K: Fluid, C: PartialEq> SimpleFluid<'a, K, C> {
    /// `SimpleFluidFilter(FluidStack)`: the fluid checked, `null` for none.
    pub fn new(checked: Option<FluidStack<K, C>>, compat: &'a FluidCompat<K>) -> Self {
        Self { checked, compat }
    }
}

impl<K: Fluid, C: PartialEq> FluidFilter<FluidStack<K, C>> for SimpleFluid<'_, K, C> {
    fn matches(&self, fluid: Option<&FluidStack<K, C>>) -> bool {
        match &self.checked {
            Some(checked) => self.compat.equivalent(Some(checked), fluid),
            None => fluid.is_none(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::fluid::{Fluid, FluidStack};
    use crate::inventory::handler::Simple;
    use crate::inventory::stack::can_merge;
    use crate::inventory::stack::fixture::TestStack;

    fn plain(item: u16) -> TestStack {
        TestStack::new(item, 1)
    }

    fn named(item: u16) -> TestStack {
        TestStack::with_data(item, 1, 7)
    }

    fn worn(item: u16, damage: u32) -> TestStack {
        TestStack::worn(item, 1, damage)
    }

    /// What the game answers about damage: the fixture's own field.
    fn damage(stack: &TestStack) -> Option<u32> {
        stack.damage
    }

    #[test]
    fn all_takes_everything_the_empty_stack_included() {
        assert!(All.matches(Some(&plain(1))));
        assert!(All.matches(None::<&TestStack>));
    }

    #[test]
    fn a_rule_is_whatever_it_says() {
        let odd = Rule(|stack: Option<&TestStack>| stack.is_some_and(|stack| stack.item % 2 == 1));
        assert!(odd.matches(Some(&plain(3))));
        assert!(!odd.matches(Some(&plain(4))));
        assert!(!odd.matches(None));
    }

    #[test]
    fn and_wants_both_and_the_first_alone_without_a_second() {
        let one = SameItem(plain(1));
        let two = SameItem(plain(2));
        let both = And { first: &one, second: Some(&two) };
        assert!(!both.matches(Some(&plain(1))));
        let first = And { first: &one, second: None };
        assert!(first.matches(Some(&plain(1))));
        assert!(!first.matches(Some(&plain(2))));
        assert!(!first.matches(None));
    }

    #[test]
    fn one_item_takes_that_item_with_its_components() {
        let filter = SameItem(named(1));
        assert!(filter.matches(Some(&named(1))));
        assert!(filter.matches(Some(&TestStack::with_data(1, 64, 7))), "the count is not compared");
        assert!(!filter.matches(Some(&plain(1))));
        assert!(!filter.matches(Some(&plain(2))));
        assert!(!filter.matches(None));
        assert!(filter.examples().is_empty(), "BCCE's default shows no example");
    }

    #[test]
    fn fuel_is_what_the_game_says_burns() {
        let coal = Fuel(|stack: &TestStack| stack.item == 1);
        assert!(coal.matches(Some(&plain(1))));
        assert!(!coal.matches(Some(&plain(2))));
        assert!(!coal.matches(None), "an empty stack does not burn");
    }


    #[test]
    fn an_array_takes_any_of_its_stacks_and_everything_without_a_filter() {
        // No stack at all, or none that holds anything: everything, the empty stack included.
        let none: ArrayStack<TestStack> = ArrayStack::new(Vec::new());
        assert!(none.matches(Some(&plain(1))));
        assert!(none.matches(None));
        let empty = ArrayStack::new(vec![None, None]);
        assert!(!empty.has_filter());
        assert!(empty.matches(Some(&plain(1))));
        assert!(empty.matches(None));
        // Stacks that hold something: any one of them, the same item with the same components.
        let one = ArrayStack::new(vec![None, Some(named(1)), Some(plain(2))]);
        assert!(one.has_filter());
        assert_eq!(one.stacks().len(), 3);
        assert!(one.matches(Some(&named(1))));
        assert!(one.matches(Some(&plain(2))));
        assert!(!one.matches(Some(&plain(1))), "a component tells two stacks apart");
        assert!(!one.matches(Some(&plain(3))));
        assert!(!one.matches(None));
        assert_eq!(one.examples(), vec![named(1), plain(2)]);
    }

    #[test]
    fn an_array_asks_another_filter_about_every_one_of_its_stacks() {
        let filter = ArrayStack::new(vec![None, Some(plain(1))]);
        assert!(filter.matches_filter(&All), "the empty stack is passed on too, and ALL takes it");
        assert!(filter.matches_filter(&SameItem(plain(1))));
        assert!(!filter.matches_filter(&SameItem(plain(2))));
        let inverted = Inverted { filter: &All };
        assert!(!filter.matches_filter(&inverted));
        assert!(filter.matches_filter(&PassThrough));
    }

    #[test]
    fn the_list_variant_compares_the_item_and_the_damage_and_no_other_component() {
        let filter = ArrayStackOrList::new(vec![Some(worn(1, 3)), Some(plain(2))], damage);
        assert!(filter.matches(Some(&TestStack::worn_with_data(1, 1, 3, 7))), "a component is not looked at");
        assert!(filter.matches(Some(&worn(1, 3))));
        assert!(!filter.matches(Some(&worn(1, 4))), "another damage");
        assert!(filter.matches(Some(&plain(2))));
        assert!(!filter.matches(Some(&plain(1))), "an item that cannot be damaged has no damage to compare");
        assert!(!filter.matches(None));
        assert_eq!(filter.examples(), vec![worn(1, 3), plain(2)]);
        // Without a filter it takes everything, as the plain array does.
        let none = ArrayStackOrList::new(Vec::new(), damage);
        assert!(none.matches(None));
        assert!(none.matches(Some(&plain(9))));
    }

    #[test]
    fn an_aggregate_wants_every_filter() {
        let one = SameItem(named(1));
        let both: Aggregate<TestStack> = Aggregate { filters: vec![&one, &PassThrough] };
        assert!(both.matches(Some(&named(1))));
        assert!(!both.matches(Some(&plain(1))));
        assert!(!both.matches(None), "the empty stack is asked of every filter");
        let none: Aggregate<TestStack> = Aggregate { filters: Vec::new() };
        assert!(none.matches(Some(&plain(1))));
        assert!(none.matches(None));
    }

    #[test]
    fn inverted_takes_what_is_not_empty_and_not_taken() {
        let one = SameItem(plain(1));
        let filter = Inverted { filter: &one };
        assert!(!filter.matches(Some(&plain(1))));
        assert!(filter.matches(Some(&plain(2))));
        assert!(!filter.matches(None), "never the empty stack");
        let all = Inverted { filter: &All };
        assert!(!all.matches(Some(&plain(1))));
        assert!(!all.matches(None));
    }

    #[test]
    fn pass_through_takes_any_stack_that_holds_something() {
        assert!(PassThrough.matches(Some(&plain(1))));
        assert!(PassThrough.matches(Some(&TestStack::new(1, 64))));
        assert!(!PassThrough.matches(None::<&TestStack>));
    }

    #[test]
    fn delegating_takes_what_any_slot_of_the_handler_matches() {
        let mut handler: Simple<TestStack> = Simple::new(3, |stack| stack.max);
        handler.stacks = vec![None, Some(plain(1)), Some(named(2))];
        // ISingleStackFilter: the slot's stack against the one tested.
        let same = |target: Option<&TestStack>, to_test: Option<&TestStack>| match (target, to_test) {
            (Some(target), Some(to_test)) => can_merge(target, to_test),
            _ => false,
        };
        let filter = Delegating { per_stack: same, handler: &handler };
        assert!(filter.matches(Some(&plain(1))));
        assert!(filter.matches(Some(&named(2))));
        assert!(!filter.matches(Some(&plain(2))));
        assert!(!filter.matches(Some(&plain(3))));
        assert!(!filter.matches(None));
        // A filter that takes anything: the empty slot is asked too.
        let any = |_: Option<&TestStack>, _: Option<&TestStack>| true;
        let all_slots = Delegating { per_stack: any, handler: &handler };
        assert!(all_slots.matches(Some(&plain(9))));
        assert!(all_slots.matches(None));
    }


    /// A fluid by its id and the type it belongs to; id 0 is the empty one.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct TestFluid {
        id: u16,
        kind: u16,
    }

    impl Fluid for TestFluid {
        fn is_empty(&self) -> bool {
            self.id == 0
        }

        fn same_type(&self, other: &Self) -> bool {
            self.kind == other.kind
        }
    }

    fn stack(id: u16, components: u32, amount: u64) -> FluidStack<TestFluid, u32> {
        FluidStack { fluid: TestFluid { id, kind: id }, components, amount }
    }

    #[test]
    fn an_array_of_fluids_takes_an_equivalent_one_and_nothing_without_one() {
        let compat = FluidCompat::new();
        let filter = ArrayFluid::new(vec![Some(stack(1, 0, 1000)), None], &compat);
        assert!(filter.has_filter());
        assert!(filter.matches(Some(&stack(1, 0, 5))), "the amount is not compared");
        assert!(!filter.matches(Some(&stack(1, 7, 1000))), "another component");
        assert!(!filter.matches(Some(&stack(2, 0, 1000))));
        assert!(!filter.matches(None), "unlike an array of stacks, an array of fluids never takes null");
        let none: ArrayFluid<TestFluid, u32> = ArrayFluid::new(Vec::new(), &compat);
        assert!(!none.has_filter());
        assert!(!none.matches(Some(&stack(1, 0, 1))));
        let nulls = ArrayFluid::new(vec![None, None], &compat);
        assert!(!nulls.matches(Some(&stack(1, 0, 1))));
    }

    #[test]
    fn an_array_made_of_containers_keeps_the_fluids_that_are_there() {
        let compat = FluidCompat::new();
        // A bucket of water, a bucket of the empty fluid, and a bucket of a fluid of which there is none.
        let buckets = vec![Some(1u16), Some(2), Some(3), None];
        let fluid_of = |item: &u16| match item {
            1 => Some(stack(1, 0, 1000)),
            2 => Some(stack(0, 0, 0)),
            _ => Some(stack(3, 0, 0)),
        };
        let filter = ArrayFluid::from_containers(&buckets, &compat, fluid_of);
        assert_eq!(filter.fluids.len(), 4);
        assert!(filter.fluids[0].is_some());
        assert!(filter.fluids[1].is_none(), "the empty fluid is no filter");
        assert!(filter.fluids[2].is_none(), "nor is a fluid of which there is none");
        assert!(filter.fluids[3].is_none());
        assert!(filter.matches(Some(&stack(1, 0, 1))));
        assert!(!filter.matches(Some(&stack(3, 0, 1))));
    }

    #[test]
    fn a_simple_fluid_filter_takes_the_equivalent_fluid_or_null_alone() {
        let compat = FluidCompat::new();
        let water = SimpleFluid::new(Some(stack(1, 0, 1000)), &compat);
        assert!(water.matches(Some(&stack(1, 0, 1))));
        assert!(!water.matches(Some(&stack(2, 0, 1))));
        assert!(!water.matches(None));
        let nothing = SimpleFluid::new(None, &compat);
        assert!(nothing.matches(None));
        assert!(!nothing.matches(Some(&stack(1, 0, 1))));
        assert!(!nothing.matches(Some(&stack(0, 0, 0))), "an empty fluid stack is not null");
    }

    #[test]
    fn inverted_and_pass_through_fluids() {
        let compat = FluidCompat::new();
        let water = SimpleFluid::new(Some(stack(1, 0, 1000)), &compat);
        let not_water = InvertedFluid { delegate: &water };
        assert!(!not_water.matches(Some(&stack(1, 0, 1))));
        assert!(not_water.matches(Some(&stack(2, 0, 1))));
        assert!(not_water.matches(None), "null is not water");
        // Pass-through: anything that is not null, a stack of the empty fluid included.
        assert!(PassThroughFluid.matches(Some(&stack(1, 0, 1))));
        assert!(PassThroughFluid.matches(Some(&stack(0, 0, 0))));
        assert!(!PassThroughFluid.matches(None::<&FluidStack<TestFluid, u32>>));
    }
}

