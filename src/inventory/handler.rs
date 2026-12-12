//! BCCE's item handlers, with no Horizon type in them: `ItemHandlerSimple` and its insertion
//! function, `ItemHandlerFiltered`, the combined handler, the insert-only and extract-only
//! wrappers of `ItemHandlerManager`, and that manager's layout of which handler each side of a
//! machine reaches.
//!
//! `ItemHandlerSimple`'s algorithms are the free functions here, written against the `Handler`
//! trait, so any storage that can read and write a slot gets them: a plain `Simple` in the host
//! tests, a block entity's slots on the server (`host.rs`). A slot is written only through
//! `Handler::set`, which on the server is a journaled write, so everything the functions do
//! follows the transaction they run in.

use crate::inventory::filter::StackFilter;
use crate::inventory::stack::{Stack, can_merge};

/// An indexed inventory: BCCE's `IItemHandlerModifiable` with `IItemHandlerAdv`'s insertion
/// check and the `StackChangeCallback`.
pub trait Handler<S: Stack> {
    /// How many slots it has (`IItemHandler.getSlots`).
    fn slots(&self) -> usize;
    /// What slot `slot` holds; none for an empty slot or one out of range.
    fn get(&self, slot: usize) -> Option<S>;
    /// Writes slot `slot`: the one write every change goes through (`setStackInternal`).
    fn set(&mut self, slot: usize, stack: Option<S>);
    /// `IItemHandler.getSlotLimit`: the most slot `slot` holds, whatever the item. On
    /// `ItemHandlerSimple` this is also the insertion function's cap
    /// (`setLimitedInsertor`), which is `u32::MAX` for BCCE's default inserter.
    fn slot_limit(&self, slot: usize) -> u32;
    /// `ItemStack.getMaxStackSize`, after the stack's own components.
    fn stack_max(&self, stack: &S) -> u32;
    /// `StackInsertionChecker.canSet`: whether `stack` may be in slot `slot` at all.
    fn can_set(&self, _slot: usize, _stack: &S) -> bool {
        true
    }
    /// `WrappedItemHandlerInsert`: nothing goes in through this view.
    fn can_insert(&self, _slot: usize) -> bool {
        true
    }
    /// `WrappedItemHandlerExtract`: nothing comes out through this view.
    fn can_extract(&self, _slot: usize) -> bool {
        true
    }
    /// `StackChangeCallback.onStackChange`, after slot `slot` was written.
    fn changed(&mut self, _slot: usize, _before: Option<&S>, _after: Option<&S>) {}
    /// `IItemHandlerFiltered.getFilter`: what slot `slot` takes, for a machine that shows it.
    fn filter(&self, slot: usize) -> Option<S> {
        self.get(slot)
    }
    /// The most slot `slot` holds of `stack`: the slot's limit and the stack's own.
    fn limit(&self, slot: usize, stack: &S) -> u32 {
        self.slot_limit(slot).min(self.stack_max(stack))
    }
}

/// `StackInsertionFunction.InsertionResult`: what slot `slot` becomes and what is left over.
#[derive(Clone, Debug, PartialEq)]
pub struct Insertion<S> {
    pub to_set: Option<S>,
    pub to_return: Option<S>,
}

/// `StackInsertionFunction.getInsertionFunction(maxStackSize)`: what becomes of `to_insert` in a
/// slot that holds `adding_to`, where `max_stack_size` is the insertion function's cap.
///
/// One difference from BCCE, which is a bug there: where the cap is zero, BCCE sets the slot's
/// count to zero and so empties a slot that held something. Here nothing is taken and the slot
/// keeps what it had.
pub fn insertion<S: Stack>(adding_to: Option<S>, to_insert: S, max_stack_size: u32, stack_max: impl Fn(&S) -> u32) -> Insertion<S> {
    let Some(existing) = adding_to else {
        let max = max_stack_size.min(stack_max(&to_insert));
        if to_insert.count() <= max {
            return Insertion { to_set: Some(to_insert), to_return: None };
        }
        return Insertion { to_set: to_insert.with_count(max), to_return: to_insert.with_count(to_insert.count() - max) };
    };
    let take_back = |existing: S| Insertion { to_set: Some(existing), to_return: Some(to_insert.clone()) };
    let max = max_stack_size.min(stack_max(&existing));
    if max == 0 {
        return take_back(existing);
    }
    // BCCE's own early way out: a slot already at the cap takes nothing.
    if existing.count() == max_stack_size || !can_merge(&existing, &to_insert) {
        return take_back(existing);
    }
    let count = existing.count() + to_insert.count();
    if count <= max {
        Insertion { to_set: existing.with_count(count), to_return: None }
    } else {
        Insertion { to_set: existing.with_count(max), to_return: to_insert.with_count(count - max) }
    }
}

/// `ItemHandlerSimple.insertItem`: what is left of `stack` after slot `slot` took what it can
/// (none when it took all of it). With `simulate` nothing is written.
///
/// Where the checker refuses what the insertion function made of the two stacks BCCE raises a
/// crash report ("Conflicting Insertion!"); here nothing is written and the stack comes back.
pub fn insert_item<S: Stack, H: Handler<S> + ?Sized>(handler: &mut H, slot: usize, stack: S, simulate: bool) -> Option<S> {
    if slot >= handler.slots() || !handler.can_insert(slot) || !handler.can_set(slot, &stack) {
        return Some(stack);
    }
    let current = handler.get(slot);
    if let Some(holding) = &current
        && !handler.can_set(slot, holding)
    {
        return Some(stack);
    }
    let result = insertion(current.clone(), stack.clone(), handler.slot_limit(slot), |stack| handler.stack_max(stack));
    if let Some(to_set) = &result.to_set
        && !handler.can_set(slot, to_set)
    {
        return Some(stack);
    }
    if !simulate {
        handler.set(slot, result.to_set.clone());
        handler.changed(slot, current.as_ref(), result.to_set.as_ref());
    }
    result.to_return
}

/// `ItemHandlerSimple.extractItem`: up to `amount` of what slot `slot` holds, without a filter.
/// A slot holding fewer than `amount` gives all of it. None for an empty slot or nothing taken.
pub fn extract_item<S: Stack, H: Handler<S> + ?Sized>(handler: &mut H, slot: usize, amount: u32, simulate: bool) -> Option<S> {
    if amount == 0 || slot >= handler.slots() || !handler.can_extract(slot) {
        return None;
    }
    let current = handler.get(slot)?;
    let take = amount.min(current.count());
    let taken = current.with_count(take)?;
    if !simulate {
        let left = current.with_count(current.count() - take);
        handler.set(slot, left.clone());
        handler.changed(slot, Some(&current), left.as_ref());
    }
    Some(taken)
}

/// `ItemHandlerSimple.extract(slot, filter, min, max, simulate)`: up to `max` of slot `slot`,
/// and only when it holds at least `min` of what `filter` takes.
pub fn extract_filtered<S: Stack, H: Handler<S> + ?Sized>(
    handler: &mut H,
    slot: usize,
    filter: &dyn StackFilter<S>,
    min: u32,
    max: u32,
    simulate: bool,
) -> Option<S> {
    if slot >= handler.slots() || !handler.can_extract(slot) {
        return None;
    }
    let min = min.max(1);
    if max < min {
        return None;
    }
    let current = handler.get(slot)?;
    if current.count() < min || !filter.matches(Some(&current)) {
        return None;
    }
    let take = current.count().min(max);
    let taken = current.with_count(take)?;
    if !simulate {
        let left = current.with_count(current.count() - take);
        handler.set(slot, left.clone());
        handler.changed(slot, Some(&current), left.as_ref());
    }
    Some(taken)
}

/// `IItemHandlerModifiable.setStackInSlot`: writes slot `slot` and tells the callback.
pub fn set_stack<S: Stack, H: Handler<S> + ?Sized>(handler: &mut H, slot: usize, stack: Option<S>) {
    if slot >= handler.slots() {
        return;
    }
    let before = handler.get(slot);
    handler.set(slot, stack.clone());
    handler.changed(slot, before.as_ref(), stack.as_ref());
}

/// `AbstractInvItemTransactor.insertAnyAmount`: the slots that hold something first, then the
/// empty ones. What is left of `stack`.
pub fn insert_any<S: Stack, H: Handler<S> + ?Sized>(handler: &mut H, stack: S, simulate: bool) -> Option<S> {
    let slots = handler.slots();
    let mut empty = Vec::new();
    let mut rest = stack;
    for slot in 0..slots {
        if handler.get(slot).is_none() {
            empty.push(slot);
        } else {
            rest = insert_item(handler, slot, rest, simulate)?;
        }
    }
    for slot in empty {
        rest = insert_item(handler, slot, rest, simulate)?;
    }
    Some(rest)
}

/// `AbstractInvItemTransactor.insertAllAtOnce`: all of `stack` or none of it. Every slot is
/// asked first, with nothing written; only when all of it fits is it written.
pub fn insert_all_at_once<S: Stack, H: Handler<S> + ?Sized>(handler: &mut H, stack: S, simulate: bool) -> Option<S> {
    let slots = handler.slots();
    let mut asked = Vec::new();
    let mut empty = Vec::new();
    let mut rest = Some(stack.clone());
    for slot in 0..slots {
        if handler.get(slot).is_none() {
            empty.push(slot);
            continue;
        }
        rest = insert_item(handler, slot, rest?, true);
        asked.push(slot);
        if rest.is_none() {
            break;
        }
    }
    if rest.is_some() {
        for slot in empty {
            rest = insert_item(handler, slot, rest?, true);
            asked.push(slot);
            if rest.is_none() {
                break;
            }
        }
    }
    if rest.is_some() {
        return Some(stack);
    }
    if simulate {
        return None;
    }
    let mut left = Some(stack);
    for slot in asked {
        left = insert_item(handler, slot, left?, false);
    }
    left
}

/// `AbstractInvItemTransactor.insert(NonNullList, simulate)`: what is left of each stack.
pub fn insert_list<S: Stack, H: Handler<S> + ?Sized>(handler: &mut H, stacks: Vec<S>, simulate: bool) -> Vec<S> {
    let slots = handler.slots();
    let mut left = Vec::new();
    for stack in stacks {
        let mut rest = Some(stack);
        for slot in 0..slots {
            let Some(pending) = rest else {
                break;
            };
            rest = insert_item(handler, slot, pending, simulate);
        }
        left.extend(rest);
    }
    left
}

/// `AbstractInvItemTransactor.extract(filter, min, max, simulate)`: up to `max` of one kind of
/// item that `filter` takes, and only when at least `min` of it is there. Every slot is asked
/// first; the take happens only when the slots that can give the same item add up to `min`.
pub fn extract_any<S: Stack, H: Handler<S> + ?Sized>(
    handler: &mut H,
    filter: &dyn StackFilter<S>,
    min: u32,
    max: u32,
    simulate: bool,
) -> Option<S> {
    let min = min.max(1);
    if min > max {
        return None;
    }
    let mut valids = Vec::new();
    let mut total = 0u32;
    let mut kind: Option<S> = None;
    for slot in 0..handler.slots() {
        let Some(possible) = extract_filtered(handler, slot, filter, 1, max - total, true) else { continue };
        match &kind {
            None => kind = Some(possible.clone()),
            Some(known) if !can_merge(known, &possible) => continue,
            Some(_) => {}
        }
        total += possible.count();
        valids.push(slot);
        if total >= max {
            break;
        }
    }
    if min > total {
        return None;
    }
    let mut out: Option<S> = None;
    for slot in valids {
        let want = max - out.as_ref().map_or(0, |stack| stack.count());
        let Some(taken) = extract_filtered(handler, slot, filter, 1, want, simulate) else { continue };
        out = Some(match out {
            None => taken,
            Some(held) => held.with_count(held.count() + taken.count()).unwrap_or(held),
        });
    }
    out
}

/// `InventoryUtil.addAll`: every stack `src` holds, empties left out.
pub fn add_all<S: Stack, H: Handler<S> + ?Sized>(src: &H, dst: &mut Vec<S>) {
    dst.extend((0..src.slots()).filter_map(|slot| src.get(slot)));
}

/// `ItemHandlerSimple`: a fixed number of slots in a list, with BCCE's own defaults.
pub struct Simple<S: Stack> {
    pub stacks: Vec<Option<S>>,
    /// `getSlotLimit`, and the insertion function's cap (`setLimitedInsertor`).
    pub slot_limit: u32,
    stack_max: fn(&S) -> u32,
    checker: Option<Box<dyn Fn(usize, &S) -> bool>>,
    callback: Option<Box<dyn FnMut(usize, Option<&S>, Option<&S>)>>,
}

impl<S: Stack> Simple<S> {
    /// `size` empty slots; `stack_max` is `ItemStack.getMaxStackSize` for a stack.
    pub fn new(size: usize, stack_max: fn(&S) -> u32) -> Self {
        Self { stacks: vec![None; size], slot_limit: 64, stack_max, checker: None, callback: None }
    }

    /// `setChecker`.
    pub fn set_checker(&mut self, checker: impl Fn(usize, &S) -> bool + 'static) -> &mut Self {
        self.checker = Some(Box::new(checker));
        self
    }

    /// `setCallback`.
    pub fn set_callback(&mut self, callback: impl FnMut(usize, Option<&S>, Option<&S>) + 'static) -> &mut Self {
        self.callback = Some(Box::new(callback));
        self
    }

    /// `setLimitedInsertor`.
    pub fn set_limited(&mut self, max_stack_size: u32) -> &mut Self {
        self.slot_limit = max_stack_size;
        self
    }

    /// Whether every slot is empty (`isEmpty`).
    pub fn is_empty(&self) -> bool {
        self.stacks.iter().all(Option::is_none)
    }
}

impl<S: Stack> Handler<S> for Simple<S> {
    fn slots(&self) -> usize {
        self.stacks.len()
    }

    fn get(&self, slot: usize) -> Option<S> {
        self.stacks.get(slot).cloned().flatten()
    }

    fn set(&mut self, slot: usize, stack: Option<S>) {
        if let Some(here) = self.stacks.get_mut(slot) {
            *here = stack;
        }
    }

    fn slot_limit(&self, _slot: usize) -> u32 {
        self.slot_limit
    }

    fn stack_max(&self, stack: &S) -> u32 {
        (self.stack_max)(stack)
    }

    fn can_set(&self, slot: usize, stack: &S) -> bool {
        self.checker.as_ref().is_none_or(|checker| checker(slot, stack))
    }

    fn changed(&mut self, slot: usize, before: Option<&S>, after: Option<&S>) {
        if let Some(callback) = self.callback.as_mut() {
            callback(slot, before, after);
        }
    }
}

/// `ItemHandlerFiltered`: slots of its own, each of which takes only what the filter slot of the
/// same number holds. A filter slot that is empty takes everything with `empty_is_anything`, and
/// nothing without it.
pub struct Filtered<S: Stack> {
    pub stacks: Simple<S>,
    pub filters: Vec<Option<S>>,
    pub empty_is_anything: bool,
}

impl<S: Stack> Filtered<S> {
    pub fn new(size: usize, stack_max: fn(&S) -> u32, empty_is_anything: bool) -> Self {
        Self { stacks: Simple::new(size, stack_max), filters: vec![None; size], empty_is_anything }
    }
}

impl<S: Stack> Handler<S> for Filtered<S> {
    fn slots(&self) -> usize {
        self.stacks.slots()
    }

    fn get(&self, slot: usize) -> Option<S> {
        self.stacks.get(slot)
    }

    fn set(&mut self, slot: usize, stack: Option<S>) {
        self.stacks.set(slot, stack);
    }

    fn slot_limit(&self, slot: usize) -> u32 {
        // BCCE asks getFilter, which is what the slot holds when it holds anything, and the filter slot otherwise.
        if self.empty_is_anything || self.filter(slot).is_some() {
            self.stacks.slot_limit(slot)
        } else {
            0
        }
    }

    fn stack_max(&self, stack: &S) -> u32 {
        self.stacks.stack_max(stack)
    }

    fn can_set(&self, slot: usize, stack: &S) -> bool {
        match self.filters.get(slot).cloned().flatten() {
            None => self.empty_is_anything,
            Some(wanted) => can_merge(stack, &wanted),
        }
    }

    fn changed(&mut self, slot: usize, before: Option<&S>, after: Option<&S>) {
        self.stacks.changed(slot, before, after);
    }

    fn filter(&self, slot: usize) -> Option<S> {
        self.get(slot).or_else(|| self.filters.get(slot).cloned().flatten())
    }
}

/// `CombinedItemHandlerWrapper`: the handlers' slots one after another, as one inventory.
pub struct Combined<S: Stack, H: Handler<S>> {
    pub handlers: Vec<H>,
    phantom: std::marker::PhantomData<S>,
}

impl<S: Stack, H: Handler<S>> Combined<S, H> {
    pub fn new(handlers: Vec<H>) -> Self {
        Self { handlers, phantom: std::marker::PhantomData }
    }

    /// The handler and its own slot number that slot `slot` of the whole is
    /// (`getHandlerFromIndex`, `getSlotFromIndex`).
    pub fn locate(&self, slot: usize) -> Option<(usize, usize)> {
        let mut left = slot;
        for (index, handler) in self.handlers.iter().enumerate() {
            let slots = handler.slots();
            if left < slots {
                return Some((index, left));
            }
            left -= slots;
        }
        None
    }
}

impl<S: Stack, H: Handler<S>> Handler<S> for Combined<S, H> {
    fn slots(&self) -> usize {
        self.handlers.iter().map(Handler::slots).sum()
    }

    fn get(&self, slot: usize) -> Option<S> {
        let (index, own) = self.locate(slot)?;
        self.handlers[index].get(own)
    }

    fn set(&mut self, slot: usize, stack: Option<S>) {
        if let Some((index, own)) = self.locate(slot) {
            self.handlers[index].set(own, stack);
        }
    }

    fn slot_limit(&self, slot: usize) -> u32 {
        match self.locate(slot) {
            Some((index, own)) => self.handlers[index].slot_limit(own),
            None => 0,
        }
    }

    fn stack_max(&self, stack: &S) -> u32 {
        self.handlers.first().map_or(0, |handler| handler.stack_max(stack))
    }

    fn can_set(&self, slot: usize, stack: &S) -> bool {
        self.locate(slot).is_some_and(|(index, own)| self.handlers[index].can_set(own, stack))
    }

    fn can_insert(&self, slot: usize) -> bool {
        self.locate(slot).is_some_and(|(index, own)| self.handlers[index].can_insert(own))
    }

    fn can_extract(&self, slot: usize) -> bool {
        self.locate(slot).is_some_and(|(index, own)| self.handlers[index].can_extract(own))
    }

    fn changed(&mut self, slot: usize, before: Option<&S>, after: Option<&S>) {
        if let Some((index, own)) = self.locate(slot) {
            self.handlers[index].changed(own, before, after);
        }
    }

    fn filter(&self, slot: usize) -> Option<S> {
        let (index, own) = self.locate(slot)?;
        self.handlers[index].filter(own)
    }
}

/// `WrappedItemHandlerInsert`: a view that takes but gives nothing.
pub struct InsertOnly<H>(pub H);

impl<S: Stack, H: Handler<S>> Handler<S> for InsertOnly<H> {
    fn slots(&self) -> usize {
        self.0.slots()
    }
    fn get(&self, slot: usize) -> Option<S> {
        self.0.get(slot)
    }
    fn set(&mut self, slot: usize, stack: Option<S>) {
        self.0.set(slot, stack);
    }
    fn slot_limit(&self, slot: usize) -> u32 {
        self.0.slot_limit(slot)
    }
    fn stack_max(&self, stack: &S) -> u32 {
        self.0.stack_max(stack)
    }
    fn can_set(&self, slot: usize, stack: &S) -> bool {
        self.0.can_set(slot, stack)
    }
    fn can_extract(&self, _slot: usize) -> bool {
        false
    }
    fn changed(&mut self, slot: usize, before: Option<&S>, after: Option<&S>) {
        self.0.changed(slot, before, after);
    }
    fn filter(&self, slot: usize) -> Option<S> {
        self.0.filter(slot)
    }
}

/// `WrappedItemHandlerExtract`: a view that gives but takes nothing.
pub struct ExtractOnly<H>(pub H);

impl<S: Stack, H: Handler<S>> Handler<S> for ExtractOnly<H> {
    fn slots(&self) -> usize {
        self.0.slots()
    }
    fn get(&self, slot: usize) -> Option<S> {
        self.0.get(slot)
    }
    fn set(&mut self, slot: usize, stack: Option<S>) {
        self.0.set(slot, stack);
    }
    fn slot_limit(&self, slot: usize) -> u32 {
        self.0.slot_limit(slot)
    }
    fn stack_max(&self, stack: &S) -> u32 {
        self.0.stack_max(stack)
    }
    fn can_set(&self, slot: usize, stack: &S) -> bool {
        self.0.can_set(slot, stack)
    }
    fn can_insert(&self, _slot: usize) -> bool {
        false
    }
    fn changed(&mut self, slot: usize, before: Option<&S>, after: Option<&S>) {
        self.0.changed(slot, before, after);
    }
    fn filter(&self, slot: usize) -> Option<S> {
        self.0.filter(slot)
    }
}

/// `ItemHandlerManager.EnumAccess`: what a handler lets the outside world do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Not reachable from outside.
    None,
    /// Not reachable from outside, and its contents are not dropped when the block is broken
    /// (a filter's ghost items, which are "free").
    Phantom,
    Insert,
    Extract,
    /// Full interaction.
    Both,
}

impl Access {
    /// Whether anything may go in through this access.
    pub fn inserts(self) -> bool {
        matches!(self, Self::Insert | Self::Both)
    }

    /// Whether anything may come out through this access.
    pub fn extracts(self) -> bool {
        matches!(self, Self::Extract | Self::Both)
    }

    /// Whether the handler's contents are dropped when its block is broken.
    pub fn drops(self) -> bool {
        self != Self::Phantom
    }
}

/// `EnumPipePart`: a machine's centre and its six sides, by `Direction`'s number (down, up,
/// north, south, west, east).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Center,
    Side(u8),
}

impl Part {
    /// The part a `Direction` number names; none from above a cardinal number.
    pub fn from_side(side: u8) -> Option<Self> {
        (side < 6).then_some(Self::Side(side))
    }
}

struct Entry<S: Stack, H> {
    name: String,
    handler: H,
    access: Access,
    parts: Vec<Part>,
    phantom: std::marker::PhantomData<S>,
}

/// `ItemHandlerManager`: a machine's named handlers, each with what it lets the world do and
/// which parts of the machine reach it. The handlers themselves live wherever the machine keeps
/// them (a block entity's slots on the server); this is the layout that says who sees what.
pub struct Manager<S: Stack, H: Handler<S>> {
    entries: Vec<Entry<S, H>>,
}

impl<S: Stack, H: Handler<S>> Default for Manager<S, H> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<S: Stack, H: Handler<S>> Manager<S, H> {
    pub fn new() -> Self {
        Self::default()
    }

    /// `addInvHandler(key, handler, access, parts)`: no parts means the centre alone.
    pub fn add(&mut self, name: &str, handler: H, access: Access, parts: &[Part]) -> &mut H {
        let parts = if parts.is_empty() { vec![Part::Center] } else { parts.to_vec() };
        self.entries.push(Entry { name: name.to_owned(), handler, access, parts, phantom: std::marker::PhantomData });
        &mut self.entries.last_mut().expect("the handler just added").handler
    }

    /// The handler registered under `name`.
    pub fn handler(&self, name: &str) -> Option<&H> {
        self.entries.iter().find(|entry| entry.name == name).map(|entry| &entry.handler)
    }

    /// The handler registered under `name`, to change.
    pub fn handler_mut(&mut self, name: &str) -> Option<&mut H> {
        self.entries.iter_mut().find(|entry| entry.name == name).map(|entry| &mut entry.handler)
    }

    /// Every handler's contents, as the block's drops (`addDrops`: all but the phantoms).
    pub fn drops(&self, to_drop: &mut Vec<S>) {
        for entry in self.entries.iter().filter(|entry| entry.access.drops()) {
            add_all(&entry.handler, to_drop);
        }
    }

    /// What the machine's `part` reaches: the handlers registered for it that let anything
    /// through, one after another, each with its own access (`Wrapper.genWrapper`).
    pub fn view(&mut self, part: Part) -> View<'_, S, H> {
        let mut handlers = Vec::new();
        for entry in self.entries.iter_mut() {
            if entry.parts.contains(&part) && (entry.access.inserts() || entry.access.extracts()) {
                handlers.push((&mut entry.handler, entry.access));
            }
        }
        View::new(handlers)
    }
}

/// What one part of a machine reaches: its handlers' slots in a row, each keeping its own
/// access, so a slot of an insert-only handler gives nothing and takes.
pub struct View<'a, S: Stack, H> {
    handlers: Vec<(&'a mut H, Access)>,
    /// Where each handler's slots start.
    starts: Vec<usize>,
    slots: usize,
    phantom: std::marker::PhantomData<S>,
}

impl<'a, S: Stack, H: Handler<S>> View<'a, S, H> {
    fn new(handlers: Vec<(&'a mut H, Access)>) -> Self {
        let mut starts = Vec::with_capacity(handlers.len());
        let mut slots = 0;
        for (handler, _) in &handlers {
            starts.push(slots);
            slots += handler.slots();
        }
        Self { handlers, starts, slots, phantom: std::marker::PhantomData }
    }

    fn locate(&self, slot: usize) -> Option<(usize, usize)> {
        let index = self.starts.iter().rposition(|start| *start <= slot)?;
        (slot < self.slots).then(|| (index, slot - self.starts[index]))
    }
}

impl<S: Stack, H: Handler<S>> Handler<S> for View<'_, S, H> {
    fn slots(&self) -> usize {
        self.slots
    }

    fn get(&self, slot: usize) -> Option<S> {
        let (index, own) = self.locate(slot)?;
        self.handlers[index].0.get(own)
    }

    fn set(&mut self, slot: usize, stack: Option<S>) {
        if let Some((index, own)) = self.locate(slot) {
            self.handlers[index].0.set(own, stack);
        }
    }

    fn slot_limit(&self, slot: usize) -> u32 {
        match self.locate(slot) {
            Some((index, own)) => self.handlers[index].0.slot_limit(own),
            None => 0,
        }
    }

    fn stack_max(&self, stack: &S) -> u32 {
        self.handlers.first().map_or(0, |(handler, _)| handler.stack_max(stack))
    }

    fn can_set(&self, slot: usize, stack: &S) -> bool {
        self.locate(slot).is_some_and(|(index, own)| self.handlers[index].0.can_set(own, stack))
    }

    fn can_insert(&self, slot: usize) -> bool {
        self.locate(slot).is_some_and(|(index, own)| self.handlers[index].1.inserts() && self.handlers[index].0.can_insert(own))
    }

    fn can_extract(&self, slot: usize) -> bool {
        self.locate(slot).is_some_and(|(index, own)| self.handlers[index].1.extracts() && self.handlers[index].0.can_extract(own))
    }

    fn changed(&mut self, slot: usize, before: Option<&S>, after: Option<&S>) {
        if let Some((index, own)) = self.locate(slot) {
            self.handlers[index].0.changed(own, before, after);
        }
    }

    fn filter(&self, slot: usize) -> Option<S> {
        let (index, own) = self.locate(slot)?;
        self.handlers[index].0.filter(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::filter::All;
    use crate::inventory::stack::fixture::TestStack;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn max(stack: &TestStack) -> u32 {
        stack.max
    }

    fn simple(size: usize) -> Simple<TestStack> {
        Simple::new(size, max)
    }

    fn filled(stacks: &[Option<TestStack>]) -> Simple<TestStack> {
        let mut handler = simple(stacks.len());
        handler.stacks = stacks.to_vec();
        handler
    }

    #[test]
    fn an_empty_slot_takes_a_stack_up_to_the_smaller_of_its_two_limits() {
        let mut handler = simple(2);
        // A stack of 64 into an empty slot: all of it.
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 64), false), None);
        assert_eq!(handler.get(0), Some(TestStack::new(1, 64)));
        // 100 into an empty slot of a 64 stack: 64 go in, 36 come back.
        let left = insert_item(&mut handler, 1, TestStack::new(1, 100), false);
        assert_eq!(left, Some(TestStack::new(1, 36)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 64)));
        // An item that stacks to 16, and a slot limited to 10.
        let mut limited = simple(1);
        limited.set_limited(10);
        assert_eq!(insert_item(&mut limited, 0, TestStack::sized(2, 16, 16), false), Some(TestStack::sized(2, 6, 16)));
        assert_eq!(limited.get(0), Some(TestStack::sized(2, 10, 16)));
        // A slot out of range takes nothing.
        assert_eq!(insert_item(&mut handler, 5, TestStack::new(1, 1), false), Some(TestStack::new(1, 1)));
    }

    #[test]
    fn a_slot_merges_only_the_same_item_with_the_same_components() {
        let mut handler = filled(&[Some(TestStack::new(1, 60)), Some(TestStack::with_data(1, 5, 7))]);
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 10), false), Some(TestStack::new(1, 6)));
        assert_eq!(handler.get(0), Some(TestStack::new(1, 64)));
        assert_eq!(insert_item(&mut handler, 1, TestStack::new(1, 1), false), Some(TestStack::new(1, 1)), "another component");
        assert_eq!(insert_item(&mut handler, 1, TestStack::new(2, 1), false), Some(TestStack::new(2, 1)), "another item");
        assert_eq!(handler.get(1), Some(TestStack::with_data(1, 5, 7)));
        // Exactly up to the limit goes in whole.
        assert_eq!(insert_item(&mut handler, 1, TestStack::with_data(1, 59, 7), false), None);
        assert_eq!(handler.get(1), Some(TestStack::with_data(1, 64, 7)));
        // A full slot takes nothing.
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 1), false), Some(TestStack::new(1, 1)));
    }


    #[test]
    fn simulating_writes_nothing_and_the_callback_sees_before_and_after() {
        let seen: Rc<RefCell<Vec<(usize, Option<TestStack>, Option<TestStack>)>>> = Rc::new(RefCell::new(Vec::new()));
        let mut handler = filled(&[Some(TestStack::new(1, 60))]);
        let log = seen.clone();
        handler.set_callback(move |slot, before, after| log.borrow_mut().push((slot, before.cloned(), after.cloned())));
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 10), true), Some(TestStack::new(1, 6)));
        assert_eq!(handler.get(0), Some(TestStack::new(1, 60)));
        assert!(seen.borrow().is_empty());
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 10), false), Some(TestStack::new(1, 6)));
        assert_eq!(*seen.borrow(), vec![(0, Some(TestStack::new(1, 60)), Some(TestStack::new(1, 64)))]);
        // A write of the whole slot tells the callback too.
        set_stack(&mut handler, 0, None);
        assert_eq!(seen.borrow().len(), 2);
        assert_eq!(seen.borrow()[1], (0, Some(TestStack::new(1, 64)), None));
    }

    #[test]
    fn the_checker_refuses_what_it_does_not_want() {
        let mut handler = simple(2);
        handler.set_checker(|slot, stack| slot == 0 && stack.item == 1);
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(2, 1), false), Some(TestStack::new(2, 1)));
        assert_eq!(insert_item(&mut handler, 1, TestStack::new(1, 1), false), Some(TestStack::new(1, 1)));
        assert_eq!(handler.get(0), None);
        assert_eq!(handler.get(1), None);
        // A checker that refuses what the slot already holds stops the insert too (canSet(slot, current)).
        let mut strict = filled(&[Some(TestStack::new(1, 5))]);
        strict.set_checker(|_, stack| stack.item == 2);
        assert_eq!(insert_item(&mut strict, 0, TestStack::new(2, 1), false), Some(TestStack::new(2, 1)));
        assert_eq!(strict.get(0), Some(TestStack::new(1, 5)));
    }

    #[test]
    fn a_zero_limit_takes_nothing_and_empties_nothing() {
        let mut handler = simple(1);
        handler.set_limited(0);
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 5), false), Some(TestStack::new(1, 5)));
        assert_eq!(handler.get(0), None);
        set_stack(&mut handler, 0, Some(TestStack::new(1, 5)));
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 5), false), Some(TestStack::new(1, 5)));
        assert_eq!(handler.get(0), Some(TestStack::new(1, 5)), "BCCE would have emptied the slot here");
    }


    #[test]
    fn extracting_takes_what_is_there_up_to_the_amount() {
        let mut handler = filled(&[Some(TestStack::new(1, 5)), Some(TestStack::new(1, 64)), None]);
        // Fewer than asked: the whole slot, and the slot is empty afterwards.
        assert_eq!(extract_item(&mut handler, 0, 10, false), Some(TestStack::new(1, 5)));
        assert_eq!(handler.get(0), None);
        assert_eq!(extract_item(&mut handler, 1, 10, true), Some(TestStack::new(1, 10)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 64)), "simulated");
        assert_eq!(extract_item(&mut handler, 1, 10, false), Some(TestStack::new(1, 10)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 54)));
        assert_eq!(extract_item(&mut handler, 1, 54, false), Some(TestStack::new(1, 54)));
        assert_eq!(handler.get(1), None);
        assert_eq!(extract_item(&mut handler, 2, 1, false), None, "an empty slot");
        assert_eq!(extract_item(&mut handler, 1, 1, false), None);
        assert_eq!(extract_item(&mut handler, 1, 0, false), None, "nothing asked");
    }

    #[test]
    fn a_filtered_extract_needs_the_filter_and_the_minimum() {
        let mut handler = filled(&[Some(TestStack::new(1, 3)), Some(TestStack::new(1, 20)), Some(TestStack::with_data(1, 20, 7))]);
        let plain = crate::inventory::filter::SameItem(TestStack::new(1, 1));
        // Three is under the minimum of five.
        assert_eq!(extract_filtered(&mut handler, 0, &plain, 5, 10, true), None);
        assert_eq!(extract_filtered(&mut handler, 1, &plain, 5, 10, true), Some(TestStack::new(1, 10)));
        assert_eq!(extract_filtered(&mut handler, 1, &plain, 5, 10, false), Some(TestStack::new(1, 10)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 10)));
        // The minimum of zero counts as one; a maximum under the minimum takes nothing.
        assert_eq!(extract_filtered(&mut handler, 1, &plain, 0, 1, true), Some(TestStack::new(1, 1)));
        assert_eq!(extract_filtered(&mut handler, 1, &plain, 5, 4, true), None);
        // Another component is another item to the filter.
        assert_eq!(extract_filtered(&mut handler, 2, &plain, 1, 1, true), None);
        assert_eq!(extract_filtered(&mut handler, 2, &All, 1, 64, false), Some(TestStack::with_data(1, 20, 7)));
        assert_eq!(handler.get(2), None);
    }


    #[test]
    fn any_amount_fills_the_slots_that_hold_something_first() {
        let mut handler = filled(&[Some(TestStack::new(1, 60)), None, Some(TestStack::with_data(1, 64, 7))]);
        let left = insert_any(&mut handler, TestStack::new(1, 100), false);
        // 4 topped up slot 0 and 64 filled the empty slot 1; the 32 that nothing else takes come back.
        assert_eq!(left, Some(TestStack::new(1, 32)));
        assert_eq!(handler.get(0), Some(TestStack::new(1, 64)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 64)));
        assert_eq!(handler.get(2), Some(TestStack::with_data(1, 64, 7)));
        // What is left goes to the empty slots, in order.
        let mut handler = filled(&[Some(TestStack::new(1, 64)), None, None]);
        assert_eq!(insert_any(&mut handler, TestStack::new(1, 70), false), None);
        assert_eq!(handler.get(1), Some(TestStack::new(1, 64)));
        assert_eq!(handler.get(2), Some(TestStack::new(1, 6)));
        // Nothing fits: it all comes back.
        let mut full = filled(&[Some(TestStack::new(1, 64)), Some(TestStack::new(1, 64))]);
        assert_eq!(insert_any(&mut full, TestStack::new(1, 1), true), Some(TestStack::new(1, 1)));
    }

    #[test]
    fn all_at_once_takes_everything_or_nothing() {
        let mut handler = filled(&[Some(TestStack::new(1, 60)), None]);
        // 68 fits: 4 on top of slot 0 and 64 in slot 1, and only then is anything written.
        assert_eq!(insert_all_at_once(&mut handler, TestStack::new(1, 68), true), None);
        assert_eq!(handler.get(0), Some(TestStack::new(1, 60)), "simulated");
        assert_eq!(insert_all_at_once(&mut handler, TestStack::new(1, 68), false), None);
        assert_eq!(handler.get(0), Some(TestStack::new(1, 64)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 64)));
        // 69 does not fit: nothing is written and all of it comes back.
        let mut handler = filled(&[Some(TestStack::new(1, 60)), None]);
        assert_eq!(insert_all_at_once(&mut handler, TestStack::new(1, 69), false), Some(TestStack::new(1, 69)));
        assert_eq!(handler.get(0), Some(TestStack::new(1, 60)));
        assert_eq!(handler.get(1), None);
        // A list: each stack on its own, what is left of each comes back.
        let left = insert_list(&mut handler, vec![TestStack::new(1, 10), TestStack::new(2, 100)], false);
        assert_eq!(left, vec![TestStack::new(2, 100)]);
        assert_eq!(handler.get(0), Some(TestStack::new(1, 64)));
        assert_eq!(handler.get(1), Some(TestStack::new(1, 6)));
    }


    #[test]
    fn a_take_needs_the_minimum_of_one_kind() {
        let mut handler = filled(&[
            Some(TestStack::new(1, 3)),
            Some(TestStack::with_data(1, 20, 7)),
            Some(TestStack::new(1, 4)),
            Some(TestStack::new(2, 50)),
        ]);
        let plain = crate::inventory::filter::SameItem(TestStack::new(1, 1));
        // Seven of the plain item: under the minimum of eight, nothing is taken, and nothing was.
        assert_eq!(extract_any(&mut handler, &plain, 8, 20, false), None);
        assert_eq!(handler.get(0), Some(TestStack::new(1, 3)));
        assert_eq!(handler.get(2), Some(TestStack::new(1, 4)));
        // Exactly the minimum, across both slots.
        assert_eq!(extract_any(&mut handler, &plain, 7, 20, true), Some(TestStack::new(1, 7)));
        assert_eq!(handler.get(0), Some(TestStack::new(1, 3)));
        assert_eq!(extract_any(&mut handler, &plain, 7, 20, false), Some(TestStack::new(1, 7)));
        assert_eq!(handler.get(0), None);
        assert_eq!(handler.get(2), None);
        // A minimum of zero is one; a maximum under it takes nothing.
        assert_eq!(extract_any(&mut handler, &plain, 0, 0, false), None);
        assert_eq!(extract_any(&mut handler, &All, 1, 20, false), Some(TestStack::with_data(1, 20, 7)), "the first slot that holds something");
        assert_eq!(handler.get(1), None);
        assert_eq!(handler.get(3), Some(TestStack::new(2, 50)));
    }

    #[test]
    fn a_filtered_handler_takes_what_its_filter_slots_hold() {
        let mut handler = Filtered::new(3, max, false);
        handler.filters = vec![Some(TestStack::new(1, 1)), None, Some(TestStack::with_data(2, 1, 7))];
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(1, 5), false), None);
        assert_eq!(insert_item(&mut handler, 0, TestStack::new(2, 5), false), Some(TestStack::new(2, 5)));
        assert_eq!(insert_item(&mut handler, 1, TestStack::new(1, 5), false), Some(TestStack::new(1, 5)), "an empty filter slot takes nothing");
        assert_eq!(handler.slot_limit(1), 0);
        assert_eq!(insert_item(&mut handler, 2, TestStack::with_data(2, 5, 7), false), None);
        assert_eq!(insert_item(&mut handler, 2, TestStack::new(2, 5), false), Some(TestStack::new(2, 5)));
        // The filter of a slot that holds something is what it holds.
        assert_eq!(handler.filter(0), Some(TestStack::new(1, 5)));
        assert_eq!(handler.filter(1), None);
        assert_eq!(handler.filter(2), Some(TestStack::with_data(2, 5, 7)), "what the slot holds, not its filter slot");
        // With an empty filter slot taking anything.
        let mut anything = Filtered::new(2, max, true);
        anything.filters = vec![Some(TestStack::new(1, 1)), None];
        assert_eq!(insert_item(&mut anything, 1, TestStack::new(2, 5), false), None);
        assert_eq!(anything.slot_limit(1), 64);
    }


    #[test]
    fn combined_slots_follow_each_other() {
        let mut combined = Combined::new(vec![filled(&[Some(TestStack::new(1, 5))]), simple(2)]);
        assert_eq!(combined.slots(), 3);
        assert_eq!(combined.locate(1), Some((1, 0)));
        assert_eq!(combined.locate(3), None);
        assert_eq!(combined.get(0), Some(TestStack::new(1, 5)));
        assert_eq!(insert_item(&mut combined, 2, TestStack::new(2, 3), false), None);
        assert_eq!(combined.handlers[1].get(1), Some(TestStack::new(2, 3)));
        assert_eq!(extract_item(&mut combined, 2, 3, false), Some(TestStack::new(2, 3)));
        assert_eq!(combined.get(2), None);
    }

    #[test]
    fn the_wrappers_take_or_give() {
        let mut insert_only = InsertOnly(filled(&[Some(TestStack::new(1, 5))]));
        assert_eq!(insert_item(&mut insert_only, 0, TestStack::new(1, 1), false), None);
        assert_eq!(extract_item(&mut insert_only, 0, 1, false), None);
        assert_eq!(extract_filtered(&mut insert_only, 0, &All, 1, 1, false), None);
        assert_eq!(insert_only.0.get(0), Some(TestStack::new(1, 6)));

        let mut extract_only = ExtractOnly(filled(&[Some(TestStack::new(1, 5))]));
        assert_eq!(insert_item(&mut extract_only, 0, TestStack::new(1, 1), false), Some(TestStack::new(1, 1)));
        assert_eq!(extract_item(&mut extract_only, 0, 2, false), Some(TestStack::new(1, 2)));
        assert_eq!(extract_only.0.get(0), Some(TestStack::new(1, 3)));
    }


    #[test]
    fn a_manager_gives_each_part_the_handlers_it_registers() {
        let mut manager: Manager<TestStack, Simple<TestStack>> = Manager::new();
        manager.add("input", filled(&[Some(TestStack::new(1, 10))]), Access::Insert, &[Part::Side(0), Part::Side(1)]);
        manager.add("output", filled(&[Some(TestStack::new(2, 10))]), Access::Extract, &[Part::Side(0)]);
        manager.add("fuel", filled(&[Some(TestStack::new(3, 10))]), Access::Both, &[]);
        manager.add("ghost", filled(&[Some(TestStack::new(4, 1))]), Access::Phantom, &[Part::Center]);
        manager.add("private", filled(&[Some(TestStack::new(5, 1))]), Access::None, &[Part::Center]);

        // No parts means the centre. The input is not on it: the fuel alone.
        assert_eq!(manager.view(Part::Center).slots(), 1);
        // The north side (side 2) reaches nothing.
        assert_eq!(manager.view(Part::Side(2)).slots(), 0);
        // Down: the input, then the output.
        let mut down = manager.view(Part::Side(0));
        assert_eq!(down.slots(), 2);
        assert_eq!(down.get(0), Some(TestStack::new(1, 10)));
        assert_eq!(down.get(1), Some(TestStack::new(2, 10)));
        assert_eq!(insert_item(&mut down, 0, TestStack::new(1, 5), false), None, "the input takes");
        assert_eq!(insert_item(&mut down, 1, TestStack::new(2, 5), false), Some(TestStack::new(2, 5)), "the output does not");
        assert_eq!(extract_item(&mut down, 0, 1, false), None, "the input gives nothing");
        assert_eq!(extract_item(&mut down, 1, 4, false), Some(TestStack::new(2, 4)));
        drop(down);

        // Up: the input alone.
        let mut up = manager.view(Part::Side(1));
        assert_eq!(up.slots(), 1);
        assert_eq!(insert_item(&mut up, 0, TestStack::new(1, 1), false), None);
        drop(up);

        // The centre's fuel takes and gives.
        let mut center = manager.view(Part::Center);
        assert_eq!(insert_item(&mut center, 0, TestStack::new(3, 1), false), None);
        assert_eq!(extract_item(&mut center, 0, 1, false), Some(TestStack::new(3, 1)));

        // Nothing of the private or the phantom handler is seen. The private one's content is still dropped and
        // the phantom's is not (BCCE: every handler but a phantom goes into handlersToDrop).
        let mut drops = Vec::new();
        manager.drops(&mut drops);
        assert_eq!(drops.len(), 4);
        assert!(drops.iter().all(|stack| stack.item != 4));
        assert!(drops.iter().any(|stack| stack.item == 5));
        assert_eq!(manager.handler("fuel").map(|handler| handler.get(0)), Some(Some(TestStack::new(3, 10))));
        assert!(manager.handler("missing").is_none());
    }
}
