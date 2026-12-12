//! `buildcraft.lib.fluid.Tank` and `TankManager`: what a machine's tanks hold and how they answer
//! a fluid handler. No Horizon type is named here, so the numbers are checked on the host
//! (`tests/fluid.rs`) against BCCE's methods one by one.
//!
//! A fluid is told apart as work package 02's filters tell one (`inventory::fluid`): `K` is the
//! fluid, `C` its data components, and two stacks are equivalent as `FluidCompat` says
//! (`FluidCompatRegistry.areEquivalent`: the same fluid, one type of fluid, or two fluids of one
//! registered group, with equal components). `FluidCompat::canonical_of` is `canonicalize`: a
//! fluid of a registered group is stored under the group's canonical fluid.
//!
//! Amounts are millibuckets in a `u64`, as `FluidStack`'s are.
//!
//! One difference, forced by the type: where BCCE hands a filter the empty stack of an empty
//! tank, this hands it nothing and skips the tank. An empty tank gives nothing either way, so
//! the result is the same for every filter.

use std::fmt;

use crate::inventory::filter::FluidFilter;
use crate::inventory::fluid::{Fluid, FluidCompat, FluidStack};

/// A fluid stack as the tanks hold one.
pub type Stack<K, C> = FluidStack<K, C>;

/// The filter of a tank that takes any fluid (`Tank(name, capacity, tile, null)`).
pub struct AnyFluid;

impl<S> FluidFilter<S> for AnyFluid {
    fn matches(&self, _: Option<&S>) -> bool {
        true
    }
}

/// A machine's own rule as a filter (`Tank.setFilter(Predicate<FluidStack>)`): a closure that is
/// given the stack, which is never empty.
pub struct Validator<F>(pub F);

impl<S, F: Fn(&S) -> bool> FluidFilter<S> for Validator<F> {
    fn matches(&self, fluid: Option<&S>) -> bool {
        fluid.is_some_and(&self.0)
    }
}

/// One tank: a name, a capacity in millibuckets, what it holds, whether it may be filled or
/// drained, and a filter (`validator`).
pub struct Tank<'a, K: Fluid, C: PartialEq> {
    name: String,
    capacity: u64,
    can_fill: bool,
    can_drain: bool,
    filter: Box<dyn FluidFilter<Stack<K, C>> + 'a>,
    compat: &'a FluidCompat<K>,
    fluid: Option<Stack<K, C>>,
    /// How often the contents changed since it was last asked (`onContentsChanged`).
    changes: u64,
}

impl<K: Fluid + fmt::Debug, C: PartialEq + fmt::Debug> fmt::Debug for Tank<'_, K, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tank")
            .field("name", &self.name)
            .field("capacity", &self.capacity)
            .field("fluid", &self.fluid)
            .field("can_fill", &self.can_fill)
            .field("can_drain", &self.can_drain)
            .finish()
    }
}

impl<'a, K: Fluid + Clone, C: PartialEq + Clone> Tank<'a, K, C> {
    /// `Tank(name, capacity, tile)`: it takes any fluid, and may be filled and drained.
    pub fn new(name: impl Into<String>, capacity: u64, compat: &'a FluidCompat<K>) -> Self {
        Self {
            name: name.into(),
            capacity,
            can_fill: true,
            can_drain: true,
            filter: Box::new(AnyFluid),
            compat,
            fluid: None,
            changes: 0,
        }
    }

    /// `Tank(name, capacity, tile, filter)`: only a fluid the filter accepts may go in.
    pub fn filtered(mut self, filter: impl FluidFilter<Stack<K, C>> + 'a) -> Self {
        self.filter = Box::new(filter);
        self
    }

    /// `setCanFill` and `setCanDrain` at once: input-only is `io(true, false)`, output-only
    /// `io(false, true)`.
    pub fn io(mut self, can_fill: bool, can_drain: bool) -> Self {
        self.can_fill = can_fill;
        self.can_drain = can_drain;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// `getCapacity`.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    pub fn can_fill(&self) -> bool {
        self.can_fill
    }

    pub fn can_drain(&self) -> bool {
        self.can_drain
    }

    pub fn set_can_fill(&mut self, can_fill: bool) {
        self.can_fill = can_fill;
    }

    pub fn set_can_drain(&mut self, can_drain: bool) {
        self.can_drain = can_drain;
    }

    pub fn set_filter(&mut self, filter: impl FluidFilter<Stack<K, C>> + 'a) {
        self.filter = Box::new(filter);
    }

    /// `setCapacity`: false, and nothing changed, for a capacity that is not positive (BCCE
    /// throws `IllegalArgumentException`). What is held beyond the new capacity is cut back.
    pub fn set_capacity(&mut self, capacity: u64) -> bool {
        if capacity == 0 {
            return false;
        }
        self.capacity = capacity;
        if let Some(fluid) = &mut self.fluid {
            fluid.amount = fluid.amount.min(capacity);
        }
        self.changed();
        true
    }

    /// `getFluid`: what it holds; `None` for the empty stack.
    pub fn fluid(&self) -> Option<&Stack<K, C>> {
        self.fluid.as_ref()
    }

    /// `getFluidAmount`.
    pub fn amount(&self) -> u64 {
        self.fluid.as_ref().map_or(0, |fluid| fluid.amount)
    }

    /// `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.amount() == 0
    }

    /// `isFull`.
    pub fn is_full(&self) -> bool {
        self.fluid.is_some() && self.amount() >= self.capacity
    }

    /// How often the contents changed since the last call; the caller marks the block entity
    /// and tells its clients when it is not zero.
    pub fn take_changes(&mut self) -> u64 {
        std::mem::take(&mut self.changes)
    }

    fn changed(&mut self) {
        self.changes += 1;
    }

    /// `FluidCompatRegistry.canonicalize`: the stack under the canonical fluid of its group.
    pub fn canonicalize(&self, stack: &Stack<K, C>) -> Stack<K, C> {
        match self.compat.canonical_of(&stack.fluid) {
            Some(canonical) if canonical != &stack.fluid => {
                Stack { fluid: canonical.clone(), components: stack.components.clone(), amount: stack.amount }
            }
            _ => stack.clone(),
        }
    }

    /// `FluidCompatRegistry.areEquivalent(FluidStack, FluidStack)`; `None` is BCCE's `null`.
    pub fn equivalent(&self, first: Option<&Stack<K, C>>, second: Option<&Stack<K, C>>) -> bool {
        self.compat.equivalent(first, second)
    }

    /// `isFluidValid`: the filter takes the canonical form of the fluid, and the tank is empty
    /// or holds an equivalent stack.
    pub fn is_fluid_valid(&self, stack: &Stack<K, C>) -> bool {
        let normalized = self.canonicalize(stack);
        !normalized.fluid.is_empty()
            && self.filter.matches(Some(&normalized))
            && self.fluid.as_ref().is_none_or(|held| self.compat.equivalent(Some(&normalized), Some(held)))
    }

    /// `fill(resource, action)`: nothing goes in while the tank may not be filled.
    pub fn fill(&mut self, resource: &Stack<K, C>, simulate: bool) -> u64 {
        if !self.can_fill {
            return 0;
        }
        self.fill_internal(resource, simulate)
    }

    /// `fillInternal`: how much of `resource` goes in (or would, when `simulate`). The fluid is
    /// stored in its canonical form. What is held beyond the capacity gives nothing.
    pub fn fill_internal(&mut self, resource: &Stack<K, C>, simulate: bool) -> u64 {
        let resource = self.canonicalize(resource);
        if resource.fluid.is_empty() || !self.is_fluid_valid(&resource) {
            return 0;
        }
        let held = self.amount();
        let Some(fluid) = &self.fluid else {
            let amount = self.capacity.min(resource.amount);
            if amount > 0 && !simulate {
                self.fluid = Some(Stack { amount, ..resource });
                self.changed();
            }
            return amount;
        };
        if !self.compat.equivalent(Some(fluid), Some(&resource)) || self.capacity <= held {
            return 0;
        }
        let (filled, now) = if resource.amount < self.capacity - held {
            (resource.amount, held + resource.amount)
        } else {
            (self.capacity - held, self.capacity)
        };
        if filled > 0 && !simulate {
            self.fluid.as_mut().map(|held| held.amount = now);
            self.changed();
        }
        filled
    }

    /// `drain(filter, maxDrain, action)`: what comes out of a tank whose fluid the filter takes.
    pub fn drain_filtered(&mut self, filter: &dyn FluidFilter<Stack<K, C>>, max: u64, simulate: bool) -> Option<Stack<K, C>> {
        if !self.can_drain {
            return None;
        }
        match &self.fluid {
            Some(fluid) if fluid.amount > 0 && filter.matches(Some(fluid)) => self.drain_internal(max, simulate),
            _ => None,
        }
    }

    /// `drain(resource, action)`: only an equivalent stack comes out, at most as much of it as
    /// `resource` holds.
    pub fn drain_fluid(&mut self, resource: &Stack<K, C>, simulate: bool) -> Option<Stack<K, C>> {
        if !self.can_drain {
            return None;
        }
        self.drain_internal_fluid(resource, simulate)
    }

    /// `drainInternal(FluidStack, action)`.
    pub fn drain_internal_fluid(&mut self, resource: &Stack<K, C>, simulate: bool) -> Option<Stack<K, C>> {
        match &self.fluid {
            Some(fluid) if fluid.amount > 0 && resource.amount > 0 && self.compat.equivalent(Some(resource), Some(fluid)) => {
                self.drain_internal(resource.amount, simulate)
            }
            _ => None,
        }
    }

    /// `drain(maxDrain, action)`: whatever it holds, up to `max`.
    pub fn drain(&mut self, max: u64, simulate: bool) -> Option<Stack<K, C>> {
        if !self.can_drain {
            return None;
        }
        self.drain_internal(max, simulate)
    }

    /// `drainInternal(int maxDrain, action)`: whatever the switch says. `None` for an empty tank;
    /// a stack of 0 mB when there is a fluid but `max` is 0, as BCCE's empty stack.
    pub fn drain_internal(&mut self, max: u64, simulate: bool) -> Option<Stack<K, C>> {
        let fluid = self.fluid.as_ref()?;
        let drained = fluid.amount.min(max);
        let out = Stack { amount: drained, ..fluid.clone() };
        if drained > 0 && !simulate {
            let fluid = self.fluid.as_mut()?;
            fluid.amount -= drained;
            if fluid.amount == 0 {
                self.fluid = None;
            }
            self.changed();
        }
        Some(out)
    }

    /// `setFluid(stack)`: what the tank holds, as given, in its canonical form.
    pub fn set_fluid(&mut self, stack: Option<Stack<K, C>>) {
        self.fluid = stack.map(|stack| self.canonicalize(&stack)).filter(|stack| stack.amount > 0 && !stack.fluid.is_empty());
    }

    /// `normalizeLoadedFluid`: after loading, what has no capacity, is empty, or fails the filter
    /// is dropped, and what exceeds the capacity is cut back.
    pub fn normalize_loaded(&mut self) {
        let keep = match &self.fluid {
            Some(fluid) => self.capacity > 0 && fluid.amount > 0 && !fluid.fluid.is_empty() && self.filter.matches(Some(fluid)),
            None => false,
        };
        if !keep {
            if self.fluid.take().is_some() {
                self.changed();
            }
            return;
        }
        if let Some(fluid) = &mut self.fluid {
            fluid.amount = fluid.amount.min(self.capacity);
        }
    }
}

/// A machine's tanks, answering as one fluid handler (`TankManager`).
pub struct TankManager<'a, K: Fluid, C: PartialEq> {
    compat: &'a FluidCompat<K>,
    tanks: Vec<Tank<'a, K, C>>,
}

impl<'a, K: Fluid + Clone, C: PartialEq + Clone> TankManager<'a, K, C> {
    /// `new TankManager()`: no tank.
    pub fn new(compat: &'a FluidCompat<K>) -> Self {
        Self { compat, tanks: Vec::new() }
    }

    /// `new TankManager(tanks...)`.
    pub fn with(compat: &'a FluidCompat<K>, tanks: Vec<Tank<'a, K, C>>) -> Self {
        Self { compat, tanks }
    }

    /// `addLast`.
    pub fn add(&mut self, tank: Tank<'a, K, C>) {
        self.tanks.push(tank);
    }

    /// `getTanks`.
    pub fn len(&self) -> usize {
        self.tanks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tanks.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Tank<'a, K, C>> {
        self.tanks.get(index)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Tank<'a, K, C>> {
        self.tanks.get_mut(index)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Tank<'a, K, C>> {
        self.tanks.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tank<'a, K, C>> {
        self.tanks.iter_mut()
    }

    /// `FluidCompatRegistry.areEquivalent`.
    pub fn equivalent(&self, first: Option<&Stack<K, C>>, second: Option<&Stack<K, C>>) -> bool {
        self.compat.equivalent(first, second)
    }

    /// `getFillOrderTanks`: the tanks that may be filled, input-only ones first.
    fn fill_order(&self) -> Vec<usize> {
        let order = |both: bool| {
            (0..self.tanks.len()).filter(move |index| {
                let tank = &self.tanks[*index];
                tank.can_fill() && (if both { tank.can_drain() } else { !tank.can_drain() })
            })
        };
        order(false).chain(order(true)).collect()
    }

    /// `getDrainOrderTanks`: the tanks that may be drained, output-only ones first.
    fn drain_order(&self) -> Vec<usize> {
        let order = |both: bool| {
            (0..self.tanks.len()).filter(move |index| {
                let tank = &self.tanks[*index];
                tank.can_drain() && (if both { tank.can_fill() } else { !tank.can_fill() })
            })
        };
        order(false).chain(order(true)).collect()
    }

    /// `fill(resource, action)`: tank after tank in fill order until all of it is in.
    pub fn fill(&mut self, resource: &Stack<K, C>, simulate: bool) -> u64 {
        let mut left = resource.amount;
        let mut filled = 0;
        for index in self.fill_order() {
            let used = self.tanks[index].fill(&Stack { amount: left, ..resource.clone() }, simulate);
            if used > 0 {
                left -= used;
                filled += used;
                if left == 0 {
                    return filled;
                }
            }
        }
        filled
    }

    /// `drain(resource, action)`: only what is equivalent to `resource`, tank after tank in
    /// drain order, at most `resource`'s amount in all.
    pub fn drain_fluid(&mut self, resource: &Stack<K, C>, simulate: bool) -> Option<Stack<K, C>> {
        if resource.fluid.is_empty() {
            return None;
        }
        let mut left = resource.amount;
        let mut out: Option<Stack<K, C>> = None;
        for index in self.drain_order() {
            if left == 0 {
                break;
            }
            let Some(drained) = self.tanks[index].drain_fluid(&Stack { amount: left, ..resource.clone() }, simulate) else {
                continue;
            };
            if drained.amount == 0 {
                continue;
            }
            match &mut out {
                Some(out) => out.amount += drained.amount,
                None => {
                    out = Some(Stack { fluid: resource.fluid.clone(), components: resource.components.clone(), amount: drained.amount })
                }
            }
            left -= drained.amount;
        }
        out
    }

    /// `drain(maxDrain, action)`: the first tank that has anything decides the fluid, and the
    /// tanks after it add to it only when they hold an equivalent stack.
    pub fn drain(&mut self, max: u64, simulate: bool) -> Option<Stack<K, C>> {
        self.drain_in(max, simulate, |_| true)
    }

    /// `drain(filter, maxDrain, action)`: as `drain`, of the tanks whose fluid the filter takes.
    pub fn drain_filtered(&mut self, filter: &dyn FluidFilter<Stack<K, C>>, max: u64, simulate: bool) -> Option<Stack<K, C>> {
        self.drain_in(max, simulate, |tank| tank.fluid().is_some_and(|held| filter.matches(Some(held))))
    }

    /// `drain(maxDrain)` and `drain(filter, maxDrain)`: the same walk in drain order, of the
    /// tanks `takes` says to ask.
    fn drain_in(&mut self, max: u64, simulate: bool, takes: impl Fn(&Tank<'a, K, C>) -> bool) -> Option<Stack<K, C>> {
        let mut left = max;
        let mut out: Option<Stack<K, C>> = None;
        for index in self.drain_order() {
            if !takes(&self.tanks[index]) {
                continue;
            }
            // The first tank that has anything decides the fluid: a later tank is asked of its
            // fluid before it gives anything, as BCCE asks `tank.getFluid()`.
            if out.as_ref().is_some_and(|out| !self.compat.equivalent(Some(out), self.tanks[index].fluid())) {
                continue;
            }
            let Some(drained) = self.tanks[index].drain(left, simulate) else { continue };
            if drained.amount == 0 {
                continue;
            }
            left -= drained.amount;
            match &mut out {
                None => out = Some(drained),
                Some(out) => out.amount += drained.amount,
            }
        }
        out
    }

    /// `serializeNBT`: every tank as `(name, fluid)`.
    pub fn save(&self) -> Vec<(String, Option<Stack<K, C>>)> {
        self.tanks.iter().map(|tank| (tank.name().to_owned(), tank.fluid().cloned())).collect()
    }

    /// `deserializeNBT`: every tank reads what was saved under its name (`None` where nothing
    /// was), canonicalized and normalized as `readFromNBT` has it.
    pub fn load(&mut self, saved: &[(String, Option<Stack<K, C>>)]) {
        for tank in &mut self.tanks {
            let fluid = saved.iter().find(|(name, _)| name == tank.name()).and_then(|(_, fluid)| fluid.clone());
            tank.fluid = fluid.map(|fluid| tank.canonicalize(&fluid));
            tank.normalize_loaded();
        }
    }
}
