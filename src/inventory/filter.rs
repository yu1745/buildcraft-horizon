//! What takes a stack, and what takes a fluid: BCCE's `IStackFilter` and `IFluidFilter` and the
//! filters built on them. No Horizon type is named here.
//!
//! BCCE's filters are asked with a stack that is never empty (`IStackFilter.matches`: "stack.isEmpty
//! will always return false"), and the ones that check for an empty stack anyway (`InvertedStackFilter`,
//! `PassThroughStackFilter`) are written here as BCCE has them: a filter is given `Option<&S>`, and
//! `None` is the empty stack.

use crate::inventory::stack::{Stack, can_merge};

/// `IStackFilter`: whether a stack matches. `None` is the empty stack.
pub trait StackFilter<S> {
    fn matches(&self, stack: Option<&S>) -> bool;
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
