//! The host side of the inventories: Horizon's `ItemStack` as the pure modules' `Stack`, a block
//! entity's own slots as a `Handler` (`BeView`), any block's items as a `Transactor`
//! (`CapTransactor` over `ITEMS`, `StorageTransactor` over `STORAGE`), and the capability a
//! machine answers for its own block entity (`SidedItems`). `docs/wp02.md` says how a machine
//! uses them.
//!
//! Nothing here keeps an inventory in the mod's memory. A machine's items are the block entity's
//! own item slots, read and written through the host in the transaction of the call, so an
//! abort puts back what a move wrote. The only thing in memory is a view's layout: which of the
//! block entity's slots a part of the machine reaches, and what it may do with them.

use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use mod_api::*;

use crate::inventory::filter::{Fuel, StackFilter};
use crate::inventory::handler::{
    Access, Handler, Part, extract_any, extract_item, insert_all_at_once, insert_any, insert_item, insert_list,
};
use crate::inventory::stack::{Damage, Stack, can_merge};
use crate::inventory::transactor::{Transactor, move_items};
use crate::util::Pos;

thread_local! {
    /// How many calls into the host this thread has made: each of them crosses the wire, and a
    /// callback has about a hundred milliseconds for all of them together.
    static CROSSINGS: Cell<u32> = const { Cell::new(0) };
}

/// Counts one call into the host.
fn crossed() {
    CROSSINGS.with(|count| count.set(count.get().wrapping_add(1)));
}

/// How many calls into the host were counted since the last reset_crossings.
pub fn crossings() -> u32 {
    CROSSINGS.with(Cell::get)
}

/// Starts the count again.
pub fn reset_crossings() {
    CROSSINGS.with(|count| count.set(0));
}

impl Stack for ItemStack {
    fn count(&self) -> u32 {
        ItemStack::count(self)
    }

    fn with_count(&self, count: u32) -> Option<Self> {
        let mut stack = self.clone();
        stack.set_count(count).ok()?;
        (count > 0).then_some(stack)
    }

    fn same_item(&self, other: &Self) -> bool {
        self.is_stackable_with(other)
    }

    /// `ItemResource` hashes by the item, its damage and its component patch, the count apart:
    /// the same hash the game's own stores key their kinds by.
    fn identity_hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        ItemResource::of(self).hash(&mut hasher);
        hasher.finish()
    }

    /// `ItemStack.isSameItem`: the same item, whatever its components.
    fn same_kind(&self, other: &Self) -> bool {
        ItemStack::same_item(self, other)
    }
}

/// `ItemStack.isDamageableItem` and `getDamageValue` for a stack: how much damage it has taken,
/// or none for an item that cannot be damaged. This is what `StackUtil.isMatchingItem` asks
/// about, and what `ArrayStackOrList` is made of.
pub fn damage_of(host: &dyn Host, stack: &ItemStack) -> Option<u32> {
    ItemResource::of(stack).damageable(host).then(|| stack.damage())
}

/// `StackFilter.FUEL`: whether the stack burns. BCCE asks `ItemStack.getBurnTime(null) > 0`;
/// Horizon answers the cooking-fuel burn time in ticks (`item_burn_time`).
pub fn is_fuel(host: &dyn Host, stack: &ItemStack) -> bool {
    host.item_burn_time(stack.item()).is_some_and(|ticks| ticks > 0)
}

/// `StackFilter.FUEL` as the game's answer gives it, for a machine that moves items with the
/// shared host. It borrows the host only while it answers, so it is safe between the calls a
/// move makes into its two ends.
pub fn fuel(shared: Shared<'_>) -> Fuel<impl Fn(&ItemStack) -> bool + '_> {
    Fuel(move |stack: &ItemStack| {
        let borrow = shared.borrow();
        is_fuel(&**borrow, stack)
    })
}

/// What the game answers about damage, for `ArrayStackOrList` and `StackUtil.isMatchingItem`.
pub fn damage(shared: Shared<'_>) -> impl Damage<ItemStack> + '_ {
    move |stack: &ItemStack| {
        let borrow = shared.borrow();
        damage_of(&**borrow, stack)
    }
}

/// The host both ends of a move share: a move holds two inventories at once, and each of them
/// is given the host for every call it makes. Nothing may hold a borrow of it across a call
/// into a filter or into the other end, which is what `move_items` does.
pub type Shared<'a> = Rc<RefCell<&'a mut dyn ServerHost>>;

/// Which of a block entity's slots a view reaches: the block entity's slot and the handler it
/// belongs to, for each slot of the view.
pub type SlotMap = Rc<Vec<(usize, &'static HandlerSpec)>>;

/// What a filter slot says about the slots it filters (`ItemHandlerFiltered`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    /// The block entity's slot holding the item the filtered slots take.
    pub slot: usize,
    /// Whether an empty filter slot takes anything (`emptyIsAnything`).
    pub empty_is_anything: bool,
}

/// One of a machine's handlers (`ItemHandlerManager.addInvHandler`): a run of the block entity's
/// slots, what the world may do with it, and which parts of the machine reach it.
#[derive(Clone, Copy, Debug)]
pub struct HandlerSpec {
    /// Its name, as the machine's own code asks for it.
    pub name: &'static str,
    /// Its first slot of the block entity's own.
    pub first: usize,
    /// How many slots it has.
    pub slots: usize,
    /// What the world may do with it (`EnumAccess`).
    pub access: Access,
    /// Which parts reach it; none means the centre alone (`EnumPipePart.CENTER`).
    pub parts: &'static [Part],
    /// The most one slot holds (`setLimitedInsertor`); `u32::MAX` for the item's own maximum.
    pub limit: u32,
    /// The filter slots, where it is an `ItemHandlerFiltered`.
    pub filter: Option<Filter>,
}

/// A machine's handlers, and how many slots its block entity has.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// How many slots the block entity's container declares.
    pub slots: usize,
    pub handlers: &'static [HandlerSpec],
}

impl Layout {
    /// What `part` reaches: every handler registered for it that lets anything through, its
    /// slots in a row (`ItemHandlerManager.Wrapper.genWrapper`). A part that reaches nothing
    /// has no slots, which is what its `ITEMS` capability then answers with.
    pub fn view(&self, part: Part) -> SlotMap {
        let mut map = Vec::new();
        for spec in self.handlers {
            let reached = if spec.parts.is_empty() { part == Part::Center } else { spec.parts.contains(&part) };
            if reached && (spec.access.inserts() || spec.access.extracts()) {
                map.extend((0..spec.slots).map(|offset| (spec.first + offset, spec)));
            }
        }
        Rc::new(map)
    }

    /// Every slot of the block entity, whatever its handler lets the world do: what the
    /// machine's own code works on.
    pub fn whole(&self) -> SlotMap {
        let map = self.handlers.iter().flat_map(|spec| (0..spec.slots).map(move |offset| (spec.first + offset, spec))).collect();
        Rc::new(map)
    }

    /// The container the block declares (`Registrar::block_container`): the slot count the
    /// game keeps, and the slots a hopper takes from and puts into on each side.
    pub fn container(&self) -> ModContainer {
        let all: Vec<usize> = (0..self.slots).collect();
        ModContainer {
            slots: self.slots,
            faces: std::array::from_fn(|_| all.clone()),
            inputs: self.slots_of(|spec| spec.access.inserts()),
            outputs: self.slots_of(|spec| spec.access.extracts()),
            menu: None,
        }
    }

    fn slots_of(&self, takes: impl Fn(&HandlerSpec) -> bool) -> Vec<usize> {
        self.handlers.iter().filter(|spec| takes(spec)).flat_map(|spec| spec.first..spec.first + spec.slots).collect()
    }
}

/// What a move tells two ends apart by (`IItemTransactor.backingIdentity`): the level and
/// position of the inventory behind every wrapper and sided view, so that a move never goes
/// from an inventory into itself.
pub fn identity_of(level: LevelRef, pos: Pos) -> usize {
    let mut hasher = DefaultHasher::new();
    level.hash(&mut hasher);
    pos.hash(&mut hasher);
    hasher.finish() as usize
}

/// The most one stack of `stack` holds by its own `minecraft:max_stack_size` component, where it
/// has one that is above zero.
fn own_max(stack: &ItemStack) -> Option<u32> {
    let patch = stack.components().map(|components| components.as_nbt())?;
    match patch.get(&"minecraft:max_stack_size".into()) {
        Some(Tag::Int(max)) if *max > 0 => Some(*max as u32),
        _ => None,
    }
}

/// `Item.getDefaultMaxStackSize` for an item, as the game says.
fn item_max(host: &dyn ServerHost, item: ItemKey) -> u32 {
    crossed();
    host.max_stack_size(item).unwrap_or(64)
}

/// How many of `stack` one slot holds: the stack's own `minecraft:max_stack_size` component
/// where it has one, else the item's (`Item.getDefaultMaxStackSize`). The game checks the same
/// limit when a slot is written.
pub fn stack_max_of(host: &dyn ServerHost, stack: &ItemStack) -> u32 {
    own_max(stack).unwrap_or_else(|| item_max(host, stack.item())).max(1)
}

/// The part of a machine a capability lookup was made through: the side it names, or the
/// centre for no side.
pub fn part_of(side: Option<Direction>) -> Part {
    match side.and_then(|direction| Direction::ALL.iter().position(|known| *known == direction)) {
        Some(index) => Part::Side(index as u8),
        None => Part::Center,
    }
}

/// A block entity's own slots, as one part of a machine reaches them (`ItemHandlerManager`'s
/// wrapper for that part) or all of them. Every read and write goes to the block entity through
/// the host, in the transaction `tx` where there is one.
pub struct BeView<'a> {
    host: Shared<'a>,
    tx: Option<&'a Transaction>,
    entity: BlockEntityRef,
    layout: &'static Layout,
    /// How many of the block entity's slots its item list holds right now. A list that was
    /// reloaded from NBT is only as long as its last occupied slot, until a tick pads it
    /// (`gui::menu`), so a slot past the end reads empty and takes nothing.
    present: usize,
    /// The handle no longer names a loaded block entity.
    stale: bool,
    map: SlotMap,
    identity: usize,
    /// Set when the game refused a write the rules allowed: the caller must end its
    /// transaction without a commit.
    failed: bool,
    dirty: bool,
    /// What each of the block entity's slots held when it was last read or written here. A
    /// callback asks for the same slots again and again (every scan of a move), and each ask
    /// would cross the wire.
    held: RefCell<Vec<Option<Option<ItemStack>>>>,
    /// The most one stack of an item holds, as the game said.
    maxes: RefCell<Vec<(ItemKey, u32)>>,
}

impl<'a> BeView<'a> {
    /// The view of the machine at `pos` over the slots `map` names, read and written with
    /// `host` in `tx`. None where no block entity stands there.
    pub fn new(
        host: &'a mut dyn ServerHost,
        tx: Option<&'a Transaction>,
        level: LevelRef,
        pos: Pos,
        layout: &'static Layout,
        map: SlotMap,
    ) -> Option<Self> {
        Self::shared(Rc::new(RefCell::new(host)), tx, level, pos, layout, map)
    }

    /// The same, for one of the two ends of a move, which share the host.
    pub fn shared(host: Shared<'a>, tx: Option<&'a Transaction>, level: LevelRef, pos: Pos, layout: &'static Layout, map: SlotMap) -> Option<Self> {
        let (entity, present, stale) = {
            let borrow = host.borrow();
            crossed();
            let entity = borrow.block_entity(level, pos)?;
            crossed();
            let (present, stale) = match entity.item_slot(&**borrow, layout.slots.saturating_sub(1) as u32) {
                Ok(_) => (layout.slots, false),
                Err(BlockEntityItemError::SlotOutOfBounds { slots, .. }) => (slots as usize, false),
                Err(_) => (0, true),
            };
            if present < layout.slots {
                // The list is short: its next tick answers `Changed` and the game pads it.
                crate::gui::menu::reloaded(&**borrow, level, pos);
            }
            (entity, present, stale)
        };
        Some(Self {
            host,
            tx,
            entity,
            layout,
            present,
            stale,
            map,
            identity: identity_of(level, pos),
            failed: false,
            dirty: false,
            held: RefCell::new(vec![None; layout.slots]),
            maxes: RefCell::new(Vec::new()),
        })
    }

    /// How many of the block entity's slots its item list holds right now.
    pub fn present(&self) -> usize {
        self.present
    }

    /// The machine's layout.
    pub fn layout(&self) -> &'static Layout {
        self.layout
    }

    /// The block entity's slot behind slot `slot` of the view.
    pub fn block_entity_slot(&self, slot: usize) -> Option<usize> {
        self.map.get(slot).map(|(be, _)| *be)
    }

    /// The handler slot `slot` belongs to.
    pub fn spec(&self, slot: usize) -> Option<&'static HandlerSpec> {
        self.map.get(slot).map(|(_, spec)| *spec)
    }

    /// Whether the game refused a write the rules allowed.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Tells the game the block entity changed (`BlockEntity.setChanged`), when a slot was
    /// written. A notification is not undone by ending a transaction without a commit.
    pub fn flush(&mut self) {
        if self.dirty {
            self.dirty = false;
            let mut borrow = self.host.borrow_mut();
            crossed();
            let _ = self.entity.set_changed(&mut **borrow);
        }
    }

    fn read(&self, be: usize) -> Option<ItemStack> {
        if be >= self.present || self.stale {
            return None;
        }
        if let Some(held) = self.held.borrow().get(be).and_then(Option::as_ref) {
            return held.clone();
        }
        let read = {
            let borrow = self.host.borrow();
            crossed();
            self.entity.item_slot(&**borrow, be as u32).ok().flatten()
        };
        if let Some(slot) = self.held.borrow_mut().get_mut(be) {
            *slot = Some(read.clone());
        }
        read
    }

    fn write(&mut self, be: usize, stack: Option<ItemStack>) {
        let Some(tx) = self.tx else {
            self.failed = true;
            return;
        };
        if be >= self.present || self.stale {
            self.failed = true;
            return;
        }
        let written = {
            let mut borrow = self.host.borrow_mut();
            crossed();
            self.entity.set_item_slot(&mut **borrow, tx, be as u32, stack.clone()).is_ok()
        };
        if !written {
            self.failed = true;
            return;
        }
        if let Some(slot) = self.held.borrow_mut().get_mut(be) {
            *slot = Some(stack);
        }
    }
}

impl Handler<ItemStack> for BeView<'_> {
    fn slots(&self) -> usize {
        self.map.len()
    }

    fn get(&self, slot: usize) -> Option<ItemStack> {
        self.read(self.map.get(slot)?.0)
    }

    fn set(&mut self, slot: usize, stack: Option<ItemStack>) {
        let Some((be, _)) = self.map.get(slot).copied() else { return };
        self.write(be, stack);
    }

    fn slot_limit(&self, slot: usize) -> u32 {
        self.spec(slot).map_or(0, |spec| spec.limit)
    }

    fn stack_max(&self, stack: &ItemStack) -> u32 {
        if let Some(own) = own_max(stack) {
            return own.max(1);
        }
        let item = stack.item();
        if let Some((_, max)) = self.maxes.borrow().iter().find(|(known, _)| *known == item) {
            return *max;
        }
        let max = {
            let borrow = self.host.borrow();
            item_max(&**borrow, item)
        };
        self.maxes.borrow_mut().push((item, max.max(1)));
        max.max(1)
    }

    fn can_set(&self, slot: usize, stack: &ItemStack) -> bool {
        let Some((be, spec)) = self.map.get(slot) else { return false };
        if *be >= self.present || self.stale {
            return false;
        }
        // The filter slot of the same number in the filter handler (§ItemHandlerFiltered§).
        match spec.filter {
            None => true,
            Some(filter) => match self.read(filter.slot + be.saturating_sub(spec.first)) {
                None => filter.empty_is_anything,
                Some(wanted) => can_merge(stack, &wanted),
            },
        }
    }

    fn can_insert(&self, slot: usize) -> bool {
        self.spec(slot).is_some_and(|spec| spec.access.inserts())
    }

    fn can_extract(&self, slot: usize) -> bool {
        self.spec(slot).is_some_and(|spec| spec.access.extracts())
    }

    fn changed(&mut self, _slot: usize, _before: Option<&ItemStack>, _after: Option<&ItemStack>) {
        self.dirty = true;
    }

    fn filter(&self, slot: usize) -> Option<ItemStack> {
        let (be, spec) = self.map.get(slot)?;
        self.read(*be).or_else(|| spec.filter.and_then(|filter| self.read(filter.slot + be.saturating_sub(spec.first))))
    }
}

/// Our own machine's slots as something to move items into and out of
/// (`AbstractInvItemTransactor` over `ItemHandlerSimple` and its wrappers).
impl Transactor<ItemStack> for BeView<'_> {
    fn insert(&mut self, stack: ItemStack, all_or_none: bool, simulate: bool) -> Option<ItemStack> {
        if all_or_none { insert_all_at_once(self, stack, simulate) } else { insert_any(self, stack, simulate) }
    }

    fn insert_all(&mut self, stacks: Vec<ItemStack>, simulate: bool) -> Vec<ItemStack> {
        insert_list(self, stacks, simulate)
    }

    fn extract(&mut self, filter: &dyn StackFilter<ItemStack>, min: u32, max: u32, simulate: bool) -> Option<ItemStack> {
        extract_any(self, filter, min, max, simulate)
    }

    fn identity(&self) -> usize {
        self.identity
    }
}

/// Any block's items through `ITEMS`: a chest, a double chest as the one container it is, a
/// hopper, a furnace's own sides, another mod's handler. A question that would write goes into
/// a transaction of its own that is thrown away, so the answer is exact and nothing is left
/// behind.
pub struct CapTransactor<'a> {
    host: Shared<'a>,
    tx: &'a Transaction,
    cap: Capability<dyn ResourceHandler<ItemResource>>,
    identity: usize,
    size: usize,
    /// Every slot's kind and amount, read once and then kept: a move asks its source again and
    /// again, and each ask would cross the wire twice a slot.
    held: RefCell<Option<Vec<Option<(ItemResource, u32)>>>>,
}

impl CapTransactor<'_> {
    /// The handler's slots, as they were when the transactor was made.
    pub fn size(&self) -> usize {
        self.size
    }

    /// What every slot holds, as this transactor last read or left it.
    fn snapshot(&self) -> Vec<Option<(ItemResource, u32)>> {
        if let Some(held) = self.held.borrow().as_ref() {
            return held.clone();
        }
        let mut slots = Vec::with_capacity(self.size);
        for index in 0..self.size {
            let mut borrow = self.host.borrow_mut();
            crossed();
            let resource = self.cap.resource(&mut **borrow, index);
            // An empty slot has nothing to count.
            let amount = if resource.is_some() {
                crossed();
                self.cap.amount(&mut **borrow, index)
            } else {
                0
            };
            drop(borrow);
            slots.push(resource.map(|resource| (resource, amount)));
        }
        *self.held.borrow_mut() = Some(slots.clone());
        slots
    }
}

impl Transactor<ItemStack> for CapTransactor<'_> {
    fn insert(&mut self, stack: ItemStack, all_or_none: bool, simulate: bool) -> Option<ItemStack> {
        let resource = ItemResource::of(&stack);
        let count = stack.count();
        let mut went = 0u32;
        let mut borrow = self.host.borrow_mut();
        let _ = borrow.transaction(|host, tx| {
            crossed();
            went = self.cap.insert_any(host, tx, &resource, count).min(count);
            if simulate || (all_or_none && went < count) { Err(()) } else { Ok(()) }
        });
        drop(borrow);
        if !simulate {
            // Where the handler put them is its own to say.
            *self.held.borrow_mut() = None;
        }
        stack.with_count(count - went)
    }

    fn extract(&mut self, filter: &dyn StackFilter<ItemStack>, min: u32, max: u32, simulate: bool) -> Option<ItemStack> {
        let min = min.max(1);
        if min > max {
            return None;
        }
        // One kind, as the handlers' own extract takes: the first the filter takes, and the
        // slots of that kind alone add up to the minimum.
        let mut kind: Option<ItemResource> = None;
        let mut total = 0u32;
        let mut plan: Vec<(usize, u32)> = Vec::new();
        for (index, held) in self.snapshot().iter().enumerate() {
            let Some((resource, amount)) = held else { continue };
            let resource = resource.clone();
            if *amount == 0 || !resource.to_stack(1).is_some_and(|one| filter.matches(Some(&one))) {
                continue;
            }
            match &kind {
                None => kind = Some(resource),
                Some(known) if *known != resource => continue,
                Some(_) => {}
            }
            let take = (*amount).min(max - total);
            plan.push((index, take));
            total += take;
            if total >= max {
                break;
            }
        }
        if total < min {
            return None;
        }
        let kind = kind?;
        if simulate {
            return kind.to_stack(total);
        }
        let mut taken = 0u32;
        for (index, want) in plan {
            let ask = want.min(total - taken);
            if ask == 0 {
                break;
            }
            let got = {
                let mut borrow = self.host.borrow_mut();
                crossed();
                self.cap.extract(&mut **borrow, self.tx, index, &kind, ask).min(ask)
            };
            taken += got;
            // What the slot holds now, as far as this transactor knows.
            if let Some(slots) = self.held.borrow_mut().as_mut() {
                let left = match slots.get_mut(index) {
                    Some(Some((_, amount))) => {
                        *amount = amount.saturating_sub(got);
                        *amount
                    }
                    _ => 0,
                };
                if left == 0 && index < slots.len() {
                    slots[index] = None;
                }
            }
        }
        kind.to_stack(taken)
    }

    fn identity(&self) -> usize {
        self.identity
    }
}

/// Whether `cap`'s handler can be listed with `ItemStorage::page`: only the game's own adapter
/// over `ITEMS` can. A handler a mod provides — ours or another's — reached the mod as a held
/// proxy, and `page` does not cross the wire: the wasm guest answers `unsupported`, which traps
/// and stops the whole mod for the rest of the session (`docs/architecture.md`, 「跨组 ItemStorage」).
/// So a mod's handler is never listed; it counts as one that cannot answer, and the move is
/// done again on `ITEMS`.
pub fn storage_lists(cap: &Capability<dyn ItemStorage>) -> bool {
    cap.owner() == "the game"
}

/// Any block's items through `STORAGE`, by kind and in 64-bit amounts: the game's own
/// containers in one pass over their slots, a mod's `ITEMS` handler slot by slot, a bulk store
/// in constant time. Where a handler cannot answer, `unavailable` is set: the caller undoes
/// what the move wrote and does the move again on `ITEMS`.
pub struct StorageTransactor<'a> {
    host: Shared<'a>,
    tx: &'a Transaction,
    cap: Capability<dyn ItemStorage>,
    identity: usize,
    unavailable: bool,
    /// What it holds by kind, listed once and then kept until something is written.
    kinds: RefCell<Option<Vec<(ItemResource, u64)>>>,
}

impl StorageTransactor<'_> {
    /// Whether a question was refused (`StorageError::Unavailable` and the rest).
    pub fn unavailable(&self) -> bool {
        self.unavailable
    }

    /// Everything it holds, by kind, in the order the listing gives it. A handler that is not
    /// the game's own adapter is never asked (`storage_lists`): it counts as one that cannot
    /// answer.
    pub fn list(&mut self) -> Result<Vec<(ItemResource, u64)>, ()> {
        if !storage_lists(&self.cap) {
            self.unavailable = true;
            return Err(());
        }
        if let Some(held) = self.kinds.borrow().as_ref() {
            return Ok(held.clone());
        }
        let mut out: Vec<(ItemResource, u64)> = Vec::new();
        let mut page = StoragePage::new(MAX_STORAGE_PAGE).map_err(|_| ())?;
        let mut cursor = Some(0u64);
        // A handler that never ends its listing must not spin here.
        for _ in 0..64 {
            let Some(at) = cursor else { break };
            let next = {
                let mut borrow = self.host.borrow_mut();
                crossed();
                self.cap.page(&mut **borrow, at, &mut page)
            };
            match next {
                Ok(next) => cursor = next,
                Err(_) => {
                    self.unavailable = true;
                    return Err(());
                }
            }
            for (resource, amount) in page.entries() {
                match out.iter_mut().find(|(known, _)| known == resource) {
                    Some(entry) => entry.1 = entry.1.saturating_add(*amount),
                    None => out.push((resource.clone(), *amount)),
                }
            }
        }
        *self.kinds.borrow_mut() = Some(out.clone());
        Ok(out)
    }
}

impl Transactor<ItemStack> for StorageTransactor<'_> {
    fn insert(&mut self, stack: ItemStack, all_or_none: bool, simulate: bool) -> Option<ItemStack> {
        let resource = ItemResource::of(&stack);
        let count = u64::from(stack.count());
        let mut went = 0u64;
        let mut borrow = self.host.borrow_mut();
        // Asked of the handler first: a handler that cannot answer says so here, before anything
        // is written.
        crossed();
        if self.cap.space_for(&mut **borrow, &resource).is_err() {
            self.unavailable = true;
            drop(borrow);
            return Some(stack);
        }
        let _ = borrow.transaction(|host, tx| {
            crossed();
            went = self.cap.insert(host, tx, &resource, count).min(count);
            if simulate || (all_or_none && went < count) { Err(()) } else { Ok(()) }
        });
        drop(borrow);
        if !simulate {
            *self.kinds.borrow_mut() = None;
        }
        stack.with_count(stack.count() - went as u32)
    }

    fn extract(&mut self, filter: &dyn StackFilter<ItemStack>, min: u32, max: u32, simulate: bool) -> Option<ItemStack> {
        let min = min.max(1);
        if min > max {
            return None;
        }
        let kinds = self.list().ok()?;
        // One kind, as the handlers' own extract takes: the first the filter takes.
        let (kind, held) = kinds.into_iter().find(|(resource, _)| resource.to_stack(1).is_some_and(|one| filter.matches(Some(&one))))?;
        if held < u64::from(min) {
            return None;
        }
        let want = held.min(u64::from(max));
        if simulate {
            return kind.to_stack(want as u32);
        }
        let mut borrow = self.host.borrow_mut();
        crossed();
        let took = self.cap.extract(&mut **borrow, self.tx, &kind, want).min(want);
        drop(borrow);
        *self.kinds.borrow_mut() = None;
        kind.to_stack(took as u32)
    }

    fn identity(&self) -> usize {
        self.identity
    }
}

/// The `ITEMS` capability of one of our machines, as one side reaches it: the handlers
/// registered for that part, each with its own access, a filter slot's rule and its limit. It
/// answers even where the part reaches nothing, with no slots, so that the game's own provider
/// for the declared container never answers instead and shows what the machine keeps to itself.
struct SidedItems {
    at: BlockSide,
    layout: &'static Layout,
    map: SlotMap,
}

impl SidedItems {
    fn view<'a>(&self, host: &'a mut dyn ServerHost, tx: Option<&'a Transaction>) -> Option<BeView<'a>> {
        BeView::new(host, tx, self.at.level, self.at.pos, self.layout, self.map.clone())
    }
}

impl ResourceHandler<ItemResource> for SidedItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        self.map.len()
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.view(host, None)?.get(index).map(|stack| ItemResource::of(&stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.view(host, None).and_then(|view| view.get(index)).map_or(0, |stack| stack.count())
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        let Some(spec) = self.map.get(index).map(|(_, spec)| *spec) else { return 0 };
        let Some(stack) = resource.to_stack(1) else { return 0 };
        spec.limit.min(stack_max_of(host, &stack))
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> bool {
        let Some(view) = self.view(host, None) else { return false };
        let Some(stack) = resource.to_stack(1) else { return false };
        view.can_insert(index) && view.slot_limit(index) > 0 && view.can_set(index, &stack)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(mut view) = self.view(host, Some(tx)) else { return 0 };
        let Some(stack) = resource.to_stack(amount) else { return 0 };
        let left = insert_item(&mut view, index, stack, false);
        let went = amount - left.map_or(0, |left| left.count()).min(amount);
        view.flush();
        if view.failed() { 0 } else { went }
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(mut view) = self.view(host, Some(tx)) else { return 0 };
        if !view.get(index).is_some_and(|held| resource.matches(&held)) {
            return 0;
        }
        let taken = extract_item(&mut view, index, amount, false).map_or(0, |taken| taken.count());
        view.flush();
        if view.failed() { 0 } else { taken.min(amount) }
    }

    /// The slots that hold something first, then the empty ones (`insertAnyAmount`), which is
    /// not the index order the trait's own default walks.
    fn insert_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &ItemResource, amount: u32) -> u32 {
        let Some(mut view) = self.view(host, Some(tx)) else { return 0 };
        let Some(stack) = resource.to_stack(amount) else { return 0 };
        let left = insert_any(&mut view, stack, false);
        let went = amount - left.map_or(0, |left| left.count()).min(amount);
        view.flush();
        if view.failed() { 0 } else { went }
    }
}

/// Answers `ITEMS` for every block entity of type `kind` with `layout`'s view of the side asked
/// through. From `Hooks::register`, ahead of the game's own provider.
pub fn expose(r: &mut dyn Registrar, kind: &BlockEntityTypeKey, layout: &'static Layout) {
    r.block_entity_capability_before_game(&ITEMS, kind, move |_host, at| {
        let map = layout.view(part_of(at.side));
        Some(Box::new(SidedItems { at, layout, map }) as Box<dyn ResourceHandler<ItemResource>>)
    });
}

/// How a move reaches a block that is not ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// `STORAGE` where a handler answers, else `ITEMS`.
    Auto,
    /// `ITEMS`, slot by slot.
    Items,
    /// `STORAGE`, by kind.
    Storage,
}

/// One end of a move: our own machine's slots, or any block's items.
#[derive(Clone, Copy, Debug)]
pub struct End {
    pub level: LevelRef,
    pub pos: Pos,
    /// Which part of the block is reached: a machine's centre or one of its six sides. A block
    /// asked from no particular side is reached through its centre.
    pub part: Part,
    /// Our machine's layout; none for any other block.
    pub layout: Option<&'static Layout>,
    /// Every slot of our machine, whatever its handler lets the world do.
    pub whole: bool,
}

impl End {
    /// One of our own machines, as `part` reaches it.
    pub fn own(level: LevelRef, pos: Pos, layout: &'static Layout, part: Part) -> Self {
        Self { level, pos, part, layout: Some(layout), whole: false }
    }

    /// Our own machine's every slot: what its own code works on.
    pub fn hands(level: LevelRef, pos: Pos, layout: &'static Layout) -> Self {
        Self { level, pos, part: Part::Center, layout: Some(layout), whole: true }
    }

    /// Any block's items, as its face number `side` reaches them (none: from no side).
    pub fn any(level: LevelRef, pos: Pos, side: Option<u8>) -> Self {
        Self { level, pos, part: side.map_or(Part::Center, Part::Side), layout: None, whole: false }
    }
}

/// What a move did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    /// How many items moved.
    pub items: u32,
    /// Which capability the blocks that are not ours were reached through.
    pub route: Route,
    /// Whether `STORAGE` could not answer and the move was done again on `ITEMS`.
    pub fell_back: bool,
}

/// One end of a move, made: our own machine, a block through `ITEMS`, or a block through `STORAGE`.
enum One<'a> {
    Own(BeView<'a>),
    Items(CapTransactor<'a>),
    Storage(StorageTransactor<'a>),
}

impl One<'_> {
    fn transactor(&mut self) -> &mut dyn Transactor<ItemStack> {
        match self {
            Self::Own(view) => view,
            Self::Items(cap) => cap,
            Self::Storage(storage) => storage,
        }
    }

    fn finish(&mut self) {
        if let Self::Own(view) = self {
            view.flush();
        }
    }

    /// The game refused a write the rules allowed.
    fn refused(&self) -> bool {
        matches!(self, Self::Own(view) if view.failed())
    }

    /// A `STORAGE` handler could not answer.
    fn unavailable(&self) -> bool {
        matches!(self, Self::Storage(storage) if storage.unavailable())
    }
}

fn make<'a>(shared: &Shared<'a>, tx: &'a Transaction, end: &End, route: Route) -> Result<One<'a>, String> {
    let Some(layout) = end.layout else {
        let side = match end.part {
            Part::Side(index) => Some(Direction::ALL[usize::from(index.min(5))]),
            Part::Center => None,
        };
        let identity = identity_of(end.level, end.pos);
        let mut borrow = shared.borrow_mut();
        return match route {
            Route::Items => {
                crossed();
                let cap = end.level.capability(&mut **borrow, &ITEMS, end.pos, side).ok_or("nothing to move into or out of there")?;
                crossed();
                let size = cap.size(&mut **borrow);
                Ok(One::Items(CapTransactor { host: shared.clone(), tx, cap, identity, size, held: RefCell::new(None) }))
            }
            Route::Storage | Route::Auto => {
                crossed();
                let cap = end.level.capability(&mut **borrow, &STORAGE, end.pos, side).ok_or("nothing to move into or out of there")?;
                Ok(One::Storage(StorageTransactor {
                    host: shared.clone(),
                    tx,
                    cap,
                    identity,
                    unavailable: false,
                    kinds: RefCell::new(None),
                }))
            }
        };
    };
    let map = if end.whole { layout.whole() } else { layout.view(end.part) };
    BeView::shared(shared.clone(), Some(tx), end.level, end.pos, layout, map).map(One::Own).ok_or_else(|| "no block entity of ours there".to_owned())
}

/// One move along one route: how many moved, and whether a `STORAGE` handler could not answer.
fn run(
    host: &mut dyn ServerHost,
    tx: &Transaction,
    from: &End,
    to: &End,
    filter: Option<&dyn StackFilter<ItemStack>>,
    max: u32,
    route: Route,
) -> Result<(u32, bool), String> {
    let shared: Shared = Rc::new(RefCell::new(host));
    let mut src = make(&shared, tx, from, route)?;
    let mut dst = make(&shared, tx, to, route)?;
    let moved = move_items(src.transactor(), dst.transactor(), filter, max);
    src.finish();
    dst.finish();
    if src.refused() || dst.refused() {
        return Err("the game refused a write the rules allowed".to_owned());
    }
    Ok((moved, src.unavailable() || dst.unavailable()))
}

/// Moves up to `max` items that `filter` takes out of `from` into `to`, in the open transaction
/// `tx`: how many moved, and by which route the blocks that are not ours were reached.
///
/// With `Route::Auto` the move is tried on `STORAGE` first, in a transaction of its own: where
/// a handler cannot answer, what it wrote is undone and the move is done again on `ITEMS`. With
/// an explicit `Route::Storage` an unanswered question is an error, and the caller must end
/// its transaction without a commit.
pub fn move_between(
    host: &mut dyn ServerHost,
    tx: &Transaction,
    from: End,
    to: End,
    filter: Option<&dyn StackFilter<ItemStack>>,
    max: u32,
    route: Route,
) -> Result<Moved, String> {
    if route != Route::Auto {
        let (items, unavailable) = run(host, tx, &from, &to, filter, max, route)?;
        if unavailable {
            return Err("the storage handler could not answer".to_owned());
        }
        return Ok(Moved { items, route, fell_back: false });
    }
    let mut answer = None;
    let _ = host.transaction(|host, tx| {
        match run(host, tx, &from, &to, filter, max, Route::Storage) {
            Ok((items, false)) => {
                answer = Some(items);
                Ok(())
            }
            _ => Err(()),
        }
    });
    if let Some(items) = answer {
        return Ok(Moved { items, route: Route::Storage, fell_back: false });
    }
    let (items, _) = run(host, tx, &from, &to, filter, max, Route::Items)?;
    Ok(Moved { items, route: Route::Items, fell_back: true })
}
/// 让有物品能力要求的槽位在写入前检查候选栈。其它槽位规则仍由 WP02 执行。
pub fn checked_items(at: BlockSide, layout: &'static Layout) -> Box<dyn ResourceHandler<ItemResource>> {
    Box::new(SidedItems { at, layout, map: layout.view(part_of(at.side)) })
}
