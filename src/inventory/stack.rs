//! An item stack as the inventories see it (`Stack`), what tells two stacks apart (`Key`, BCCE's
//! `ItemStackKey`), and what BCCE's `StackUtil` and `SaturatingAmounts` do with stacks. Nothing
//! here names a Horizon type: the host side implements `Stack` for `ItemStack` (`host.rs`) and the
//! host tests run this module on its own.
//!
//! A stack is never empty here: a slot with nothing in it is `None`, as Horizon's own slots are.
//! BCCE's `StackUtil.EMPTY` and `ItemStackKey.EMPTY` are that `None`.

use std::hash::{Hash, Hasher};

/// What a pipe or an inventory holds: a stack with its count, and what makes two of them the same
/// item. `same_item` is BCCE's `StackUtil.canMerge` (`ItemStack.isSameItemSameComponents`): the
/// same item with the same components, the count apart, so damage, a custom name and any data a
/// mod put on a stack all tell two stacks apart.
pub trait Stack: Clone {
    /// How many are in the stack (always one or more).
    fn count(&self) -> u32;
    /// The same stack with `count` of it; none for a count of zero.
    fn with_count(&self, count: u32) -> Option<Self>;
    /// Whether both are one and the same item with the same components, count apart.
    fn same_item(&self, other: &Self) -> bool;
    /// A hash of the item and its components, the count apart: two stacks that are `same_item`
    /// hash alike, whatever their counts. `Key` mixes the count in itself.
    fn identity_hash(&self) -> u64;
}

/// `StackUtil.hash`: the item, its count and its components. (BCCE's `Objects.hash(item, count,
/// componentsPatch)`; zero for an empty stack, which is `None` here.)
pub fn stack_hash<S: Stack>(stack: &S) -> u64 {
    mix(stack.identity_hash(), stack.count())
}

fn mix(identity: u64, count: u32) -> u64 {
    identity ^ u64::from(count).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// `StackUtil.canMerge`: the same item with the same components, however many of each.
pub fn can_merge<S: Stack>(a: &S, b: &S) -> bool {
    a.same_item(b)
}

/// `StackUtil.contains(required, container)`: `container` is `required`'s item and holds at
/// least as many.
pub fn contains<S: Stack>(required: &S, container: &S) -> bool {
    can_merge(required, container) && container.count() >= required.count()
}

/// `StackUtil.contains(required, Collection)`: one stack of `containers` is `required`'s item
/// and holds at least as many.
pub fn contains_in<S: Stack>(required: &S, containers: &[Option<S>]) -> bool {
    containers.iter().flatten().any(|container| contains(required, container))
}

/// `StackUtil.containsAll`: every non-empty stack of `required` is contained in one stack of
/// `containers` (BCCE assumes the required stacks are of different items).
pub fn contains_all<S: Stack>(required: &[Option<S>], containers: &[Option<S>]) -> bool {
    required.iter().flatten().all(|needed| contains_in(needed, containers))
}

/// `StackUtil.mergeStacks(mergeSource, mergeTarget, doMerge)`: how many of `source` go into
/// `target`, which is `max`-limited (`ItemStack.getMaxStackSize`, the slot's limit included).
/// Nothing when they are not the same item or `target` is full; `target` grows only with
/// `do_merge`.
pub fn merge_stacks<S: Stack>(source: &S, target: &mut S, max: u32, do_merge: bool) -> u32 {
    if !can_merge(source, target) {
        return 0;
    }
    let room = max.saturating_sub(target.count());
    let merged = room.min(source.count());
    if merged < 1 {
        return 0;
    }
    if do_merge && let Some(grown) = target.with_count(target.count() + merged) {
        *target = grown;
    }
    merged
}

/// `StackUtil.mergeSameItems`: `items` with the stacks of one item merged into the first of
/// them.
pub fn merge_same_items<S: Stack>(items: Vec<S>) -> Vec<S> {
    let mut stacks: Vec<S> = Vec::new();
    for item in items {
        match stacks.iter_mut().find(|stack| can_merge(&**stack, &item)) {
            Some(stack) => {
                if let Some(grown) = stack.with_count(stack.count() + item.count()) {
                    *stack = grown;
                }
            }
            None => stacks.push(item),
        }
    }
    stacks
}

/// `StackUtil.isMatchingItemOrList`, `matchesStackOrList` and `canStacksOrListsMerge` without
/// BCCE's item lists (`BuildCraftApi.ITEM_LISTS`, which Horizon has no counterpart of): the same
/// item with the same components, and never for an empty stack. The list variants of
/// `ArrayStackFilter` therefore behave as this one does.
pub fn matches_item<S: Stack>(base: &S, test: &S) -> bool {
    can_merge(base, test)
}

/// BCCE's `ItemStackKey`: a stack as a map's key. Two keys are equal when they are the same item
/// with the same components *and* the same count, so a key counts one kind of stack exactly;
/// `single` forgets the count.
#[derive(Clone, Debug)]
pub struct Key<S> {
    stack: S,
    hash: u64,
}

impl<S: Stack> Key<S> {
    /// The key of `stack`, count included.
    pub fn new(stack: S) -> Self {
        Self { hash: stack_hash(&stack), stack }
    }

    /// `ItemStackKey.single`: the key of `stack` as one item, without copying a stack merely to
    /// count it.
    pub fn single(stack: S) -> Self {
        match stack.with_count(1) {
            Some(one) => Self::new(one),
            None => Self { hash: 0, stack },
        }
    }

    /// The stack the key was made of.
    pub fn stack(&self) -> &S {
        &self.stack
    }

    /// The key's stack, given up.
    pub fn into_stack(self) -> S {
        self.stack
    }

    /// `StackUtil.hash` of the key's stack.
    pub fn hash(&self) -> u64 {
        self.hash
    }
}

impl<S: Stack> PartialEq for Key<S> {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.stack.count() == other.stack.count() && self.stack.same_item(&other.stack)
    }
}

impl<S: Stack> Eq for Key<S> {}

impl<S: Stack> Hash for Key<S> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

/// `SaturatingAmounts.saturatingAdd`: a non-negative sum that stops at `i64::MAX`, and never
/// goes below zero.
pub fn saturating_add(left: i64, right: i64) -> i64 {
    if right <= 0 {
        return left.max(0);
    }
    if left >= i64::MAX - right {
        return i64::MAX;
    }
    left.max(0) + right
}

/// A stack for the host tests: an item by its number, its count, one component value (`None` for
/// a plain item) and the most one stack of it holds.
#[cfg(test)]
pub mod fixture {
    use super::Stack;

    #[derive(Clone, Debug, PartialEq)]
    pub struct TestStack {
        pub item: u16,
        pub count: u32,
        pub data: Option<u32>,
        pub max: u32,
    }

    impl TestStack {
        /// `count` of a plain item that stacks to 64.
        pub fn new(item: u16, count: u32) -> Self {
            Self { item, count, data: None, max: 64 }
        }

        /// `count` of an item carrying the component `data`.
        pub fn with_data(item: u16, count: u32, data: u32) -> Self {
            Self { item, count, data: Some(data), max: 64 }
        }

        /// `count` of a plain item that stacks to `max`.
        pub fn sized(item: u16, count: u32, max: u32) -> Self {
            Self { item, count, data: None, max }
        }
    }

    impl Stack for TestStack {
        fn count(&self) -> u32 {
            self.count
        }

        fn with_count(&self, count: u32) -> Option<Self> {
            (count > 0).then(|| Self { count, ..self.clone() })
        }

        fn same_item(&self, other: &Self) -> bool {
            self.item == other.item && self.data == other.data
        }

        fn identity_hash(&self) -> u64 {
            (u64::from(self.item) << 32) ^ u64::from(self.data.unwrap_or(0)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::TestStack;
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn merge_takes_the_same_item_with_the_same_components() {
        let plain = TestStack::new(1, 64);
        let named = TestStack::with_data(1, 64, 7);
        assert!(can_merge(&plain, &TestStack::new(1, 3)));
        assert!(!can_merge(&plain, &named), "a component tells two stacks apart");
        assert!(!can_merge(&plain, &TestStack::new(2, 64)));
        // Item lists are not ported: the list variants are this one.
        assert!(matches_item(&named, &TestStack::with_data(1, 1, 7)));
        assert!(!matches_item(&named, &plain));
    }

    #[test]
    fn contains_wants_the_item_and_enough_of_it() {
        let needed = TestStack::new(1, 5);
        assert!(contains(&needed, &TestStack::new(1, 5)));
        assert!(contains(&needed, &TestStack::new(1, 64)));
        assert!(!contains(&needed, &TestStack::new(1, 4)));
        assert!(!contains(&needed, &TestStack::with_data(1, 64, 7)));
        let slots = vec![None, Some(TestStack::new(2, 1)), Some(TestStack::new(1, 9))];
        assert!(contains_in(&needed, &slots));
        assert!(!contains_in(&TestStack::new(2, 2), &slots));
        let required = vec![Some(TestStack::new(1, 5)), None, Some(TestStack::new(2, 1))];
        assert!(contains_all(&required, &slots));
        assert!(!contains_all(&[Some(TestStack::new(2, 2))], &slots));
    }

    #[test]
    fn merging_stops_at_the_most_a_stack_holds() {
        let source = TestStack::new(1, 20);
        let mut target = TestStack::new(1, 50);
        // Asked with nothing done: the count, and the target is left alone.
        assert_eq!(merge_stacks(&source, &mut target, 64, false), 14);
        assert_eq!(target.count(), 50);
        assert_eq!(merge_stacks(&source, &mut target, 64, true), 14);
        assert_eq!(target.count(), 64);
        assert_eq!(merge_stacks(&source, &mut target, 64, true), 0, "a full target takes nothing");
        let mut other = TestStack::with_data(1, 1, 7);
        assert_eq!(merge_stacks(&source, &mut other, 64, true), 0, "another item never merges");
        // A slot of its own limit: 10 of a stack of 64.
        let mut small = TestStack::new(1, 8);
        assert_eq!(merge_stacks(&source, &mut small, 10, true), 2);
        assert_eq!(small.count(), 10);
    }

    #[test]
    fn same_items_are_merged_into_the_first_of_them() {
        let merged = merge_same_items(vec![
            TestStack::new(1, 5),
            TestStack::with_data(1, 2, 7),
            TestStack::new(1, 3),
            TestStack::new(2, 1),
        ]);
        assert_eq!(merged, vec![TestStack::new(1, 8), TestStack::with_data(1, 2, 7), TestStack::new(2, 1)]);
    }

    #[test]
    fn a_key_is_the_item_its_components_and_its_count() {
        let a = Key::new(TestStack::new(1, 5));
        assert_eq!(a, Key::new(TestStack::new(1, 5)));
        assert_ne!(a, Key::new(TestStack::new(1, 6)), "the count is part of the key");
        assert_ne!(a, Key::new(TestStack::with_data(1, 5, 7)));
        // `single` forgets the count, so one key counts a kind of item.
        assert_eq!(Key::single(TestStack::new(1, 5)), Key::single(TestStack::new(1, 64)));
        let mut counts: HashMap<Key<TestStack>, u32> = HashMap::new();
        for stack in [TestStack::new(1, 5), TestStack::with_data(1, 5, 7), TestStack::new(1, 5), TestStack::new(2, 5)] {
            *counts.entry(Key::new(stack)).or_default() += 1;
        }
        assert_eq!(counts.len(), 3);
        assert_eq!(counts[&Key::new(TestStack::new(1, 5))], 2);
        assert_eq!(stack_hash(&TestStack::new(1, 5)), a.hash());
        assert_ne!(stack_hash(&TestStack::new(1, 6)), a.hash());
    }

    #[test]
    fn amounts_saturate_and_never_go_negative() {
        assert_eq!(saturating_add(3, 4), 7);
        assert_eq!(saturating_add(0, 0), 0);
        assert_eq!(saturating_add(-5, 0), 0);
        assert_eq!(saturating_add(5, -9), 5, "a negative add leaves the left as it is, never below zero");
        assert_eq!(saturating_add(-5, 3), 3);
        assert_eq!(saturating_add(i64::MAX - 2, 2), i64::MAX);
        assert_eq!(saturating_add(i64::MAX - 2, 3), i64::MAX);
        assert_eq!(saturating_add(i64::MAX, 1), i64::MAX);
    }
}
