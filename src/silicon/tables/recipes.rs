use super::*;
use crate::inventory::craft::Blacklist;
use crate::{
    core::data::{custom_data, stack_with_data},
    robotics::{
        core::{BOARDS, Board, DEFAULT_CAPACITY},
        item,
    },
};

pub const BOARD: &str = "buildcraftrobotics:redstone_board";
pub const PROPERTY: &str = "buildcraftrobotics:board";
pub const TYPES: [&str; 4] = [
    "buildcraftsilicon:programming",
    "buildcraftsilicon:robot_board_integration",
    "buildcraftsilicon:table_blacklist",
    "buildcraftsilicon:integration",
];
static CATALOG: Mutex<Option<Arc<Catalog>>> = Mutex::new(None);
#[derive(Default)]
pub(super) struct Catalog {
    pub programs: Vec<(i64, String)>,
    pub robot: Option<(String, i64)>,
    pub blacklist: Blacklist,
    pub fixed: Vec<RecipeDef>,
}
pub(crate) fn invalidate() {
    *CATALOG.lock().unwrap() = None
}
pub(super) fn catalog(host: &mut dyn ServerHost) -> Arc<Catalog> {
    if let Some(c) = CATALOG.lock().unwrap().as_ref() {
        return c.clone();
    }
    let mut c = Catalog::default();
    let mut bans = BTreeMap::<String, BTreeSet<String>>::new();
    for row in host.recipes_of_type(TYPES[2]).iter() {
        let Ok(value) = json::parse(&row.json.to_string()) else {
            continue;
        };
        if let Some(machine) = value.get("machine").and_then(Json::string) {
            let denied = bans.entry(machine.into()).or_default();
            if let Some(id) = value.get("recipe").and_then(Json::string) {
                denied.insert(id.to_owned());
            }
            if let Some(ids) = value.get("recipes").and_then(Json::array) {
                denied.extend(ids.iter().filter_map(Json::string).map(str::to_owned));
            }
        }
    }
    c.blacklist.publish(bans);
    for row in host.recipes_of_type(TYPES[3]).iter() {
        if !c.blacklist.is_denied("integration_table", &row.id)
            && let Some(mut def) = logic::integration(&row.id, &row.json.to_string())
            && let Some(output) = build_result(host, &def.result)
            && output.count() <= host::stack_max_of(host, &output)
        {
            resolve_recipe(host, &mut def);
            c.fixed.push(def);
        }
    }
    let mut programs = vec![];
    for ty in &TYPES[..2] {
        for row in host.recipes_of_type(ty).iter() {
            let Ok(value) = json::parse(&row.json.to_string()) else {
                continue;
            };
            let Some(Json::Number(mj)) = value.get("energy").and_then(|e| e.get("mj")) else {
                continue;
            };
            if mj.fract() != 0.0 || *mj <= 0.0 || *mj > 281474976.0 {
                continue;
            }
            let cost = *mj as i64 * logic::COST;
            if *ty == TYPES[1] {
                if !c.blacklist.is_denied("integration_table", &row.id) {
                    c.robot = Some((row.id.clone(), cost))
                }
            } else if let Some(key) = value.get("board_key").and_then(Json::string)
                && item::board_named(key).model_index > 0
            {
                programs.push((row.id.clone(), key.to_string(), cost));
            }
        }
    }
    c.programs = logic::options(
        programs
            .iter()
            .map(|(id, k, e)| (id.as_str(), k.as_str(), *e)),
        |id| c.blacklist.is_denied("programming_table", id),
    );
    let c = Arc::new(c);
    *CATALOG.lock().unwrap() = Some(c.clone());
    c
}
pub fn board_stack(host: &dyn Host, b: &Board) -> Option<ItemStack> {
    let stack = ItemStack::new(host.item_key(&identifier(BOARD)?)?, 1)?;
    let mut data = Compound::new();
    for (k, v) in [("id", b.id), ("board_key", b.key), ("board_color", b.color)] {
        util::put(&mut data, k, Tag::String(v.into()))
    }
    let stack = stack_with_data(
        host,
        &stack,
        data,
        Some(if b.model_index == 0 { 16 } else { 1 }),
    )?;
    let mut name = Compound::new();
    util::put(
        &mut name,
        "translate",
        Tag::String(
            format!("item.buildcraftrobotics.redstone_board.{}", b.key)
                .as_str()
                .into(),
        ),
    );
    ItemResource::of(&stack)
        .with_component(
            host,
            &ComponentId::new("minecraft:item_name")?,
            Tag::Compound(name),
        )
        .ok()?
        .to_stack(1)
}
pub fn board(stack: &ItemStack) -> &'static Board {
    let data = custom_data(stack);
    let id = util::text(&data, "id")
        .or_else(|| util::text(&crate::core::data::compound(&data, "board")?, "id"));
    item::board_named(&id.unwrap_or_default())
}
pub fn creative(host: &dyn ClientHost, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab == "buildcraftrobotics:boards" {
        event
            .items
            .extend(BOARDS.iter().filter_map(|b| board_stack(host, b)));
    }
}

pub(super) fn integration(
    host: &mut dyn ServerHost,
    items: &[Option<ItemStack>],
    c: &Catalog,
) -> Option<(String, i64, ItemStack, u32)> {
    let center = items[0].as_ref()?;
    let views = slots_view(host, &items[..9]);
    for def in &c.fixed {
        if let Some(n) = logic::matches(def, &views) {
            return Some((
                def.id.clone(),
                def.energy,
                build_result(host, &def.result)?,
                n,
            ));
        }
    }
    if item::is_robot_item(host, center) {
        let (id, energy) = c.robot.as_ref()?;
        let data = item::read_data(center);
        let mut ring = items[1..9].iter().flatten();
        let card = ring.next()?;
        if card.item().id(host) != BOARD
            || card.count() != 1
            || ring.next().is_some()
            || data.board().model_index != 0
            || data.packed.is_some()
        {
            return None;
        }
        let b = board(card);
        if b.model_index == 0 {
            return None;
        }
        let initial = if data.energy > 0 {
            i64::from(data.energy)
        } else {
            DEFAULT_CAPACITY / 5
        };
        return Some((
            id.clone(),
            *energy,
            item::create_stack(host, b.key, initial, None)?,
            1,
        ));
    }
    // 任务书扩展：沿用现有插件配方的第一个原料作中心，外围必须恰好扣完。

    for def in load_recipes(host).iter() {
        if !def.result.item.starts_with("buildcraftsilicon:plug/")
            || c.blacklist.is_denied("integration_table", &def.id)
        {
            continue;
        }
        if let Some(n) = logic::matches(def, &views) {
            return Some((
                def.id.clone(),
                def.energy,
                build_result(host, &def.result)?,
                n,
            ));
        }
    }
    None
}
