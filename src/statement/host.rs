//! The game side of the statement core: `World` over `LevelRef` and the capabilities the
//! triggers read (`ITEMS`, `FLUIDS`, MJ, `ENERGY`, `HAS_WORK`, `CONTROLLABLE`), and the
//! conversion between Horizon's `Compound` and the pure `Nbt`.
//!
//! One `ServerWorld` is made per container and per tick. Its item and fluid snapshots are made
//! only when a trigger asks for them, and an insert probe runs in a transaction that is aborted,
//! so a trigger never writes.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::energy;
use crate::inventory::nbt;
use crate::statement::core::{
    self, Click, ControlMode, FluidNeed, FluidParam, FluidSlotView, ItemNeed, ItemSlotView, Nbt, StackParam, StmtCtx, World,
};
use crate::util::{self, Pos};

/// What a container (a gate, a machine, the debug statement block) gives the statements on it.
pub trait Container {
    fn pos(&self) -> Pos;
    /// The block a statement on this container reaches: its own position unless a debug gate
    /// pretends to stand beside a real one.
    fn target(&self) -> Pos {
        self.pos()
    }
    /// The face the container itself is on, for `ISidedStatementContainer`; none for a machine
    /// whose statements are not on a side.
    fn side(&self) -> Option<u8>;
    fn is_redstone(&self) -> bool;
    fn redstone_input(&mut self, host: &mut dyn ServerHost, side: Option<u8>) -> i32;
    fn set_redstone_output(&mut self, host: &mut dyn ServerHost, side: Option<u8>, value: i32) -> bool;
}

static ENGINE_BLOCK: OnceLock<BlockKey> = OnceLock::new();
/// The place provider `contained_fluid` reads a filter stack through.
const STACK_PLACE: &str = "buildcraft:statement_stack";
static STACKS: LazyLock<Mutex<BTreeMap<u64, ItemStack>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static NEXT_STACK: AtomicU64 = AtomicU64::new(1);

/// The engine block, resolved at registration: the engine stage trigger only answers for it.
pub fn set_engine_block(block: BlockKey) {
    let _ = ENGINE_BLOCK.set(block);
}

/// Makes a lone stack reachable as an item place, so `ITEM_FLUIDS` (BCCE's
/// `FluidUtil.getFluidContained`) answers for it without listing item ids.
pub fn register_place(r: &mut dyn Registrar) {
    r.place_provider(STACK_PLACE, Arc::new(StatementStacks));
}

struct StatementStacks;

impl PlaceProvider for StatementStacks {
    fn stack(&self, _: &mut dyn ServerHost, key: u64) -> Option<ItemStack> {
        STACKS.lock().unwrap().get(&key).cloned()
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: u64, _: &ItemResource, _: u32) -> u32 {
        0
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: u64, _: &ItemResource, _: u32) -> u32 {
        0
    }
}

/// A container's statements against one level.
pub struct ServerWorld<'a> {
    pub host: &'a mut dyn ServerHost,
    pub level: LevelRef,
    pub container: &'a mut dyn Container,
    /// The reads made in this tick, shared by every gate: eight rules on one chest make one pass
    /// over its slots, and 64 gates on that chest make one between them.
    pub cache: &'a mut Cache,
}

/// One tick's capability reads, by target and question.
#[derive(Default)]
pub struct Cache {
    items: Vec<ItemRead>,
    fluids: Vec<FluidRead>,
}

struct ItemRead {
    target: Pos,
    external: bool,
    part: u8,
    searched: Option<StackParam>,
    need: ItemNeed,
    result: Option<Vec<ItemSlotView>>,
}

struct FluidRead {
    target: Pos,
    external: bool,
    part: u8,
    searched: Option<FluidParam>,
    need: FluidNeed,
    result: Option<Vec<FluidSlotView>>,
}

fn neighbour(pos: Pos, side: u8) -> Pos {
    std::array::from_fn(|axis| pos[axis] + util::NORMAL[usize::from(side)][axis])
}

fn target(ctx: StmtCtx, level: LevelRef, pos: Pos) -> Option<(LevelRef, Pos, Option<Direction>)> {
    if ctx.external {
        let side = ctx.side?;
        Some((level, neighbour(pos, side), Some(Direction::ALL[usize::from(side) ^ 1])))
    } else {
        Some((level, pos, None))
    }
}

impl World for ServerWorld<'_> {
    fn container_is_redstone(&self) -> bool {
        self.container.is_redstone()
    }

    fn container_side(&self) -> Option<u8> {
        self.container.side()
    }

    fn redstone_input(&mut self, side: Option<u8>) -> i32 {
        self.container.redstone_input(self.host, side)
    }

    fn set_redstone_output(&mut self, side: Option<u8>, value: i32) -> bool {
        self.container.set_redstone_output(self.host, side, value)
    }

    fn items(&mut self, ctx: StmtCtx, searched: Option<&StackParam>, need: ItemNeed) -> Option<Vec<ItemSlotView>> {
        let target_pos = self.container.target();
        if let Some(entry) = self.cache.items.iter().find(|entry| {
            entry.target == target_pos
                && entry.external == ctx.external
                && entry.part == ctx.part
                && entry.searched.as_ref() == searched
                && entry.need == need
        }) {
            return entry.result.clone();
        }
        let (level, at, side) = target(ctx, self.level, self.container.target())?;
        let result = (|| {
            let handler = level.capability(self.host, &ITEMS, at, side)?;
            let slots = handler.size(self.host);
            if slots == 0 {
                return None;
            }
            let searched = searched.and_then(|stack| stack_of(self.host, stack));
            let searched_resource = searched.as_ref().map(ItemResource::of);
            let mut out = Vec::with_capacity(slots);
            for index in 0..slots {
                let resource = handler.resource(self.host, index);
                // An empty slot has no amount to ask for: `resource` already answered none.
                let count = if resource.is_some() { handler.amount(self.host, index) } else { 0 };
                let held = resource.as_ref().and_then(|resource| {
                    resource.to_stack(count.max(1)).map(|stack| stack_param(self.host, &stack))
                });
                let cap_held = if need.capacity {
                    resource
                        .as_ref()
                        .map(|resource| handler.capacity(self.host, index, resource))
                        .unwrap_or(0)
                } else {
                    0
                };
                let cap_searched = if need.capacity {
                    searched_resource
                        .as_ref()
                        .map(|resource| handler.capacity(self.host, index, resource))
                        .unwrap_or(64)
                } else {
                    0
                };
                let probe_one = if need.probe_one {
                    searched_resource
                        .as_ref()
                        .is_some_and(|resource| probe_insert(self.host, &handler, index, resource, 1) > 0)
                } else {
                    false
                };
                let probe_full = if need.probe_full {
                    searched_resource.as_ref().map_or(0, |resource| {
                        let amount = cap_searched.max(1);
                        probe_insert(self.host, &handler, index, resource, amount)
                    })
                } else {
                    0
                };
                out.push(ItemSlotView { held, count, cap_held, cap_searched, probe_one, probe_full });
            }
            Some(out)
        })();
        self.cache.items.push(ItemRead {
            target: target_pos,
            external: ctx.external,
            part: ctx.part,
            searched: searched.cloned(),
            need,
            result: result.clone(),
        });
        result
    }

    fn fluids(&mut self, ctx: StmtCtx, searched: Option<&FluidParam>, need: FluidNeed) -> Option<Vec<FluidSlotView>> {
        let target_pos = self.container.target();
        if let Some(entry) = self.cache.fluids.iter().find(|entry| {
            entry.target == target_pos
                && entry.external == ctx.external
                && entry.part == ctx.part
                && entry.searched.as_ref() == searched
                && entry.need == need
        }) {
            return entry.result.clone();
        }
        let (level, at, side) = target(ctx, self.level, self.container.target())?;
        let result = (|| {
            let handler = level.capability(self.host, &FLUIDS, at, side)?;
            let tanks = handler.size(self.host);
            if tanks == 0 {
                return None;
            }
            let searched = searched.and_then(|fluid| fluid_resource(self.host, fluid));
            let mut out = Vec::with_capacity(tanks);
            for index in 0..tanks {
                let resource = handler.resource(self.host, index);
                let amount = handler.amount(self.host, index);
                let capacity = resource
                    .as_ref()
                    .map(|resource| handler.capacity(self.host, index, resource))
                    .or_else(|| searched.as_ref().map(|resource| handler.capacity(self.host, index, resource)))
                    .unwrap_or(0);
                let fill_one = if need.fill_one {
                    searched.as_ref().is_some_and(|resource| probe_fluid(self.host, &handler, index, resource, 1) > 0)
                } else {
                    false
                };
                out.push(FluidSlotView {
                    fluid: resource.as_ref().map(|resource| fluid_param(self.host, resource)),
                    amount,
                    capacity,
                    fill_one,
                });
            }
            Some(out)
        })();
        self.cache.fluids.push(FluidRead {
            target: target_pos,
            external: ctx.external,
            part: ctx.part,
            searched: searched.cloned(),
            need,
            result: result.clone(),
        });
        result
    }

    fn has_items(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level.capability(self.host, &ITEMS, at, side).is_some()
    }

    fn has_fluids(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level.capability(self.host, &FLUIDS, at, side).is_some()
    }

    fn contained_fluid(&mut self, stack: &StackParam) -> Option<FluidParam> {
        let stack = stack_of(self.host, stack)?;
        contained_fluid(self.host, &stack)
    }

    fn mj(&mut self, ctx: StmtCtx) -> Option<(i64, i64)> {
        let (level, at, side) = target(ctx, self.level, self.container.target())?;
        let handler = level.capability(self.host, &energy::MJ, at, side)?;
        Some((handler.amount(self.host), handler.capacity(self.host)))
    }

    fn has_mj(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level.capability(self.host, &energy::MJ, at, side).is_some()
    }

    fn engine_stage(&mut self, ctx: StmtCtx) -> Option<u8> {
        if !ctx.external {
            return None;
        }
        let (level, at, _) = target(ctx, self.level, self.container.target())?;
        let engine = ENGINE_BLOCK.get()?;
        if level.block_state(self.host, at)?.block() != *engine {
            return None;
        }
        let entity = self.host.block_entity(level, at)?;
        let data = entity.data(self.host)?;
        Some(util::int(&data, "Stage").clamp(0, 4) as u8)
    }

    fn work(&mut self, ctx: StmtCtx) -> Option<bool> {
        let (level, at, side) = target(ctx, self.level, self.container.target())?;
        let handler = level.capability(self.host, &super::HAS_WORK, at, side)?;
        Some(handler.has_work(self.host))
    }

    fn has_work(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level.capability(self.host, &super::HAS_WORK, at, side).is_some()
    }

    fn machine_accepts(&mut self, ctx: StmtCtx, mode: ControlMode) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level
            .capability(self.host, &super::CONTROLLABLE, at, side)
            .is_some_and(|handler| handler.accepts(mode))
    }

    fn set_machine_mode(&mut self, ctx: StmtCtx, mode: ControlMode) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level
            .capability(self.host, &super::CONTROLLABLE, at, side)
            .is_some_and(|handler| handler.accepts(mode) && handler.set_mode(self.host, mode))
    }
}

/// `IStatementParameter.onClick` needs the held stack's max size; the host answers it.
pub fn max_stack_of(host: &dyn Host, stack: &StackParam) -> u32 {
    stack_of_shared(host, stack).and_then(|stack| host.max_stack_size(stack.item())).unwrap_or(64)
}

/// A parameter click, with the cursor item the menu gave.
pub fn click_parameter(host: &dyn Host, statement: &'static dyn core::Statement, index: usize, param: &core::Parameter, carried: Option<&StackParam>, click: Click) -> Option<core::Parameter> {
    let max = carried
        .and_then(|stack| stack_of_shared(host, stack))
        .and_then(|stack| host.max_stack_size(stack.item()))
        .unwrap_or(64);
    statement.on_click_parameter(index, param, carried, click, max)
}

fn probe_insert(host: &mut dyn ServerHost, handler: &Capability<dyn ResourceHandler<ItemResource>>, index: usize, resource: &ItemResource, amount: u32) -> u32 {
    let mut took = 0;
    let _ = host.transaction(|host, tx| {
        took = handler.insert(host, tx, index, resource, amount);
        Err::<(), ()>(())
    });
    took
}

fn probe_fluid(host: &mut dyn ServerHost, handler: &Capability<dyn ResourceHandler<FluidResource>>, index: usize, resource: &FluidResource, amount: u32) -> u32 {
    let mut took = 0;
    let _ = host.transaction(|host, tx| {
        took = handler.insert(host, tx, index, resource, amount);
        Err::<(), ()>(())
    });
    took
}

/// `StackParam` -> the game's stack.
pub fn stack_of(host: &mut dyn ServerHost, stack: &StackParam) -> Option<ItemStack> {
    let Tag::Compound(map) = to_tag(&stack.0) else { return None };
    ItemStack::from_nbt(host, &map)
}

pub fn stack_of_shared(host: &dyn Host, stack: &StackParam) -> Option<ItemStack> {
    let Tag::Compound(map) = to_tag(&stack.0) else { return None };
    ItemStack::from_nbt(host, &map)
}

/// The game's stack -> `StackParam`.
pub fn stack_param(host: &dyn Host, stack: &ItemStack) -> StackParam {
    let tag = nbt::stack_tag(host, stack);
    StackParam(from_tag(&tag))
}

/// `FluidParam` -> a resource at one mB.
pub fn fluid_resource(host: &mut dyn ServerHost, fluid: &FluidParam) -> Option<FluidResource> {
    let key = host.fluid_key(&fluid.fluid)?;
    let mut stack = FluidStack::new(key, 1);
    if let Some(components) = &fluid.components {
        if let Tag::Compound(map) = to_tag(components) {
            stack.components = Some(Box::new(Components::from(map)));
        }
    }
    Some(FluidResource::of(&stack))
}

fn fluid_param(host: &dyn Host, resource: &FluidResource) -> FluidParam {
    let id = match resource.fluid() {
        FluidIdentity::Resolved(key) => key.id(host),
        FluidIdentity::Unresolved(handle) => handle.id(host),
        _ => String::new(),
    };
    let components = resource.to_stack(1).components.map(|components| from_tag(&Tag::Compound(components.as_nbt().clone())));
    FluidParam { fluid: id, components }
}

/// What item carries which fluid, through the item's `ITEM_FLUIDS` capability: BCCE's
/// `FluidUtil.getFluidContained`. The stack is put in a mod place for the lookup, so our own
/// buckets, canisters and shards and the game's buckets are all answered by their providers.
pub fn contained_fluid(host: &mut dyn ServerHost, stack: &ItemStack) -> Option<FluidParam> {
    let key = NEXT_STACK.fetch_add(1, Ordering::Relaxed);
    STACKS.lock().unwrap().insert(key, stack.clone());
    let place = ItemPlace::Mod { provider: STACK_PLACE, key };
    let answer = (|| {
        let handler = place.capability(host, &ITEM_FLUIDS)?;
        let resource = handler.resource(host, 0)?;
        (handler.amount(host, 0) > 0).then(|| fluid_param(host, &resource))
    })();
    STACKS.lock().unwrap().remove(&key);
    answer
}

// ---------------------------------------------------------------------------------------------
// NBT
// ---------------------------------------------------------------------------------------------

pub fn from_tag(tag: &Tag) -> Nbt {
    match tag {
        Tag::End => Nbt::End,
        Tag::Byte(value) => Nbt::Byte(*value),
        Tag::Short(value) => Nbt::Short(*value),
        Tag::Int(value) => Nbt::Int(*value),
        Tag::Long(value) => Nbt::Long(*value),
        Tag::Float(value) => Nbt::Float(*value),
        Tag::Double(value) => Nbt::Double(*value),
        Tag::ByteArray(value) => Nbt::ByteArray(value.clone()),
        Tag::String(value) => Nbt::String(value.to_string_lossy()),
        Tag::List(values) => Nbt::List(values.iter().map(from_tag).collect()),
        Tag::Compound(values) => Nbt::Compound(values.iter().map(|(key, value)| (key.to_string_lossy(), from_tag(value))).collect()),
        Tag::IntArray(values) => Nbt::IntArray(values.clone()),
        Tag::LongArray(values) => Nbt::LongArray(values.clone()),
    }
}

pub fn to_tag(nbt: &Nbt) -> Tag {
    match nbt {
        Nbt::End => Tag::End,
        Nbt::Byte(value) => Tag::Byte(*value),
        Nbt::Short(value) => Tag::Short(*value),
        Nbt::Int(value) => Tag::Int(*value),
        Nbt::Long(value) => Tag::Long(*value),
        Nbt::Float(value) => Tag::Float(*value),
        Nbt::Double(value) => Tag::Double(*value),
        Nbt::ByteArray(value) => Tag::ByteArray(value.clone()),
        Nbt::String(value) => Tag::String(value.as_str().into()),
        Nbt::List(values) => Tag::List(values.iter().map(to_tag).collect()),
        Nbt::Compound(values) => Tag::Compound(compound(values)),
        Nbt::IntArray(values) => Tag::IntArray(values.clone()),
        Nbt::LongArray(values) => Tag::LongArray(values.clone()),
    }
}

pub fn compound(values: &BTreeMap<String, Nbt>) -> Compound {
    values.iter().map(|(key, value)| (key.as_str().into(), to_tag(value))).collect()
}

pub fn from_compound(values: &Compound) -> Nbt {
    from_tag(&Tag::Compound(values.clone()))
}

/// A gate's saved statement pair: `FullStatement` under a compound key.
pub fn read_full(nbt: &Compound, key: &str, class: core::StatementClass, params: usize) -> core::FullStatement {
    let mut full = core::FullStatement::new(class, params);
    if let Some(Tag::Compound(map)) = nbt.get(&key.into()) {
        full.read_nbt(&from_compound(map));
    }
    full
}

pub fn write_full(nbt: &mut Compound, key: &str, full: &core::FullStatement) {
    let Tag::Compound(map) = to_tag(&full.write_nbt()) else { return };
    nbt.insert(key.into(), Tag::Compound(map));
}
