//! `buildcraft.lib.fluid.Tank` and `TankManager`: what a machine's tanks hold and how they answer
//! a fluid handler, with nothing of Horizon in it, so the numbers can be checked on the host.
//!
//! A tank holds one fluid with its data components, or nothing. `K` is the key a fluid is told
//! apart by (`FluidId` below in the game: the registered id and its components); two keys are
//! "equivalent" when they are equal, as `FluidCompatRegistry.areEquivalent` answers for the same
//! fluid and the same components. Nothing here canonicalises a tag to its first fluid
//! (`FluidCompatRegistry.registerCanonical`): the port has no such registry, so a tank never
//! changes the id of what it was given.
#![allow(dead_code)]

use std::fmt;

/// A fluid as the tank logic tells two apart: its registered id and its data components.
/// `components` is whatever the game side finds canonical for them (the compound's debug text),
/// empty for a fluid without any. It is opaque here: the logic only compares it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FluidId {
    pub id: String,
    pub components: String,
}

impl FluidId {
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into(), components: String::new() }
    }

    pub fn with_components(id: impl Into<String>, components: impl Into<String>) -> Self {
        Self { id: id.into(), components: components.into() }
    }

    /// Nothing in it.
    pub fn is_empty(&self) -> bool {
        self.id.is_empty()
    }
}

/// Whether a tank takes a fluid (`IFluidFilter`, which work package 02 owns for items): "this kind
/// of fluid and these components are accepted". A closure is one.
pub trait FluidFilter<K> {
    fn matches(&self, fluid: &K) -> bool;
}

impl<K, F: Fn(&K) -> bool> FluidFilter<K> for F {
    fn matches(&self, fluid: &K) -> bool {
        self(fluid)
    }
}

/// A tank that takes any fluid.
pub fn any<K>() -> Box<dyn FluidFilter<K> + Send + Sync> {
    Box::new(|_: &K| true)
}

/// One tank: a name, a capacity in millibuckets, what it holds, whether it may be filled or
/// drained, and an optional filter.
pub struct Tank<K = FluidId> {
    name: String,
    capacity: u32,
    can_fill: bool,
    can_drain: bool,
    filter: Box<dyn FluidFilter<K> + Send + Sync>,
    fluid: Option<(K, u32)>,
    /// How often the contents changed since it was last asked (`onContentsChanged`).
    changes: u64,
}

impl<K: Clone + PartialEq + fmt::Debug> fmt::Debug for Tank<K> {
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

impl<K: Clone + PartialEq> Tank<K> {
    /// A tank of `capacity` millibuckets that takes any fluid.
    pub fn new(name: impl Into<String>, capacity: u32) -> Self {
        Self {
            name: name.into(),
            capacity,
            can_fill: true,
            can_drain: true,
            filter: any(),
            fluid: None,
            changes: 0,
        }
    }

    /// With a filter: only a fluid the filter accepts may go in.
    pub fn filtered(mut self, filter: impl FluidFilter<K> + Send + Sync + 'static) -> Self {
        self.filter = Box::new(filter);
        self
    }

    /// An input-only (`false, true`) or output-only (`true, false`) tank, or a plain one.
    pub fn io(mut self, can_fill: bool, can_drain: bool) -> Self {
        self.can_fill = can_fill;
        self.can_drain = can_drain;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn capacity(&self) -> u32 {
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

    pub fn set_filter(&mut self, filter: impl FluidFilter<K> + Send + Sync + 'static) {
        self.filter = Box::new(filter);
    }

    /// `setCapacity`: must be positive; what is held beyond it is cut back.
    pub fn set_capacity(&mut self, capacity: u32) {
        assert!(capacity > 0, "tank capacity must be positive");
        self.capacity = capacity;
        if let Some((_, amount)) = &mut self.fluid
            && *amount > capacity
        {
            *amount = capacity;
        }
        self.changes += 1;
    }

    /// What it holds, with its amount; `None` for an empty tank.
    pub fn fluid(&self) -> Option<(&K, u32)> {
        self.fluid.as_ref().map(|(fluid, amount)| (fluid, *amount))
    }

    pub fn amount(&self) -> u32 {
        self.fluid.as_ref().map_or(0, |(_, amount)| *amount)
    }

    pub fn is_empty(&self) -> bool {
        self.amount() == 0
    }

    pub fn is_full(&self) -> bool {
        self.amount() >= self.capacity
    }

    /// How often the contents changed since the last call; the caller syncs the client when it is
    /// not zero, and throttles that.
    pub fn take_changes(&mut self) -> u64 {
        std::mem::take(&mut self.changes)
    }

    fn changed(&mut self) {
        self.changes += 1;
    }

    /// `isFluidValid`: the filter takes it, and the tank is empty or holds the same fluid with the
    /// same components.
    pub fn is_fluid_valid(&self, fluid: &K) -> bool {
        self.filter.matches(fluid) && self.fluid.as_ref().is_none_or(|(held, _)| held == fluid)
    }

    /// `fill`: nothing goes in while the tank may not be filled.
    pub fn fill(&mut self, fluid: &K, amount: u32, simulate: bool) -> u32 {
        if !self.can_fill {
            return 0;
        }
        self.fill_internal(fluid, amount, simulate)
    }

    /// `fillInternal`: how much of `amount` goes in (or would, when `simulate`).
    pub fn fill_internal(&mut self, fluid: &K, amount: u32, simulate: bool) -> u32 {
        if amount == 0 || !self.is_fluid_valid(fluid) {
            return 0;
        }
        let room = self.capacity.saturating_sub(self.amount());
        let filled = room.min(amount);
        if simulate || filled == 0 {
            return filled;
        }
        match &mut self.fluid {
            Some((_, held)) => *held += filled,
            None => self.fluid = Some((fluid.clone(), filled)),
        }
        self.changed();
        filled
    }

    /// `drain(IFluidFilter, maxDrain, action)`: what comes out, or `None`.
    pub fn drain_filtered(&mut self, filter: &dyn FluidFilter<K>, max: u32, simulate: bool) -> Option<(K, u32)> {
        if !self.can_drain {
            return None;
        }
        match &self.fluid {
            Some((held, _)) if filter.matches(held) => self.drain_internal(max, simulate),
            _ => None,
        }
    }

    /// `drain(FluidStack, action)`: only the same fluid with the same components comes out.
    pub fn drain_fluid(&mut self, fluid: &K, max: u32, simulate: bool) -> Option<(K, u32)> {
        if !self.can_drain {
            return None;
        }
        if self.fluid.as_ref().is_some_and(|(held, _)| held == fluid) {
            self.drain_internal(max, simulate)
        } else {
            None
        }
    }

    /// `drain(maxDrain, action)`: whatever it holds, up to `max`.
    pub fn drain(&mut self, max: u32, simulate: bool) -> Option<(K, u32)> {
        if !self.can_drain {
            return None;
        }
        self.drain_internal(max, simulate)
    }

    pub fn drain_internal(&mut self, max: u32, simulate: bool) -> Option<(K, u32)> {
        let (held, amount) = self.fluid.as_mut()?;
        let drained = (*amount).min(max);
        let out = (held.clone(), drained);
        if !simulate && drained > 0 {
            *amount -= drained;
            if *amount == 0 {
                self.fluid = None;
            }
            self.changed();
        }
        Some(out)
    }

    /// `setFluid`: what the tank holds, as given.
    pub fn set_fluid(&mut self, fluid: Option<(K, u32)>) {
        self.fluid = fluid;
        self.changed();
    }

    /// `normalizeLoadedFluid`: after loading, what does not fit or pass the filter is dropped.
    pub fn normalize_loaded(&mut self) {
        let keep = match &self.fluid {
            Some((fluid, amount)) => self.capacity > 0 && *amount > 0 && self.filter.matches(fluid),
            None => false,
        };
        if !keep {
            if self.fluid.is_some() {
                self.fluid = None;
                self.changed();
            }
            return;
        }
        if let Some((_, amount)) = &mut self.fluid
            && *amount > self.capacity
        {
            *amount = self.capacity;
        }
    }
}

/// A machine's tanks, answering as one fluid handler (`TankManager`).
pub struct TankManager<K = FluidId> {
    tanks: Vec<Tank<K>>,
}

impl<K: Clone + PartialEq> Default for TankManager<K> {
    fn default() -> Self {
        Self { tanks: Vec::new() }
    }
}

impl<K: Clone + PartialEq> TankManager<K> {
    pub fn new(tanks: Vec<Tank<K>>) -> Self {
        Self { tanks }
    }

    pub fn add(&mut self, tank: Tank<K>) {
        self.tanks.push(tank);
    }

    pub fn len(&self) -> usize {
        self.tanks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tanks.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Tank<K>> {
        self.tanks.get(index)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Tank<K>> {
        self.tanks.get_mut(index)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Tank<K>> {
        self.tanks.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tank<K>> {
        self.tanks.iter_mut()
    }

    /// The index of the tank called `name`.
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.tanks.iter().position(|tank| tank.name() == name)
    }

    /// The tanks that take fluid, input-only ones first (`getFillOrderTanks`).
    fn fill_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tanks.len()).filter(|index| self.tanks[*index].can_fill() && !self.tanks[*index].can_drain()).collect();
        order.extend((0..self.tanks.len()).filter(|index| self.tanks[*index].can_fill() && self.tanks[*index].can_drain()));
        order
    }

    /// The tanks that give fluid, output-only ones first (`getDrainOrderTanks`).
    fn drain_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tanks.len()).filter(|index| !self.tanks[*index].can_fill() && self.tanks[*index].can_drain()).collect();
        order.extend((0..self.tanks.len()).filter(|index| self.tanks[*index].can_fill() && self.tanks[*index].can_drain()));
        order
    }

    /// `fill`: how much of `amount` goes in, tank after tank in fill order.
    pub fn fill(&mut self, fluid: &K, amount: u32, simulate: bool) -> u32 {
        let mut left = amount;
        let mut filled = 0;
        for index in self.fill_order() {
            let used = self.tanks[index].fill(fluid, left, simulate);
            if used > 0 {
                left -= used;
                filled += used;
                if left == 0 {
                    break;
                }
            }
        }
        filled
    }

    /// `drain(FluidStack, action)`: only what matches `fluid`, up to `max`.
    pub fn drain_fluid(&mut self, fluid: &K, max: u32, simulate: bool) -> Option<(K, u32)> {
        let mut left = max;
        let mut out: Option<(K, u32)> = None;
        for index in self.drain_order() {
            if left == 0 {
                break;
            }
            let Some((held, amount)) = self.tanks[index].drain_fluid(fluid, left, simulate) else {
                continue;
            };
            if amount == 0 {
                continue;
            }
            match &mut out {
                Some((_, taken)) => *taken += amount,
                None => out = Some((held, amount)),
            }
            left -= amount;
        }
        out
    }

    /// `drain(maxDrain, action)`: the first tank that has anything decides the fluid; the next
    /// tanks add to it only when they hold the same.
    pub fn drain(&mut self, max: u32, simulate: bool) -> Option<(K, u32)> {
        let mut left = max;
        let mut out: Option<(K, u32)> = None;
        for index in self.drain_order() {
            if left == 0 {
                break;
            }
            match &mut out {
                None => {
                    if let Some((held, amount)) = self.tanks[index].drain(left, simulate)
                        && amount > 0
                    {
                        left -= amount;
                        out = Some((held, amount));
                    }
                }
                Some((fluid, taken)) => {
                    let wanted = fluid.clone();
                    if let Some((held, amount)) = self.tanks[index].drain_fluid(&wanted, left, simulate)
                        && amount > 0
                    {
                        left -= amount;
                        *taken += amount;
                        debug_assert!(held == wanted);
                    }
                }
            }
        }
        out
    }

    /// `drain(IFluidFilter, maxDrain, action)`: only the tanks whose fluid the filter accepts.
    pub fn drain_filtered(&mut self, filter: &dyn FluidFilter<K>, max: u32, simulate: bool) -> Option<(K, u32)> {
        let mut left = max;
        let mut out: Option<(K, u32)> = None;
        for index in self.drain_order() {
            if left == 0 {
                break;
            }
            match &mut out {
                None => {
                    if let Some((held, amount)) = self.tanks[index].drain_filtered(filter, left, simulate)
                        && amount > 0
                    {
                        left -= amount;
                        out = Some((held, amount));
                    }
                }
                Some((fluid, taken)) => {
                    let wanted = fluid.clone();
                    if self.tanks[index].fluid().is_some_and(|(held, _)| *held == wanted)
                        && let Some((_, amount)) = self.tanks[index].drain_filtered(filter, left, simulate)
                        && amount > 0
                    {
                        left -= amount;
                        *taken += amount;
                    }
                }
            }
        }
        out
    }

    /// Every tank as `(name, fluid, amount)`, in order, for saving.
    pub fn to_parts(&self) -> Vec<(String, Option<K>, u32)> {
        self.tanks.iter().map(|tank| (tank.name().to_owned(), tank.fluid().map(|(fluid, _)| fluid.clone()), tank.amount())).collect()
    }

    /// What `to_parts` wrote, tank by tank, each checked against its filter and capacity
    /// (`readFromNBT` then `normalizeLoadedFluid`).
    pub fn load_parts(&mut self, parts: &[(String, Option<K>, u32)]) {
        for (index, tank) in self.tanks.iter_mut().enumerate() {
            let saved = parts.iter().find(|(name, _, _)| name == tank.name()).or_else(|| parts.get(index));
            tank.fluid = saved.and_then(|(_, fluid, amount)| fluid.clone().map(|fluid| (fluid, *amount)));
            tank.normalize_loaded();
        }
    }
}
