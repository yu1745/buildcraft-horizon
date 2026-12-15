//! `buildcraftfactory:distiller`: BCCE's `BlockDistiller` and `TileDistiller_BC8`.
//!
//! Three 4 000 mB tanks (`in`, `gasOut`, `liquidOut`) and a 1 024 MJ battery. The pure rules
//! (power ramp, progress, refund escrow, saved form) are in `logic`; this module keeps the
//! attachment truth, exposes the six faces and drives one level tick per loaded distiller.

pub mod logic;
pub mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::energy::MjHandler;
use crate::factory::recipe_host;
use crate::fluid::store::{self, Face, GameStack, MachineSpec, TankSpec};
use crate::statement::Work;
use crate::util::Pos;

use logic::{
    DistillJob, DistillerState, SavedFields, SavedFieldsMut, TankView, BATTERY_CAPACITY,
    FULL_POWER_BUFFER_FRACTION, MAX_MJ_PER_TICK, TANK_CAPACITY,
};

pub const BLOCK: &str = "buildcraftfactory:distiller";

static BLOCK_KEY: OnceLock<BlockKey> = OnceLock::new();

pub fn block() -> BlockKey {
    *BLOCK_KEY.get().expect("the distiller block is registered")
}

fn spec_storage() -> &'static MachineSpec {
    static SPEC: OnceLock<&'static MachineSpec> = OnceLock::new();
    SPEC.get_or_init(|| {
        Box::leak(Box::new(MachineSpec::new(vec![
            TankSpec::new("in", TANK_CAPACITY).io(true, false),
            TankSpec::new("gasOut", TANK_CAPACITY).io(false, true),
            TankSpec::new("liquidOut", TANK_CAPACITY).io(false, true),
        ])))
    })
}

pub fn spec() -> &'static MachineSpec {
    store::declared(block()).unwrap_or_else(|| spec_storage())
}

/// The client-visible model variables (BCCE `NET_RENDER_DATA`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visible {
    pub active: bool,
    /// `powerAvgClient / 1_000_000`, the integer MJ BCCE sends to the model.
    pub power_average: i32,
    pub power_max: i32,
}

impl Default for Visible {
    fn default() -> Self {
        Self { active: false, power_average: 0, power_max: (MAX_MJ_PER_TICK / 1_000_000) as i32 }
    }
}

static STATE: AttachmentType<DistillerState> = AttachmentType {
    namespace: "buildcraftfactory",
    name: "distiller_state",
    default: DistillerState::default,
    codec: Some(AttachmentCodec { encode: encode_state, decode: decode_state }),
    copy_on_death: false,
    sync: false,
};

pub static VISIBLE: AttachmentType<Visible> = AttachmentType {
    namespace: "buildcraftfactory",
    name: "distiller_visible",
    default: Visible::default,
    codec: Some(AttachmentCodec { encode: encode_visible, decode: decode_visible }),
    copy_on_death: false,
    sync: true,
};

fn holder(pos: Pos) -> Holder {
    Holder::BlockEntity(pos)
}

struct NbtFields<'a>(&'a Compound);

impl SavedFields for NbtFields<'_> {
    fn i64(&self, key: &str) -> Option<i64> {
        match key {
            "battery.stored" => match self.0.get(&"battery".into()) {
                Some(Tag::Compound(battery)) => Some(crate::util::long(battery, "stored")),
                _ => None,
            },
            other => self.0.get(&other.into()).and_then(|tag| match tag {
                Tag::Long(value) => Some(*value),
                Tag::Int(value) => Some(i64::from(*value)),
                _ => None,
            }),
        }
    }

    fn string(&self, key: &str) -> Option<String> {
        self.0.get(&key.into()).and_then(|tag| match tag {
            Tag::String(value) => value.to_string().ok(),
            _ => None,
        })
    }

    fn i32_array(&self, key: &str) -> Option<Vec<i32>> {
        match self.0.get(&key.into()) {
            Some(Tag::IntArray(values)) => Some(values.clone()),
            _ => None,
        }
    }
}

struct NbtFieldsMut<'a>(&'a mut Compound);

impl SavedFieldsMut for NbtFieldsMut<'_> {
    fn set_i64(&mut self, key: &str, value: i64) {
        match key {
            "battery.stored" => {
                let stored = Compound::from([("stored".into(), Tag::Long(value))]);
                self.0.insert("battery".into(), Tag::Compound(stored));
            }
            other => {
                self.0.insert(other.into(), Tag::Long(value));
            }
        }
    }

    fn set_string(&mut self, key: &str, value: &str) {
        self.0.insert(key.into(), Tag::String(value.into()));
    }

    fn set_i32_array(&mut self, key: &str, value: &[i32]) {
        self.0.insert(key.into(), Tag::IntArray(value.to_vec()));
    }
}

fn encode_state(state: &DistillerState) -> Result<Compound, AttachmentError> {
    let mut out = Compound::new();
    logic::save_state(state, &mut NbtFieldsMut(&mut out));
    Ok(out)
}

fn decode_state(data: &Compound) -> Result<DistillerState, AttachmentError> {
    Ok(logic::load_state(&NbtFields(data)))
}

fn encode_visible(visible: &Visible) -> Result<Compound, AttachmentError> {
    Ok(Compound::from([
        ("active".into(), Tag::Byte(i8::from(visible.active))),
        ("power_average".into(), Tag::Int(visible.power_average)),
        ("power_max".into(), Tag::Int(visible.power_max)),
    ]))
}

fn decode_visible(data: &Compound) -> Result<Visible, AttachmentError> {
    Ok(Visible {
        active: crate::util::byte(data, "active") != 0,
        power_average: crate::util::int(data, "power_average"),
        power_max: {
            let max = crate::util::int(data, "power_max");
            if max > 0 { max } else { (MAX_MJ_PER_TICK / 1_000_000) as i32 }
        },
    })
}

pub fn read_visible(host: &dyn Host, pos: Pos) -> Visible {
    use mod_api::AttachmentQueries;
    let Some(level) = host.level(host.dimension()) else { return Visible::default() };
    let Some(entity) = host.block_entity_identity(level, pos) else { return Visible::default() };
    host.query(&VISIBLE)
        .ok()
        .and_then(|query| query.get(AttachmentHolder::BlockEntity(entity)).ok().flatten())
        .unwrap_or_default()
}

fn load_state(host: &mut dyn ServerHost, pos: Pos) -> DistillerState {
    STATE.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default()
}

fn save_state(host: &mut dyn ServerHost, pos: Pos, state: &DistillerState) {
    let _ = STATE.set(host, holder(pos), state.clone());
}

/// Operator view for the real-client acceptance script; the state lives in attachments, which
/// vanilla `/data get block` does not include.
pub fn debug_line(host: &mut dyn ServerHost, pos: Pos) -> Option<String> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let state = load_state(host, pos);
    let visible = read_visible(host, pos);
    let time = level.game_time(host).unwrap_or(0);
    Some(format!(
        "battery={} distill_power={} pending={} recipe={} has_work={} active={} power_average={} power_max={} average={} time={}",
        state.battery,
        state.distill_power,
        state.pending_refund,
        if state.recipe_key.is_empty() { "-" } else { &state.recipe_key },
        u8::from(has_work_now(host, pos)),
        u8::from(visible.active),
        visible.power_average,
        visible.power_max,
        state.average.average_long(),
        time,
    ))
}

pub fn debug_set_tank(host: &mut dyn ServerHost, pos: Pos, tank: &str, fluid: &str, amount: u64) -> Option<()> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let spec = spec();
    let index = spec.tanks.iter().position(|known| known.name == tank)?;
    if amount > 0 {
        let id = debug_fluid_id(fluid);
        host.fluid_key(&id)?;
        let capacity = u64::from(spec.tanks[index].capacity);
        store::edit(host, pos, spec, |tanks| {
            if let Some(tank) = tanks.get_mut(index) {
                tank.set_fluid(Some(GameStack {
                    fluid: store::FluidId::new(&id),
                    components: None,
                    amount: amount.min(capacity),
                }));
            }
        })?;
    } else {
        store::edit(host, pos, spec, |tanks| {
            if let Some(tank) = tanks.get_mut(index) {
                tank.set_fluid(None);
            }
        })?;
    }
    Some(())
}

pub fn debug_set_energy(host: &mut dyn ServerHost, pos: Pos, micro: i64) -> Option<()> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let mut state = load_state(host, pos);
    state.battery = micro.clamp(0, BATTERY_CAPACITY);
    save_state(host, pos, &state);
    Some(())
}

fn debug_fluid_id(name: &str) -> String {
    match name {
        "water" => "minecraft:water".to_owned(),
        "lava" => "minecraft:lava".to_owned(),
        name if name.contains(':') => name.to_owned(),
        name => format!("buildcraftenergy:{name}"),
    }
}

fn stored_stack<'a>(stored: &'a store::Stored, name: &str) -> Option<&'a GameStack> {
    stored.tanks.iter().find(|(tank, _)| tank == name).and_then(|(_, fluid)| fluid.as_ref())
}

fn tank_view<'a>(stack: Option<&'a GameStack>) -> TankView<'a> {
    match stack {
        Some(stack) if stack.amount > 0 && !stack.fluid.0.is_empty() => TankView {
            fluid: Some(stack.fluid.0.as_str()),
            amount: u32::try_from(stack.amount).unwrap_or(u32::MAX),
            capacity: TANK_CAPACITY,
            components: stack.components.is_some(),
        },
        _ => TankView { fluid: None, amount: 0, capacity: TANK_CAPACITY, components: false },
    }
}

/// BCCE rounds `powerAvgClient` to the nearest half MJ before sending it to the model.
fn visible_of(state: &DistillerState, result: &logic::DistillerResult) -> Visible {
    let half = 500_000_i64;
    let rounded = ((state.average.average_long() as f64) / half as f64).round() as i64 * half;
    let power_average = i32::try_from(rounded / 1_000_000).unwrap_or(i32::MAX);
    Visible {
        active: result.active,
        power_average,
        power_max: (MAX_MJ_PER_TICK / 1_000_000) as i32,
    }
}

fn update_visible(host: &mut dyn ServerHost, pos: Pos, want: Visible, time: i64) {
    let old = VISIBLE.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    if old == want {
        return;
    }
    // BCCE sends the render data at most once every two ticks (`SafeTimeTracker` minimum 2);
    // an active-state change is sent at once.
    if old.active != want.active || time % 2 == 0 {
        let _ = VISIBLE.set(host, holder(pos), want);
        if old.active != want.active
            || (!want.active && want.power_average == 0 && old.power_average != 0)
        {
            let dimension = host.dimension();
            if let Some(level) = host.level(&dimension) {
                crate::factory::bump_visual(host, level, pos);
            }
        }
    }
}

/// One server tick of `TileDistiller_BC8.update`.
fn tick_one(host: &mut dyn ServerHost, pos: Pos) {
    let set = recipe_host::recipes(host);
    let stored = store::TANKS.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    let input = tank_view(stored_stack(&stored, "in"));
    let gas = tank_view(stored_stack(&stored, "gasOut"));
    let liquid = tank_view(stored_stack(&stored, "liquidOut"));

    let mut state = load_state(host, pos);
    let previous = state.clone();

    let recipe = input.fluid.and_then(|fluid| set.find_distill(fluid));
    let identity = recipe.map(|recipe| recipe.identity()).unwrap_or_default();
    let gas_recipe = recipe.and_then(|recipe| recipe.gas.as_ref().map(|gas| gas.fluid.clone()));
    let liquid_recipe = recipe.and_then(|recipe| recipe.liquid.as_ref().map(|liquid| liquid.fluid.clone()));

    let result = match recipe {
        Some(recipe) => {
            let job = DistillJob {
                key: &identity,
                input_fluid: &recipe.input.fluid,
                input_mb: recipe.input.mb,
                gas: recipe.gas.as_ref().map(|gas| (gas.fluid.as_str(), gas.mb)),
                liquid: recipe.liquid.as_ref().map(|liquid| (liquid.fluid.as_str(), liquid.mb)),
                power_required: recipe.power_micro_mj,
            };
            logic::tick(
                &mut state,
                input,
                gas,
                liquid,
                Some(&job),
                BATTERY_CAPACITY,
                MAX_MJ_PER_TICK,
                FULL_POWER_BUFFER_FRACTION,
                1.0,
            )
        }
        None => logic::tick(
            &mut state,
            input,
            gas,
            liquid,
            None,
            BATTERY_CAPACITY,
            MAX_MJ_PER_TICK,
            FULL_POWER_BUFFER_FRACTION,
            1.0,
        ),
    };

    if result.completed {
        let input_after = result.input_after;
        let gas_after = result.gas_after;
        let liquid_after = result.liquid_after;
        let _ = store::edit(host, pos, spec(), |tanks| {
            if let Some(tank) = tanks.get_mut(0) {
                if input_after == 0 {
                    tank.set_fluid(None);
                } else if let Some(held) = tank.fluid().cloned() {
                    tank.set_fluid(Some(GameStack { amount: u64::from(input_after), ..held }));
                }
            }
            if let Some(tank) = tanks.get_mut(1) {
                if gas_after == 0 {
                    tank.set_fluid(None);
                } else if let Some(fluid) = gas_recipe.as_deref() {
                    let components = tank.fluid().and_then(|held| held.components.clone());
                    tank.set_fluid(Some(GameStack {
                        fluid: store::FluidId::new(fluid),
                        components,
                        amount: u64::from(gas_after),
                    }));
                }
            }
            if let Some(tank) = tanks.get_mut(2) {
                if liquid_after == 0 {
                    tank.set_fluid(None);
                } else if let Some(fluid) = liquid_recipe.as_deref() {
                    let components = tank.fluid().and_then(|held| held.components.clone());
                    tank.set_fluid(Some(GameStack {
                        fluid: store::FluidId::new(fluid),
                        components,
                        amount: u64::from(liquid_after),
                    }));
                }
            }
        });
    }

    let time = host.level(&host.dimension()).and_then(|level| level.game_time(host)).unwrap_or(0);
    let core_changed = previous.battery != state.battery
        || previous.distill_power != state.distill_power
        || previous.recipe_key != state.recipe_key
        || previous.pending_refund != state.pending_refund;
    let average_changed = previous.average != state.average;
    if core_changed || (average_changed && (time % 20 == 0 || state.average.average_long() == 0)) {
        save_state(host, pos, &state);
    }

    update_visible(host, pos, visible_of(&state, &result), time);

    let told = crate::fluid::store::TOLD.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    let changed = lock(&LAST_TOLD)
        .insert((host.dimension().to_owned(), pos), told.clone())
        .is_some_and(|old| old != told);
    if changed && !result.active {
        let dimension = host.dimension();
        if let Some(level) = host.level(&dimension) {
            crate::factory::bump_visual(host, level, pos);
        }
    }
}

fn has_work_now(host: &mut dyn ServerHost, pos: Pos) -> bool {
    let set = recipe_host::recipes(host);
    let stored = store::TANKS.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    let input = tank_view(stored_stack(&stored, "in"));
    let gas = tank_view(stored_stack(&stored, "gasOut"));
    let liquid = tank_view(stored_stack(&stored, "liquidOut"));
    let Some(fluid) = input.fluid else { return false };
    let Some(recipe) = set.find_distill(fluid) else { return false };
    if input.amount < recipe.input.mb {
        return false;
    }
    let can_fill = |view: TankView<'_>, out: Option<(&str, u32)>| match out {
        None => true,
        Some((_, 0)) => true,
        Some((fluid, amount)) => {
            if view.amount > 0 && (view.components || view.fluid != Some(fluid)) {
                return false;
            }
            view.amount.saturating_add(amount) <= view.capacity
        }
    };
    can_fill(gas, recipe.gas.as_ref().map(|gas| (gas.fluid.as_str(), gas.mb)))
        && can_fill(liquid, recipe.liquid.as_ref().map(|liquid| (liquid.fluid.as_str(), liquid.mb)))
}

struct DistillerMji {
    pos: Pos,
}

impl MjHandler for DistillerMji {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        load_state(host, self.pos).battery
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        BATTERY_CAPACITY
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        if micro <= 0 {
            return 0;
        }
        let mut state = load_state(host, self.pos);
        let free = (BATTERY_CAPACITY - state.battery).max(0);
        let accepted = micro.min(free);
        if accepted > 0 {
            state.battery += accepted;
            save_state(host, self.pos, &state);
        }
        accepted
    }

    fn can_insert(&self) -> bool {
        true
    }
}

impl crate::energy::mj::MjReceiver for DistillerMji {}

struct HasWork {
    pos: Pos,
}

impl Work for HasWork {
    fn has_work(&self, host: &mut dyn ServerHost) -> bool {
        has_work_now(host, self.pos)
    }
}

/// One fluid handler of the distiller. `side == None` is BCCE's `tankManager` (all three tanks,
/// used by a bucket in the hand); a side is `EnumPipePart`'s face mapping.
struct FaceTanks {
    pos: Pos,
    slots: Vec<(usize, bool, bool)>,
}

impl FaceTanks {
    fn tank(&self, index: usize) -> Option<(usize, bool, bool)> {
        self.slots.get(index).copied()
    }

    fn accepts(&self, host: &mut dyn ServerHost, tank: usize, fluid: &str) -> bool {
        tank != 0 || recipe_host::recipes(host).find_distill(fluid).is_some()
    }
}

impl ResourceHandler<FluidResource> for FaceTanks {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        self.slots.len()
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        let (tank, _, _) = self.tank(index)?;
        let stored = store::TANKS.get_existing(host, holder(self.pos)).ok().flatten().unwrap_or_default();
        let stack = stored_stack(&stored, spec().tanks[tank].name)?;
        store::resource_of(host, stack)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((tank, _, _)) = self.tank(index) else { return 0 };
        let stored = store::TANKS.get_existing(host, holder(self.pos)).ok().flatten().unwrap_or_default();
        u32::try_from(stored_stack(&stored, spec().tanks[tank].name).map_or(0, |stack| stack.amount))
            .unwrap_or(u32::MAX)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        let Some((tank, fill, _)) = self.tank(index) else { return 0 };
        if !fill {
            return 0;
        }
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        if !self.accepts(host, tank, &fluid.0) {
            return 0;
        }
        let stored = store::TANKS.get_existing(host, holder(self.pos)).ok().flatten().unwrap_or_default();
        let held = stored_stack(&stored, spec().tanks[tank].name);
        let components = store::components_of(resource);
        match held {
            Some(stack) if stack.fluid != fluid || stack.components != components => 0,
            Some(stack) => u32::try_from(u64::from(spec().tanks[tank].capacity).saturating_sub(stack.amount))
                .unwrap_or(0),
            None => spec().tanks[tank].capacity,
        }
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _: &Transaction,
        index: usize,
        resource: &FluidResource,
        amount: u32,
    ) -> u32 {
        let Some((tank, fill, _)) = self.tank(index) else { return 0 };
        if !fill || amount == 0 {
            return 0;
        }
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        if !self.accepts(host, tank, &fluid.0) {
            return 0;
        }
        let stack = GameStack { fluid, components: store::components_of(resource), amount: u64::from(amount) };
        store::edit(host, self.pos, spec(), |tanks| {
            tanks.get_mut(tank).map_or(0, |tank| tank.fill(&stack, false))
        })
        .map(|filled| u32::try_from(filled).unwrap_or(u32::MAX))
        .unwrap_or(0)
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _: &Transaction,
        index: usize,
        resource: &FluidResource,
        amount: u32,
    ) -> u32 {
        let Some((tank, _, drain)) = self.tank(index) else { return 0 };
        if !drain || amount == 0 {
            return 0;
        }
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        let stack = GameStack { fluid, components: store::components_of(resource), amount: u64::from(amount) };
        store::edit(host, self.pos, spec(), |tanks| {
            tanks
                .get_mut(tank)
                .and_then(|tank| tank.drain_fluid(&stack, false))
                .map_or(0, |out| out.amount)
        })
        .map(|drained| u32::try_from(drained).unwrap_or(u32::MAX))
        .unwrap_or(0)
    }

    fn insert_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        let mut went = 0;
        for index in 0..self.slots.len() {
            let left = amount.saturating_sub(went);
            if left == 0 {
                break;
            }
            went += self.insert(host, tx, index, resource, left);
        }
        went
    }

    fn extract_any(&self, host: &mut dyn ServerHost, tx: &Transaction, resource: &FluidResource, amount: u32) -> u32 {
        let mut came = 0;
        for index in 0..self.slots.len() {
            let left = amount.saturating_sub(came);
            if left == 0 {
                break;
            }
            came += self.extract(host, tx, index, resource, left);
        }
        came
    }
}

fn face_slots(side: Option<Direction>) -> Vec<(usize, bool, bool)> {
    match side {
        None => vec![(0, true, false), (1, false, true), (2, false, true)],
        Some(direction) => match direction {
            Direction::Down => vec![(2, false, true)],
            Direction::Up => vec![(1, false, true)],
            _ => vec![(0, true, false)],
        },
    }
}

fn provider(host: &mut dyn ServerHost, at: BlockSide) -> Option<Box<dyn ResourceHandler<FluidResource>>> {
    if at.level.block(&*host, at.pos) != Some(block()) {
        return None;
    }
    Some(Box::new(FaceTanks { pos: at.pos, slots: face_slots(at.side) }) as Box<dyn ResourceHandler<FluidResource>>)
}

/// The distillers of each loaded dimension, like the engines' table: the block entity's tick is
/// not used because it is taken out of the world while its tick runs, and attachments would not
/// answer there.
static LOADED: LazyLock<Mutex<BTreeMap<String, BTreeSet<Pos>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static UNLOADS: LazyLock<Mutex<BTreeMap<(String, [i32; 2]), u64>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static LAST_CLICK: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
static LAST_TOLD: LazyLock<Mutex<BTreeMap<(String, Pos), store::Stored>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn loaded_add(dimension: &str, pos: Pos) {
    lock(&LOADED).entry(dimension.to_owned()).or_default().insert(pos);
}

fn loaded_remove(dimension: &str, pos: Pos) {
    lock(&LOADED).entry(dimension.to_owned()).or_default().remove(&pos);
    lock(&LAST_TOLD).remove(&(dimension.to_owned(), pos));
}

/// `Hooks::level_tick_post`.
pub fn tick(host: &mut dyn ServerHost, _level: LevelRef, name: &str) {
    let positions: Vec<Pos> = {
        let mut all = lock(&LOADED);
        match all.get_mut(name) {
            Some(set) if !set.is_empty() => set.iter().copied().collect(),
            _ => return,
        }
    };
    for pos in positions {
        let dimension = host.dimension();
        let Some(level) = host.level(&dimension) else { return };
        if level.block(&*host, pos) != Some(block()) {
            loaded_remove(name, pos);
            continue;
        }
        tick_one(host, pos);
    }
}

pub fn block_changed(dimension: &str, pos: Pos, old: BlockState, new: BlockState) {
    let key = block();
    let was = old.block() == key;
    let now = new.block() == key;
    if now && !was {
        loaded_add(dimension, pos);
    } else if was && !now {
        loaded_remove(dimension, pos);
    }
}

pub fn chunk_unloaded(dimension: &str, chunk: [i32; 2]) {
    if let Some(set) = lock(&LOADED).get_mut(dimension) {
        set.retain(|pos| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
    }
    lock(&LAST_TOLD).retain(|(name, pos), _| {
        name != dimension || (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1])
    });
    *lock(&UNLOADS).entry((dimension.to_owned(), chunk)).or_default() += 1;
}

pub fn debug_unloads(host: &dyn Host, pos: Pos) -> u64 {
    lock(&UNLOADS)
        .get(&(host.dimension().to_owned(), [pos[0] >> 4, pos[2] >> 4]))
        .copied()
        .unwrap_or(0)
}

pub fn debug_last_click() -> String {
    lock(&LAST_CLICK).clone()
}

pub fn unloaded(dimension: Option<&str>) {
    let mut all = lock(&LOADED);
    match dimension {
        Some(name) => {
            all.remove(name);
            lock(&LAST_TOLD).retain(|(known, _), _| known != name);
        }
        None => {
            all.clear();
            lock(&LAST_TOLD).clear();
        }
    }
    drop(all);
    render::reset();
}

/// `Hooks::right_click_block`: BCCE's `tankManager.onActivated`, which works the three tanks as
/// one regardless of the clicked face. Only a fluid container in the hand claims the click.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    let name = click.dimension.key().id();
    let sneaking = |host: &dyn Host| {
        host.player(click.player).and_then(|player| player.is_secondary_use_active(host)) == Some(true)
    };
    let (side, sneak) = match &host {
        HostSide::Client(client) => ("client", sneaking(*client)),
        HostSide::Server(server) => ("server", sneaking(*server)),
    };
    *lock(&LAST_CLICK) = format!(
        "side={side} sneak={sneak} stack={} pos={:?} block={:?}",
        click.stack.is_some(),
        click.pos,
        match &host {
            HostSide::Client(client) => client.level(&name).and_then(|level| level.block(*client, click.pos)),
            HostSide::Server(server) => server.level(&name).and_then(|level| level.block(*server, click.pos)),
        }
    );
    match host {
        HostSide::Server(server) => {
            let Some(level) = server.level(&name) else { return Flow::Continue };
            if level.block(&*server, click.pos) != Some(block()) {
                return Flow::Continue;
            }
            if sneaking(&*server) && click.stack.is_some() {
                return Flow::Continue;
            }
            let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
            if place.capability(server, &ITEM_FLUIDS).is_none() {
                return Flow::Continue;
            }
            let Some(handler) = level.capability(server, &FLUIDS, click.pos, None) else {
                return Flow::Continue;
            };
            let Some(player) = server.player(click.player) else { return Flow::Continue };
            let _ = fluid_util::interact_with_handler(server, player, click.hand, Some(click.pos), &handler);
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
        HostSide::Client(client) => {
            let Some(level) = client.level(&name) else { return Flow::Continue };
            if level.block(&*client, click.pos) != Some(block()) {
                return Flow::Continue;
            }
            if sneaking(&*client) && click.stack.is_some() {
                return Flow::Continue;
            }
            let Some(stack) = click.stack else { return Flow::Continue };
            if !crate::fluid::items::is_container(client, &stack) {
                return Flow::Continue;
            }
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
    }
}

fn drop_tanks(level: &mut dyn LevelRandomHost, pos: Pos, drops: &mut Vec<ItemStack>) {
    let Some(stored) = store::held_in(level, pos) else { return };
    for (_, fluid) in stored.tanks {
        let Some(fluid) = fluid else { continue };
        if fluid.amount == 0 || fluid.fluid.0.is_empty() {
            continue;
        }
        drops.extend(crate::factory::tank::shards(&fluid.fluid.0, u32::try_from(fluid.amount).unwrap_or(u32::MAX)));
    }
}

/// BCCE `BlockPlaceContext.getHorizontalDirection().getOpposite()`.
pub fn facing_for_yaw(yaw: f32) -> &'static str {
    let mut degrees = yaw.rem_euclid(360.0);
    if degrees < 0.0 {
        degrees += 360.0;
    }
    if !(45.0..315.0).contains(&degrees) {
        "north"
    } else if degrees < 135.0 {
        "east"
    } else if degrees < 225.0 {
        "south"
    } else {
        "west"
    }
}

pub struct BlockDef;

#[mod_api::horizon_part]
impl BlockPart for BlockDef {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let facing = facing_for_yaw(event.context.yaw);
        Some(level.state_with_property(event.state, "facing", facing))
    }
}

pub struct Entity;

#[mod_api::horizon_part]
impl BlockPart for Entity {}

#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        render::client_tick(host, event.pos, event.state);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        render::submit(host, event);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        if let Some(value) = event.entity.nbt.get(&"BcVisual".into()) {
            tag.insert("BcVisual".into(), value.clone());
        }
        (!tag.is_empty()).then_some(tag)
    }

    fn block_entity_on_load(&self, mut side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = &mut side {
            let host = &mut **host;
            let Some(level) = event.entity.level(&*host) else { return };
            let Some(pos) = event.entity.position(&*host) else { return };
            let Some(name) = level.dimension().id(&*host) else { return };
            store::refresh(host, pos);
            loaded_add(&name, pos);
        }
    }

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        drop_tanks(level, pos, event.drops);
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let _ = BLOCK_KEY.set(block);
    let kind = r.block_entity_type("distiller").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, Entity).map_err(|error| format!("{error:?}"))?;
    r.block_entity_capability_before_game(&FLUIDS, &kind, provider);
    r.block_part(block, BlockDef);
    store::declare_if(
        r,
        kind,
        block,
        |_, _, _| true,
        MachineSpec::new(vec![
            TankSpec::new("in", TANK_CAPACITY).io(true, false),
            TankSpec::new("gasOut", TANK_CAPACITY).io(false, true),
            TankSpec::new("liquidOut", TANK_CAPACITY).io(false, true),
        ])
        .faces([Face::Closed; 6]),
    );
    r.block_capability(&crate::energy::MJ, &block, |_, at, _, _| {
        Some(Box::new(DistillerMji { pos: at.pos }) as Box<dyn MjHandler>)
    });
    r.block_capability(&crate::statement::HAS_WORK, &block, |_, at, _, _| {
        Some(Box::new(HasWork { pos: at.pos }) as Box<dyn Work>)
    });
    Ok(())
}
