//! `ItemRobot` and `ItemRobotStation`: the robot item's custom data, the packed identity, item
//! naming, and placing a robot on a docking station.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use mod_api::*;
use mod_api::text::TextStyle;

use super::core::{
    board_by_id, Board, Data, PackedRobot, RobotItemData, StationKey, BOARDS,
    EMPTY_BOARD, NULL_ROBOT_ID,
};
use super::entity::{self, RobotState};
use crate::transport::plug::Pipe;

pub const ROBOT_ITEM: &str = "buildcraftrobotics:robot";
pub const STATION_ITEM: &str = "buildcraftrobotics:robot_station";

static ROBOT_KEY: OnceLock<ItemKey> = OnceLock::new();
static STATION_KEY: OnceLock<ItemKey> = OnceLock::new();

pub const ROBOT_MODEL_PROPERTY: &str = "buildcraftrobotics:robot";
pub const ROBOT_POWER_PROPERTY: &str = "buildcraftrobotics:robot_power";

pub fn register(r: &mut dyn Registrar) {
    let _ = ROBOT_KEY.set(r.item_key(ROBOT_ITEM));
    let _ = STATION_KEY.set(r.item_key(STATION_ITEM));
}

pub fn robot_item_key() -> Option<ItemKey> {
    ROBOT_KEY.get().copied()
}

pub fn station_item_key() -> Option<ItemKey> {
    STATION_KEY.get().copied()
}

pub fn is_robot_item(host: &dyn Host, stack: &ItemStack) -> bool {
    robot_item_key().is_some_and(|key| stack.item() == key)
        || stack.item().id(host) == ROBOT_ITEM
}

pub fn board_named(name: &str) -> &'static Board {
    super::core::BOARDS
        .iter()
        .find(|board| board.id == name || board.key == name)
        .unwrap_or(EMPTY_BOARD)
}

pub fn name_key(board: &Board) -> String {
    if board.id == EMPTY_BOARD.id {
        "item.buildcraftrobotics.robot.empty".to_owned()
    } else {
        format!("item.buildcraftrobotics.robot.{}", board.key)
    }
}

pub fn uuid_string(uuid: u128) -> String {
    let hex = format!("{uuid:032x}");
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn data_to_compound(data: &Data) -> Tag {
    match data {
        Data::Byte(value) => Tag::Byte(*value),
        Data::Int(value) => Tag::Int(*value),
        Data::Long(value) => Tag::Long(*value),
        Data::Float(value) => Tag::Float(value.to_bits()),
        Data::String(value) => Tag::String(value.as_str().into()),
        Data::List(values) => Tag::List(values.iter().map(data_to_compound).collect()),
        Data::Compound(map) => {
            let mut out = Compound::new();
            for (key, value) in map {
                out.insert(key.as_str().into(), data_to_compound(value));
            }
            Tag::Compound(out)
        }
    }
}

fn compound_to_data(tag: &Tag) -> Data {
    match tag {
        Tag::Byte(value) => Data::Byte(*value),
        Tag::Short(value) => Data::Int(i32::from(*value)),
        Tag::Int(value) => Data::Int(*value),
        Tag::Long(value) => Data::Long(*value),
        Tag::Float(bits) => Data::Float(f32::from_bits(*bits)),
        Tag::Double(bits) => Data::String(f64::from_bits(*bits).to_string()),
        Tag::String(value) => Data::String(value.to_string_lossy()),
        Tag::List(values) => Data::List(values.iter().map(compound_to_data).collect()),
        Tag::Compound(map) => Data::Compound(
            map.iter()
                .map(|(key, value)| (key.to_string_lossy(), compound_to_data(value)))
                .collect::<BTreeMap<_, _>>(),
        ),
        _ => Data::Byte(0),
    }
}

pub fn data_to_tag(data: &Data) -> Tag {
    data_to_compound(data)
}

pub fn tag_to_data(tag: &Tag) -> Data {
    compound_to_data(tag)
}

fn with_item_name(host: &dyn Host, stack: ItemStack, key: &str) -> Option<ItemStack> {
    let id = ComponentId::new("minecraft:item_name")?;
    let mut name = Compound::new();
    name.insert("translate".into(), Tag::String(key.into()));
    let resource = ItemResource::of(&stack)
        .with_component(host, &id, Tag::Compound(name))
        .ok()?;
    resource.to_stack(1)
}

pub fn create_stack(
    host: &dyn Host,
    board_name: &str,
    energy: i64,
    packed: Option<PackedRobot>,
) -> Option<ItemStack> {
    let key = robot_item_key()?;
    let board = board_named(board_name);
    let mut data = RobotItemData::new(board, energy.clamp(0, i64::from(i32::MAX)) as i32);
    data.packed = packed;
    let base = ItemStack::new(key, 1)?;
    let stack = crate::core::data::stack_with_data(host, &base, match data_to_tag(&data.to_data()) {
        Tag::Compound(tag) => tag,
        _ => Compound::new(),
    }, None)?;
    with_item_name(host, stack, &name_key(board))
}

pub fn read_data(stack: &ItemStack) -> RobotItemData {
    let tag = crate::core::data::custom_data(stack);
    RobotItemData::from_data(&compound_to_data(&Tag::Compound(tag)))
}

pub fn name_of(stack: &ItemStack) -> String {
    let data = read_data(stack);
    name_key(data.board())
}

/// A robot converted back to an item by a real dismantle or death. `token` is the one-use proof
/// from the registry identity ledger; without a valid robot id BCCE does not authenticate it.
pub fn packed_stack(host: &mut dyn ServerHost, state: &RobotState, token: Option<String>) -> Option<ItemStack> {
    let packed = match token.filter(|token| !token.is_empty()) {
        Some(token)
            if state.robot_id > 0 && state.robot_id != NULL_ROBOT_ID =>
        {
            Some(PackedRobot {
                id: state.robot_id,
                token,
                owner: state.owner_id.clone(),
                name: state.owner_name.clone(),
            })
        }
        _ => None,
    };
    create_stack(&*host, &state.board_id, state.battery.stored, packed)
}

/// A robot packed by a real dismantle: like [`packed_stack`], plus the whole robot state in
/// `bc_robot_state` so that placing the item restores cargo, wearables, held item, fluid and aim.
/// This is the work package's extension over BCCE's item data (BCCE drops cargo separately).
pub fn packed_stack_with_state(
    host: &mut dyn ServerHost,
    state: &RobotState,
    token: Option<String>,
) -> Option<ItemStack> {
    let stack = packed_stack(host, state, token)?;
    let mut custom = crate::core::data::custom_data(&stack);
    custom.insert("bc_robot_state".into(), Tag::Compound(entity::state_to_compound(&*host, state)));
    crate::core::data::stack_with_data(&*host, &stack, custom, None)
}

/// The state a dismantled robot item carries, if it has one.
pub fn robot_state_of(host: &dyn Host, stack: &ItemStack) -> Option<RobotState> {
    let custom = crate::core::data::custom_data(stack);
    let Tag::Compound(data) = custom.get(&"bc_robot_state".into())? else { return None };
    Some(entity::state_from_compound(host, data))
}

/// The `cargo=` field of `bc robot held`: `cobblestone:7` style, comma-separated.
pub fn cargo_summary(host: &dyn Host, stack: &ItemStack) -> String {
    let Some(state) = robot_state_of(host, stack) else { return String::new() };
    let mut parts = Vec::new();
    for stack in state.cargo.iter().flatten() {
        if stack.count() == 0 {
            continue;
        }
        let full = stack.item().id(host);
        let name = full.rsplit(':').next().unwrap_or(full.as_str());
        parts.push(format!("{name}:{}", stack.count()));
    }
    parts.join(",")
}

fn allows_owner(host: &dyn ServerHost, owner_id: &str, player: PlayerRef) -> bool {
    if owner_id.is_empty() {
        return true;
    }
    if owner_id == uuid_string(player.uuid()) {
        return true;
    }
    player.permission_level(host).unwrap_or(0) >= 2
}

fn consume_hand(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand) -> bool {
    let place = ItemPlace::PlayerHand { player: player.uuid(), hand };
    let Some(resource) = place.resource(host) else { return false };
    host.transaction(|host, tx| Ok::<u32, ()>(place.extract(host, tx, &resource, 1))).unwrap_or(0) == 1
}

/// `ItemRobot.placeOnStation`: create the robot at the station face, bind it as the station's
/// main/current dock, consume one item, or roll everything back.
pub fn place_on_station(
    host: &mut dyn ServerHost,
    dimension: &str,
    key: StationKey,
    player: PlayerRef,
    hand: Hand,
    stack: &ItemStack,
) -> bool {
    if !is_robot_item(&*host, stack) {
        return false;
    }
    let data = read_data(stack);
    if data.board().id == EMPTY_BOARD.id {
        return true;
    }
    entity::ensure_station_in(host, dimension, key);
    let book = entity::book_snapshot_in(host, dimension);
    let Some(station) = book.station(key) else { return true };
    if station.is_taken() {
        return true;
    }
    let packed = data.packed.clone();
    if let Some(packed) = &packed {
        if stack.count() != 1
            || !book.identity_matches(packed.id, &packed.token, &packed.owner, &packed.name)
            || book.loaded.contains(&packed.id)
            || !allows_owner(&*host, &packed.owner, player)
        {
            return true;
        }
    }
    let Some(center) = entity::station_center(key) else { return true };
    let Some(entity_id) = entity::summon_centered(host, dimension, center) else { return true };
    let Some(entity) = host.entity(entity_id) else { return true };
    let Some(mut state) = entity::state_of_in(host, dimension, entity) else {
        let _ = entity.discard(host);
        return true;
    };
    let old_id = state.robot_id;
    let robot_id = packed.as_ref().map_or(old_id, |packed| packed.id);
    let (owner_id, owner_name) = match &packed {
        Some(packed) if !packed.owner.is_empty() => (packed.owner.clone(), packed.name.clone()),
        _ => {
            let name = player.name(&*host).unwrap_or_default();
            (uuid_string(player.uuid()), name)
        }
    };

    let booked = entity::with_book_in(host, dimension, |book| {
        book.register_station(key);
        if book.stations.get(&key).is_none_or(|station| station.is_taken()) {
            return false;
        }
        if let Some(packed) = &packed {
            if !book.identity_matches(packed.id, &packed.token, &packed.owner, &packed.name)
                || book.loaded.contains(&packed.id)
                || !book.consume_identity(packed.id, &packed.token, &packed.owner, &packed.name)
            {
                return false;
            }
        }
        if old_id != robot_id {
            book.loaded.remove(&old_id);
            book.register_robot(robot_id);
        }
        if !book.take_as_main(key, robot_id) {
            if let Some(packed) = &packed {
                book.restore_identity(packed.id, &packed.token, &packed.owner, &packed.name);
            }
            if old_id != robot_id {
                book.loaded.remove(&robot_id);
                book.register_robot(old_id);
            }
            return false;
        }
        true
    });
    if !booked {
        let _ = entity.discard(host);
        entity::with_book_in(host, dimension, |book| {
            book.kill_robot(old_id);
            if old_id != robot_id {
                book.kill_robot(robot_id);
            }
        });
        return true;
    }

    let saved = robot_state_of(&*host, stack);
    entity::with_state_in(host, dimension, entity, |state| {
        state.robot_id = robot_id;
        state.board_id = data.board_id.clone();
        let capacity = i64::from(data.energy_capacity.max(0));
        if capacity > 0 {
            state.battery = super::core::Battery::with_stored(capacity, i64::from(data.energy));
        } else {
            state.battery.set_stored(i64::from(data.energy));
        }
        state.asleep = false;
        state.owner_id = owner_id;
        state.owner_name = owner_name;
        state.linked_station = Some(key);
        state.last_main_station = Some(key);
        state.current_station = Some(key);
        state.main_station_released_manually = false;
        state.target = None;
        state.stalled_ticks = 0;
        state.speed = crate::config::get().robot_speed;
        if let Some(saved) = &saved {
            state.item_in_use = saved.item_in_use.clone();
            state.cargo = saved.cargo.clone();
            state.wearables = saved.wearables.clone();
            state.fluid = saved.fluid.clone();
            state.item_active = saved.item_active;
            state.aim_yaw = saved.aim_yaw;
            state.aim_pitch = saved.aim_pitch;
            state.ticks_charging = saved.ticks_charging;
        }
    });
    entity::snap_to_station_in(host, dimension, entity, key);

    let creative = player.is_creative(&*host) == Some(true);
    if packed.is_some() || !creative {
        let _ = consume_hand(host, player, hand);
    }
    true
}

pub fn is_robot_stack(host: &dyn Host, stack: &ItemStack) -> bool {
    is_robot_item(host, stack)
}

/// The model item property of `ItemRobot`: `modelIndex / 100`.
pub fn board_model_value(stack: &ItemStack) -> f32 {
    let data = read_data(stack);
    data.board().model_value()
}

/// The model item property of `ItemRobot`: whether the robot has any charge.
pub fn has_energy(stack: &ItemStack) -> f32 {
    let data = read_data(stack);
    if data.energy > 0 { 1.0 } else { 0.0 }
}

/// `Hooks::register_range_select_item_model_property`: the two properties BCCE's item model
/// overrides dispatch on (`buildcraftrobotics:robot` board model value and `robot_power`).
pub fn register_model_properties(event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>) {
    event.properties.push(ROBOT_MODEL_PROPERTY.into());
    event.properties.push(ROBOT_POWER_PROPERTY.into());
}

/// `Hooks::item_model_range_property`: BCCE's `getRobotModelValue` and `hasEnergy` predicates.
pub fn model_property(event: &mut ItemModelRangePropertyEvent<'_>) {
    if event.property == ROBOT_MODEL_PROPERTY {
        event.value = board_model_value(event.stack);
    } else if event.property == ROBOT_POWER_PROPERTY {
        event.value = has_energy(event.stack);
    }
}

/// `Hooks::build_creative_mode_tab_contents` for `buildcraftrobotics:boards`: BCCE's
/// `ItemRobot.addCreativeTabItems` (the empty robot at 0 MJ, then each board at 0 and full
/// capacity) followed by the docking station. The stacks carry custom data, so they cannot be
/// listed in the data-driven tab's item ids.
pub fn creative_tab_contents(host: &mut dyn ClientHost, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "buildcraftrobotics:boards" {
        return;
    }
    if let Some(stack) = create_stack(&*host, "empty", 0, None) {
        event.items.push(stack);
    }
    for board in BOARDS.iter().skip(1) {
        if let Some(stack) = create_stack(&*host, board.key, 0, None) {
            event.items.push(stack);
        }
        if let Some(stack) = create_stack(&*host, board.key, crate::config::get().robot_capacity, None) {
            event.items.push(stack);
        }
    }
    super::processor::creative(host,event);
    if let Some(key) = station_item_key()
        && let Some(stack) = ItemStack::new(key, 1)
    {
        event.items.push(stack);
    }
}

/// Item part for the robot item: tooltip lines only; placing goes through the station pluggable
/// after the pipe's block part has aimed at its face.
pub struct RobotItemPart;

#[mod_api::horizon_part]
impl ItemPart for RobotItemPart {
    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        let data = {
            let custom = crate::core::data::custom_data(event.stack);
            RobotItemData::from_data(&compound_to_data(&Tag::Compound(custom)))
        };
        let board = data.board();
        if board.id == EMPTY_BOARD.id {
            return;
        }
        let mut bold = TextStyle::default();
        bold.bold = Some(true);
        event.lines.push((
            Text::translate(format!("buildcraft.boardRobot.{}", board.key), Vec::new())
                .with_style(bold),
            u32::MAX,
        ));
        let mut gray = TextStyle::default();
        gray.color = Some("gray".to_owned());
        event.lines.push((
            Text::translate(format!("buildcraft.{}.desc", board.legacy_lang_key()), Vec::new())
                .with_style(gray.clone()),
            u32::MAX,
        ));
        let energy = crate::mj::format_micro(super::core::robot_energy_to_micro_mj(i64::from(data.energy)));
        let capacity = crate::mj::format_micro(super::core::robot_energy_to_micro_mj(i64::from(data.energy_capacity)));
        event.lines.push((
            Text::translate(
                "tooltip.buildcraftrobotics.robot.energy",
                vec![Text::literal(energy), Text::literal(capacity)],
            )
            .with_style(gray),
            u32::MAX,
        ));
        let _ = host;
    }
}

/// `bc robot item <board> <energy>` helper: create a fresh stack.
pub fn command_stack(host: &mut dyn ServerHost, board_name: &str, energy: i64) -> Option<ItemStack> {
    create_stack(&*host, board_name, energy, None)
}

#[allow(dead_code)]
fn _pipe_types(_pipe: &Pipe<'_>) {}

pub(super) fn named(host: &dyn Host, stack: ItemStack, key: &str) -> Option<ItemStack> {
    with_item_name(host, stack, key)
}
