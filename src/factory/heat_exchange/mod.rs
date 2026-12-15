//! `buildcraftfactory:heat_exchange`: BCCE's `BlockHeatExchange` and `TileHeatExchange`.
//!
//! A same-facing horizontal chain of 3 to 5 blocks; the first is the Start section and the last
//! the End section. Only Start and End hold two 2 000 mB tanks (in the block entity's `TANKS`
//! attachment), so a chain rebuilt or rotated by the wrench moves fluid by position without
//! caching a second copy anywhere. Start runs the warm-up state machine and the exact heat
//! balance; both sections push their outputs and Start's four container slots move fluid every
//! fifth tick.

pub mod gui;
pub mod logic;
pub mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::factory::recipe;
use crate::factory::recipe_host;
use crate::fluid::store::{self, Face as TankFace, GameStack, MachineSpec, Stored, TankSpec};
use crate::gui::menu as gui_menu;
use crate::util::{self, Pos};

use logic::{
    Face, HeatRecipeView, HeatStartState, HeatTileState, HeatTransfer, Neighbor, ProgressState,
    SectionKind, StructurePlan, TankView, ExchangeView, TANK_CAPACITY,
    AUTO_OUTPUT_LIMIT,
};

pub const BLOCK: &str = "buildcraftfactory:heat_exchange";
pub const MENU: &str = "buildcraftfactory:heat_exchange";

static BLOCK_KEY: OnceLock<BlockKey> = OnceLock::new();
static SMOKE: OnceLock<ParticleKey> = OnceLock::new();
static CLOUD: OnceLock<ParticleKey> = OnceLock::new();

pub fn block() -> BlockKey {
    *BLOCK_KEY.get().expect("the heat exchanger block is registered")
}

pub(crate) fn smoke_key() -> Option<ParticleKey> {
    SMOKE.get().copied()
}

pub(crate) fn cloud_key() -> Option<ParticleKey> {
    CLOUD.get().copied()
}

fn spec_start_storage() -> &'static MachineSpec {
    static SPEC: OnceLock<&'static MachineSpec> = OnceLock::new();
    SPEC.get_or_init(|| {
        Box::leak(Box::new(
            MachineSpec::new(vec![
                TankSpec::new("input", TANK_CAPACITY).configured(|| crate::config::get().heat_capacity).io(true, true),
                TankSpec::new("output", TANK_CAPACITY).configured(|| crate::config::get().heat_capacity).io(false, true),
            ])
            .faces([TankFace::Closed; 6]),
        ))
    })
}

fn spec_end_storage() -> &'static MachineSpec {
    static SPEC: OnceLock<&'static MachineSpec> = OnceLock::new();
    SPEC.get_or_init(|| {
        Box::leak(Box::new(
            MachineSpec::new(vec![
                TankSpec::new("input", TANK_CAPACITY).configured(|| crate::config::get().heat_capacity).io(true, true),
                TankSpec::new("output", TANK_CAPACITY).configured(|| crate::config::get().heat_capacity).io(false, true),
            ])
            .faces([TankFace::Closed; 6]),
        ))
    })
}

fn spec_for(kind: SectionKind) -> &'static MachineSpec {
    match kind {
        SectionKind::Start => spec_start_storage(),
        SectionKind::End => spec_end_storage(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileState {
    pub tile: HeatTileState,
    pub owner: String,
}

impl Default for TileState {
    fn default() -> Self {
        Self { tile: HeatTileState::default(), owner: String::new() }
    }
}

impl TileState {
    pub fn kind(&self) -> Option<SectionKind> {
        self.tile.kind
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visible {
    pub kind: u8,
    pub middle_count: u8,
    pub end: Pos,
    pub state: u8,
    pub progress: i32,
    pub owner: String,
}

impl Default for Visible {
    fn default() -> Self {
        Self {
            kind: 0,
            middle_count: 0,
            end: [0, 0, 0],
            state: 0,
            progress: 0,
            owner: String::new(),
        }
    }
}

pub(super) static STATE: AttachmentType<TileState> = AttachmentType {
    namespace: "buildcraftfactory",
    name: "heat_exchange_state",
    default: TileState::default,
    codec: Some(AttachmentCodec { encode: encode_state, decode: decode_state }),
    copy_on_death: false,
    sync: false,
};

pub static VISIBLE: AttachmentType<Visible> = AttachmentType {
    namespace: "buildcraftfactory",
    name: "heat_exchange_visible",
    default: Visible::default,
    codec: Some(AttachmentCodec { encode: encode_visible, decode: decode_visible }),
    copy_on_death: false,
    sync: true,
};

fn holder(pos: Pos) -> Holder {
    Holder::BlockEntity(pos)
}

struct NbtFields<'a>(&'a Compound);

impl logic::SavedFields for NbtFields<'_> {
    fn i64(&self, key: &str) -> Option<i64> {
        self.0.get(&key.into()).and_then(|tag| match tag {
            Tag::Long(value) => Some(*value),
            Tag::Int(value) => Some(i64::from(*value)),
            _ => None,
        })
    }

    fn string(&self, key: &str) -> Option<String> {
        self.0.get(&key.into()).and_then(|tag| match tag {
            Tag::String(value) => value.to_string().ok(),
            _ => None,
        })
    }
}

struct NbtFieldsMut<'a>(&'a mut Compound);

impl logic::SavedFieldsMut for NbtFieldsMut<'_> {
    fn set_i64(&mut self, key: &str, value: i64) {
        self.0.insert(key.into(), Tag::Long(value));
    }

    fn set_string(&mut self, key: &str, value: &str) {
        self.0.insert(key.into(), Tag::String(value.into()));
    }
}

fn encode_state(state: &TileState) -> Result<Compound, AttachmentError> {
    let mut out = Compound::new();
    logic::save_state(&state.tile, &mut NbtFieldsMut(&mut out));
    if !state.owner.is_empty() {
        out.insert("owner".into(), Tag::String(state.owner.as_str().into()));
    }
    Ok(out)
}

fn decode_state(data: &Compound) -> Result<TileState, AttachmentError> {
    Ok(TileState {
        tile: logic::load_state(&NbtFields(data)),
        owner: util::text(data, "owner").unwrap_or_default(),
    })
}

fn encode_visible(visible: &Visible) -> Result<Compound, AttachmentError> {
    let mut out = Compound::new();
    out.insert("kind".into(), Tag::Int(i32::from(visible.kind)));
    out.insert("middle_count".into(), Tag::Int(i32::from(visible.middle_count)));
    out.insert("end".into(), Tag::IntArray(vec![visible.end[0], visible.end[1], visible.end[2]]));
    out.insert("state".into(), Tag::Int(i32::from(visible.state)));
    out.insert("progress".into(), Tag::Int(visible.progress));
    if !visible.owner.is_empty() {
        out.insert("owner".into(), Tag::String(visible.owner.as_str().into()));
    }
    Ok(out)
}

fn decode_visible(data: &Compound) -> Result<Visible, AttachmentError> {
    let end = match data.get(&"end".into()) {
        Some(Tag::IntArray(values)) if values.len() == 3 => [values[0], values[1], values[2]],
        _ => [0, 0, 0],
    };
    Ok(Visible {
        kind: util::int(data, "kind").clamp(0, 2) as u8,
        middle_count: util::int(data, "middle_count").clamp(0, 3) as u8,
        end,
        state: util::int(data, "state").clamp(0, 3) as u8,
        progress: util::int(data, "progress").clamp(0, crate::config::get().heat_warmup),
        owner: util::text(data, "owner").unwrap_or_default(),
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

fn load_state(host: &mut dyn ServerHost, pos: Pos) -> TileState {
    (*super::hot::HEAT.read(host, pos)).clone()
}

fn save_state(host: &mut dyn ServerHost, pos: Pos, state: &TileState) {
    super::hot::HEAT.put(host.dimension(), pos, state.clone());
}

fn read_tanks(host: &mut dyn ServerHost, pos: Pos) -> Stored {
    (*super::hot::TANKS.read(host, pos)).clone()
}

fn stored_fluid(stored: &Stored, name: &str) -> Option<GameStack> {
    stored
        .tanks
        .iter()
        .find(|(tank, _)| tank == name)
        .and_then(|(_, stack)| stack.clone())
        .filter(|stack| stack.amount > 0 && !stack.fluid.0.is_empty())
}

fn make_stored(input: Option<GameStack>, output: Option<GameStack>) -> Stored {
    let mut tanks = Vec::new();
    if let Some(input) = input.filter(|stack| stack.amount > 0) {
        tanks.push(("input".to_owned(), Some(input)));
    }
    if let Some(output) = output.filter(|stack| stack.amount > 0) {
        tanks.push(("output".to_owned(), Some(output)));
    }
    Stored { tanks }
}

fn tank_view(stack: Option<&GameStack>) -> TankView<'_> {
    match stack {
        Some(stack) if stack.amount > 0 => TankView {
            fluid: Some(stack.fluid.0.as_str()),
            amount: u32::try_from(stack.amount).unwrap_or(u32::MAX),
            capacity: crate::config::get().heat_capacity,
            components: stack.components.is_some(),
        },
        _ => TankView { fluid: None, amount: 0, capacity: crate::config::get().heat_capacity, components: false },
    }
}

fn facing_of(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Face> {
    let states = host.block_states();
    let state = level.block_state(host, pos)?;
    state.property(&states, "facing").ok().flatten().and_then(Face::from_name)
}

fn direction_side(face: Face) -> Option<usize> {
    util::direction(face.name())
}

fn chunk_loaded(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    host.chunk(level, [pos[0] >> 4, pos[2] >> 4]).is_some()
}

fn scan_chain(host: &mut dyn ServerHost, level: LevelRef, origin: Pos, facing: Face) -> Option<Vec<Pos>> {
    let key = block();
    logic::scan_chain(origin, facing, |pos| {
        if !chunk_loaded(host, level, pos) {
            return Neighbor::Unloaded;
        }
        let Some(state) = level.block_state(&*host, pos) else { return Neighbor::Other };
        if state.block() != key {
            return Neighbor::Other;
        }
        let states = host.block_states();
        match state.property(&states, "facing").ok().flatten().and_then(Face::from_name) {
            Some(other) => Neighbor::Exchanger(other),
            None => Neighbor::Other,
        }
    })
}

fn set_props(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, props: &[(&str, &str)]) {
    let key = block();
    let Some(mut state) = level.block_state(&*host, pos).filter(|state| state.block() == key) else { return };
    let states = host.block_states();
    let mut changed = false;
    for (name, value) in props {
        if state.property(&states, name).ok().flatten() == Some(*value) {
            continue;
        }
        let Ok(next) = state.with(&states, name, value) else { continue };
        state = next;
        changed = true;
    }
    if changed {
        let _ = level.set_block(&mut *host, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE);
    }
}

fn connected_flags(host: &dyn Host, level: LevelRef, pos: Pos, facing: Face) -> (bool, bool) {
    let same = |at: Pos| -> bool {
        let Some(state) = level.block_state(host, at) else { return false };
        if state.block() != block() {
            return false;
        }
        let states = host.block_states();
        state.property(&states, "facing").ok().flatten().and_then(Face::from_name) == Some(facing)
    };
    (same(facing.clockwise().offset(pos, 1)), same(facing.counter_clockwise().offset(pos, 1)))
}

fn write_block_state(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, part: &str, facing: Face) {
    let (left, right) = connected_flags(host, level, pos, facing);
    set_props(
        host,
        level,
        pos,
        &[
            ("part", part),
            ("connected_y", "false"),
            ("connected_left", if left { "true" } else { "false" }),
            ("connected_right", if right { "true" } else { "false" }),
        ],
    );
}

fn update_visible(host: &mut dyn ServerHost, pos: Pos, want: Visible) {
    let old = VISIBLE.get_existing(host, holder(pos)).ok().flatten().unwrap_or_default();
    if old != want {
        let _ = VISIBLE.set(host, holder(pos), want);
        let dimension = host.dimension();
        if let Some(level) = host.level(&dimension) {
            crate::factory::bump_visual(host, level, pos);
        }
    }
}

fn spawn_shards(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, fluid: &str, amount: u32) {
    if amount == 0 {
        return;
    }
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    for stack in crate::factory::tank::shards(fluid, amount) {
        let _ = level.spawn_item(host, at[0], at[1], at[2], stack, 10);
    }
}

fn drop_tanks_as_items(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, stored: &Stored) {
    for (_, stack) in &stored.tanks {
        let Some(stack) = stack else { continue };
        if stack.amount > 0 && !stack.fluid.0.is_empty() {
            spawn_shards(host, level, pos, &stack.fluid.0, u32::try_from(stack.amount).unwrap_or(u32::MAX));
        }
    }
}

fn write_section(host: &mut dyn ServerHost, pos: Pos, kind: SectionKind, input: Option<GameStack>, output: Option<GameStack>) -> bool {
    let spec = spec_for(kind);
    store::edit(host, pos, spec, |tanks| {
        for index in 0..tanks.len() {
            let name = spec.tanks[index].name;
            let mut fluid = if name == "input" {
                input.clone()
            } else if name == "output" {
                output.clone()
            } else {
                None
            };
            if let Some(stack) = fluid.as_mut() {
                stack.amount = stack.amount.min(u64::from(crate::config::get().heat_capacity));
            }
            if let Some(tank) = tanks.get_mut(index) {
                tank.set_fluid(fluid);
            }
        }
    })
    .is_some()
}

fn clear_section_tanks(host: &mut dyn ServerHost, pos: Pos, kind: SectionKind) -> bool {
    store::edit(host, pos, spec_for(kind), |tanks| {
        for tank in tanks.iter_mut() {
            tank.set_fluid(None);
        }
    })
    .is_some()
}

fn merge_tank(
    target: &mut Option<GameStack>,
    source: &mut Option<GameStack>,
    capacity: u32,
    overflow: &mut Vec<(Pos, String, u32)>,
    at: Pos,
) {
    let Some(mut src) = source.take() else { return };
    if src.amount == 0 || src.fluid.0.is_empty() {
        return;
    }
    if src.amount > u64::from(capacity) {
        let excess = u32::try_from(src.amount - u64::from(capacity)).unwrap_or(u32::MAX);
        src.amount = u64::from(capacity);
        overflow.push((at, src.fluid.0.clone(), excess));
    }
    let compatible = match target.as_ref() {
        None => true,
        Some(t) => t.fluid == src.fluid && t.components == src.components,
    };
    if compatible {
        let have = target.as_ref().map_or(0, |t| t.amount);
        let room = u64::from(capacity).saturating_sub(have);
        let take = room.min(src.amount);
        if take > 0 {
            match target.as_mut() {
                Some(t) => t.amount += take,
                None => *target = Some(GameStack { amount: take, ..src.clone() }),
            }
            src.amount -= take;
        }
    }
    if src.amount > 0 {
        overflow.push((at, src.fluid.0.clone(), u32::try_from(src.amount).unwrap_or(u32::MAX)));
    }
}

/// The heat exchangers of each loaded dimension, and the positions whose chain must be rescanned.
static LOADED: LazyLock<Mutex<BTreeMap<String, BTreeSet<Pos>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static PENDING: LazyLock<Mutex<BTreeMap<String, BTreeSet<Pos>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static UNLOADS: LazyLock<Mutex<BTreeMap<(String, [i32; 2]), u64>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static LAST_CLICK: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
#[derive(Default)]
struct Controllers {
    endpoints: BTreeMap<Pos, Pos>,
    active: BTreeSet<Pos>,
    containers: BTreeSet<Pos>,
}

static CONTROLLERS: LazyLock<Mutex<BTreeMap<String, Controllers>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

pub(super) fn wake_all() {
    for controllers in lock(&CONTROLLERS).values_mut() {
        controllers.active.extend(controllers.endpoints.values().copied());
    }
}

pub(crate) fn wake(dimension: &str, pos: Pos) {
    if let Some(controllers) = lock(&CONTROLLERS).get_mut(dimension)
        && let Some(start) = controllers.endpoints.get(&pos)
    {
        controllers.active.insert(*start);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn loaded_add(dimension: &str, pos: Pos) {
    lock(&LOADED).entry(dimension.to_owned()).or_default().insert(pos);
}

fn loaded_remove(dimension: &str, pos: Pos) {
    lock(&LOADED).entry(dimension.to_owned()).or_default().remove(&pos);
    if let Some(controllers) = lock(&CONTROLLERS).get_mut(dimension) {
        controllers.endpoints.retain(|at, start| *at != pos && *start != pos);
        controllers.active.remove(&pos);
        controllers.containers.remove(&pos);
    }
}

pub fn enqueue(dimension: &str, pos: Pos) {
    lock(&PENDING).entry(dimension.to_owned()).or_default().insert(pos);
}

fn enqueue_neighbours(dimension: &str, pos: Pos) {
    enqueue(dimension, pos);
    for face in [Face::North, Face::East, Face::South, Face::West] {
        enqueue(dimension, face.offset(pos, 1));
    }
}

fn menu_data(host: &mut dyn ServerHost, level: LevelRef, start: Pos) -> Option<Vec<i32>> {
    let state = load_state(host, start);
    if state.kind() != Some(SectionKind::Start) {
        return None;
    }
    let middle = state.tile.start.middle_count;
    let end = if (1..=3).contains(&middle) {
        facing_of(&*host, level, start)
            .map(|facing| facing.counter_clockwise().offset(start, i32::from(middle) + 1))
            .filter(|end| chunk_loaded(&*host, level, *end))
    } else {
        None
    };
    let start_tanks = read_tanks(host, start);
    let end_tanks = end.map(|end| read_tanks(host, end)).unwrap_or_default();
    let order = [
        stored_fluid(&start_tanks, "input"),
        stored_fluid(&start_tanks, "output"),
        stored_fluid(&end_tanks, "input"),
        stored_fluid(&end_tanks, "output"),
    ];
    let mut data = Vec::with_capacity(gui::DATA_SLOTS);
    for stack in &order {
        let (fluid, amount) = match stack {
            Some(stack) if stack.amount > 0 => {
                (fluid_code(&stack.fluid.0), u32::try_from(stack.amount).unwrap_or(u32::MAX))
            }
            _ => (0, 0),
        };
        push_tank_data(&mut data, fluid, amount, crate::config::get().heat_capacity);
    }
    let packed = logic::packed_progress(&state.tile.start, crate::config::get().heat_warmup);
    data.push(packed);
    Some(data)
}

fn push_tank_data(data: &mut Vec<i32>, fluid: i32, amount: u32, capacity: u32) {
    let amount = i32::try_from(amount).unwrap_or(i32::MAX);
    let capacity = i32::try_from(capacity).unwrap_or(i32::MAX);
    pack_i32(fluid, data);
    pack_i32(amount, data);
    pack_i32(fluid, data);
    pack_i32(amount, data);
    pack_i32(capacity, data);
    pack_i32(-1, data);
    pack_i32(-1, data);
}

/// Our compact fluid code: 0 none, 1 water, 2 lava, 3+ index into `fluid::table::FLUIDS`.
fn fluid_code(id: &str) -> i32 {
    match id {
        "minecraft:water" => 1,
        "minecraft:lava" => 2,
        _ => crate::fluid::table::FLUIDS
            .iter()
            .position(|fluid| fluid.id() == id)
            .map_or(0, |index| index as i32 + 3),
    }
}

pub fn fluid_from_code(code: i32) -> Option<String> {
    match code {
        1 => Some("minecraft:water".to_owned()),
        2 => Some("minecraft:lava".to_owned()),
        n if n >= 3 => crate::fluid::table::FLUIDS.get((n - 3) as usize).map(|fluid| fluid.id()),
        _ => None,
    }
}

pub fn pack_i32(value: i32, out: &mut Vec<i32>) {
    out.push(i32::from((value & 0xffff) as u16 as i16));
    out.push(i32::from(((value >> 16) & 0xffff) as u16 as i16));
}

pub fn unpack_i32(data: &[i32], at: usize) -> i32 {
    if data.len() < at + 2 {
        return 0;
    }
    let low = i32::from(data[at] as i16 as u16);
    let high = i32::from(data[at + 1] as i16 as u16);
    low | (high << 16)
}

fn can_accept_input(host: &mut dyn ServerHost, kind: SectionKind, tank: usize, fluid: &str) -> bool {
    if tank != 0 {
        return tank == 1;
    }
    let recipes = recipe_host::recipes(host);
    match kind {
        SectionKind::Start => recipes.find_heating(fluid).is_some(),
        SectionKind::End => recipes.find_cooling(fluid).is_some(),
    }
}

fn reconcile(host: &mut dyn ServerHost, level: LevelRef, chain: &[Pos]) {
    {
        let mut all = lock(&CONTROLLERS);
        let controllers = all.entry(host.dimension().to_owned()).or_default();
        for at in chain {
            controllers.endpoints.remove(at);
            controllers.active.remove(at);
            controllers.containers.remove(at);
        }
    }
    let states: Vec<TileState> = chain.iter().map(|pos| load_state(host, *pos)).collect();
    let kinds: Vec<Option<SectionKind>> = states.iter().map(TileState::kind).collect();
    match logic::plan_structure(&kinds) {
        StructurePlan::Invalid { clear: _ } => {
            for (index, pos) in chain.iter().enumerate() {
                let stored = read_tanks(host, *pos);
                if !clear_section_tanks(host, *pos, SectionKind::Start) {
                    enqueue(host.dimension(), *pos);
                    continue;
                }
                drop_tanks_as_items(host, level, *pos, &stored);
                store::refresh(host, *pos);
                let mut state = states[index].clone();
                state.tile = HeatTileState::default();
                if state != states[index] {
                    save_state(host, *pos, &state);
                }
                update_visible(
                    host,
                    *pos,
                    Visible { owner: states[index].owner.clone(), ..Visible::default() },
                );
                if let Some(facing) = facing_of(&*host, level, *pos) {
                    write_block_state(host, level, *pos, "middle", facing);
                }
            }
            return;
        }
        StructurePlan::Valid { start_sources, end_sources, start_dest, end_dest, middle_count } => {
            let start_set: BTreeSet<usize> = start_sources.iter().copied().collect();
            let end_set: BTreeSet<usize> = end_sources.iter().copied().collect();
            let mut overflow: Vec<(Pos, String, u32)> = Vec::new();
            let mut start_input: Option<GameStack> = None;
            let mut start_output: Option<GameStack> = None;
            let mut end_input: Option<GameStack> = None;
            let mut end_output: Option<GameStack> = None;
            let mut retained_start = HeatStartState::default();
            let mut retained_owner = String::new();
            for (order, &index) in start_sources.iter().enumerate() {
                let pos = chain[index];
                let stored = read_tanks(host, pos);
                let mut input = stored_fluid(&stored, "input");
                let mut output = stored_fluid(&stored, "output");
                if order == 0 {
                    start_input = input.take();
                    start_output = output.take();
                    retained_start = states[index].tile.start.clone();
                    retained_owner = states[index].owner.clone();
                } else {
                    merge_tank(&mut start_input, &mut input, crate::config::get().heat_capacity, &mut overflow, pos);
                    merge_tank(&mut start_output, &mut output, crate::config::get().heat_capacity, &mut overflow, pos);
                }
            }
            for (order, &index) in end_sources.iter().enumerate() {
                let pos = chain[index];
                let stored = read_tanks(host, pos);
                let mut input = stored_fluid(&stored, "input");
                let mut output = stored_fluid(&stored, "output");
                if order == 0 {
                    end_input = input.take();
                    end_output = output.take();
                } else {
                    merge_tank(&mut end_input, &mut input, crate::config::get().heat_capacity, &mut overflow, pos);
                    merge_tank(&mut end_output, &mut output, crate::config::get().heat_capacity, &mut overflow, pos);
                }
            }
            for (index, pos) in chain.iter().enumerate() {
                if !start_set.contains(&index) && !end_set.contains(&index) {
                    let stored = read_tanks(host, *pos);
                    for (_, stack) in stored.tanks {
                        if let Some(stack) = stack {
                            overflow.push((*pos, stack.fluid.0, u32::try_from(stack.amount).unwrap_or(u32::MAX)));
                        }
                    }
                }
            }
            let start_pos = chain[start_dest];
            let end_pos = chain[end_dest];
            let moved = host
                .transaction(|host, _| -> Result<(), ()> {
                    for pos in chain {
                        if !clear_section_tanks(host, *pos, SectionKind::Start) {
                            return Err(());
                        }
                    }
                    if !write_section(host, start_pos, SectionKind::Start, start_input.clone(), start_output.clone()) {
                        return Err(());
                    }
                    if !write_section(host, end_pos, SectionKind::End, end_input.clone(), end_output.clone()) {
                        return Err(());
                    }
                    Ok(())
                })
                .is_ok();
            if !moved {
                enqueue(host.dimension(), start_pos);
                return;
            }
            {
                let mut all = lock(&CONTROLLERS);
                let controllers = all.entry(host.dimension().to_owned()).or_default();
                controllers.endpoints.insert(start_pos, start_pos);
                controllers.endpoints.insert(end_pos, start_pos);
                controllers.active.insert(start_pos);
                controllers.containers.insert(start_pos);
            }
            for pos in chain {
                store::refresh(host, *pos);
            }
            let mut new_states = states.clone();
            for (index, pos) in chain.iter().enumerate() {
                let mut state = states[index].clone();
                if index == start_dest {
                    state.tile = HeatTileState {
                        kind: Some(SectionKind::Start),
                        start: HeatStartState {
                            progress: retained_start.progress,
                            progress_state: retained_start.progress_state,
                            middle_count,
                            coolant_charge: retained_start.coolant_charge,
                            heatant_charge: retained_start.heatant_charge,
                        },
                    };
                    if !retained_owner.is_empty() {
                        state.owner = retained_owner.clone();
                    }
                } else if index == end_dest {
                    state.tile = HeatTileState { kind: Some(SectionKind::End), start: HeatStartState::default() };
                } else {
                    state.tile = HeatTileState::default();
                }
                if state != states[index] {
                    save_state(host, *pos, &state);
                }
                new_states[index] = state;
            }
            let start_state = &new_states[start_dest];
            if let Some(entity) = host.block_entity(level, start_pos) {
                size_items(host, entity);
            }
            for (index, pos) in chain.iter().enumerate() {
                let part = if index == start_dest {
                    "start"
                } else if index == end_dest {
                    "end"
                } else {
                    "middle"
                };
                if let Some(facing) = facing_of(&*host, level, *pos) {
                    write_block_state(host, level, *pos, part, facing);
                }
                let want = if index == start_dest {
                    Visible {
                        kind: 1,
                        middle_count,
                        end: end_pos,
                        state: start_state.tile.start.progress_state.ordinal(),
                        progress: start_state.tile.start.progress,
                        owner: start_state.owner.clone(),
                    }
                } else if index == end_dest {
                    Visible { kind: 2, ..Visible::default() }
                } else {
                    Visible::default()
                };
                update_visible(host, *pos, want);
            }
            for (at, fluid, amount) in overflow {
                spawn_shards(host, level, at, &fluid, amount);
            }
        }
    }
}

/// `Hooks::level_tick_post`: rescans chains marked by block/neighbour changes, then advances every
/// loaded Start section.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let batch = {
        let mut pending = lock(&PENDING);
        let mut taken = Vec::new();
        if let Some(set) = pending.get_mut(name) {
            while taken.len() < 128 {
                if let Some(pos) = set.pop_first() {
                    taken.push(pos);
                } else {
                    break;
                }
            }
            if set.is_empty() {
                pending.remove(name);
            }
        }
        taken
    };
    for pos in batch {
        let Some(state) = level.block_state(&*host, pos) else { continue };
        if state.block() != block() {
            continue;
        }
        let Some(facing) = facing_of(&*host, level, pos) else { continue };
        let Some(chain) = scan_chain(host, level, pos, facing) else {
            enqueue(name, pos);
            continue;
        };
        let mut pending = lock(&PENDING);
        if let Some(set) = pending.get_mut(name) {
            for at in &chain {
                set.remove(at);
            }
            if set.is_empty() {
                pending.remove(name);
            }
        }
        drop(pending);
        reconcile(host, level, &chain);
    }

    let active = lock(&CONTROLLERS).get_mut(name)
        .map(|controllers| std::mem::take(&mut controllers.active))
        .unwrap_or_default();
    for pos in active {
        let Some(state) = level.block_state(&*host, pos) else {
            loaded_remove(name, pos);
            continue;
        };
        if state.block() != block() {
            loaded_remove(name, pos);
            continue;
        }
        let tile_state = load_state(host, pos);
        if tile_state.kind() == Some(SectionKind::Start)
            && let Some(facing) = state.property(&host.block_states(), "facing").ok().flatten().and_then(Face::from_name)
            && tick_start(host, level, pos, tile_state, facing)
        {
            wake(name, pos);
        }
    }
    let watching = lock(&CONTROLLERS).get(name).is_some_and(|known| !known.containers.is_empty());
    if watching && level.game_time(host).is_some_and(|time| time % 5 == 0) {
        let pairs = lock(&CONTROLLERS).get(name).map(|controllers| {
            controllers.endpoints.iter().filter_map(|(&end, &start)| {
                (end != start && controllers.containers.contains(&start)).then_some((start, end))
            }).collect::<Vec<_>>()
        }).unwrap_or_default();
        for (start, end) in pairs {
            if !process_container_slots(host, level, start, end)
                && let Some(known) = lock(&CONTROLLERS).get_mut(name)
            {
                known.containers.remove(&start);
            }
        }
    }
    update_open_menus(host, level, name);
}

fn update_open_menus(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let open = gui_menu::open_positions();
    if open.is_empty() {
        return;
    }
    let positions: Vec<Pos> = {
        let all = lock(&LOADED);
        all.get(name)
            .map(|set| set.iter().copied().filter(|pos| open.contains(pos)).collect())
            .unwrap_or_default()
    };
    for pos in positions {
        let Some(entity) = host.block_entity(level, pos) else { continue };
        let watched = entity.viewers(&*host).is_some_and(|viewers| !viewers.is_empty());
        if !watched {
            continue;
        }
        let Some(data) = menu_data(host, level, pos) else { continue };
        if entity.data_slots(&*host).as_deref() == Some(data.as_slice()) {
            continue;
        }
        let _ = entity.set_data_slots(host, data);
    }
}

pub fn block_changed(dimension: &str, pos: Pos, old: BlockState, new: BlockState) {
    let key = block();
    let was = old.block() == key;
    let now = new.block() == key;
    if was && !now {
        loaded_remove(dimension, pos);
        enqueue_neighbours(dimension, pos);
    } else if !was && now {
        loaded_add(dimension, pos);
        enqueue_neighbours(dimension, pos);
    } else if was && now && old != new {
        enqueue_neighbours(dimension, pos);
    }
}

pub fn chunk_unloaded(dimension: &str, chunk: [i32; 2]) {
    let inside = |pos: &Pos| (pos[0] >> 4, pos[2] >> 4) == (chunk[0], chunk[1]);
    if let Some(set) = lock(&LOADED).get_mut(dimension) {
        set.retain(|pos| !inside(pos));
    }
    if let Some(set) = lock(&PENDING).get_mut(dimension) {
        set.retain(|pos| !inside(pos));
    }
    if let Some(controllers) = lock(&CONTROLLERS).get_mut(dimension) {
        controllers.endpoints.retain(|at, start| !inside(at) && !inside(start));
        controllers.active.retain(|pos| !inside(pos));
        controllers.containers.retain(|pos| !inside(pos));
    }
    *lock(&UNLOADS).entry((dimension.to_owned(), chunk)).or_default() += 1;
    render::forget_chunk(chunk);
}

pub fn unloaded(dimension: Option<&str>) {
    let mut loaded = lock(&LOADED);
    let mut pending = lock(&PENDING);
    match dimension {
        Some(name) => {
            loaded.remove(name);
            pending.remove(name);
            lock(&CONTROLLERS).remove(name);
        }
        None => {
            loaded.clear();
            pending.clear();
            lock(&CONTROLLERS).clear();
        }
    }
    drop(loaded);
    drop(pending);
    render::reset();
}

pub fn client_level() {
    render::reset();
}

fn debug_fluid_id(name: &str) -> String {
    match name {
        "water" => "minecraft:water".to_owned(),
        "lava" => "minecraft:lava".to_owned(),
        name if name.contains(':') => name.to_owned(),
        name => format!("buildcraftenergy:{name}"),
    }
}

fn debug_tank_text(stored: &Stored, name: &str) -> String {
    match stored_fluid(stored, name) {
        Some(stack) => format!("{}:{}", stack.fluid.0, stack.amount),
        None => "empty".to_owned(),
    }
}

pub fn debug_line(host: &mut dyn ServerHost, pos: Pos) -> Option<String> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let part = block_state_part(&*host, level, pos).unwrap_or("none");
    let facing = facing_of(&*host, level, pos).map_or("-", Face::name);
    let state = load_state(host, pos);
    let end = if state.kind() == Some(SectionKind::Start) {
        end_position(host, level, pos, &state)
    } else {
        None
    };
    let stored = read_tanks(host, pos);
    let end_stored = end.map(|end| read_tanks(host, end)).unwrap_or_default();
    let visible = read_visible(&*host, pos);
    let time = level.game_time(host).unwrap_or(0);
    let end_text = match end {
        Some(end) => format!("{},{},{}", end[0], end[1], end[2]),
        None => "-".to_owned(),
    };
    Some(format!(
        "section={} facing={} part={} middle_count={} end={} has_end={} progress={} state={} coolant={} heatant={} owner={} input={} output={} end_input={} end_output={} unloads={} visible={}/{}/{}/{} time={}",
        match state.kind() {
            Some(SectionKind::Start) => "start",
            Some(SectionKind::End) => "end",
            None => "none",
        },
        facing,
        part,
        state.tile.start.middle_count,
        end_text,
        u8::from(end.is_some()),
        state.tile.start.progress,
        state.tile.start.progress_state.ordinal(),
        state.tile.start.coolant_charge,
        state.tile.start.heatant_charge,
        if state.owner.is_empty() { "-" } else { &state.owner },
        debug_tank_text(&stored, "input"),
        debug_tank_text(&stored, "output"),
        debug_tank_text(&end_stored, "input"),
        debug_tank_text(&end_stored, "output"),
        debug_unloads(&*host, pos),
        visible.kind,
        visible.middle_count,
        visible.state,
        visible.progress,
        time,
    ))
}

pub fn debug_set_tank(host: &mut dyn ServerHost, pos: Pos, which: &str, fluid: &str, amount: u64) -> Option<()> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let part = block_state_part(&*host, level, pos)?;
    let kind = match part {
        "start" => SectionKind::Start,
        "end" => SectionKind::End,
        _ => return None,
    };
    let index = match which {
        "input" | "in" => 0,
        "output" | "out" => 1,
        _ => return None,
    };
    if amount > 0 {
        let id = debug_fluid_id(fluid);
        host.fluid_key(&id)?;
        store::edit(host, pos, spec_for(kind), |tanks| {
            if let Some(tank) = tanks.get_mut(index) {
                tank.set_fluid(Some(GameStack {
                    fluid: store::FluidId::new(&id),
                    components: None,
                    amount: amount.min(u64::from(crate::config::get().heat_capacity)),
                }));
            }
        })?;
    } else {
        store::edit(host, pos, spec_for(kind), |tanks| {
            if let Some(tank) = tanks.get_mut(index) {
                tank.set_fluid(None);
            }
        })?;
    }
    store::refresh(host, pos);
    Some(())
}

/// Test fixture: put a Start section straight into `state` at `progress` and tell clients.
pub fn debug_set_progress(host: &mut dyn ServerHost, pos: Pos, progress: i32, state_ordinal: i32) -> Option<()> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let mut state = load_state(host, pos);
    if state.kind() != Some(SectionKind::Start) {
        return None;
    }
    state.tile.start.progress = progress.clamp(0, crate::config::get().heat_warmup);
    state.tile.start.progress_state = ProgressState::from_ordinal_i32(state_ordinal);
    save_state(host, pos, &state);
    wake(host.dimension(), pos);
    let end = end_position(host, level, pos, &state);
    update_visible(
        host,
        pos,
        Visible {
            kind: 1,
            middle_count: state.tile.start.middle_count,
            end: end.unwrap_or([0, 0, 0]),
            state: state.tile.start.progress_state.ordinal(),
            progress: state.tile.start.progress,
            owner: state.owner.clone(),
        },
    );
    Some(())
}

pub fn debug_unloads(host: &dyn Host, pos: Pos) -> u64 {
    lock(&UNLOADS)
        .get(&(host.dimension().to_owned(), [pos[0] >> 4, pos[2] >> 4]))
        .copied()
        .unwrap_or(0)
}

pub fn debug_slots(host: &mut dyn ServerHost, pos: Pos) -> Option<String> {
    let level = host.level(host.dimension())?;
    if level.block(&*host, pos)? != block() {
        return None;
    }
    let entity = host.block_entity(level, pos)?;
    let data = entity.data_slots(&*host).unwrap_or_default();
    Some(format!(
        "slots={} input_code={} input_amount={} output_code={} output_amount={} end_input_code={} end_input_amount={} end_output_code={} end_output_amount={} progress={}",
        data.len(),
        unpack_i32(&data, 0),
        unpack_i32(&data, 2),
        unpack_i32(&data, 14),
        unpack_i32(&data, 16),
        unpack_i32(&data, 28),
        unpack_i32(&data, 30),
        unpack_i32(&data, 42),
        unpack_i32(&data, 44),
        unpack_i32(&data, 56),
    ))
}

pub fn debug_last_click() -> String {
    lock(&LAST_CLICK).clone()
}

fn push_tank(
    host: &mut dyn ServerHost,
    level: LevelRef,
    from_pos: Pos,
    kind: SectionKind,
    tank_index: usize,
    to_pos: Pos,
    to_side: usize,
    max: u32,
) -> u32 {
    let Some(to) = level.capability(host, &FLUIDS, to_pos, Some(Direction::ALL[to_side])) else { return 0 };
    let stored = read_tanks(host, from_pos);
    let name = spec_for(kind).tanks[tank_index].name;
    let Some(stack) = stored_fluid(&stored, name) else { return 0 };
    let want = u32::try_from(stack.amount.min(u64::from(max))).unwrap_or(u32::MAX);
    if want == 0 {
        return 0;
    }
    let Some(resource) = store::resource_of(host, &GameStack { amount: 1, ..stack.clone() }) else { return 0 };
    host.transaction(|host, tx| -> Result<u32, ()> {
        let went = to.insert_any(host, tx, &resource, want);
        if went == 0 {
            return Ok(0);
        }
        let drained = store::edit(host, from_pos, spec_for(kind), |tanks| {
            tanks
                .get_mut(tank_index)
                .and_then(|tank| tank.drain_fluid(&GameStack { amount: u64::from(went), ..stack.clone() }, false))
                .map_or(0, |out| out.amount)
        })
        .unwrap_or(0);
        if drained != u64::from(went) {
            return Err(());
        }
        Ok(went)
    })
    .unwrap_or(0)
}

fn push_outputs(host: &mut dyn ServerHost, level: LevelRef, start: Pos, end: Option<Pos>, facing: Face) {
    let clockwise = facing.clockwise();
    if let Some(side) = direction_side(clockwise) {
        let target = clockwise.offset(start, 1);
        push_tank(host, level, start, SectionKind::Start, 1, target, side ^ 1, AUTO_OUTPUT_LIMIT);
    }
    if let Some(end) = end {
        let target = [end[0], end[1] + 1, end[2]];
        push_tank(host, level, end, SectionKind::End, 1, target, 0, AUTO_OUTPUT_LIMIT);
    }
}

fn fill_tank(host: &mut dyn ServerHost, pos: Pos, kind: SectionKind, tank: usize, stack: &GameStack, amount: u64) -> u64 {
    let fluid_id = stack.fluid.0.clone();
    if !can_accept_input(host, kind, tank, &fluid_id) {
        return 0;
    }
    store::edit(host, pos, spec_for(kind), |tanks| {
        tanks.get_mut(tank).map_or(0, |tank| tank.fill(&GameStack { amount, ..stack.clone() }, false))
    })
    .unwrap_or(0)
}

fn drain_tank(host: &mut dyn ServerHost, pos: Pos, kind: SectionKind, tank: usize, stack: &GameStack, amount: u64) -> u64 {
    store::edit(host, pos, spec_for(kind), |tanks| {
        tanks
            .get_mut(tank)
            .and_then(|tank| tank.drain_fluid(&GameStack { amount, ..stack.clone() }, false))
            .map_or(0, |out| out.amount)
    })
    .unwrap_or(0)
}

fn transfer_slot(
    host: &mut dyn ServerHost,
    one: &ItemStack,
    tank_pos: Pos,
    kind: SectionKind,
    tank_index: usize,
    empty_item: bool,
    entity: BlockEntityRef,
    slot: u32,
) -> bool {
    if one.count() != 1 {
        return false;
    }
    host.transaction(|host, tx| -> Result<(), ()> {
        let place = host.scratch_slots(tx, one.clone()).map_err(|_| ())?.ok_or(())?;
        let cap = place.capability(host, &ITEM_FLUIDS).ok_or(())?;
        if empty_item {
            let resource = cap.resource(host, 0).ok_or(())?;
            let available = cap.amount(host, 0);
            let want = available.min(AUTO_OUTPUT_LIMIT);
            if want == 0 {
                return Err(());
            }
            let fluid = store::fluid_of(host, &resource).ok_or(())?;
            if !can_accept_input(host, kind, tank_index, &fluid.0) {
                return Err(());
            }
            let extracted = cap.extract(host, tx, 0, &resource, want);
            if extracted == 0 {
                return Err(());
            }
            let stack = GameStack {
                fluid,
                components: store::components_of(&resource),
                amount: u64::from(extracted),
            };
            let filled = fill_tank(host, tank_pos, kind, tank_index, &stack, u64::from(extracted));
            if filled < u64::from(extracted) {
                let remainder = extracted - u32::try_from(filled).unwrap_or(u32::MAX);
                let _ = cap.insert(host, tx, 0, &resource, remainder);
                if filled == 0 {
                    return Err(());
                }
            }
        } else {
            let stored = read_tanks(host, tank_pos);
            let stack = stored_fluid(&stored, spec_for(kind).tanks[tank_index].name).ok_or(())?;
            let resource = store::resource_of(host, &GameStack { amount: 1, ..stack.clone() }).ok_or(())?;
            let want = u32::try_from(stack.amount.min(u64::from(AUTO_OUTPUT_LIMIT))).unwrap_or(AUTO_OUTPUT_LIMIT);
            if want == 0 {
                return Err(());
            }
            let filled = cap.insert(host, tx, 0, &resource, want);
            if filled == 0 {
                return Err(());
            }
            let drained = drain_tank(host, tank_pos, kind, tank_index, &stack, u64::from(filled));
            if drained != u64::from(filled) {
                return Err(());
            }
        }
        let (first, second) = host.scratch_take_slots(tx, &place).ok_or(())?;
        entity.set_item_slot(host, tx, slot, first.or(second)).map_err(|_| ())?;
        Ok(())
    })
    .is_ok()
}

fn process_container_slots(host: &mut dyn ServerHost, level: LevelRef, start: Pos, end: Pos) -> bool {
    let Some(entity) = host.block_entity(level, start) else { return false };
    let mut occupied = false;
    let slots = [
        (end, SectionKind::End, 0, true),
        (start, SectionKind::Start, 0, true),
        (end, SectionKind::End, 1, false),
        (start, SectionKind::Start, 1, false),
    ];
    for (slot, (tank_pos, kind, tank_index, empty_item)) in slots.into_iter().enumerate() {
        let Ok(Some(one)) = entity.item_slot(&*host, slot as u32) else { continue };
        occupied = true;
        if one.count() != 1 {
            continue;
        }
        let _ = transfer_slot(host, &one, tank_pos, kind, tank_index, empty_item, entity, slot as u32);
    }
    occupied || entity.viewers(host).is_some_and(|viewers| !viewers.is_empty())
}

fn apply_transfer(host: &mut dyn ServerHost, start: Pos, end: Pos, transfer: &HeatTransfer<'_>,
                  start_before: &Stored, end_before: &Stored) {
    let mut s_in = stored_fluid(start_before, "input");
    let mut s_out = stored_fluid(start_before, "output");
    let mut e_in = stored_fluid(end_before, "input");
    let mut e_out = stored_fluid(end_before, "output");

    if let Some((fluid, amount)) = transfer.cooling_output {
        s_out = Some(add_fluid(s_out, fluid, amount));
    }
    if let Some(stack) = e_in.as_mut() {
        stack.amount = stack.amount.saturating_sub(u64::from(transfer.cooling_input_mb));
    }
    if let Some((fluid, amount)) = transfer.heating_output {
        e_out = Some(add_fluid(e_out, fluid, amount));
    }
    if let Some(stack) = s_in.as_mut() {
        stack.amount = stack.amount.saturating_sub(u64::from(transfer.heating_input_mb));
    }
    let s_in = s_in.filter(|stack| stack.amount > 0);
    let s_out = s_out.filter(|stack| stack.amount > 0);
    let e_in = e_in.filter(|stack| stack.amount > 0);
    let e_out = e_out.filter(|stack| stack.amount > 0);
    store::produced(host, start, make_stored(s_in, s_out));
    store::produced(host, end, make_stored(e_in, e_out));
}

fn add_fluid(existing: Option<GameStack>, fluid: &str, amount: u32) -> GameStack {
    match existing {
        Some(mut stack) => {
            stack.amount = stack.amount.saturating_add(u64::from(amount));
            stack
        }
        None => GameStack { fluid: store::FluidId::new(fluid), components: None, amount: u64::from(amount) },
    }
}

fn recipe_view(recipe: &recipe::HeatRecipe) -> HeatRecipeView<'_> {
    HeatRecipeView {
        input_fluid: &recipe.input.fluid,
        input_mb: recipe.input.mb,
        output: recipe.output.as_ref().map(|output| (output.fluid.as_str(), output.mb)),
        heat_from: recipe.heat_from,
        heat_to: recipe.heat_to,
    }
}

fn end_position(host: &mut dyn ServerHost, level: LevelRef, start: Pos, state: &TileState) -> Option<Pos> {
    let facing = facing_of(host, level, start)?;
    end_along(host, level, start, state, facing)
}

fn end_along(host: &mut dyn ServerHost, level: LevelRef, start: Pos, state: &TileState, facing: Face) -> Option<Pos> {
    let middle = state.tile.start.middle_count;
    if !(1..=3).contains(&middle) {
        return None;
    }
    let end = facing.counter_clockwise().offset(start, i32::from(middle) + 1);
    if !chunk_loaded(&*host, level, end) {
        return None;
    }
    let end_state = super::hot::HEAT.read(host, end);
    (end_state.kind() == Some(SectionKind::End)).then_some(end)
}

/// `TileHeatExchange.update` on the server for one Start section.
fn tick_start(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, mut state: TileState, facing: Face) -> bool {
    let end = end_along(host, level, pos, &state, facing);
    let start_tanks = super::hot::TANKS.read(host, pos);
    let end_tanks = end.map(|end| super::hot::TANKS.read(host, end)).unwrap_or_default();
    let c_in = stored_fluid(&end_tanks, "input");
    let c_out = stored_fluid(&start_tanks, "output");
    let h_in = stored_fluid(&start_tanks, "input");
    let h_out = stored_fluid(&end_tanks, "output");

    let recipes = recipe_host::recipes(host);
    let cooling = c_in.as_ref().and_then(|stack| recipes.find_cooling(&stack.fluid.0)).map(recipe_view);
    let heating = h_in.as_ref().and_then(|stack| recipes.find_heating(&stack.fluid.0)).map(recipe_view);
    let view = ExchangeView {
        cooling: cooling.as_ref(),
        heating: heating.as_ref(),
        c_in: tank_view(c_in.as_ref()),
        c_out: tank_view(c_out.as_ref()),
        h_in: tank_view(h_in.as_ref()),
        h_out: tank_view(h_out.as_ref()),
    };
    let previous = state.tile.start.clone();
    let previous_end = state.tile.start.middle_count;
    let transfer = logic::tick(&mut state.tile.start, &view, end.is_some(), crate::config::get().heat_warmup, crate::config::get().throughput);
    if state.tile.start != previous {
        save_state(host, pos, &state);
    }
    if let Some(end) = end
        && let Some(transfer) = &transfer
    {
        apply_transfer(host, pos, end, transfer, &start_tanks, &end_tanks);
    }
    if state.tile.start.progress_state != previous.progress_state
        || state.tile.start.middle_count != previous_end
        || end.is_none()
    {
        update_visible(
            host,
            pos,
            Visible {
                kind: 1,
                middle_count: state.tile.start.middle_count,
                end: end.unwrap_or([0, 0, 0]),
                state: state.tile.start.progress_state.ordinal(),
                progress: state.tile.start.progress,
                owner: state.owner.clone(),
            },
        );
    }
    push_outputs(host, level, pos, end, facing);
    state.tile.start.progress > 0
        || matches!(state.tile.start.progress_state, ProgressState::Preparing | ProgressState::Running)
        || c_out.is_some() || h_out.is_some()
}

/// The controller Start of the chain containing `pos`, as `TileHeatExchange.findStart`.
fn find_start(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Pos> {
    let state = load_state(host, pos);
    if state.kind() == Some(SectionKind::Start) {
        return Some(pos);
    }
    let facing = facing_of(&*host, level, pos)?;
    let toward_start = facing.clockwise();
    for offset in 1..=4 {
        let candidate = toward_start.offset(pos, offset);
        if !chunk_loaded(&*host, level, candidate) {
            return None;
        }
        let Some(block_state) = level.block_state(&*host, candidate) else { return None };
        if block_state.block() != block() {
            return None;
        }
        if facing_of(&*host, level, candidate) != Some(facing) {
            return None;
        }
        if load_state(host, candidate).kind() == Some(SectionKind::Start) {
            return Some(candidate);
        }
    }
    None
}

/// `ItemHandlerSimple` padding: the host only opens as many slots as the list has.
pub(super) fn size_items(host: &mut dyn ServerHost, entity: BlockEntityRef) {
    if matches!(entity.item_slot(host, 3), Ok(Some(_))) {
        return;
    }
    let Some(filler) = Identifier::parse("minecraft:stone").ok().and_then(|id| host.item_key(&id)) else { return };
    let Some(stack) = ItemStack::new(filler, 1) else { return };
    let _ = host.transaction(|host, tx| -> Result<(), ()> {
        entity.set_item_slot(host, tx, 3, Some(stack)).map_err(|_| ())?;
        entity.set_item_slot(host, tx, 3, None).map_err(|_| ())?;
        Ok(())
    });
}

fn open_start_menu(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, player: PlayerRef) -> bool {
    let Some(start) = find_start(host, level, pos) else { return false };
    let mut state = load_state(host, start);
    if state.owner.is_empty()
        && let Some(name) = player.name(&*host)
        && !name.is_empty()
    {
        state.owner = name;
        save_state(host, start, &state);
        let end = end_position(host, level, start, &state);
        update_visible(
            host,
            start,
            Visible {
                kind: 1,
                middle_count: state.tile.start.middle_count,
                end: end.unwrap_or([0, 0, 0]),
                state: state.tile.start.progress_state.ordinal(),
                progress: state.tile.start.progress,
                owner: state.owner.clone(),
            },
        );
    }
    let Some(entity) = host.block_entity(level, start) else { return false };
    if let Some(data) = menu_data(host, level, start) {
        let _ = entity.set_data_slots(host, data);
    }
    size_items(host, entity);
    if let Some(known) = lock(&CONTROLLERS).get_mut(host.dimension()) {
        known.containers.insert(start);
    }
    player.open_menu(host, entity) == Ok(true)
}

/// `Hooks::right_click_block`: BCCE's `TileHeatExchange.onActivated`.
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
        HostSide::Client(client) => {
            let Some(level) = client.level(&name) else { return Flow::Continue };
            if level.block(&*client, click.pos) != Some(block()) {
                return Flow::Continue;
            }
            if sneaking(&*client) && click.stack.is_some() {
                return Flow::Continue;
            }
            // `TileHeatExchange.onActivated` answers SUCCESS even when nothing happens.
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
        HostSide::Server(server) => {
            let Some(level) = server.level(&name) else { return Flow::Continue };
            if level.block(&*server, click.pos) != Some(block()) {
                return Flow::Continue;
            }
            if sneaking(&*server) && click.stack.is_some() {
                return Flow::Continue;
            }
            let state = load_state(server, click.pos);
            let is_container = {
                let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
                place.capability(server, &ITEM_FLUIDS).is_some()
            };
            if state.kind().is_some() && is_container {
                if let Some(handler) = level.capability(server, &FLUIDS, click.pos, None)
                    && let Some(player) = server.player(click.player)
                {
                    let _ = fluid_util::interact_with_handler(server, player, click.hand, Some(click.pos), &handler);
                }
                *event.cancellation_result = InteractionResult::Success;
                return Flow::Cancel;
            }
            if let Some(player) = server.player(click.player) {
                let _ = open_start_menu(server, level, click.pos, player);
            }
            *event.cancellation_result = InteractionResult::Success;
            Flow::Cancel
        }
    }
}

/// The wrench's rotation of one block or a whole chain, as `TileHeatExchange.rotate`.
pub fn rotate(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    let Some(state) = level.block_state(&*host, pos) else { return false };
    if state.block() != block() {
        return false;
    }
    let Some(facing) = facing_of(&*host, level, pos) else { return false };
    let Some(chain) = scan_chain(host, level, pos, facing) else { return false };
    if chain.len() == 1 {
        let next = facing.rotate_next();
        if let Some(state) = level.block_state(&*host, pos)
            && let Ok(updated) = state.with(&host.block_states(), "facing", next.name())
        {
            let _ = level.set_block(&mut *host, pos, updated, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE);
            enqueue(&host.dimension().to_string(), pos);
            play_slide(host, level, pos);
            return true;
        }
        return false;
    }
    let opposite = facing.opposite();
    let updates: Vec<(Pos, BlockState)> = {
        let states = host.block_states();
        chain
            .iter()
            .filter_map(|at| {
                let state = level.block_state(&*host, *at)?;
                let updated = state.with(&states, "facing", opposite.name()).ok()?;
                Some((*at, updated))
            })
            .collect()
    };
    for (at, updated) in updates {
        let _ = level.set_block(&mut *host, at, updated, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE);
    }
    let mut reversed = chain.clone();
    reversed.reverse();
    reconcile(host, level, &reversed);
    for at in &chain {
        loaded_add(&host.dimension(), *at);
    }
    play_slide(host, level, pos);
    true
}

fn play_slide(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let _ = level.play_sound(host, "minecraft:block.piston.contract", at, SoundSource::Blocks, 1.0, 0.8);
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
        let pos = [event.context.pos.x, event.context.pos.y, event.context.pos.z];
        let connected = |at: Pos| -> bool {
            let Some(other) = level.block_state(at) else { return false };
            level.state_block(other) == Some(BLOCK) && level.state_property(other, "facing") == Some(facing)
        };
        let face = Face::from_name(facing)?;
        let left = connected(face.clockwise().offset(pos, 1));
        let right = connected(face.counter_clockwise().offset(pos, 1));
        let mut state = level.state_with_property(event.state, "facing", facing)?;
        state = level.state_with_property(state, "part", "middle")?;
        state = level.state_with_property(state, "connected_y", "false")?;
        state = level.state_with_property(state, "connected_left", if left { "true" } else { "false" })?;
        state = level.state_with_property(state, "connected_right", if right { "true" } else { "false" })?;
        Some(Some(state))
    }

    fn neighbor_changed(&self, _: &mut dyn LevelTicksHost, event: &mut NeighborChangedEvent) {
        let name = event.dimension.key().id();
        enqueue_neighbours(&name, [event.pos.x, event.pos.y, event.pos.z]);
    }
}

pub struct Item;

#[mod_api::horizon_part]
impl ItemPart for Item {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let pos: Pos = event.pos;
        let dimension = host.dimension();
        loaded_add(&dimension, pos);
        enqueue_neighbours(&dimension, pos);
        let owner = event.placer.and_then(|player| player.name(&*host)).unwrap_or_default();
        if !owner.is_empty() {
            let mut state = load_state(host, pos);
            if state.owner.is_empty() {
                state.owner = owner;
                save_state(host, pos, &state);
            }
        }
    }
}

pub struct Entity;

#[mod_api::horizon_part]
impl BlockPart for Entity {}

#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_on_load(&self, mut side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = &mut side {
            let host = &mut **host;
            let Some(level) = event.entity.level(&*host) else { return };
            let Some(pos) = event.entity.position(&*host) else { return };
            let Some(name) = level.dimension().id(&*host) else { return };
            super::hot::restore(host, event.entity, pos);
            store::refresh(host, pos);
            loaded_add(&name, pos);
            enqueue(&name, pos);
        }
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

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos: Pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(stored) = super::hot::drops(level, pos) {
            for (_, stack) in stored.tanks {
                let Some(stack) = stack else { continue };
                if stack.amount > 0 && !stack.fluid.0.is_empty() {
                    event.drops.extend(crate::factory::tank::shards(
                        &stack.fluid.0,
                        u32::try_from(stack.amount).unwrap_or(u32::MAX),
                    ));
                }
            }
        }
        for stack in event.entity.items.iter().flatten() {
            if stack.count() > 0 {
                event.drops.push(stack.clone());
            }
        }
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&gui::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &gui::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &gui::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &gui::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &gui::SCREEN);
    }

    fn menu_quick_move(&self, host: &mut dyn ServerHost, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        gui::quick_move(host, event)
    }
}

pub(super) fn is_start(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level.block(host, pos) == Some(block()) && block_state_part(host, level, pos) == Some("start")
}

fn is_end(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    block_state_part(host, level, pos) == Some("end")
}

fn block_state_part(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<&'static str> {
    let state = level.block_state(host, pos)?;
    let states = host.block_states();
    match state.property(&states, "part").ok().flatten()? {
        "start" => Some("start"),
        "end" => Some("end"),
        "middle" => Some("middle"),
        _ => None,
    }
}

/// The heat exchanger's fluid handler: per-face openings of BCCE's sections, and with no side the
/// section's whole `tankManager` (used by a bucket in the hand).
struct FaceTanks {
    pos: Pos,
    kind: Option<SectionKind>,
    slots: Vec<(usize, bool, bool)>,
}

impl FaceTanks {
    fn tank(&self, index: usize) -> Option<(usize, bool, bool)> {
        self.slots.get(index).copied()
    }

    fn order_fill(&self) -> Vec<usize> {
        let mut both = Vec::new();
        let mut only = Vec::new();
        for (index, (_, fill, drain)) in self.slots.iter().enumerate() {
            if *fill && *drain {
                both.push(index);
            } else if *fill {
                only.push(index);
            }
        }
        only.into_iter().chain(both).collect()
    }

    fn order_drain(&self) -> Vec<usize> {
        let mut both = Vec::new();
        let mut only = Vec::new();
        for (index, (_, fill, drain)) in self.slots.iter().enumerate() {
            if *drain && !*fill {
                only.push(index);
            } else if *drain {
                both.push(index);
            }
        }
        only.into_iter().chain(both).collect()
    }
}

impl ResourceHandler<FluidResource> for FaceTanks {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        self.slots.len()
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        let (tank, _, _) = self.tank(index)?;
        let stored = read_tanks(host, self.pos);
        let stack = stored_fluid(&stored, spec_for(self.kind?).tanks[tank].name)?;
        store::resource_of(host, &stack)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((tank, _, _)) = self.tank(index) else { return 0 };
        let stored = read_tanks(host, self.pos);
        let name = spec_for(self.kind.unwrap_or(SectionKind::Start)).tanks[tank].name;
        u32::try_from(stored_fluid(&stored, name).map_or(0, |stack| stack.amount)).unwrap_or(u32::MAX)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        let Some((tank, fill, _)) = self.tank(index) else { return 0 };
        if !fill {
            return 0;
        }
        let Some(kind) = self.kind else { return 0 };
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        if !can_accept_input(host, kind, tank, &fluid.0) {
            return 0;
        }
        let stored = read_tanks(host, self.pos);
        let name = spec_for(kind).tanks[tank].name;
        let held = stored_fluid(&stored, name);
        let components = store::components_of(resource);
        match held {
            Some(stack) if stack.fluid != fluid || stack.components != components => 0,
            Some(stack) => u32::try_from(u64::from(crate::config::get().heat_capacity).saturating_sub(stack.amount)).unwrap_or(0),
            None => crate::config::get().heat_capacity,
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
        let Some(kind) = self.kind else { return 0 };
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        if !can_accept_input(host, kind, tank, &fluid.0) {
            return 0;
        }
        let stack = GameStack { fluid, components: store::components_of(resource), amount: u64::from(amount) };
        store::edit(host, self.pos, spec_for(kind), |tanks| {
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
        let Some(kind) = self.kind else { return 0 };
        let Some(fluid) = store::fluid_of(host, resource) else { return 0 };
        let stack = GameStack { fluid, components: store::components_of(resource), amount: u64::from(amount) };
        store::edit(host, self.pos, spec_for(kind), |tanks| {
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
        for index in self.order_fill() {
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
        for index in self.order_drain() {
            let left = amount.saturating_sub(came);
            if left == 0 {
                break;
            }
            came += self.extract(host, tx, index, resource, left);
        }
        came
    }
}

fn face_slots(part: &str, facing: Face, side: Option<Direction>) -> Vec<(usize, bool, bool)> {
    match part {
        "start" => match side {
            // `TankManager(tankOutput, tankInput)`: index 0 is the output tank, index 1 the input.
            None => vec![(1, false, true), (0, true, true)],
            Some(Direction::Down) => vec![(0, true, true)],
            Some(direction) if util::direction(facing.clockwise().name()) == Some(direction_index(direction)) => {
                vec![(1, false, true)]
            }
            _ => Vec::new(),
        },
        "end" => match side {
            None => vec![(1, false, true), (0, true, true)],
            Some(Direction::Up) => vec![(1, false, true)],
            Some(direction) if util::direction(facing.counter_clockwise().name()) == Some(direction_index(direction)) => {
                vec![(0, true, true)]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn direction_index(direction: Direction) -> usize {
    Direction::ALL.iter().position(|known| *known == direction).unwrap_or(usize::MAX)
}

fn provider(host: &mut dyn ServerHost, at: BlockSide) -> Option<Box<dyn ResourceHandler<FluidResource>>> {
    if at.level.block(&*host, at.pos) != Some(block()) {
        return None;
    }
    let part = block_state_part(&*host, at.level, at.pos)?;
    let kind = match part {
        "start" => Some(SectionKind::Start),
        "end" => Some(SectionKind::End),
        _ => None,
    };
    let slots = match kind {
        Some(kind) => {
            let facing = facing_of(&*host, at.level, at.pos)?;
            let _ = kind;
            face_slots(part, facing, at.side)
        }
        None => Vec::new(),
    };
    if slots.is_empty() {
        return None;
    }
    Some(Box::new(FaceTanks { pos: at.pos, kind, slots }) as Box<dyn ResourceHandler<FluidResource>>)
}

/// `BlockPlaceContext.getHorizontalDirection().getOpposite()`.
pub fn facing_for_yaw(yaw: f32) -> &'static str {
    let degrees = yaw.rem_euclid(360.0);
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

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let _ = BLOCK_KEY.set(block);
    let _ = SMOKE.set(r.particle_key("minecraft:large_smoke"));
    let _ = CLOUD.set(r.particle_key("minecraft:cloud"));
    let kind = r.block_entity_type("heat_exchange").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, Entity).map_err(|error| format!("{error:?}"))?;
    r.block_entity_capability_before_game(&FLUIDS, &kind, provider);
    r.block_part(block, BlockDef);
    store::declare_if_ref(r, kind, block, is_start, spec_start_storage());
    store::declare_if_ref(r, kind, block, is_end, spec_end_storage());
    let item = r.item_key("buildcraftfactory:heat_exchange");
    r.item_part(item, Item);
    gui::register(r)
}
