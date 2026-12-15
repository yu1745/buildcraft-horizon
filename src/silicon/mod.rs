//! Work package 24: lasers and the assembly table.
//!
//! The host-free pieces live in [`laser`], [`recipe`] and [`table`]. This module keeps the loaded
//! machines in per-level tables and turns the game's block entities and capabilities into them.

pub mod gate;
pub mod laser;
pub mod json;
pub mod plug;
pub mod recipe;
pub mod render;
pub mod table;
pub mod table_base;
pub mod gui;
pub mod tables;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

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
pub const TABLE_MENU: &str = "buildcraftsilicon:assembly_table";
pub const RECIPE_TYPE: &str = "buildcraftsilicon:assembly";
pub const FACADE_RECIPE: &str = "buildcraftsilicon:special/facade";
pub const FACADE_ITEM: &str = "buildcraftsilicon:plug/facade";
pub const STRUCTURE_PIPE_ITEM: &str = "buildcrafttransport:structure";
pub const FACADE_ENERGY: i64 = 64_000_000;

pub const INPUT_SLOTS: usize = 12;
pub const PAGE_SIZE: usize = 12;
pub const MENU_DATA_SLOTS: usize = 64;
pub const D_POWER: usize = 0;
pub const D_TARGET: usize = 3;
pub const D_AVG: usize = 6;
pub const D_OWNER: usize = 9;
pub const OWNER_SLOTS: usize = 16;
pub const D_PAGE: usize = 25;
pub const D_PAGES: usize = 26;
pub const D_ENTRIES: usize = 27;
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
    facing: usize,
    last_scan_time: i64,
    last_scan_side: usize,
    level_has_updated: bool,
    move_tracker: SafeTimeTracker,
    sync_tracker: SafeTimeTracker,
    endpoint_tracker: SafeTimeTracker,
    jitter: i64,
    pending_jitter: i64,
    last_sent_band: Option<usize>,
    last_saved_battery: i64,
    last_saved_target: Option<Pos>,
    received: i64,
    save_timer: u8,
    last_saved_average_nonzero: bool,
    last_saved_render: i64,
}

impl LaserRuntime {
    fn new() -> Self {
        Self {
            battery: 0,
            target: None,
            targets: Vec::new(),
            average: AverageLong::new(laser::AVERAGE_WINDOW),
            render_power: 0,
            facing: 0,
            last_scan_time: i64::MIN,
            last_scan_side: 0,
            level_has_updated: true,
            move_tracker: SafeTimeTracker::with_random(laser::TARGET_MOVE_DELAY, laser::TARGET_MOVE_RANDOM),
            sync_tracker: SafeTimeTracker::new(laser::SERVER_RENDER_SYNC_INTERVAL),
            endpoint_tracker: SafeTimeTracker::with_random(laser::CLIENT_MOVE_DELAY, laser::CLIENT_MOVE_RANDOM),
            jitter: 0,
            pending_jitter: 0,
            last_sent_band: None,
            last_saved_battery: -1,
            last_saved_target: None,
            received: 0,
            save_timer: 0,
            last_saved_average_nonzero: false,
            last_saved_render: -1,
        }
    }

    fn load(host: &mut dyn ServerHost, pos: Pos, nbt: &Compound) -> Self {
        let mut runtime = Self::new();
        runtime.received = util::long(nbt, "mj_received");
        runtime.battery = battery_from_nbt(nbt).clamp(0, crate::config::get().laser_capacity);
        runtime.target = read_pos(nbt.get(&"target_pos".into()));
        if let Ok(Some(snapshot)) = LASER_STORAGE.get_existing(host, Holder::BlockEntity(pos)) {
            if snapshot.received == runtime.received {
                runtime.battery = snapshot.battery.clamp(0, crate::config::get().laser_capacity);
            }
            runtime.average.restore_laser(&snapshot.average);
        } else if let Some(Tag::IntArray(values)) = nbt.get(&"average_power".into()) {
            runtime.average.read_from_ints(values);
        }
        runtime.last_saved_battery = runtime.battery;
        runtime.last_saved_target = runtime.target;
        runtime.last_saved_average_nonzero = !runtime.average.is_zero();
        runtime.last_saved_render = util::long(nbt, "render_power");
        runtime
    }
}

#[derive(Default, Clone, Debug)]
struct LaserStorage {
    battery: i64,
    received: i64,
    average: Vec<i32>,
}

static LASER_STORAGE: AttachmentType<LaserStorage> = AttachmentType {
    namespace: "buildcraftsilicon",
    name: "laser_storage",
    default: LaserStorage::default,
    codec: Some(AttachmentCodec {
        encode: |snapshot| Ok(Compound::from([
            ("stored".into(), Tag::Long(snapshot.battery)),
            ("received".into(), Tag::Long(snapshot.received)),
            ("average_power".into(), Tag::IntArray(snapshot.average.clone())),
        ])),
        decode: |data| {
            let Some(Tag::IntArray(average)) = data.get(&"average_power".into()) else {
                return Err(AttachmentError::Decode);
            };
            Ok(LaserStorage {
                battery: util::long(data, "stored"),
                received: util::long(data, "received"),
                average: average.clone(),
            })
        },
    }),
    copy_on_death: false,
    sync: false,
};

fn battery_from_nbt(nbt: &Compound) -> i64 {
    match nbt.get(&"battery".into()).or_else(|| nbt.get(&"mj_battery".into())) {
        Some(Tag::Compound(compound)) => util::long(compound, "stored"),
        _ => 0,
    }
}

#[derive(Clone)]
struct TableRuntime {
    other: Option<tables::Machine>,
    base: LaserTableBase,
    state: TableState,
    items: Vec<Option<ItemStack>>,
    inventory_dirty: bool,
    gui_timer: u8,
    states_dirty: bool,
    recipes_dirty: bool,
    advancement_owner: Option<String>,
    page: usize,
    menu_force: bool,
    last_gui_target: i64,
    nbt_power_dirty: bool,
    nbt_states_dirty: bool,
    nbt_force: bool,
    nbt_write_timer: u8,
}

impl TableRuntime {
    fn new() -> Self {
        Self {
            other: None,
            base: LaserTableBase::new(),
            state: TableState::new(),
            items: vec![None; INPUT_SLOTS],
            inventory_dirty: false,
            gui_timer: 0,
            states_dirty: true,
            recipes_dirty: false,
            advancement_owner: None,
            page: 0,
            menu_force: true,
            last_gui_target: i64::MIN,
            nbt_power_dirty: false,
            nbt_states_dirty: true,
            nbt_force: false,
            nbt_write_timer: 0,
        }
    }

    fn from_nbt(
        host: &mut dyn ServerHost,
        nbt: &Compound,
        recipes: &[RecipeDef],
        items: Vec<Option<ItemStack>>,
    ) -> Self {
        let mut runtime = Self::new();
        runtime.items = if items.len() == INPUT_SLOTS {
            items
        } else {
            let mut padded = items;
            padded.resize(INPUT_SLOTS, None);
            padded
        };
        runtime.base = LaserTableBase::from_power(util::long(nbt, "power"));
        if let Some(Tag::List(entries)) = nbt.get(&"recipes_states".into()) {
            for entry in entries {
                let Tag::Compound(entry) = entry else { continue };
                let Some(recipe_id) = util::text(entry, "recipe") else { continue };
                let ordinal = util::int(entry, "state");
                let Some(state) = RecipeState::from_ordinal(ordinal) else { continue };
                let saved_output = match entry.get(&"output".into()) {
                    Some(Tag::Compound(output)) => Some(output),
                    _ => None,
                };
                let found = recipes.iter().find(|recipe| {
                    if recipe.id != recipe_id {
                        return false;
                    }
                    match (saved_output, build_result(host, &recipe.result)) {
                        (Some(saved), Some(stack)) => {
                            stack.to_nbt(host).is_some_and(|built| &built == saved)
                        }
                        (Some(_), None) => false,
                        (None, _) => true,
                    }
                });
                let fallback = if found.is_none() && recipe_id == FACADE_RECIPE {
                    saved_output.and_then(|output| facade_recipe_from_output(host, output))
                } else {
                    None
                };
                if let Some(recipe) = found.cloned().or(fallback) {
                    runtime.state.entries.push(table::Instruction { recipe, state });
                }
            }
        }
        runtime.state.entries.sort_by(|a, b| table::instruction_key(&a.recipe).cmp(&table::instruction_key(&b.recipe)));
        runtime.base.set_target(runtime.state.target());
        runtime.nbt_states_dirty = false;
        runtime
    }
}

#[derive(Default)]
struct LaserLevel {
    lasers: BTreeMap<Pos, LaserRuntime>,
    active: BTreeSet<Pos>,
}

impl LaserLevel {
    fn load(&mut self, pos: Pos, runtime: LaserRuntime) {
        self.lasers.insert(pos, runtime);
        self.active.insert(pos);
    }

    fn changed(&mut self, pos: Pos) {
        let range = crate::config::get().laser_range;
        let start = [pos[0] - range, i32::MIN, i32::MIN];
        let end = [pos[0] + range, i32::MAX, i32::MAX];
        for (source, runtime) in self.lasers.range_mut(start..=end) {
            if (source[1] - pos[1]).abs() <= range && (source[2] - pos[2]).abs() <= range {
                runtime.level_has_updated = true;
                self.active.insert(*source);
            }
        }
    }
}

type LaserLevels = BTreeMap<String, LaserLevel>;

#[derive(Default)]
struct TableLevel {
    tables: BTreeMap<Pos, TableRuntime>,
    active: BTreeSet<Pos>,
}

type TableLevels = BTreeMap<String, TableLevel>;

static LASERS: LazyLock<Mutex<LaserLevels>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static TABLES: LazyLock<Mutex<TableLevels>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
type Receipts = BTreeMap<String, BTreeMap<Pos, i64>>;
static RECEIPTS: LazyLock<Mutex<Receipts>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static PENDING_TABLES: LazyLock<Mutex<BTreeMap<String, BTreeSet<Pos>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
static TABLE_SAVING: AtomicBool = AtomicBool::new(false);
static RECIPES: LazyLock<Mutex<Option<Arc<Vec<RecipeDef>>>>> = LazyLock::new(|| Mutex::new(None));
static LASER_KEY: OnceLock<BlockKey> = OnceLock::new();
static TABLE_KEY: OnceLock<BlockKey> = OnceLock::new();

pub(super) fn read_pos(tag: Option<&Tag>) -> Option<Pos> {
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
        let ingredient = parse_ingredient(value, count)?;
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

fn parse_ingredient(value: &Json, count: u32) -> Option<Ingredient> {
    match value {
        Json::String(item) => Some(match item.strip_prefix('#') {
            Some(tag) => Ingredient::Tag { tag: tag.to_owned(), count, members: Vec::new() },
            None => Ingredient::Item { item: item.clone(), count },
        }),
        Json::Array(values) => {
            let mut members = Vec::new();
            for value in values {
                members.push(parse_ingredient(value, count)?);
            }
            Some(Ingredient::Any { members, count })
        }
        Json::Object(_) => {
            if value.get("type").and_then(Json::string) == Some("buildcraftlib:strict_nbt") {
                let item = json_id(value)?.to_owned();
                let item_count = json_count(value, count);
                let nbt = value.get("nbt").and_then(Json::string).unwrap_or("").to_owned();
                Some(Ingredient::StrictNbt { item, count: item_count, nbt, components: None })
            } else if let Some(tag) = value.get("tag").and_then(Json::string) {
                Some(Ingredient::Tag { tag: tag.to_owned(), count: json_count(value, count), members: Vec::new() })
            } else {
                Some(Ingredient::Item {
                    item: json_id(value)?.to_owned(),
                    count: json_count(value, count),
                })
            }
        }
        _ => None,
    }
}

/// The canonical text of a stack's component patch (damage included), or `None` for a plain stack.
/// `Tag`'s compound is ordered, and its debug form keeps every numeric tag width.
fn components_key(host: &dyn Host, stack: &ItemStack) -> Option<String> {
    let nbt = stack.to_nbt(host)?;
    nbt.get(&"components".into()).map(|tag| format!("{tag:?}"))
}

fn result_snbt(result: &ResultSpec) -> String {
    match result.nbt.as_deref().map(str::trim) {
        Some(nbt) if !nbt.is_empty() && nbt != "{}" => format!(
            "{{id:\"{}\",count:{},components:{{\"minecraft:custom_data\":{}}}}}",
            result.item, result.count, nbt
        ),
        _ => format!("{{id:\"{}\",count:{}}}", result.item, result.count),
    }
}

fn build_result(host: &mut dyn ServerHost, result: &ResultSpec) -> Option<ItemStack> {
    host.item_from_snbt(&result_snbt(result))
}

fn strict_expected(host: &mut dyn ServerHost, item: &str, count: u32, nbt: &str) -> Option<String> {
    let spec = ResultSpec { item: item.to_owned(), count, nbt: (!nbt.trim().is_empty()).then(|| nbt.to_owned()) };
    let stack = build_result(host, &spec)?;
    components_key(host, &stack)
}

fn resolve_ingredient(host: &mut dyn ServerHost, ingredient: &mut Ingredient) {
    match ingredient {
        Ingredient::Item { .. } => {}
        Ingredient::Tag { tag, members, .. } => {
            members.clear();
            let name = if tag.contains(':') { tag.clone() } else { format!("minecraft:{tag}") };
            if let Ok(id) = Identifier::parse(&name)
                && let Some(key) = host.tags().key(&id)
                && let Some(items) = host.tags().items(key)
            {
                members.extend(items.into_iter().map(|item| item.id(&*host)));
            }
        }
        Ingredient::StrictNbt { item, count, nbt, components } => {
            *components = strict_expected(host, item, *count, nbt);
        }
        Ingredient::Any { members, .. } => {
            for member in members {
                resolve_ingredient(host, member);
            }
        }
    }
}

fn resolve_recipe(host: &mut dyn ServerHost, recipe: &mut RecipeDef) {
    for ingredient in &mut recipe.ingredients {
        resolve_ingredient(host, ingredient);
    }
}

fn load_recipes(host: &mut dyn ServerHost) -> Arc<Vec<RecipeDef>> {
    if let Some(recipes) = RECIPES.lock().unwrap().as_ref() {
        return Arc::clone(recipes);
    }
    let raw = host.recipes_of_type(RECIPE_TYPE);
    let mut parsed = Vec::new();
    for recipe in raw.iter() {
        let text = recipe.json.to_string();
        if let Some(mut def) = parse_recipe(&recipe.id, &text)
            && build_result(host, &def.result).is_some()
        {
            resolve_recipe(host, &mut def);
            parsed.push(def);
        }
    }
    let mut guard = RECIPES.lock().unwrap();
    if let Some(recipes) = guard.as_ref() {
        return Arc::clone(recipes);
    }
    let recipes = Arc::new(parsed);
    if !recipes.is_empty() {
        *guard = Some(Arc::clone(&recipes));
    }
    recipes
}

/// The SNBT text of a facade item's custom data, as BCCE's `FacadeInstance.writeToNbt` writes it.
fn facade_custom_data(host: &dyn Host, state: BlockState, hollow: bool) -> Option<String> {
    let text = host.block_state_string(state)?;
    let (name, properties) = match text.split_once('[') {
        Some((name, rest)) => (name, rest.strip_suffix(']')?),
        None => (text.as_str(), ""),
    };
    let state_tag = if properties.is_empty() {
        format!("{{Name:\"{name}\"}}")
    } else {
        let props: Vec<String> = properties
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| format!("\"{key}\":\"{value}\""))
            .collect();
        format!("{{Name:\"{name}\",Properties:{{{}}}}}", props.join(","))
    };
    Some(format!(
        "{{facade:{{states:[{{state:{state_tag}}}],isHollow:{}b}}}}",
        i8::from(hollow)
    ))
}

fn facade_recipe(
    host: &mut dyn ServerHost,
    material: &str,
    state: BlockState,
    hollow: bool,
) -> Option<RecipeDef> {
    let nbt = facade_custom_data(host, state, hollow)?;
    Some(RecipeDef {
        id: FACADE_RECIPE.to_owned(),
        energy: FACADE_ENERGY,
        ingredients: vec![
            Ingredient::Item { item: STRUCTURE_PIPE_ITEM.to_owned(), count: 3 },
            Ingredient::Item { item: material.to_owned(), count: 1 },
        ],
        result: ResultSpec { item: FACADE_ITEM.to_owned(), count: 6, nbt: Some(nbt) },
    })
}

/// `FacadeAssemblyRecipes.getOutputs`: three structure pipes in one slot plus a full-cube block
/// in another give the six normal and six hollow facades for that block's state.
fn dynamic_facade_recipes(host: &mut dyn ServerHost, slots: &[Option<StackView>]) -> Vec<RecipeDef> {
    let has_pipes = slots.iter().flatten().any(|stack| {
        stack.item == STRUCTURE_PIPE_ITEM && stack.count >= 3
    });
    if !has_pipes {
        return Vec::new();
    }
    let air = host.block_key("minecraft:air");
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for stack in slots.iter().flatten() {
        let Some(id) = identifier(&stack.item) else { continue };
        let Some(item_key) = host.item_key(&id) else { continue };
        let Some(block) = host.item_block(item_key) else { continue };
        if Some(block) == air {
            continue;
        }
        let Some(state) = host.block_state_default(block) else { continue };
        if host.block_states().has_block_entity(state) != Some(false) {
            continue;
        }
        let full_cube = host.state_outline(state).is_some_and(|boxes| {
            boxes.len() == 1
                && boxes[0].iter().zip([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]).all(|(a, b)| (a - b).abs() < 1e-6)
        });
        if !full_cube {
            continue;
        }
        let Some(material_key) = host.block_item(block) else { continue };
        let material = material_key.id(&*host);
        for hollow in [false, true] {
            if let Some(recipe) = facade_recipe(host, &material, state, hollow) {
                if seen.insert(recipe.result.nbt.clone().unwrap_or_default()) {
                    out.push(recipe);
                }
            }
        }
    }
    out
}

/// Rebuild a saved facade recipe from the persisted output stack.
fn facade_recipe_from_output(host: &mut dyn ServerHost, output: &Compound) -> Option<RecipeDef> {
    let Tag::Compound(components) = output.get(&"components".into())? else { return None };
    let Tag::Compound(data) = components.get(&"minecraft:custom_data".into())? else { return None };
    let Tag::Compound(facade) = data.get(&"facade".into())? else { return None };
    let hollow = matches!(facade.get(&"isHollow".into()), Some(Tag::Byte(value)) if *value != 0);
    let Tag::List(states) = facade.get(&"states".into())? else { return None };
    let first = states.first()?;
    let Tag::Compound(first) = first else { return None };
    let Tag::Compound(state_tag) = first.get(&"state".into())? else { return None };
    let name = match state_tag.get(&"Name".into())? {
        Tag::String(name) => name.to_string_lossy(),
        _ => return None,
    };
    let mut state_text = name.clone();
    if let Some(Tag::Compound(properties)) = state_tag.get(&"Properties".into()) {
        let pairs: Vec<String> = properties
            .iter()
            .filter_map(|(key, value)| match value {
                Tag::String(value) => Some(format!("{}={}", key.to_string_lossy(), value.to_string_lossy())),
                _ => None,
            })
            .collect();
        if !pairs.is_empty() {
            state_text.push('[');
            state_text.push_str(&pairs.join(","));
            state_text.push(']');
        }
    }
    let state = host.block_state_id(&state_text)?;
    let block_key = host.block_key(&name)?;
    let material_key = host.block_item(block_key)?;
    let material = material_key.id(&*host);
    facade_recipe(host, &material, state, hollow)
}

fn stack_view(host: &dyn Host, stack: &ItemStack) -> StackView {
    StackView { item: stack.item().id(host), count: stack.count(), nbt: components_key(host, stack) }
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

fn ensure_laser(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<LaserRuntime> {
    let name = level.dimension().id(host)?;
    if let Some(runtime) = LASERS.lock().unwrap().get(&name).and_then(|map| map.lasers.get(&pos)).cloned() {
        return Some(runtime);
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    let runtime = LaserRuntime::load(host, pos, &nbt);
    LASERS.lock().unwrap().entry(name).or_default().load(pos, runtime.clone());
    Some(runtime)
}

fn read_table_items(host: &mut dyn ServerHost, entity: BlockEntityRef) -> Option<Vec<Option<ItemStack>>> {
    let mut items = Vec::with_capacity(INPUT_SLOTS);
    for slot in 0..INPUT_SLOTS as u32 {
        items.push(entity.item_slot(&*host, slot).ok()?);
    }
    Some(items)
}

fn write_table_items(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    before: &[Option<ItemStack>],
    after: &[Option<ItemStack>],
) -> bool {
    let changed: Vec<(u32, Option<ItemStack>)> = before
        .iter()
        .zip(after)
        .enumerate()
        .filter(|(_, (old, new))| old != new)
        .map(|(index, (_, new))| (index as u32, new.clone()))
        .collect();
    if changed.is_empty() {
        return true;
    }
    host.transaction(|host, tx| {
        for (slot, stack) in &changed {
            if entity.set_item_slot(host, tx, *slot, stack.clone()).is_err() {
                return Err(());
            }
        }
        Ok::<(), ()>(())
    })
    .is_ok()
}

/// A menu opened on a trimmed item list would have fewer slots than the table declares. Growing
/// it here, before `player.open_menu`, keeps all twelve input slots addressable.
fn ensure_table_slots(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let last = (INPUT_SLOTS - 1) as u32;
    if matches!(entity.item_slot(&*host, last), Ok(Some(_))) {
        return true;
    }
    let Some(filler) = Identifier::parse("minecraft:stone").ok().and_then(|id| host.item_key(&id)) else {
        return false;
    };
    host.transaction(|host, tx| {
        entity.set_item_slot(host, tx, last, ItemStack::new(filler, 1)).map_err(|_| ())?;
        entity.set_item_slot(host, tx, last, None).map_err(|_| ())?;
        Ok::<(), ()>(())
    })
    .is_ok()
}

fn load_table_runtime(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<TableRuntime> {
    let entity = host.block_entity(level, pos)?;
    let nbt = entity.data(&*host)?;
    if let Some(kind) = tables::kind(host, level, pos) { return Some(tables::load(host,kind, &nbt)); }
    let recipes = load_recipes(host);
    let items = read_table_items(host, entity);
    let items_ready = items.is_some();
    let items = items.unwrap_or_else(|| vec![None; INPUT_SLOTS]);
    let mut runtime = TableRuntime::from_nbt(host, &nbt, &recipes[..], items);
    if !items_ready {
        runtime.inventory_dirty = true;
    }
    Some(runtime)
}

fn ensure_table(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<TableRuntime> {
    let name = level.dimension().id(host)?;
    if let Some(runtime) = TABLES.lock().unwrap().get(&name).and_then(|level| level.tables.get(&pos)).cloned() {
        return Some(runtime);
    }
    let runtime = load_table_runtime(host, level, pos)?;
    TABLES.lock().unwrap().entry(name).or_default().tables.insert(pos, runtime.clone());
    Some(runtime)
}

fn mark_table_inventory(name: &str, pos: Pos) {
    {
        let mut all = TABLES.lock().unwrap();
        if let Some(level) = all.get_mut(name)
            && let Some(runtime) = level.tables.get_mut(&pos)
        {
            runtime.inventory_dirty = true;
            level.active.insert(pos);
            return;
        }
    }
    PENDING_TABLES.lock().unwrap().entry(name.to_owned()).or_default().insert(pos);
}

fn pending_mj(host: &dyn ServerHost, level: LevelRef, name: &str, pos: Pos) -> i64 {
    let Some(before) = RECEIPTS.lock().unwrap().get(name).and_then(|map| map.get(&pos)).copied() else {
        return 0;
    };
    host.block_entity(level, pos)
        .and_then(|entity| entity.data(host))
        .map_or(0, |nbt| util::long(&nbt, "mj_received").wrapping_sub(before).max(0))
}

fn deposit(host: &mut dyn ServerHost, at: &BlockSide, current: i64, accepted: i64, laser: bool) -> i64 {
    if accepted <= 0 {
        return 0;
    }
    let Some(name) = at.level.dimension().id(host) else { return 0 };
    let Some(entity) = host.block_entity(at.level, at.pos) else { return 0 };
    let Some(nbt) = entity.data(host) else { return 0 };
    let before = util::long(&nbt, "mj_received");
    let mut data = Compound::new();
    util::put(&mut data, "mj_received", Tag::Long(before.wrapping_add(accepted)));
    if laser {
        let battery = Compound::from([("stored".into(), Tag::Long(current + accepted))]);
        util::put(&mut data, "battery", Tag::Compound(battery));
    } else {
        util::put(&mut data, "power", Tag::Long(current + accepted));
    }
    TABLE_SAVING.store(true, Ordering::Relaxed);
    let written = entity.merge_data(host, data);
    TABLE_SAVING.store(false, Ordering::Relaxed);
    if !matches!(written, Ok(true)) {
        return 0;
    }
    RECEIPTS.lock().unwrap().entry(name).or_default().entry(at.pos).or_insert(before);
    accepted
}

fn settle_mj(host: &dyn ServerHost, level: LevelRef, name: &str) {
    let Some(pending) = RECEIPTS.lock().unwrap().remove(name) else { return };
    for (pos, before) in pending {
        let Some(nbt) = host.block_entity(level, pos).and_then(|entity| entity.data(host)) else { continue };
        let accepted = util::long(&nbt, "mj_received").wrapping_sub(before);
        if accepted <= 0 {
            continue;
        }
        if let Some(lasers) = LASERS.lock().unwrap().get_mut(name)
            && let Some(runtime) = lasers.lasers.get_mut(&pos)
        {
            if runtime.battery == 0 && runtime.target.is_none() {
                runtime.last_scan_time = i64::MIN;
                runtime.level_has_updated = true;
            }
            runtime.battery = battery_from_nbt(&nbt).clamp(0, crate::config::get().laser_capacity);
            runtime.received = util::long(&nbt, "mj_received");
            runtime.last_saved_battery = runtime.battery;
            lasers.active.insert(pos);
        } else if let Some(tables) = TABLES.lock().unwrap().get_mut(name)
            && let Some(runtime) = tables.tables.get_mut(&pos)
        {
            runtime.base.power = util::long(&nbt, "power");
            runtime.base.average.push(accepted);
            runtime.menu_force = true;
            tables.active.insert(pos);
        }
    }
}

fn laser_battery_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> i64 {
    let Some(name) = level.dimension().id(host) else { return 0 };
    if let Some(battery) = LASERS.lock().unwrap().get(&name).and_then(|map| map.lasers.get(&pos)).map(|runtime| runtime.battery) {
        return battery + pending_mj(host, level, &name, pos);
    }
    ensure_laser(host, level, pos).map_or(0, |runtime| runtime.battery)
}

fn table_energy_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<(i64, i64)> {
    let name = level.dimension().id(host)?;
    if let Some((power, capacity)) = TABLES
        .lock()
        .unwrap()
        .get(&name)
        .and_then(|level| level.tables.get(&pos))
        .map(|runtime| (runtime.base.power, runtime.base.capacity()))
    {
        return Some((power + pending_mj(host, level, &name, pos), capacity));
    }
    let runtime = ensure_table(host, level, pos)?;
    Some((runtime.base.power, runtime.base.capacity()))
}

fn target_accepts(name: &str, target: Pos) -> bool {
    TABLES.lock().unwrap().get(name)
        .and_then(|entry| entry.tables.get(&target))
        .is_some_and(|table| table.base.requested() > 0)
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
    name: &str,
    check_path: bool,
) -> bool {
    (!check_path || path_clear(host, level, pos, target))
        && target_accepts(name, target)
}

fn visible_cone(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, facing: usize) -> Vec<Pos> {
    let mut targets = {
        let all = TABLES.lock().unwrap();
        let Some(entry) = all.get(name) else { return Vec::new() };
        laser::square_cone(pos, facing, crate::config::get().laser_range).into_iter()
            .filter(|candidate| entry.tables.contains_key(candidate))
            .collect::<Vec<_>>()
    };
    targets.retain(|target| path_clear(host, level, pos, *target));
    targets
}

const LASER_SAVE_TICKS: u8 = 10;

fn save_laser(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, runtime: &mut LaserRuntime, force: bool, sync: bool) {
    runtime.save_timer = runtime.save_timer.saturating_add(1);
    let battery_changed = runtime.battery != runtime.last_saved_battery;
    let target_changed = runtime.target != runtime.last_saved_target;
    let render_changed = runtime.render_power != runtime.last_saved_render;
    let average_due = if runtime.average.is_zero() {
        runtime.last_saved_average_nonzero
    } else {
        force || runtime.save_timer >= LASER_SAVE_TICKS
    };
    if !sync && !battery_changed && !target_changed && !render_changed && !average_due {
        return;
    }
    let due = force
        || target_changed
        || (battery_changed && runtime.battery == 0)
        || runtime.save_timer >= LASER_SAVE_TICKS;
    if !due && !sync {
        return;
    }
    let Some(entity) = host.block_entity(level, pos) else { return };
    if due {
        let snapshot = LaserStorage {
            battery: runtime.battery,
            received: runtime.received,
            average: runtime.average.laser_snapshot(),
        };
        if LASER_STORAGE.set(host, Holder::BlockEntity(pos), snapshot).is_ok() {
            let _ = entity.set_changed(host);
            runtime.last_saved_battery = runtime.battery;
            runtime.save_timer = 0;
            runtime.last_saved_average_nonzero = !runtime.average.is_zero();
        }
    }
    if !sync && !target_changed {
        return;
    }
    let mut data = Compound::new();
    util::put(
        &mut data,
        "has_target",
        Tag::Byte(i8::from(runtime.target.is_some())),
    );
    util::put(
        &mut data,
        "target_pos",
        Tag::IntArray(runtime.target.map(|target| target.to_vec()).unwrap_or_default()),
    );
    util::put(&mut data, "render_power", Tag::Long(runtime.render_power));
    util::put(&mut data, "jitter", Tag::Long(runtime.jitter));
    if entity.merge_data(host, data).is_ok() {
        runtime.last_saved_target = runtime.target;
        runtime.last_saved_render = runtime.render_power;
    }
}

fn tick_one_laser(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, runtime: &mut LaserRuntime, now: i64) -> bool {
    let Some(laser_key) = LASER_KEY.get().copied().or_else(|| host.block_key(LASER_BLOCK)) else { return false };
    if runtime.last_scan_time == i64::MIN || runtime.level_has_updated {
        let Some(state) = level.block_state(&*host, pos) else { return false };
        if state.block() != laser_key {
            return false;
        }
        let states = host.block_states();
        runtime.facing = state.property(&states, "facing").ok().flatten().and_then(util::direction).unwrap_or(0);
    }
    if runtime.battery <= 0 && runtime.target.is_none() && !runtime.level_has_updated && runtime.average.is_zero() {
        return true;
    }
    let facing = runtime.facing;
    let side = facing ^ 1;
    let random = |host: &mut dyn ServerHost, bound: i32| -> u64 {
        level.with_random(host, |rng| rng.next_int_bound(bound.max(1)).unwrap_or(0) as u64).unwrap_or(0)
    };

    if !runtime.average.is_zero() {
        runtime.average.tick();
    }

    let previous_target = runtime.target;
    if laser::should_rescan(runtime.last_scan_time, runtime.last_scan_side, runtime.level_has_updated, now, side, pos) {
        runtime.level_has_updated = false;
        runtime.last_scan_time = now;
        runtime.last_scan_side = side;
        runtime.targets = visible_cone(host, level, name, pos, facing);
        if let Some(target) = runtime.target
            && !runtime.targets.contains(&target)
        {
            runtime.target = None;
        }
    }

    if let Some(target) = runtime.target
        && !target_available(host, level, pos, target, name, runtime.level_has_updated)
    {
        runtime.target = None;
    }

    let fallback_random = (now as u64).wrapping_mul(6364136223846793005).wrapping_add(pos[0] as u64);
    if runtime.move_tracker.mark_time_if_delay(now, fallback_random) || runtime.target.is_none() {
        if runtime.targets.is_empty() {
            runtime.target = None;
        } else {
            let mut needy = Vec::new();
            for &target in &runtime.targets {
                if target_available(host, level, pos, target, name, runtime.level_has_updated) {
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
    }

    let mut transferred = 0i64;
    if let Some(target) = runtime.target {
        let max = laser::ramped_power(
            crate::config::get().laser_output,
            runtime.battery,
            crate::config::get().laser_capacity,
            crate::config::get().laser_fraction,
        );
        let offered = runtime.battery.min(max);
        if offered > 0 {
            let accepted = receive_beam(name, target, offered);
            runtime.battery -= accepted;
            transferred = accepted;
            runtime.average.push(transferred);
        }
    } else if !runtime.average.is_zero() {
        runtime.average.clear();
    }

    runtime.render_power = laser::render_power(transferred, runtime.average.get_average_long());
    let band = laser::power_index(runtime.render_power, crate::config::get().laser_output);
    let target_changed = runtime.target != previous_target;
    let beam_changed = band.is_some() != runtime.last_sent_band.is_some();
    let seed = (now as u64 ^ laser::block_pos_long(pos) as u64).wrapping_mul(0x9e3779b97f4a7c15);
    let jitter = (seed ^ (seed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let moved = band.is_some() && runtime.endpoint_tracker.mark_time_if_delay(now, jitter);
    if moved || target_changed || beam_changed {
        runtime.pending_jitter = jitter as i64;
    }
    let periodic = band.is_some() && runtime.sync_tracker.mark_time_if_delay(now, 0);
    let sync = target_changed || beam_changed
        || (periodic && (band != runtime.last_sent_band || runtime.pending_jitter != runtime.jitter));
    if sync {
        runtime.jitter = runtime.pending_jitter;
        runtime.last_sent_band = band;
    }
    save_laser(host, level, pos, runtime, target_changed || beam_changed, sync);
    true
}

fn tick_lasers(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let active = {
        let mut map = LASERS.lock().unwrap();
        let Some(entry) = map.get_mut(name) else { return };
        if entry.active.is_empty() {
            return;
        }
        std::mem::take(&mut entry.active)
    };
    let now = level.game_time(&*host).unwrap_or(0);
    for pos in active {
        let runtime = LASERS.lock().unwrap().get_mut(name).and_then(|entry| entry.lasers.remove(&pos));
        let Some(mut runtime) = runtime else { continue };
        if !tick_one_laser(host, level, name, pos, &mut runtime, now) {
            continue;
        }
        let mut map = LASERS.lock().unwrap();
        let Some(entry) = map.get_mut(name) else { return };
        if runtime.battery > 0 || runtime.target.is_some() || runtime.level_has_updated || !runtime.average.is_zero() {
            entry.active.insert(pos);
        }
        entry.lasers.insert(pos, runtime);
    }
}

fn shuffled_sides(host: &mut dyn ServerHost, level: LevelRef) -> [usize; 6] {
    level
        .with_random(host, |rng| {
            let mut sides = [0usize, 1, 2, 3, 4, 5];
            for index in (1..6).rev() {
                let bound = (index + 1) as i32;
                let pick = rng.next_int_bound(bound).unwrap_or(0) as usize % (index + 1);
                sides.swap(index, pick);
            }
            sides
        })
        .unwrap_or([0, 1, 2, 3, 4, 5])
}

/// `InventoryUtil.addToBestAcceptor`: random faces for `IInjectable` first, then random faces for
/// item containers, then drop at the block.
fn deliver_output(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, mut stack: ItemStack) {
    for side in shuffled_sides(host, level) {
        let neighbour: Pos = std::array::from_fn(|axis| pos[axis] + util::NORMAL[side][axis]);
        let Some(accepted) = crate::transport::inject_item(host, level, neighbour, (side ^ 1) as u8, stack.clone()) else {
            continue;
        };
        if accepted > 0 {
            stack = match stack.shrink(accepted) {
                Some(left) => left,
                None => return,
            };
        }
    }
    let resource = ItemResource::of(&stack);
    for side in shuffled_sides(host, level) {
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

fn build_menu_data(host: &mut dyn ServerHost, runtime: &TableRuntime, owner: &str) -> Vec<i32> {
    let pages = runtime.state.entries.len().div_ceil(PAGE_SIZE).max(1);
    let page = runtime.page.min(pages - 1);
    let mut data = Vec::with_capacity(MENU_DATA_SLOTS);
    util::words(runtime.base.power, &mut data);
    util::words(runtime.base.target, &mut data);
    util::words(runtime.base.ledger_average_micro(), &mut data);
    crate::gui::data::pack_text(owner, OWNER_SLOTS, &mut data);
    data.push(page as i32);
    data.push(pages as i32);
    for offset in 0..PAGE_SIZE {
        let index = page * PAGE_SIZE + offset;
        if let Some(entry) = runtime.state.entries.get(index) {
            let stack = build_result(host, &entry.recipe.result);
            crate::gui::items::publish(host, stack.as_ref(), &mut data);
            data.push(entry.state as i32);
        } else {
            crate::gui::items::publish(host, None, &mut data);
            data.push(0);
        }
    }
    data
}

fn prepare_menu_data(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(runtime) = ensure_table(host, level, pos) else { return };
    if runtime.other.is_some() { return tables::open(host,level,pos,&runtime); }
    let _ = ensure_table_slots(host, level, pos);
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some(nbt) = entity.data(&*host) else { return };
    let owner = util::text(&nbt, "Owner").unwrap_or_default();
    let data = build_menu_data(host, &runtime, &owner);
    let _ = entity.set_data_slots(host, data);
}

pub(crate) fn menu_press(
    host: &mut dyn ServerHost,
    event: &mut MenuButtonEvent<'_>,
    id: crate::gui::widget::Id,
    click: crate::gui::widget::Click,
) -> bool {
    if click.right || click.middle {
        return false;
    }
    let name = host.dimension().to_owned();
    let Some(level) = host.level(&name) else { return false };
    let pos = event.context.pos;
    let Some(mut runtime) = ensure_table(host, level, pos) else { return false };
    let pages = runtime.state.entries.len().div_ceil(PAGE_SIZE).max(1);
    let mut changed = false;
    match id.0 {
        1 => {
            runtime.page = runtime.page.min(pages - 1).saturating_sub(1);
            runtime.menu_force = true;
            changed = true;
        }
        2 => {
            runtime.page = (runtime.page.min(pages - 1) + 1).min(pages - 1);
            runtime.menu_force = true;
            changed = true;
        }
        3.. => {
            let raw = usize::from(id.0 - 3);
            let page = raw / PAGE_SIZE;
            let slot = raw % PAGE_SIZE;
            if page != runtime.page.min(pages - 1) {
                return false;
            }
            let index = page * PAGE_SIZE + slot;
            let Some(entry) = runtime.state.entries.get_mut(index) else { return false };
            let Some(stack) = build_result(host, &entry.recipe.result) else { return false };
            if stack.item().id(&*host) != entry.recipe.result.item
                || stack.count() != entry.recipe.result.count
            {
                return false;
            }
            entry.state = if entry.state == RecipeState::Possible {
                RecipeState::Saved
            } else {
                RecipeState::Possible
            };
            runtime.states_dirty = true;
            runtime.nbt_states_dirty = true;
            runtime.nbt_force = true;
            runtime.menu_force = true;
            changed = true;
        }
        _ => {}
    }
    if changed {
        runtime.base.set_target(runtime.state.target());
        let mut all = TABLES.lock().unwrap();
        let level_tables = all.entry(name).or_default();
        level_tables.tables.insert(pos, runtime);
        level_tables.active.insert(pos);
    }
    changed
}

const NBT_SAVE_TICKS: u8 = 10;

/// Writes the table's dirty saved keys through `merge_data`. Returns whether the saved data
/// actually changed; on success the dirty flags are cleared even when the host saw no change.
fn write_table_nbt(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, runtime: &mut TableRuntime) -> bool {
    let power_dirty = runtime.nbt_power_dirty;
    let states_dirty = runtime.nbt_states_dirty;
    if !power_dirty && !states_dirty {
        return false;
    }
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let mut data = Compound::new();
    if power_dirty {
        util::put(&mut data, "power", Tag::Long(runtime.base.power));
    }
    if let Some(machine) = &runtime.other {
        if states_dirty { machine.save(host, &mut data); }
    } else if states_dirty {
        let mut list = Vec::new();
        for entry in &runtime.state.entries {
            let mut item = Compound::new();
            util::put(&mut item, "recipe", Tag::String(entry.recipe.id.as_str().into()));
            if let Some(stack) = build_result(host, &entry.recipe.result)
                && let Some(output) = stack.to_nbt(host)
            {
                util::put(&mut item, "output", Tag::Compound(output));
            }
            util::put(&mut item, "state", Tag::Int(entry.state as i32));
            list.push(Tag::Compound(item));
        }
        util::put(&mut data, "recipes_states", Tag::List(list));
    }
    TABLE_SAVING.store(true, Ordering::Relaxed);
    let written = entity.merge_data(host, data);
    TABLE_SAVING.store(false, Ordering::Relaxed);
    let Ok(changed) = written else { return false };
    runtime.nbt_power_dirty = false;
    runtime.nbt_states_dirty = false;
    runtime.nbt_force = false;
    runtime.nbt_write_timer = 0;
    changed
}

enum TableOutcome {
    Active,
    Idle,
    Gone,
}

fn tick_table(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    runtime: &mut TableRuntime,
    open_positions: &BTreeSet<Pos>,
) -> TableOutcome {
    if runtime.other.is_some() {
        return tables::tick(host, level, pos, runtime, open_positions.contains(&pos));
    }
    let power_at_start = runtime.base.power;
    let mut inventory_changed = false;
    if runtime.inventory_dirty {
        let Some(entity) = host.block_entity(level, pos) else { return TableOutcome::Gone };
        let Some(items) = read_table_items(host, entity) else {
            return TableOutcome::Active;
        };
        inventory_changed = items != runtime.items;
        runtime.items = items;
        runtime.inventory_dirty = false;
        if inventory_changed {
            runtime.states_dirty = true;
            runtime.menu_force = true;
        }
    }
    runtime.base.tick();
    runtime.gui_timer = runtime.gui_timer.wrapping_add(1);
    let check_all = runtime.states_dirty || runtime.recipes_dirty || inventory_changed;
    let has_facade = runtime.state.entries.iter().any(|entry| entry.recipe.id == FACADE_RECIPE);
    let mut states_changed = false;
    if check_all {
        let slots = slots_view(&*host, &runtime.items);
        let recipes = load_recipes(host);
        let dynamic = dynamic_facade_recipes(host, &slots);
        if runtime.recipes_dirty {
            states_changed |= runtime.state.reload(&recipes, FACADE_RECIPE);
            runtime.recipes_dirty = false;
        }
        states_changed |= runtime.state.discover(&recipes, &slots);
        states_changed |= runtime.state.discover(&dynamic, &slots);
        states_changed |= runtime.state.refresh(&slots, true);
        runtime.states_dirty = false;
    } else if has_facade {
        // Addon/dynamic recipes re-evaluate their inputs every update.
        let slots = slots_view(&*host, &runtime.items);
        states_changed |= runtime.state.refresh(&slots, true);
    }
    let target = runtime.state.target();
    runtime.base.set_target(target);
    if target <= 0 {
        runtime.base.power = 0;
        if !runtime.base.average.is_zero() {
            runtime.base.average.clear();
        }
    }
    let mut items_changed = false;
    if target > 0 && runtime.base.power >= target {
        if let Some(active) = runtime.state.active().cloned() {
            let mut working = runtime.items.clone();
            if let Some(stack) = build_result(host, &active.recipe.result)
                && consume_items(&*host, &active.recipe, &mut working, false, false)
            {
                let Some(entity) = host.block_entity(level, pos) else { return TableOutcome::Gone };
                if write_table_items(host, entity, &runtime.items, &working) {
                    runtime.items = working;
                    items_changed = true;
                    runtime.menu_force = true;
                    deliver_output(host, level, pos, stack);
                    let owner = host
                        .block_entity(level, pos)
                        .and_then(|entity| entity.data(&*host))
                        .and_then(|nbt| util::text(&nbt, "Owner"))
                        .unwrap_or_default();
                    if !owner.is_empty()
                        && runtime.advancement_owner.as_deref() != Some(owner.as_str())
                        && crate::energy::advance::grant(host, &owner, "buildcraftsilicon:precision_crafting")
                    {
                        runtime.advancement_owner = Some(owner);
                    }
                    runtime.base.power -= target;
                    runtime.state.activate_next();
                    let after_slots = slots_view(&*host, &runtime.items);
                    runtime.state.refresh(&after_slots, true);
                    runtime.base.set_target(runtime.state.target());
                    if runtime.base.target <= 0 {
                        runtime.base.power = 0;
                        if !runtime.base.average.is_zero() {
                            runtime.base.average.clear();
                        }
                    }
                    runtime.states_dirty = true;
                    runtime.nbt_power_dirty = true;
                    runtime.nbt_states_dirty = true;
                    runtime.nbt_force = true;
                    states_changed = true;
                }
            } else {
                runtime.states_dirty = true;
            }
        }
    }
    if runtime.base.power != power_at_start {
        runtime.nbt_power_dirty = true;
    }
    if states_changed || runtime.states_dirty {
        runtime.nbt_states_dirty = true;
        runtime.nbt_force = true;
    }
    let mut nbt_changed = false;
    if runtime.nbt_power_dirty || runtime.nbt_states_dirty {
        runtime.nbt_write_timer = runtime.nbt_write_timer.saturating_add(1);
        let going_idle = runtime.base.target <= 0;
        if runtime.nbt_force || going_idle || runtime.nbt_write_timer >= NBT_SAVE_TICKS {
            nbt_changed = write_table_nbt(host, level, pos, runtime);
            if nbt_changed {
                runtime.menu_force = true;
            }
        }
    }
    runtime.base.set_target(runtime.state.target());
    let target = runtime.base.target;
    let open = open_positions.contains(&pos);
    let menu_due = open
        && (runtime.menu_force
            || states_changed
            || items_changed
            || nbt_changed
            || target != runtime.last_gui_target
            || (target > 0 && runtime.gui_timer % 4 == 0));
    if menu_due {
        if let Some(entity) = host.block_entity(level, pos) {
            let owner = entity.data(&*host).and_then(|nbt| util::text(&nbt, "Owner")).unwrap_or_default();
            let data = build_menu_data(host, runtime, &owner);
            let _ = entity.set_data_slots(host, data);
        }
        runtime.last_gui_target = target;
        runtime.menu_force = false;
    }
    if runtime.nbt_power_dirty || runtime.nbt_states_dirty {
        return TableOutcome::Active;
    }
    if target > 0 || runtime.states_dirty || runtime.inventory_dirty {
        TableOutcome::Active
    } else {
        TableOutcome::Idle
    }
}

fn tick_tables(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let pending: Vec<Pos> = PENDING_TABLES
        .lock()
        .unwrap()
        .remove(name)
        .map(|set| set.into_iter().collect())
        .unwrap_or_default();
    if !pending.is_empty() {
        let mut missing = Vec::new();
        {
            let mut all = TABLES.lock().unwrap();
            let entry = all.entry(name.to_owned()).or_default();
            for pos in &pending {
                match entry.tables.get_mut(pos) {
                    Some(runtime) => {
                        runtime.inventory_dirty = true;
                        runtime.states_dirty = true;
                    }
                    None => missing.push(*pos),
                }
                entry.active.insert(*pos);
            }
        }
        for pos in missing {
            if let Some(runtime) = load_table_runtime(host, level, pos) {
                let mut all = TABLES.lock().unwrap();
                let entry = all.entry(name.to_owned()).or_default();
                entry.tables.entry(pos).or_insert(runtime);
                entry.active.insert(pos);
            }
        }
    }
    let active: Vec<Pos> = {
        let mut all = TABLES.lock().unwrap();
        let Some(entry) = all.get_mut(name) else { return };
        if entry.active.is_empty() {
            return;
        }
        std::mem::take(&mut entry.active).into_iter().collect()
    };
    let open_positions = crate::gui::menu::open_positions();
    let mut keep_active = Vec::new();
    let mut resting = Vec::new();
    for pos in active {
        let runtime = {
            let mut all = TABLES.lock().unwrap();
            all.get_mut(name).and_then(|entry| entry.tables.remove(&pos))
        };
        let Some(mut runtime) = runtime else { continue };
        match tick_table(host, level, pos, &mut runtime, &open_positions) {
            TableOutcome::Gone => {}
            TableOutcome::Active => keep_active.push((pos, runtime)),
            TableOutcome::Idle => resting.push((pos, runtime)),
        }
    }
    let mut all = TABLES.lock().unwrap();
    let entry = all.entry(name.to_owned()).or_default();
    for (pos, runtime) in resting {
        entry.tables.insert(pos, runtime);
    }
    for (pos, runtime) in keep_active {
        entry.tables.insert(pos, runtime);
        entry.active.insert(pos);
    }
}

pub struct LaserPort {
    at: BlockSide,
}

impl MjHandler for LaserPort {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        laser_battery_at(host, self.at.level, self.at.pos)
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        crate::config::get().laser_capacity
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let Some(name) = self.at.level.dimension().id(host) else {
            return 0;
        };
        let missing = !LASERS
            .lock()
            .unwrap()
            .get(&name)
            .is_some_and(|entry| entry.lasers.contains_key(&self.at.pos));
        if missing
            && let Some(nbt) = host.block_entity(self.at.level, self.at.pos).and_then(|entity| entity.data(host))
        {
            let runtime = LaserRuntime::load(host, self.at.pos, &nbt);
            LASERS
                .lock()
                .unwrap()
                .entry(name)
                .or_default()
                .load(self.at.pos, runtime);
        }
        let current = self.amount(host);
        deposit(host, &self.at, current, micro.min(crate::config::get().laser_capacity - current), true)
    }

    fn can_insert(&self) -> bool {
        true
    }
}

pub struct TablePort {
    at: BlockSide,
}

fn receive_beam(name: &str, pos: Pos, offered: i64) -> i64 {
    let mut map = TABLES.lock().unwrap();
    let Some(level) = map.get_mut(name) else { return 0 };
    let Some(runtime) = level.tables.get_mut(&pos) else { return 0 };
    let accepted = runtime.base.receive(offered);
    if accepted > 0 {
        runtime.nbt_power_dirty = true;
        runtime.menu_force = true;
        level.active.insert(pos);
    }
    accepted
}

impl MjHandler for TablePort {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        table_energy_at(host, self.at.level, self.at.pos).map_or(0, |(power, _)| power)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        table_energy_at(host, self.at.level, self.at.pos).map_or(0, |(_, capacity)| capacity)
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let Some((current, capacity)) = table_energy_at(host, self.at.level, self.at.pos) else { return 0 };
        deposit(host, &self.at, current, micro.min(capacity - current), false)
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
        if let Some(name) = self.at.level.dimension().id(host)
            && let Some(target) = TABLES
                .lock()
                .unwrap()
                .get(&name)
                .and_then(|level| level.tables.get(&self.at.pos))
                .map(|runtime| runtime.base.target)
        {
            return target > 0;
        }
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
        let runtime = LaserRuntime::load(host, pos, &nbt);
        LASERS.lock().unwrap().entry(name).or_default().load(pos, runtime);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let nbt = &event.entity.nbt;
        let target = if util::byte(nbt, "has_target") != 0 {
            read_pos(nbt.get(&"target_pos".into()))
        } else {
            None
        };
        let mut tag = Compound::new();
        util::put(&mut tag, "has_target", Tag::Byte(i8::from(target.is_some())));
        util::put(
            &mut tag,
            "target_pos",
            Tag::IntArray(target.map(|pos| pos.to_vec()).unwrap_or_default()),
        );
        util::put(&mut tag, "render_power", Tag::Long(util::long(nbt, "render_power")));
        util::put(&mut tag, "jitter", Tag::Long(util::long(nbt, "jitter")));
        Some(tag)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        render::submit(host, event.draw, event.pos, event.state, &event.entity.nbt);
    }

    fn block_entity_render_bounding_box(
        &self,
        _host: &dyn ClientHost,
        event: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        if let Some(bounds) = render::bounds(event.pos, &event.entity.nbt) {
            *event.bounds = bounds;
        }
    }
}

pub struct TableBlock;

#[mod_api::horizon_part]
impl BlockPart for TableBlock {
    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        let _ = ensure_table(host, level, event.click.pos);
        prepare_menu_data(host, level, event.click.pos);
        crate::gui::menu::open(host, event.click, level)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        let sneaking = host
            .player(event.click.player)
            .and_then(|player| player.is_secondary_use_active(&*host))
            == Some(true);
        if sneaking && event.click.stack.is_some() {
            return None;
        }
        let _ = ensure_table(host, level, event.click.pos);
        prepare_menu_data(host, level, event.click.pos);
        crate::gui::menu::open(host, event.click, level)
    }
}

/// `BlockLaserTable.useItemOn`/`useWithoutItem` answer SUCCESS, so a click with an item opens
/// the menu too. The client claims it first, or its prediction sends an item use afterwards; with
/// sneak and a held item the block is passed over so the item can place.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let HostSide::Client(client) = host else { return Flow::Continue };
    let key = TABLE_KEY.get().copied().or_else(|| client.block_key(TABLE_BLOCK));
    let Some(level) = client.level(&event.click.dimension.key().id()) else { return Flow::Continue };
    if level.block(client, event.click.pos).is_none_or(|b| Some(b) != key && !tables::registered(b)) {
        return Flow::Continue;
    }
    let sneaking = client
        .player(event.click.player)
        .and_then(|player| player.is_secondary_use_active(client))
        == Some(true);
    if sneaking && event.click.stack.is_some() {
        return Flow::Continue;
    }
    *event.cancellation_result = InteractionResult::Success;
    Flow::Cancel
}

pub struct TableItem;

#[mod_api::horizon_part]
impl ItemPart for TableItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        let Some(level) = host.level(host.dimension()) else { return };
        let Some(placer) = event.placer else { return };
        let Some(entity) = host.block_entity(level, event.pos) else { return };
        let Some(nbt) = entity.data(&*host) else { return };
        if util::text(&nbt, "Owner").is_some_and(|owner| !owner.is_empty()) {
            return;
        }
        let Some(name) = placer.name(&*host) else { return };
        let mut data = Compound::new();
        util::put(&mut data, "Owner", Tag::String(name.as_str().into()));
        let _ = entity.merge_data(host, data);
    }
}

pub struct TableEntity;

#[mod_api::horizon_part]
impl BlockPart for TableEntity {
    /// Any write to the table's inventory (pipe, hopper, player menu, or `/data merge`) marks
    /// the cached item list stale and puts the table back in the active set. Our own raw item
    /// writes synthesize no notice and our `merge_data` writes are guarded by `TABLE_SAVING`.
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        if TABLE_SAVING.load(Ordering::Relaxed) {
            return;
        }
        let Some(key) = TABLE_KEY.get().copied().or_else(|| host.block_key(TABLE_BLOCK)) else { return };
        if event.state.block() != key && !tables::registered(event.state.block()) {
            return;
        }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        mark_table_inventory(host.dimension(), pos);
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for TableEntity {
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        let HostSide::Server(host) = side else { return };
        let (Some(level), Some(pos)) = (event.entity.level(&*host), event.entity.position(&*host)) else { return };
        let Some(name) = level.dimension().id(&*host) else { return };
        let recipes = load_recipes(host);
        let Some(nbt) = event.entity.data(&*host) else { return };
        let mut runtime = TableRuntime::from_nbt(host, &nbt, &recipes[..], vec![None; INPUT_SLOTS]);
        runtime.inventory_dirty = true;
        if let Some(lasers) = LASERS.lock().unwrap().get_mut(&name) {
            lasers.changed(pos);
        }
        let mut all = TABLES.lock().unwrap();
        let level_tables = all.entry(name).or_default();
        level_tables.tables.insert(pos, runtime);
        level_tables.active.insert(pos);
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == TABLE_BLOCK).then(|| crate::gui::screen(&gui::SCREEN))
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
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    tables::register(r)?;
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
    let _ = TABLE_KEY.set(table);
    crate::gui::menu::declare(TABLE_BLOCK, TABLE_MENU, crate::gui::menu::Rules::default());
    let table_item = r.item_key(TABLE_BLOCK);
    let table_entity = r.block_entity_type(TABLE_ENTITY).blocks(&[TABLE_BLOCK]).build();
    r.block_entity_part(&table_entity, TableEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(table, TableBlock);
    r.item_part(table_item, TableItem);
    let mut container = LAYOUT.container();
    container.menu = Some(TABLE_MENU.to_owned());
    r.block_container(&table, container);
    host::expose(r, &table_entity, &LAYOUT);
    r.block_capability(&energy::MJ, &table, |_, at, _, _| Some(Box::new(TablePort { at }) as Box<dyn MjHandler>));
    r.block_capability(&HAS_WORK, &table, |_, at, _, _| {
        Some(Box::new(TableWorkAt { at }) as Box<dyn Work>)
    });
    Ok(())
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    settle_mj(host, level, name);
    tick_lasers(host, level, name);
    tick_tables(host, level, name);
}

pub fn block_changed(name: &str, pos: Pos, old: BlockState, new: BlockState) {
    if old.block() != new.block() {
        if let Some(pending) = RECEIPTS.lock().unwrap().get_mut(name) {
            pending.remove(&pos);
        }
    }
    if let Some(entry) = LASERS.lock().unwrap().get_mut(name) {
        if old.block() != new.block() && Some(&old.block()) == LASER_KEY.get() {
            entry.lasers.remove(&pos);
            entry.active.remove(&pos);
        }
        entry.changed(pos);
    }
    if let Some(table) = TABLE_KEY.get().copied()
        && (old.block() == table || tables::registered(old.block()))
        && new.block() != old.block()
    {
        if let Some(level) = TABLES.lock().unwrap().get_mut(name) {
            level.tables.remove(&pos);
            level.active.remove(&pos);
        }
        if let Some(pending) = PENDING_TABLES.lock().unwrap().get_mut(name) {
            pending.remove(&pos);
        }
    }
}

pub fn chunk_unloaded(name: &str, chunk: [i32; 2]) {
    if let Some(pending) = RECEIPTS.lock().unwrap().get_mut(name) {
        pending.retain(|pos, _| [pos[0] >> 4, pos[2] >> 4] != chunk);
    }
    if let Some(lasers) = LASERS.lock().unwrap().get_mut(name) {
        lasers.lasers.retain(|pos, _| [pos[0] >> 4, pos[2] >> 4] != chunk);
        lasers.active.retain(|pos| [pos[0] >> 4, pos[2] >> 4] != chunk);
    }
    if let Some(tables) = TABLES.lock().unwrap().get_mut(name) {
        tables.tables.retain(|pos, _| !(pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]));
        tables.active.retain(|pos| !(pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]));
    }
    if let Some(pending) = PENDING_TABLES.lock().unwrap().get_mut(name) {
        pending.retain(|pos| !(pos[0] >> 4 == chunk[0] && pos[2] >> 4 == chunk[1]));
    }
}

pub fn level_unloaded(name: &str) {
    LASERS.lock().unwrap().remove(name);
    TABLES.lock().unwrap().remove(name);
    PENDING_TABLES.lock().unwrap().remove(name);
    RECEIPTS.lock().unwrap().remove(name);
}

pub fn server_stopped() {
    tables::recipes::invalidate();
    LASERS.lock().unwrap().clear();
    TABLES.lock().unwrap().clear();
    PENDING_TABLES.lock().unwrap().clear();
    RECEIPTS.lock().unwrap().clear();
    *RECIPES.lock().unwrap() = None;
}

/// The server is about to stop: flush every loaded table's power and recipe states into its
/// block entity before the world's last save.
pub fn save_all(host: &mut dyn ServerHost) {
    let pending: Vec<_> = RECEIPTS.lock().unwrap().keys().cloned().collect();
    for name in pending {
        if let Some(level) = host.level(&name) {
            settle_mj(host, level, &name);
        }
    }
    let names: Vec<String> = TABLES.lock().unwrap().keys().cloned().collect();
    for name in names {
        let Some(level) = host.level(&name) else { continue };
        let tables = {
            let mut all = TABLES.lock().unwrap();
            all.get_mut(&name).map(|entry| std::mem::take(&mut entry.tables)).unwrap_or_default()
        };
        let mut saved = BTreeMap::new();
        for (pos, mut runtime) in tables {
            tables::flush_power(host, &name, level, pos, &runtime);
            runtime.nbt_power_dirty = true;
            runtime.nbt_states_dirty = true;
            runtime.nbt_force = true;
            let _ = write_table_nbt(host, level, pos, &mut runtime);
            saved.insert(pos, runtime);
        }
        let mut all = TABLES.lock().unwrap();
        let entry = all.entry(name).or_default();
        for (pos, runtime) in saved {
            entry.tables.insert(pos, runtime);
        }
    }
    let names: Vec<String> = LASERS.lock().unwrap().keys().cloned().collect();
    for name in names {
        let Some(level) = host.level(&name) else { continue };
        let lasers = {
            let mut all = LASERS.lock().unwrap();
            all.get_mut(&name).map(|entry| std::mem::take(&mut entry.lasers)).unwrap_or_default()
        };
        let mut saved = BTreeMap::new();
        for (pos, mut runtime) in lasers {
            save_laser(host, level, pos, &mut runtime, true, true);
            saved.insert(pos, runtime);
        }
        let mut all = LASERS.lock().unwrap();
        let entry = all.entry(name).or_default();
        for (pos, runtime) in saved {
            entry.lasers.insert(pos, runtime);
        }
    }
}

/// Data or tags reloaded: rebuild the recipe cache and let loaded tables load their saved states
/// again against the new recipe table.
pub fn tags_updated() {
    tables::recipes::invalidate();
    *RECIPES.lock().unwrap() = None;
    for level in TABLES.lock().unwrap().values_mut() {
        for (pos, runtime) in &mut level.tables {
            runtime.recipes_dirty = true;
            runtime.states_dirty = true;
            runtime.menu_force = true;
            level.active.insert(*pos);
        }
    }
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
                if let Some(machine) = &runtime.other {
                    return Ok(format!("table pos={pos:?} power={} target={} {}",runtime.base.power,runtime.base.target,machine.describe(&runtime.items)));
                }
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
                let mut map = TABLES.lock().unwrap();
                let level_tables = map
                    .get_mut(&name)
                    .ok_or("no assembly table there")?;
                let runtime = level_tables.tables.get_mut(&pos).ok_or("no assembly table there")?;
                let Some(entry) = runtime.state.entries.iter_mut().find(|entry| entry.recipe.id == recipe_id) else {
                    return Err("recipe is not discovered at that table".into());
                };
                entry.state = RecipeState::Saved;
                runtime.states_dirty = true;
                runtime.nbt_states_dirty = true;
                runtime.nbt_force = true;
                level_tables.active.insert(pos);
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

/// 准星提示只读装配台的当前能量与目标，不经菜单加载库存。
pub fn table_progress(name: &str, pos: Pos) -> Option<(i64, i64)> {
    let tables = TABLES.lock().unwrap();
    let base = &tables.get(name)?.tables.get(&pos)?.base;
    Some((base.power, base.target))
}
