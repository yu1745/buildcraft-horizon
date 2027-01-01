//! The game side of the statement core: `World` over `LevelRef` and the capabilities the
//! triggers read (`ITEMS`, `FLUIDS`, MJ, `ENERGY`, `HAS_WORK`, `CONTROLLABLE`), and the
//! conversion between Horizon's `Compound` and the pure `Nbt`.
//!
//! One `ServerWorld` is made per container and per tick. Its item and fluid snapshots are made
//! only when a trigger asks for them, and an insert probe runs in a transaction that is aborted,
//! so a trigger never writes.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::energy;
use crate::inventory::nbt;
use crate::statement::core::{
    self, StatementClass, Wrapper, Click, ControlMode, FluidNeed, FluidParam, FluidSlotView, ItemNeed, ItemSlotView, Nbt, StackParam, StmtCtx, World,
};
use crate::util::{self, Pos};

/// What a container (a gate, a machine, the debug statement block) gives the statements on it.
pub trait Container {
    fn pipe_signals(&self) -> u16 { 0 }
    fn emit_signals(&mut self, _mask: u16) {}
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

/// The `type` of the engine at `at`, if an engine stands there.
fn engine_type(host: &dyn ServerHost, level: LevelRef, at: Pos) -> Option<String> {
    let state = level.block_state(host, at)?;
    if state.block() != *ENGINE_BLOCK.get()? {
        return None;
    }
    state.property(&host.block_states(), "type").ok().flatten().map(str::to_owned)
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

/// One tick's capability reads. What a target holds is read once, whatever is asked of it; the
/// part that depends on the filter (its room, the insert probes) is kept per filter.
#[derive(Default)]
pub struct Cache {
    items: HashMap<Reach, ItemTarget>,
    fluids: HashMap<Reach, FluidTarget>,
    contained: Vec<(StackParam, Option<FluidParam>)>,
}

/// The container's target, and whether and through which part the statement reaches beyond it.
type Reach = (Pos, bool, u8);

struct ItemTarget {
    /// None: the target has no item slots.
    slots: Option<Vec<ItemBase>>,
    answers: Vec<(Option<StackParam>, ItemNeed, Vec<ItemSlotView>)>,
}

struct ItemBase {
    held: Option<StackParam>,
    count: u32,
    cap_held: u32,
}

struct FluidTarget {
    slots: Option<Vec<FluidBase>>,
    answers: Vec<(Option<FluidParam>, FluidNeed, Vec<FluidSlotView>)>,
}

struct FluidBase {
    fluid: Option<FluidParam>,
    amount: u32,
    capacity: u32,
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
    fn robot_station(&mut self, op: &str, args: &[Option<core::Parameter>]) -> bool {
        let Some(dim) = self.level.dimension().id(self.host) else { return false };
        crate::robotics::statements::evaluate(self.host, &dim, self.container.pos(), op, args)
    }
    fn plug_choices(&mut self, class: StatementClass, out: &mut Vec<Wrapper>) {
        if let Some(name) = self.level.dimension().id(self.host)
            && let Some(f) = crate::transport::plug::fittings(&name, self.container.pos()) {
            crate::silicon::plug::devices::choices(&f, class, out);
            crate::robotics::statements::choices(&f, class, out);
            crate::transport::stripes::direction::choices(&f, class, out);
        }
    }
    fn pulsar(&mut self, side: u8, single: bool) {
        crate::silicon::plug::devices::action(self.level, self.container.pos(), side, single);
    }
    fn stripes_direction(&mut self, side: u8) {
        if let Some(name) = self.level.dimension().id(self.host) {
            crate::transport::stripes::turn(&name, self.container.pos(), side);
        }
    }
    fn pipe_timer(&mut self, period: i64) -> bool {
        self.level.game_time(self.host).is_some_and(|t| crate::silicon::plug::devices::logic::timer(t as i64, period))
    }
    fn pipe_light(&mut self, side: u8) -> Option<bool> {
        let p = neighbour(self.container.pos(), side);
        Some(crate::silicon::plug::devices::logic::bright(
            self.level.brightness(self.host, LightLayer::Block, p)?,
            self.level.brightness(self.host, LightLayer::Sky, p)?,
            self.level.get_sky_darken(self.host)?))
    }
    fn pipe_has_item(&mut self, filter: Option<&StackParam>) -> bool {
        let Some(name) = self.level.dimension().id(self.host) else { return false };
        crate::transport::pipe_items(&name, self.container.pos()).is_some_and(|items| {
            items.iter().any(|(_,item)| filter.is_none_or(|f| f.same_item(&stack_param(self.host, &item.stack))))
        })
    }
    fn pipe_has_fluid(&mut self, filter: Option<&FluidParam>) -> bool {
        let Some(name) = self.level.dimension().id(self.host) else { return false };
        crate::transport::fluid::contains_for_gate(&name, self.container.pos(), filter.map(|f| f.fluid.as_str()))
    }
    fn pipe_requests_power(&mut self) -> bool {
        let Some(name) = self.level.dimension().id(self.host) else { return false };
        let now = self.level.game_time(self.host).unwrap_or(0);
        crate::transport::power::gate_state(&name, self.container.pos(), now).is_some_and(|s| s.2)
    }
    fn pipe_colour(&mut self, dye: u8) {
        if let Some(name) = self.level.dimension().id(self.host) {
            crate::transport::apply_gate_colour(&name, self.container.pos(), dye);
        }
    }
    fn pipe_preset(&mut self, slot: usize) {
        if let Some(name) = self.level.dimension().id(self.host) {
            crate::transport::activate_preset(&name, self.container.pos(), slot);
        }
    }
    fn pipe_limit(&mut self, kind: &str, shift: u8) {
        let Some(name) = self.level.dimension().id(self.host) else { return };
        let pos = self.container.pos();
        let now = self.level.game_time(self.host).unwrap_or(0);
        if crate::transport::power::gate_state(&name, pos, now).is_some_and(|s| s.0 == kind && s.1 != shift) {
            crate::transport::power::apply_action_limit(self.host, self.level, pos, shift);
        }
    }
    fn pipe_signals(&self) -> u16 { self.container.pipe_signals() }
    fn emit_signals(&mut self, mask: u16) { self.container.emit_signals(mask) }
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
        let reach = (self.container.target(), ctx.external, ctx.part);
        let known = self.cache.items.get(&reach);
        if let Some(known) = known {
            known.slots.as_ref()?;
            if let Some((_, _, views)) = known.answers.iter().find(|(asked, for_need, _)| asked.as_ref() == searched && *for_need == need) {
                return Some(views.clone());
            }
        }
        let (level, at, side) = target(ctx, self.level, reach.0)?;
        // The handler is only asked for when something is left to read from it.
        let filter = searched.and_then(|stack| stack_of(self.host, stack)).map(|stack| ItemResource::of(&stack));
        // The engine's `ITEMS` capability answers one slot for the Stirling engine and none for
        // the other four (`energy::EngineItems`); a zero-slot handler is no item holder.
        let handler = if known.is_none() || filter.is_some() {
            level.capability(self.host, &ITEMS, at, side)
        } else {
            None
        };
        if known.is_none() {
            let slots = handler.as_ref().and_then(|handler| {
                let size = handler.size(self.host);
                (size > 0).then(|| {
                    (0..size)
                        .map(|index| match handler.resource(self.host, index) {
                            Some(resource) => {
                                let count = handler.amount(self.host, index);
                                ItemBase {
                                    held: resource.to_stack(count.max(1)).map(|stack| stack_param(self.host, &stack)),
                                    count,
                                    cap_held: handler.capacity(self.host, index, &resource),
                                }
                            }
                            None => ItemBase { held: None, count: 0, cap_held: 0 },
                        })
                        .collect()
                })
            });
            self.cache.items.insert(reach, ItemTarget { slots, answers: Vec::new() });
        }
        let known = self.cache.items.get_mut(&reach)?;
        let views: Vec<ItemSlotView> = known
            .slots
            .as_ref()?
            .iter()
            .enumerate()
            .map(|(index, base)| {
                let asked = filter.as_ref().zip(handler.as_ref());
                let cap_searched = match asked {
                    Some((resource, handler)) if need.capacity || need.probe_full => handler.capacity(self.host, index, resource),
                    _ => 64,
                };
                let probe_one = need.probe_one && asked.is_some_and(|(resource, handler)| probe_insert(self.host, handler, index, resource, 1) > 0);
                let probe_full = match asked {
                    Some((resource, handler)) if need.probe_full => probe_insert(self.host, handler, index, resource, cap_searched.max(1)),
                    _ => 0,
                };
                ItemSlotView { held: base.held.clone(), count: base.count, cap_held: base.cap_held, cap_searched, probe_one, probe_full }
            })
            .collect();
        known.answers.push((searched.cloned(), need, views.clone()));
        Some(views)
    }

    fn fluids(&mut self, ctx: StmtCtx, searched: Option<&FluidParam>, need: FluidNeed) -> Option<Vec<FluidSlotView>> {
        let reach = (self.container.target(), ctx.external, ctx.part);
        let known = self.cache.fluids.get(&reach);
        if let Some(known) = known {
            known.slots.as_ref()?;
            if let Some((_, _, views)) = known.answers.iter().find(|(asked, for_need, _)| asked.as_ref() == searched && *for_need == need) {
                return Some(views.clone());
            }
        }
        let (level, at, side) = target(ctx, self.level, reach.0)?;
        let filter = searched.and_then(|fluid| fluid_resource(self.host, fluid));
        let handler = if known.is_none() || filter.is_some() { level.capability(self.host, &FLUIDS, at, side) } else { None };
        if known.is_none() {
            let slots = handler.as_ref().and_then(|handler| {
                let size = handler.size(self.host);
                (size > 0).then(|| {
                    (0..size)
                        .map(|index| match handler.resource(self.host, index) {
                            Some(resource) => FluidBase {
                                amount: handler.amount(self.host, index),
                                capacity: handler.capacity(self.host, index, &resource),
                                fluid: Some(fluid_param(self.host, &resource)),
                            },
                            None => FluidBase { fluid: None, amount: 0, capacity: 0 },
                        })
                        .collect()
                })
            });
            self.cache.fluids.insert(reach, FluidTarget { slots, answers: Vec::new() });
        }
        let known = self.cache.fluids.get_mut(&reach)?;
        let views: Vec<FluidSlotView> = known
            .slots
            .as_ref()?
            .iter()
            .enumerate()
            .map(|(index, base)| {
                let asked = filter.as_ref().zip(handler.as_ref());
                let capacity = match asked {
                    Some((resource, handler)) if base.fluid.is_none() => handler.capacity(self.host, index, resource),
                    _ => base.capacity,
                };
                let fill_one = need.fill_one && asked.is_some_and(|(resource, handler)| probe_fluid(self.host, handler, index, resource, 1) > 0);
                FluidSlotView { fluid: base.fluid.clone(), amount: base.amount, capacity, fill_one }
            })
            .collect();
        known.answers.push((searched.cloned(), need, views.clone()));
        Some(views)
    }

    fn has_items(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level
            .capability(self.host, &ITEMS, at, side)
            .is_some_and(|handler| handler.size(self.host) > 0)
    }

    fn has_fluids(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        level.capability(self.host, &FLUIDS, at, side).is_some()
    }

    fn contained_fluid(&mut self, stack: &StackParam) -> Option<FluidParam> {
        if let Some((_, known)) = self.cache.contained.iter().find(|(asked, _)| asked == stack) {
            return known.clone();
        }
        let answer = stack_of(self.host, stack).and_then(|stack| contained_fluid(self.host, &stack));
        self.cache.contained.push((stack.clone(), answer.clone()));
        answer
    }

    fn mj(&mut self, ctx: StmtCtx) -> Option<(i64, i64)> {
        let (level, at, side) = target(ctx, self.level, self.container.target())?;
        if engine_type(self.host, level, at).is_some() {
            return None;
        }
        let handler = level.capability(self.host, &energy::MJ, at, side)?;
        Some((handler.amount(self.host), handler.capacity(self.host)))
    }

    fn has_mj(&mut self, ctx: StmtCtx) -> bool {
        let Some((level, at, side)) = target(ctx, self.level, self.container.target()) else {
            return false;
        };
        // An engine's MJ port is an `EngineConnector`, which is no `IMjReadable`: `TriggerPower`
        // is not offered on it.
        engine_type(self.host, level, at).is_none() && level.capability(self.host, &energy::MJ, at, side).is_some()
    }

    fn engine_stage(&mut self, ctx: StmtCtx) -> Option<u8> {
        if !ctx.external {
            return None;
        }
        let (level, at, _) = target(ctx, self.level, self.container.target())?;
        engine_type(self.host, level, at)?;
        let entity = self.host.block_entity(level, at)?;
        let data = entity.data(self.host)?;
        // 5 is `BLACK`, the creative engine's: none of the five triggers is true for it.
        Some(util::int(&data, "Stage").clamp(0, 5) as u8)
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
