//! Work package 24: lasers and the assembly table.
//!
//! The host-free pieces live in [`laser`], [`recipe`] and [`table`]. This module keeps the loaded
//! machines in per-level tables and turns the game's block entities and capabilities into them.

pub mod laser;
pub mod json;
pub mod recipe;
pub mod table;
pub mod table_base;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::energy::{self, MjHandler};
use crate::inventory::handler::{Access, Part};
use crate::inventory::host::{self, HandlerSpec, Layout};
use crate::statement::{HAS_WORK, Work};
use crate::util::{self, Pos};

use json::Json;
use laser::{AverageLong, SafeTimeTracker};
use recipe::{Ingredient, RecipeDef, ResultSpec, StackView, matches_ingredient};
use table::{RecipeState, TableState};
use table_base::LaserTableBase;

pub const LASER_BLOCK: &str = "buildcraftsilicon:laser";
pub const LASER_ENTITY: &str = "laser";
pub const TABLE_BLOCK: &str = "buildcraftsilicon:assembly_table";
pub const TABLE_ENTITY: &str = "assembly_table";
pub const RECIPE_TYPE: &str = "buildcraftsilicon:assembly";

pub const INPUT_SLOTS: usize = 12;
pub const TABLE_BLOCKS: [&str; 5] = [
    TABLE_BLOCK,
    table_base::RESERVED_TABLES[0],
    table_base::RESERVED_TABLES[1],
    table_base::RESERVED_TABLES[2],
    table_base::RESERVED_TABLES[3],
];

const PARTS: [Part; 7] = [
    Part::Center,
    Part::Side(0),
    Part::Side(1),
    Part::Side(2),
    Part::Side(3),
    Part::Side(4),
    Part::Side(5),
];

pub static LAYOUT: Layout = Layout {
    slots: INPUT_SLOTS,
    handlers: &[HandlerSpec {
        name: "inv",
        first: 0,
        slots: INPUT_SLOTS,
        access: Access::Both,
        parts: &PARTS,
        limit: u32::MAX,
        filter: None,
    }],
};

/// The laser's battery, target and rolling average. The block entity keeps the saved truth;
/// this is the live simulation between level ticks.
#[derive(Clone)]
struct LaserRuntime {
    battery: i64,
    target: Option<Pos>,
    targets: Vec<Pos>,
    average: AverageLong,
    render_power: i64,
    last_scan_time: i64,
    last_scan_side: usize,
    level_has_updated: bool,
    move_tracker: SafeTimeTracker,
    sync_tracker: SafeTimeTracker,
    last_sent_active: bool,
    last_saved_battery: i64,
    last_saved_target: Option<Pos>,
    last_saved_average: Vec<i32>,
}

impl LaserRuntime {
    fn new() -> Self {
        Self {
            battery: 0,
            target: None,
            targets: Vec::new(),
            average: AverageLong::new(laser::AVERAGE_WINDOW),
            render_power: 0,
            last_scan_time: i64::MIN,
            last_scan_side: 0,
            level_has_updated: true,
            move_tracker: SafeTimeTracker::with_random(laser::TARGET_MOVE_DELAY, laser::TARGET_MOVE_RANDOM),
            sync_tracker: SafeTimeTracker::new(laser::SERVER_RENDER_SYNC_INTERVAL),
            last_sent_active: false,
            last_saved_battery: -1,
            last_saved_target: None,
            last_saved_average: Vec::new(),
        }
    }

    fn from_nbt(nbt: &Compound) -> Self {
        let mut runtime = Self::new();
        let battery = match nbt.get(&"battery".into()).or_else(|| nbt.get(&"mj_battery".into())) {
            Some(Tag::Compound(compound)) => util::long(compound, "stored"),
            _ => 0,
        };
        runtime.battery = battery.clamp(0, laser::BATTERY_CAPACITY);
        runtime.target = read_pos(nbt.get(&"target_pos".into()));
        if let Some(Tag::IntArray(values)) = nbt.get(&"average_power".into()) {
            runtime.average.read_from_ints(values);
        }
        runtime.last_saved_battery = runtime.battery;
        runtime.last_saved_target = runtime.target;
        runtime.last_saved_average = runtime.average.write_to_ints();
        runtime
    }
}

/// One assembly table's live state. Its power and recipe states are written back into the block
/// entity's compound from its own tick (no `merge_data`, which would trim the 12-slot item list).
#[derive(Clone)]
struct TableRuntime {
    base: LaserTableBase,
    state: TableState,
}

impl TableRuntime {
    fn new() -> Self {
        Self { base: LaserTableBase::new(), state: TableState::new() }
    }

    fn from_nbt(nbt: &Compound, recipes: &[RecipeDef]) -> Self {
        let mut runtime = Self::new();
        runtime.base = LaserTableBase::from_power(util::long(nbt, "power"));
        if let Some(Tag::List(entries)) = nbt.get(&"recipes_states".into()) {
            for entry in entries {
                let Tag::Compound(entry) = entry else { continue };
                let Some(recipe_id) = util::text(entry, "recipe") else { continue };
                let ordinal = util::int(entry, "state");
                let Some(state) = RecipeState::from_ordinal(ordinal) else { continue };
                if let Some(recipe) = recipes.iter().find(|recipe| recipe.id == recipe_id) {
                    runtime.state.entries.push(table::Instruction { recipe: recipe.clone(), state });
                }
            }
        }
        runtime.state.entries.sort_by(|a, b| table::instruction_key(&a.recipe).cmp(&table::instruction_key(&b.recipe)));
        runtime.base.set_target(runtime.state.target());
        runtime
    }
}

static LASERS: LazyLock<Mutex<BTreeMap<(String, Pos), LaserRuntime>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static TABLES: LazyLock<Mutex<BTreeMap<(String, Pos), TableRuntime>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static RECIPES: LazyLock<Mutex<Option<Vec<RecipeDef>>>> = LazyLock::new(|| Mutex::new(None));
static PENDING_CHANGES: LazyLock<Mutex<BTreeSet<(String, Pos)>>> = LazyLock::new(|| Mutex::new(BTreeSet::new()));
static LASER_KEY: OnceLock<BlockKey> = OnceLock::new();

fn read_pos(tag: Option<&Tag>) -> Option<Pos> {
    match tag? {
        Tag::IntArray(values) if values.len() >= 3 => Some([values[0], values[1], values[2]]),
        Tag::List(values) if values.len() >= 3 => {
            let mut out = [0; 3];
            for (index, value) in values.iter().take(3).enumerate() {
                let Tag::Int(value) = value else { return None };
                out[index] = *value;
            }
            Some(out)
        }
        _ => None,
    }
}

fn identifier(name: &str) -> Option<Identifier> {
    let name = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
    Identifier::parse(&name).ok()
}

fn json_id(value: &Json) -> Option<&str> {
    value.get("id").or_else(|| value.get("item")).and_then(Json::string)
}

fn json_count(value: &Json, fallback: u32) -> u32 {
    value
        .get("count")
        .and_then(|value| match value {
            Json::Number(number) => Some(*number as u32),
            _ => None,
        })
        .unwrap_or(fallback)
}

fn parse_recipe(id: &str, json_text: &str) -> Option<RecipeDef> {
    let root = json::parse(json_text).ok()?;
    let energy = root.get("MJ").and_then(|value| match value {
        Json::Number(number) => Some(*number as i64),
        _ => None,
    })?;
    let counts: Vec<u32> = root
        .get("ingredient_counts")
        .and_then(Json::array)
        .map(|values| {
            values
                .iter()
                .map(|value| match value {
                    Json::Number(number) => *number as u32,
                    _ => 1,
                })
                .collect()
        })
        .unwrap_or_default();
    let mut ingredients = Vec::new();
    for (index, value) in root.get("ingredients")?.array()?.iter().enumerate() {
        let count = counts.get(index).copied().unwrap_or(1).max(1);
        let ingredient = match value {
            Json::String(item) => Ingredient::Item { item: item.clone(), count },
            Json::Object(_) => {
                if let Some(item) = json_id(value) {
                    let item_count = json_count(value, count);
                    if value.get("type").and_then(Json::string) == Some("buildcraftlib:strict_nbt") {
                        Ingredient::StrictNbt {
                            item: item.to_owned(),
                            count: item_count,
                            nbt: value.get("nbt").and_then(Json::string).unwrap_or("").to_owned(),
                        }
                    } else if let Some(tag) = value.get("tag").and_then(Json::string) {
                        Ingredient::Tag { tag: tag.to_owned(), count: item_count }
                    } else {
                        Ingredient::Item { item: item.to_owned(), count: item_count }
                    }
                } else if let Some(tag) = value.get("tag").and_then(Json::string) {
                    Ingredient::Tag { tag: tag.to_owned(), count }
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        ingredients.push(ingredient);
    }
    let result = root.get("result")?;
    let result = ResultSpec {
        count: json_count(result, 1).max(1),
        item: json_id(result)?.to_owned(),
        nbt: result.get("nbt").and_then(Json::string).map(str::to_owned),
    };
    Some(RecipeDef { id: id.to_owned(), energy, ingredients, result })
}

fn load_recipes(host: &mut dyn ServerHost) -> Vec<RecipeDef> {
    if let Some(recipes) = RECIPES.lock().unwrap().as_ref() {
        return recipes.clone();
    }
    let raw = host.recipes_of_type(RECIPE_TYPE);
    let mut parsed = Vec::new();
    for recipe in raw.iter() {
        let text = recipe.json.to_string();
        if let Some(def) = parse_recipe(&recipe.id, &text) {
            parsed.push(def);
        }
    }
    let mut guard = RECIPES.lock().unwrap();
    if let Some(recipes) = guard.as_ref() {
        return recipes.clone();
    }
    if !parsed.is_empty() {
        *guard = Some(parsed.clone());
    }
    parsed
}

fn stack_view(host: &dyn ServerHost, stack: &ItemStack) -> StackView {
    StackView { item: stack.item().id(host), count: stack.count(), nbt: None }
}

fn slots_view(host: &dyn ServerHost, items: &[Option<ItemStack>]) -> Vec<Option<StackView>> {
    items.iter().map(|slot| slot.as_ref().map(|stack| stack_view(host, stack))).collect()
}

fn consume_items(
    host: &dyn ServerHost,
    recipe: &RecipeDef,
    items: &mut [Option<ItemStack>],
    simulate: bool,
    precise: bool,
) -> bool {
    let mut working = items.to_vec();
    for ingredient in &recipe.ingredients {
        let mut remaining = ingredient.count();
        for slot in working.iter_mut() {
            if remaining == 0 {
                break;
            }
            let Some(stack) = slot.as_mut() else { continue };
            let view = stack_view(host, stack);
            if !matches_ingredient(ingredient, &view) {
                continue;
            }
            let spend = remaining.min(stack.count());
            remaining -= spend;
            let next = stack.clone().shrink(spend);
            *slot = next;
        }
        if remaining != 0 {
            return false;
        }
    }
    if precise && working.iter().any(Option::is_some) {
        return false;
    }
    if !simulate {
        items.clone_from_slice(&working);
    }
    true
}

fn machine_key(name: &str, pos: Pos) -> (String, Pos) {
    (name.to_owned(), pos)
}

fn ensure_laser(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<LaserRuntime> {
    let name = level.dimension().id(host)?;
    let key = machine_key(&name, pos);
    if let Some(runtime) = LASERS.lock().unwrap().get(&key).cloned() {
        return Some(runtime);
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    let runtime = LaserRuntime::from_nbt(&nbt);
    LASERS.lock().unwrap().insert(key, runtime.clone());
    Some(runtime)
}

fn ensure_table(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<TableRuntime> {
    let name = level.dimension().id(host)?;
    let key = machine_key(&name, pos);
    if let Some(runtime) = TABLES.lock().unwrap().get(&key).cloned() {
        return Some(runtime);
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    let recipes = load_recipes(host);
    let runtime = TableRuntime::from_nbt(&nbt, &recipes);
    TABLES.lock().unwrap().insert(key, runtime.clone());
    Some(runtime)
}

fn facing_of(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> Option<usize> {
    let states = host.block_states();
    let state = level.block_state(host, pos)?;
    state.property(&states, "facing").ok().flatten().and_then(util::direction)
}

fn target_accepts(host: &mut dyn ServerHost, level: LevelRef, target: Pos, side: usize) -> bool {
    let Some(port) = level.capability(host, &energy::MJ, target, Some(Direction::ALL[side])) else {
        return false;
    };
    port.capacity(host) > port.amount(host)
}

fn path_clear(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, target: Pos) -> bool {
    let air = host.block_key("minecraft:air");
    for cell in laser::path_on(target, pos) {
        if cell == pos {
            continue;
        }
        if !level.is_loaded(&*host, cell) {
            return false;
        }
        if level.block_state(&*host, cell).map(|state| state.block()) != air {
            return false;
        }
    }
    level.is_loaded(&*host, target)
}

fn target_available(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    target: Pos,
    side: usize,
    check_path: bool,
) -> bool {
    (!check_path || path_clear(host, level, pos, target))
        && target_accepts(host, level, target, side)
}

fn visible_cone(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, facing: usize) -> Vec<Pos> {
    let air = host.block_key("minecraft:air");
    let table = host.block_key(TABLE_BLOCK);
    let mut all_visible = BTreeSet::new();
    all_visible.insert(pos);
    let mut targets = Vec::new();
    for candidate in laser::square_cone(pos, facing, laser::TARGET_RANGE) {
        let required = laser::path_on(candidate, pos);
        let unknown: Vec<Pos> = required.into_iter().filter(|cell| !all_visible.contains(cell)).collect();
        let mut visible = true;
        for cell in unknown {
            if !level.is_loaded(&*host, cell) {
                visible = false;
                break;
            }
            if level.block_state(&*host, cell).is_some_and(|state| Some(state.block()) == air) {
                all_visible.insert(cell);
            } else {
                visible = false;
                break;
            }
        }
        if !visible || !level.is_loaded(&*host, candidate) {
            continue;
        }
        if level.block_state(&*host, candidate).is_some_and(|state| Some(state.block()) == table) {
            targets.push(candidate);
        }
    }
    targets
}

fn save_laser(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, runtime: &mut LaserRuntime) {
    let average = runtime.average.write_to_ints();
    if runtime.battery == runtime.last_saved_battery
        && runtime.target == runtime.last_saved_target
        && average == runtime.last_saved_average
    {
        return;
    }
    let Some(entity) = host.block_entity(level, pos) else { return };
    let mut data = Compound::new();
    util::put(
        &mut data,
        "battery",
        Tag::Compound(Compound::from([("stored".into(), Tag::Long(runtime.battery))])),
    );
    if let Some(target) = runtime.target {
        util::put(&mut data, "target_pos", Tag::IntArray(target.to_vec()));
    }
    util::put(&mut data, "average_power", Tag::IntArray(average.clone()));
    if entity.merge_data(host, data).unwrap_or(false) {
        runtime.last_saved_battery = runtime.battery;
        runtime.last_saved_target = runtime.target;
        runtime.last_saved_average = average;
    }
}

fn tick_one_laser(
    host: &mut dyn ServerHost,
    level: LevelRef,
    name: &str,
    pos: Pos,
    mut runtime: LaserRuntime,
) {
    let Some(laser_key) = LASER_KEY.get().copied().or_else(|| host.block_key(LASER_BLOCK)) else { return };
    if level.block_state(&*host, pos).map(|state| state.block()) != Some(laser_key) {
        return;
    }
    let facing = facing_of(&*host, level, pos).unwrap_or(0);
    let side = facing ^ 1;
    let now = level.game_time(&*host).unwrap_or(0);
    let random = |host: &mut dyn ServerHost, bound: i32| -> u64 {
        level.with_random(host, |rng| rng.next_int_bound(bound.max(1)).unwrap_or(0) as u64).unwrap_or(0)
    };

    runtime.average.tick();

    let previous_target = runtime.target;
    if laser::should_rescan(runtime.last_scan_time, runtime.last_scan_side, runtime.level_has_updated, now, side, pos) {
        runtime.level_has_updated = false;
        runtime.last_scan_time = now;
        runtime.last_scan_side = side;
        runtime.targets = visible_cone(host, level, pos, facing);
        if let Some(target) = runtime.target
            && !runtime.targets.contains(&target)
        {
            runtime.target = None;
        }
    }

    if let Some(target) = runtime.target
        && !target_available(host, level, pos, target, side, runtime.level_has_updated)
    {
        runtime.target = None;
    }

    let fallback_random = (now as u64).wrapping_mul(6364136223846793005).wrapping_add(pos[0] as u64);
    if runtime.move_tracker.mark_time_if_delay(now, fallback_random) || runtime.target.is_none() {
        let mut needy = Vec::new();
        for target in runtime.targets.clone() {
            if target_available(host, level, pos, target, side, runtime.level_has_updated) {
                needy.push(target);
            }
        }
        if needy.is_empty() {
            runtime.target = None;
        } else {
            let at = random(host, needy.len() as i32) as usize % needy.len();
            runtime.target = Some(needy[at]);
        }
    }

    let mut transferred = 0i64;
    if let Some(target) = runtime.target {
        let max = laser::ramped_power(
            laser::MAX_OUTPUT_PER_TICK,
            runtime.battery,
            laser::BATTERY_CAPACITY,
            laser::FULL_POWER_FRACTION,
        );
        let offered = runtime.battery.min(max);
        if offered > 0 {
            let accepted = host
                .transaction(|host, tx| {
                    let Some(port) = level.capability(host, &energy::MJ, target, Some(Direction::ALL[side])) else {
                        return Ok::<i64, ()>(0);
                    };
                    Ok::<i64, ()>(port.insert(host, tx, offered).clamp(0, offered))
                })
                .unwrap_or(0);
            runtime.battery -= accepted;
            transferred = accepted;
            runtime.average.push(transferred);
        }
    } else {
        runtime.average.clear();
    }

    runtime.render_power = laser::render_power(transferred, runtime.average.get_average_long());
    let beam_active = runtime.target.is_some() && runtime.render_power > 0;
    let target_changed = runtime.target != previous_target;
    let beam_changed = beam_active != runtime.last_sent_active;
    let sync_random = fallback_random.rotate_left(13);
    let periodic = beam_active && runtime.sync_tracker.mark_time_if_delay(now, sync_random);
    if target_changed || beam_changed || periodic {
        runtime.last_sent_active = beam_active;
        host.block_entity_sync(pos);
    }
    save_laser(host, level, pos, &mut runtime);
    LASERS.lock().unwrap().insert(machine_key(name, pos), runtime);
}

fn tick_lasers(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let positions: Vec<Pos> = LASERS
        .lock()
        .unwrap()
        .keys()
        .filter(|(level_name, _)| level_name == name)
        .map(|(_, pos)| *pos)
        .collect();
    for pos in positions {
        let runtime = LASERS.lock().unwrap().remove(&machine_key(name, pos));
        if let Some(runtime) = runtime {
            tick_one_laser(host, level, name, pos, runtime);
        }
    }
}

fn deliver_output(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, mut stack: ItemStack) {
    let resource = ItemResource::of(&stack);
    for side in 0..6 {
        let neighbour: Pos = std::array::from_fn(|axis| pos[axis] + util::NORMAL[side][axis]);
        let face = Some(Direction::ALL[side ^ 1]);
        let Some(cap) = level.capability(host, &ITEMS, neighbour, face) else { continue };
        let count = stack.count();
        let accepted = host
            .transaction(|host, tx| Ok::<u32, ()>(cap.insert_any(host, tx, &resource, count).min(count)))
            .unwrap_or(0);
        if accepted > 0 {
            stack = match stack.shrink(accepted) {
                Some(left) => left,
                None => return,
            };
        }
    }
    let _ = level.spawn_item(
        host,
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 0.5,
        f64::from(pos[2]) + 0.5,
        stack,
        10,
    );
}

fn write_table_nbt(nbt: &mut Compound, runtime: &TableRuntime) -> bool {
    let mut changed = false;
    if util::long(nbt, "power") != runtime.base.power {
        util::put(nbt, "power", Tag::Long(runtime.base.power));
        changed = true;
    }
    let mut list = Vec::new();
    for entry in &runtime.state.entries {
        let mut item = Compound::new();
        util::put(&mut item, "recipe", Tag::String(entry.recipe.id.as_str().into()));
        util::put(&mut item, "state", Tag::Int(entry.state as i32));
        list.push(Tag::Compound(item));
    }
    let next = Tag::List(list);
    if nbt.get(&"recipes_states".into()) != Some(&next) {
        util::put(nbt, "recipes_states", next);
        changed = true;
    }
    changed
}

fn tick_table(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, event: &mut BlockEntityTickEvent<'_>) {
    let name = level.dimension().id(&*host).unwrap_or_else(|| host.dimension().to_owned());
    let key = machine_key(&name, pos);
    if event.entity.items.len() < INPUT_SLOTS {
        event.entity.items.resize(INPUT_SLOTS, None);
    }
    let recipes = load_recipes(host);
    let mut runtime = TABLES.lock().unwrap().remove(&key).unwrap_or_else(|| TableRuntime::from_nbt(&event.entity.nbt, &recipes));
    runtime.base.tick();
    let slots = slots_view(&*host, &event.entity.items);
    let mut changed = runtime.state.discover(&recipes, &slots);
    changed |= runtime.state.refresh(&slots, true);
    let target = runtime.state.target();
    runtime.base.set_target(target);
    if target <= 0 {
        runtime.base.power = 0;
        runtime.base.average.clear();
    }
    let mut items_changed = false;
    if target > 0 && runtime.base.power >= target {
        if let Some(active) = runtime.state.active().cloned() {
            if consume_items(&*host, &active.recipe, &mut event.entity.items, false, false) {
                items_changed = true;
                if let Some(item_key) = identifier(&active.recipe.result.item).and_then(|id| host.item_key(&id)) {
                    if let Some(stack) = ItemStack::new(item_key, active.recipe.result.count) {
                        deliver_output(host, level, pos, stack);
                    }
                }
                runtime.base.power -= target;
                runtime.state.activate_next();
                let after_slots = slots_view(&*host, &event.entity.items);
                runtime.state.refresh(&after_slots, true);
                runtime.base.set_target(runtime.state.target());
                changed = true;
            }
        }
    }
    let nbt_changed = write_table_nbt(&mut event.entity.nbt, &runtime);
    runtime.base.set_target(runtime.state.target());
    TABLES.lock().unwrap().insert(key, runtime);
    if changed || items_changed || nbt_changed {
        *event.reply = BlockEntityTickReply::Changed;
    } else {
        *event.reply = BlockEntityTickReply::Unchanged;
    }
    crate::gui::menu::grown(host, event);
}

pub struct LaserPort {
    at: BlockSide,
}

impl MjHandler for LaserPort {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        ensure_laser(host, self.at.level, self.at.pos).map_or(0, |runtime| runtime.battery)
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        laser::BATTERY_CAPACITY
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        ensure_laser(host, self.at.level, self.at.pos);
        let Some(key) = self.at.level.dimension().id(host).map(|name| machine_key(&name, self.at.pos)) else {
            return 0;
        };
        let mut map = LASERS.lock().unwrap();
        let Some(runtime) = map.get_mut(&key) else { return 0 };
        let room = (laser::BATTERY_CAPACITY - runtime.battery).max(0);
        let accepted = micro.max(0).min(room);
        runtime.battery += accepted;
        accepted
    }

    fn can_insert(&self) -> bool {
        true
    }
}

pub struct TablePort {
    at: BlockSide,
}

impl MjHandler for TablePort {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        ensure_table(host, self.at.level, self.at.pos).map_or(0, |runtime| runtime.base.power)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        ensure_table(host, self.at.level, self.at.pos).map_or(0, |runtime| runtime.base.capacity())
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let Some(name) = self.at.level.dimension().id(host) else { return 0 };
        let key = machine_key(&name, self.at.pos);
        let known = TABLES.lock().unwrap().get(&key).map(|runtime| runtime.base.target);
        let target = match known {
            Some(target) => target,
            None => ensure_table(host, self.at.level, self.at.pos).map_or(0, |runtime| runtime.base.target),
        };
        if target <= 0 {
            return 0;
        }
        let mut map = TABLES.lock().unwrap();
        let Some(runtime) = map.get_mut(&key) else { return 0 };
        runtime.base.set_target(target);
        runtime.base.receive(micro)
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: i64) -> i64 {
        0
    }

    fn can_insert(&self) -> bool {
        true
    }
}

pub struct TableWorkAt {
    at: BlockSide,
}

impl Work for TableWorkAt {
    fn has_work(&self, host: &mut dyn ServerHost) -> bool {
        ensure_table(host, self.at.level, self.at.pos).is_some_and(|runtime| runtime.base.target > 0)
    }
}

pub struct LaserBlock;

#[mod_api::horizon_part]
impl BlockPart for LaserBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let key = LASER_KEY.get().copied()?;
        if event.state.block() != key {
            return None;
        }
        // `BlockPlaceContext.getHorizontalDirection()` is `Direction.fromYaw(yaw)` and BCCE
        // stores its opposite. Minecraft yaw 0 is south; `BY_2D_DATA` is south, west, north, east.
        let quarter = ((event.context.yaw as f64 / 90.0) + 0.5).floor() as i32;
        let facing = match quarter.rem_euclid(4) {
            0 => 2, // south -> north
            1 => 5, // west -> east
            2 => 3, // north -> south
            _ => 4, // east -> west
        };
        level.state_with_property(event.state, "facing", util::SIDES[facing]).map(Some)
    }
}

pub struct LaserItem;

#[mod_api::horizon_part]
impl ItemPart for LaserItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let Some(placer) = event.placer else { return };
        let entity = placer.entity();
        let Some(position) = entity.position(&*host) else { return };
        let Some(eye) = entity.eye_position(&*host) else { return };
        let close_x = (position[0] - f64::from(event.pos[0])).abs() < 2.0;
        let close_z = (position[2] - f64::from(event.pos[2])).abs() < 2.0;
        if !close_x || !close_z {
            return;
        }
        let facing = if eye[1] - f64::from(event.pos[1]) > 2.0 {
            Some("down")
        } else if f64::from(event.pos[1]) - eye[1] > 0.0 {
            Some("up")
        } else {
            None
        };
        if let Some(facing) = facing {
            let _ = host.set_block_property(event.pos, "facing", facing);
        }
    }
}

pub struct LaserEntity;

#[mod_api::horizon_part]
impl BlockPart for LaserEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for LaserEntity {
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(host) = side else { return };
        let (Some(level), Some(pos)) = (event.entity.level(&*host), event.entity.position(&*host)) else { return };
        let Some(name) = level.dimension().id(&*host) else { return };
        let Some(nbt) = event.entity.data(&*host) else { return };
        let runtime = LaserRuntime::from_nbt(&nbt);
        LASERS.lock().unwrap().insert(machine_key(&name, pos), runtime);
    }
}

pub struct TableBlock;

#[mod_api::horizon_part]
impl BlockPart for TableBlock {}

pub struct TableEntity;

#[mod_api::horizon_part]
impl BlockPart for TableEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for TableEntity {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, mut side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        crate::gui::menu::on_load(side.reborrow(), event);
        let HostSide::Server(host) = side else { return };
        let (Some(level), Some(pos)) = (event.entity.level(&*host), event.entity.position(&*host)) else { return };
        let Some(name) = level.dimension().id(&*host) else { return };
        let recipes = load_recipes(host);
        let Some(nbt) = event.entity.data(&*host) else { return };
        let runtime = TableRuntime::from_nbt(&nbt, &recipes);
        TABLES.lock().unwrap().insert(machine_key(&name, pos), runtime);
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let name = host.dimension().to_owned();
        let Some(level) = host.level(&name) else { return };
        tick_table(host, level, event.pos, event);
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    r.register_recipe_type(RECIPE_TYPE);
    r.register_raw_recipe_serializer(RECIPE_TYPE, RECIPE_TYPE);

    let laser = r.block_key(LASER_BLOCK);
    let _ = LASER_KEY.set(laser);
    let laser_item = r.item_key(LASER_BLOCK);
    let laser_entity = r.block_entity_type(LASER_ENTITY).blocks(&[LASER_BLOCK]).build();
    r.block_entity_part(&laser_entity, LaserEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(laser, LaserBlock);
    r.item_part(laser_item, LaserItem);
    r.block_capability(&energy::MJ, &laser, |_, at, _, _| Some(Box::new(LaserPort { at }) as Box<dyn MjHandler>));

    let table = r.block_key(TABLE_BLOCK);
    let table_entity = r.block_entity_type(TABLE_ENTITY).blocks(&[TABLE_BLOCK]).build();
    r.block_entity_part(&table_entity, TableEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(table, TableBlock);
    r.block_container(&table, LAYOUT.container());
    host::expose(r, &table_entity, &LAYOUT);
    r.block_capability(&energy::MJ, &table, |_, at, _, _| Some(Box::new(TablePort { at }) as Box<dyn MjHandler>));
    r.block_capability(&HAS_WORK, &table, |_, at, _, _| {
        Some(Box::new(TableWorkAt { at }) as Box<dyn Work>)
    });
    Ok(())
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let pending: Vec<Pos> = {
        let mut set = PENDING_CHANGES.lock().unwrap();
        let mine: Vec<Pos> = set.iter().filter(|(level_name, _)| level_name == name).map(|(_, pos)| *pos).collect();
        for pos in &mine {
            set.remove(&(name.to_owned(), *pos));
        }
        mine
    };
    if !pending.is_empty() {
        let mut map = LASERS.lock().unwrap();
        for pos in pending {
            for ((level_name, laser_pos), runtime) in map.iter_mut() {
                if level_name == name
                    && (0..3).all(|axis| (laser_pos[axis] - pos[axis]).abs() <= laser::TARGET_RANGE)
                {
                    runtime.level_has_updated = true;
                }
            }
        }
    }
    tick_lasers(host, level, name);
}

pub fn block_changed(name: &str, pos: Pos, _old: BlockState, _new: BlockState) {
    PENDING_CHANGES.lock().unwrap().insert((name.to_owned(), pos));
}

pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    LASERS.lock().unwrap().retain(|(level, pos), _| !(level == name && pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]));
    TABLES.lock().unwrap().retain(|(level, pos), _| !(level == name && pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]));
}

pub fn level_unloaded(name: &str) {
    LASERS.lock().unwrap().retain(|(level, _), _| level != name);
    TABLES.lock().unwrap().retain(|(level, _), _| level != name);
}

pub fn server_stopped() {
    LASERS.lock().unwrap().clear();
    TABLES.lock().unwrap().clear();
    *RECIPES.lock().unwrap() = None;
}

fn command_pos(event: &RunModCommandEvent<'_>) -> Result<Pos, String> {
    match event.command.argument("pos") {
        Some(CommandArgumentValue::BlockPos(pos)) => Ok(*pos),
        _ => Err("a block position is wanted".into()),
    }
}

fn command_text<'a>(event: &'a RunModCommandEvent<'_>, name: &str) -> Result<&'a str, String> {
    match event.command.argument(name) {
        Some(CommandArgumentValue::String(text)) => Ok(text),
        _ => Err(format!("{name} is wanted")),
    }
}

pub fn command(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Flow {
    let answer = (|| -> Result<String, String> {
        let level = host.level(&host.dimension()).ok_or("no level")?;
        let pos = command_pos(event)?;
        match event.command.literals.get(2).map(String::as_str) {
            Some("state") => {
                let runtime = ensure_table(host, level, pos).ok_or("no assembly table there")?;
                let entries: Vec<String> = runtime
                    .state
                    .entries
                    .iter()
                    .map(|entry| format!("{}:{}", entry.recipe.id, entry.state as i32))
                    .collect();
                Ok(format!(
                    "table pos={pos:?} power={} target={} entries=[{}]",
                    runtime.base.power,
                    runtime.base.target,
                    entries.join(",")
                ))
            }
            Some("save") => {
                let recipe_id = command_text(event, "recipe")?;
                let name = host.dimension().to_owned();
                let key = machine_key(&name, pos);
                let mut map = TABLES.lock().unwrap();
                let runtime = map.get_mut(&key).ok_or("no assembly table there")?;
                let Some(entry) = runtime.state.entries.iter_mut().find(|entry| entry.recipe.id == recipe_id) else {
                    return Err("recipe is not discovered at that table".into());
                };
                entry.state = RecipeState::Saved;
                Ok(format!("saved {recipe_id} at {pos:?}"))
            }
            Some("laser") => {
                let runtime = ensure_laser(host, level, pos).ok_or("no laser there")?;
                Ok(format!(
                    "laser pos={pos:?} battery={} target={:?} average={} render={} candidates={}",
                    runtime.battery,
                    runtime.target,
                    runtime.average.get_average_long(),
                    runtime.render_power,
                    runtime.targets.len()
                ))
            }
            _ => Err("use state, save or laser".into()),
        }
    })();
    let line = answer.unwrap_or_else(|error| format!("bc silicon: {error}"));
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

