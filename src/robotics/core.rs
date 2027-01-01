//! Host-independent robotics rules: the numbers, battery arithmetic, board table, robot item
//! data, station/resource/identity bookkeeping, straight-line movement and the render brightness
//! calculation. Nothing here names a Horizon type, so `tests/robotics.rs` builds it as a crate
//! of its own.

use std::collections::{BTreeMap, BTreeSet};

pub const ROBOT_HALF_SIZE: f64 = 0.25;
/// BCCE `EntityRobot.ENERGY_UNITS_PER_MJ`: 100 internal units to one MJ.
pub const ENERGY_UNITS_PER_MJ: i64 = 100;
pub const MICRO_MJ_PER_MJ: i64 = 1_000_000;
pub const DEFAULT_CAPACITY: i64 = 1_000 * ENERGY_UNITS_PER_MJ;
pub const SAFETY_ENERGY: i64 = DEFAULT_CAPACITY / 5;
pub const RETURN_RESERVE: i64 = 20 * ENERGY_UNITS_PER_MJ;
pub const MAX_CHARGE_MICRO_PER_TICK: i64 = 20 * MICRO_MJ_PER_MJ;
pub const MAX_WEARABLES: usize = 8;
pub const MAX_CARGO_SLOTS: usize = 16;
pub const CARGO_STACK_LIMIT: u32 = 64;
pub const FLUID_CAPACITY: u32 = 4_000;
pub const MOVE_SPEED: f64 = 0.15;
pub const MOVE_COST_UNITS: i64 = 3;
pub const DAMAGE_MJ_PER_HIT_POINT: f64 = 26.0;
pub const UNARMORED_DAMAGE_MULTIPLIER: f64 = 0.7;
pub const NULL_ROBOT_ID: i64 = i64::MAX;
pub const STATION_REBIND_GRACE_TICKS: i64 = 20;
pub const INVALID_STATION_GRACE_TICKS: i64 = 20;
pub const RESTORED_LEASE_GRACE_TICKS: i64 = 20 * 60 * 10;

// ---------------------------------------------------------------------------------------
// Boards (`BCRoboticsBoards`)
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Board {
    pub id: &'static str,
    pub key: &'static str,
    pub color: &'static str,
    pub robot_texture: &'static str,
    pub energy_cost_mj: i32,
    pub model_index: u8,
}

impl Board {
    /// `BoardEntry.modelValue`: the model index divided by one hundred.
    pub fn model_value(&self) -> f32 {
        f32::from(self.model_index) / 100.0
    }

    /// `BoardEntry.boardColorValue`.
    pub fn color_value(&self) -> f32 {
        match self.color {
            "green" => 0.10,
            "blue" => 0.20,
            "red" => 0.30,
            "yellow" => 0.40,
            _ => 0.0,
        }
    }

    /// `BasicBoardNBT.getRobotTexture`: the BCCE texture path, without the namespace prefix.
    pub fn texture_path(&self) -> String {
        format!("entities/{}", self.robot_texture)
    }

    /// `BoardEntry.legacyLangKey`: the suffix of `buildcraft.boardRobot*.desc`.
    pub fn legacy_lang_key(&self) -> String {
        match self.key {
            "empty" => "boardRobotClean".to_owned(),
            "fluid_carrier" => "boardRobotFluidCarrier".to_owned(),
            "leave_cutter" => "boardRobotLeaveCutter".to_owned(),
            _ => {
                let mut chars = self.key.chars();
                match chars.next() {
                    Some(first) => format!("boardRobot{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => "boardRobot".to_owned(),
                }
            }
        }
    }
}

/// In BCCE's registration order; `model_index` is persisted in item models and must only grow.
pub const BOARDS: [Board; 21] = [
    Board { id: "buildcraft:boardRobotEmpty", key: "empty", color: "clean", robot_texture: "robot_base", energy_cost_mj: 0, model_index: 0 },
    Board { id: "buildcraft:boardRobotPicker", key: "picker", color: "green", robot_texture: "robot_picker", energy_cost_mj: 800, model_index: 1 },
    Board { id: "buildcraft:boardRobotCarrier", key: "carrier", color: "green", robot_texture: "robot_carrier", energy_cost_mj: 800, model_index: 2 },
    Board { id: "buildcraft:boardRobotFluidCarrier", key: "fluid_carrier", color: "green", robot_texture: "robot_fluid_carrier", energy_cost_mj: 800, model_index: 3 },
    Board { id: "buildcraft:boardRobotLumberjack", key: "lumberjack", color: "blue", robot_texture: "robot_lumberjack", energy_cost_mj: 3200, model_index: 4 },
    Board { id: "buildcraft:boardRobotHarvester", key: "harvester", color: "blue", robot_texture: "robot_harvester", energy_cost_mj: 3200, model_index: 5 },
    Board { id: "buildcraft:miner", key: "miner", color: "blue", robot_texture: "robot_miner", energy_cost_mj: 3200, model_index: 6 },
    Board { id: "buildcraft:boardRobotPlanter", key: "planter", color: "blue", robot_texture: "robot_planter", energy_cost_mj: 3200, model_index: 7 },
    Board { id: "buildcraft:boardRobotFarmer", key: "farmer", color: "blue", robot_texture: "robot_farmer", energy_cost_mj: 3200, model_index: 8 },
    Board { id: "buildcraft:leave_cutter", key: "leave_cutter", color: "blue", robot_texture: "robot_leave_cutter", energy_cost_mj: 3200, model_index: 9 },
    Board { id: "buildcraft:boardRobotButcher", key: "butcher", color: "blue", robot_texture: "robot_butcher", energy_cost_mj: 3200, model_index: 10 },
    Board { id: "buildcraft:shovelman", key: "shovelman", color: "blue", robot_texture: "robot_shovelman", energy_cost_mj: 3200, model_index: 11 },
    Board { id: "buildcraft:boardRobotPump", key: "pump", color: "blue", robot_texture: "robot_pump", energy_cost_mj: 3200, model_index: 12 },
    Board { id: "buildcraft:boardRobotDelivery", key: "delivery", color: "green", robot_texture: "robot_delivery", energy_cost_mj: 12800, model_index: 13 },
    Board { id: "buildcraft:boardRobotKnight", key: "knight", color: "red", robot_texture: "robot_knight", energy_cost_mj: 12800, model_index: 14 },
    Board { id: "buildcraft:boardRobotBomber", key: "bomber", color: "red", robot_texture: "robot_bomber", energy_cost_mj: 12800, model_index: 15 },
    Board { id: "buildcraft:boardRobotStripes", key: "stripes", color: "yellow", robot_texture: "robot_stripes", energy_cost_mj: 12800, model_index: 16 },
    Board { id: "buildcraft:boardRobotBuilder", key: "builder", color: "yellow", robot_texture: "robot_builder", energy_cost_mj: 51200, model_index: 17 },
    Board { id: "buildcraft:boardRobotShepherd", key: "shepherd", color: "blue", robot_texture: "robot_sheepherd", energy_cost_mj: 3200, model_index: 18 },
    Board { id: "buildcraft:boardRobotFisher", key: "fisher", color: "blue", robot_texture: "robot_fisher", energy_cost_mj: 3200, model_index: 19 },
    Board { id: "buildcraft:boardRobotBeekeeper", key: "beekeeper", color: "blue", robot_texture: "robot_beekeeper", energy_cost_mj: 3200, model_index: 20 },
];

pub const EMPTY_BOARD: &Board = &BOARDS[0];

pub fn board_by_id(id: &str) -> &'static Board {
    if id.is_empty() {
        return EMPTY_BOARD;
    }
    BOARDS.iter().find(|board| board.id == id).unwrap_or(EMPTY_BOARD)
}

pub fn board_by_key(key: &str) -> &'static Board {
    BOARDS.iter().find(|board| board.key == key).unwrap_or(EMPTY_BOARD)
}

// ---------------------------------------------------------------------------------------
// Battery and charging
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub stored: i64,
    pub capacity: i64,
    /// `(microJoules * ENERGY_UNITS_PER_MJ) % MICRO_MJ_PER_MJ`.
    pub charge_remainder: i64,
}

impl Default for Battery {
    fn default() -> Self {
        Self::new(crate::config::get().robot_capacity)
    }
}

impl Battery {
    pub fn new(capacity: i64) -> Self {
        Self { stored: 0, capacity: capacity.max(0), charge_remainder: 0 }
    }

    pub fn with_stored(capacity: i64, stored: i64) -> Self {
        let capacity = capacity.max(0);
        Self { stored: stored.clamp(0, capacity), capacity, charge_remainder: 0 }
    }

    pub fn room(&self) -> i64 {
        (self.capacity - self.stored).max(0)
    }

    pub fn is_full(&self) -> bool {
        self.stored >= self.capacity
    }

    /// `setEnergy`: clamp to `[0, capacity]` and clear the fractional remainder.
    pub fn set_stored(&mut self, stored: i64) {
        self.stored = stored.clamp(0, self.capacity.max(0));
        self.charge_remainder = 0;
    }

    /// `EntityRobot.getMjPowerRequestedForCharging`, in microMJ.
    pub fn requested_micro(&self) -> i64 {
        let requested = self.room();
        if requested <= 0 {
            return 0;
        }
        let numerator = requested
            .saturating_mul(MICRO_MJ_PER_MJ)
            .saturating_sub(self.charge_remainder.clamp(0, MICRO_MJ_PER_MJ - 1));
        ceil_div(numerator, ENERGY_UNITS_PER_MJ)
    }

    /// `EntityRobot.receivePower`: takes up to `max_receive` microMJ and returns what could not be
    /// taken (`maxReceive - accepted`), matching BCCE. Horizon capability handlers return the
    /// accepted amount instead; use [`Self::accept_micro`] there.
    pub fn receive_power(&mut self, max_receive: i64, execute: bool) -> i64 {
        if max_receive <= 0 {
            return max_receive;
        }
        let requested = self.room();
        if requested <= 0 {
            if execute {
                self.charge_remainder = 0;
            }
            return max_receive;
        }
        let accepted = max_receive.min(self.requested_micro());
        if accepted > 0 && execute {
            let numerator = accepted.saturating_mul(ENERGY_UNITS_PER_MJ).saturating_add(self.charge_remainder);
            let energy_received = numerator / MICRO_MJ_PER_MJ;
            self.charge_remainder = numerator % MICRO_MJ_PER_MJ;
            if energy_received > 0 {
                let added = energy_received.min(requested);
                self.stored = (self.stored + added).min(self.capacity);
                if self.stored >= self.capacity {
                    self.charge_remainder = 0;
                }
            }
        }
        max_receive - accepted
    }

    /// The accepted amount of [`Self::receive_power`], for Horizon's `MjHandler::insert`.
    pub fn accept_micro(&mut self, max_receive: i64, execute: bool) -> i64 {
        max_receive - self.receive_power(max_receive, execute)
    }

    /// FE 可能小于一个机器人储能单位。与 MJ 充电共用余数，只转移整 FE。
    pub fn stored_micro(&self) -> i64 {
        robot_energy_to_micro_mj(self.stored).saturating_add(self.charge_remainder / ENERGY_UNITS_PER_MJ)
    }

    pub fn insert_fe(&mut self, amount: u32, ratio: i64) -> u32 {
        let count = i64::from(amount).min(self.requested_micro() / ratio);
        self.accept_micro(count * ratio, true);
        count as u32
    }

    pub fn extract_fe(&mut self, amount: u32, ratio: i64) -> u32 {
        let micro = self.stored_micro();
        let count = i64::from(amount).min(micro / ratio);
        if count > 0 {
            let left = micro - count * ratio;
            let unit = MICRO_MJ_PER_MJ / ENERGY_UNITS_PER_MJ;
            self.stored = left / unit;
            self.charge_remainder = (left % unit) * ENERGY_UNITS_PER_MJ;
        }
        count as u32
    }

    /// `MjBattery.tick`'s legacy overfill loss.
    pub fn tick_loss(&mut self) -> i64 {
        let limit = if self.capacity > i64::MAX / 2 { i64::MAX } else { self.capacity * 2 };
        let excess = (self.stored - limit).max(0);
        if excess == 0 {
            return 0;
        }
        let lost = excess.div_euclid(32) + i64::from(excess.rem_euclid(32) != 0);
        self.stored -= lost;
        lost
    }

    /// `EntityRobot.hurt`: `battery.getStored() - energy > 0` survives the hit, otherwise the
    /// robot converts to its drops. Floor is strict: exactly zero left converts.
    pub fn survives_hit(&self, energy: i64) -> bool {
        self.stored - energy > 0
    }
}

fn ceil_div(value: i64, divisor: i64) -> i64 {
    if value <= 0 {
        0
    } else {
        (value + divisor - 1) / divisor
    }
}

/// `EntityRobot.robotEnergyToMicroMj`.
pub fn robot_energy_to_micro_mj(units: i64) -> i64 {
    if units <= 0 {
        return 0;
    }
    let max_before_multiply = i64::MAX / MICRO_MJ_PER_MJ;
    if units > max_before_multiply {
        return i64::MAX;
    }
    units.saturating_mul(MICRO_MJ_PER_MJ) / ENERGY_UNITS_PER_MJ
}

/// `EntityRobot` damage: `mul` starts at `round(26 * 100)` and each wearable scales it.
pub fn damage_units(amount: f32, wearables: impl IntoIterator<Item = Wearable>) -> i64 {
    let mut mul = (crate::config::get().robot_damage * 100.0).round() as i64;
    for wearable in wearables {
        match wearable {
            Wearable::Armor(defense) => {
                mul = mul * 2 / (2 + i64::from(defense)).max(2);
            }
            Wearable::Other => {
                mul = (mul as f32 * crate::config::get().robot_multiplier as f32).round() as i64;
            }
        }
    }
    (amount * mul as f32).round() as i64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wearable {
    Armor(i32),
    Other,
}

// ---------------------------------------------------------------------------------------
// Robot item data
// ---------------------------------------------------------------------------------------

/// A small NBT-like tree, enough for the item custom data and station references the pure rules
/// own. The host layer converts it to and from Horizon's `Compound`.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Byte(i8),
    Int(i32),
    Long(i64),
    Float(f32),
    String(String),
    List(Vec<Data>),
    Compound(BTreeMap<String, Data>),
}

impl Data {
    pub fn compound() -> Self {
        Self::Compound(BTreeMap::new())
    }

    pub fn as_compound(&self) -> Option<&BTreeMap<String, Data>> {
        match self {
            Self::Compound(map) => Some(map),
            _ => None,
        }
    }

    pub fn as_compound_mut(&mut self) -> Option<&mut BTreeMap<String, Data>> {
        match self {
            Self::Compound(map) => Some(map),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Data> {
        self.as_compound()?.get(key)
    }

    pub fn int(&self, key: &str, fallback: i32) -> i32 {
        match self.get(key) {
            Some(Self::Int(value)) => *value,
            Some(Self::Long(value)) => i32::try_from(*value).unwrap_or(fallback),
            _ => fallback,
        }
    }

    pub fn long(&self, key: &str, fallback: i64) -> i64 {
        match self.get(key) {
            Some(Self::Long(value)) => *value,
            Some(Self::Int(value)) => i64::from(*value),
            _ => fallback,
        }
    }

    pub fn float(&self, key: &str, fallback: f32) -> f32 {
        match self.get(key) {
            Some(Self::Float(value)) => *value,
            _ => fallback,
        }
    }

    pub fn byte(&self, key: &str, fallback: i8) -> i8 {
        match self.get(key) {
            Some(Self::Byte(value)) => *value,
            _ => fallback,
        }
    }

    pub fn string(&self, key: &str, fallback: &str) -> String {
        match self.get(key) {
            Some(Self::String(value)) => value.clone(),
            _ => fallback.to_owned(),
        }
    }

    pub fn insert(&mut self, key: &str, value: Data) {
        if let Some(map) = self.as_compound_mut() {
            map.insert(key.to_owned(), value);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedRobot {
    pub id: i64,
    pub token: String,
    pub owner: String,
    pub name: String,
}

impl PackedRobot {
    pub fn proof(&self) -> String {
        format!("{}:{}:{}", self.token, self.owner, self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RobotItemData {
    pub board_id: String,
    pub energy: i32,
    pub energy_capacity: i32,
    pub robot_key: String,
    pub packed: Option<PackedRobot>,
}

impl RobotItemData {
    pub fn new(board: &Board, energy: i32) -> Self {
        let capacity = crate::config::get().robot_capacity as i32;
        Self {
            board_id: board.id.to_owned(),
            energy: energy.clamp(0, capacity),
            energy_capacity: capacity,
            robot_key: board.key.to_owned(),
            packed: None,
        }
    }

    /// `ItemRobot.createRobotStack`: `board` is `{id: board.id}` and the packed identity sits
    /// under `bc_packed_robot`.
    pub fn to_data(&self) -> Data {
        let mut board = Data::compound();
        board.insert("id", Data::String(self.board_id.clone()));
        let mut root = Data::compound();
        root.insert("board", board);
        root.insert("energy", Data::Int(self.energy));
        root.insert("energy_capacity", Data::Int(self.energy_capacity));
        root.insert("robot_key", Data::String(self.robot_key.clone()));
        if let Some(packed) = &self.packed {
            let mut tag = Data::compound();
            tag.insert("id", Data::Long(packed.id));
            tag.insert("token", Data::String(packed.token.clone()));
            tag.insert("owner", Data::String(packed.owner.clone()));
            tag.insert("name", Data::String(packed.name.clone()));
            root.insert("bc_packed_robot", tag);
        }
        root
    }

    pub fn from_data(data: &Data) -> Self {
        let board_id = data
            .get("board")
            .map(|board| board.string("id", ""))
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| EMPTY_BOARD.id.to_owned());
        let board = board_by_id(&board_id);
        let raw_capacity = data.int("energy_capacity", 0);
        let energy_capacity = if raw_capacity > 0 && raw_capacity <= 100_000_000 {
            raw_capacity
        } else {
            crate::config::get().robot_capacity as i32
        };
        let energy = data.int("energy", 0).clamp(0, energy_capacity);
        let robot_key = data.string("robot_key", board.key);
        let packed = data.get("bc_packed_robot").and_then(|tag| {
            let id = tag.long("id", 0);
            let token = tag.string("token", "");
            if id <= 0 || id == NULL_ROBOT_ID || token.is_empty() {
                return None;
            }
            Some(PackedRobot { id, token, owner: tag.string("owner", ""), name: tag.string("name", "") })
        });
        Self { board_id, energy, energy_capacity, robot_key, packed }
    }

    /// BCCE's custom-data key names; the host writes this compound under
    /// `minecraft:custom_data`.
    pub fn board(&self) -> &'static Board {
        board_by_id(&self.board_id)
    }
}

// ---------------------------------------------------------------------------------------
// Station references and the per-level book
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationKey {
    pub pos: [i32; 3],
    pub side: i8,
}

impl StationKey {
    pub fn new(pos: [i32; 3], side: Option<u8>) -> Self {
        Self { pos, side: side.map_or(-1, |side| side as i8) }
    }

    pub fn side(&self) -> Option<u8> {
        (0..=5).contains(&self.side).then_some(self.side as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationState {
    None,
    Available,
    Reserved,
    Linked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Station {
    pub key: StationKey,
    pub robot_id: i64,
    pub is_main: bool,
    pub manually_released_id: i64,
}

impl Station {
    pub fn new(key: StationKey) -> Self {
        Self { key, robot_id: NULL_ROBOT_ID, is_main: false, manually_released_id: NULL_ROBOT_ID }
    }

    pub fn is_taken(&self) -> bool {
        self.robot_id != NULL_ROBOT_ID
    }

    pub fn state(&self, exists: bool) -> StationState {
        if !exists {
            StationState::None
        } else if !self.is_taken() {
            StationState::Available
        } else if self.is_main {
            StationState::Linked
        } else {
            StationState::Reserved
        }
    }

    pub fn write_data(&self) -> Data {
        let mut index = Data::compound();
        index.insert("x", Data::Int(self.key.pos[0]));
        index.insert("y", Data::Int(self.key.pos[1]));
        index.insert("z", Data::Int(self.key.pos[2]));
        let mut root = Data::compound();
        root.insert("index", index);
        root.insert("side", Data::Byte(self.key.side));
        root.insert("isMain", Data::Byte(i8::from(self.is_main)));
        root.insert("robotId", Data::Long(self.robot_id));
        if self.manually_released_id != NULL_ROBOT_ID {
            root.insert("manuallyReleasedRobotId", Data::Long(self.manually_released_id));
        }
        root
    }

    pub fn read_data(data: &Data) -> Option<Self> {
        let index = data.get("index")?.as_compound()?;
        let pos = [
            match index.get("x") {
                Some(Data::Int(value)) => *value,
                _ => 0,
            },
            match index.get("y") {
                Some(Data::Int(value)) => *value,
                _ => 0,
            },
            match index.get("z") {
                Some(Data::Int(value)) => *value,
                _ => 0,
            },
        ];
        let side = data.byte("side", -1);
        let key = StationKey { pos, side };
        Some(Self {
            key,
            robot_id: data.long("robotId", NULL_ROBOT_ID),
            is_main: data.byte("isMain", 0) != 0,
            manually_released_id: data.long("manuallyReleasedRobotId", NULL_ROBOT_ID),
        })
    }
}

/// The per-dimension station/resource/identity book: BCCE's `SimpleRobotRegistry` reduced to
/// the rules this package and 27/28 rely on. Serialized to a compact binary blob for the level
/// attachment; every mutation is synchronous and testable without a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StationBook {
    pub next_robot_id: i64,
    pub stations: BTreeMap<StationKey, Station>,
    pub resources: BTreeMap<String, i64>,
    pub packed: BTreeMap<i64, String>,
    pub controllers: BTreeMap<i64, String>,
    pub loaded: BTreeSet<i64>,
    pub unloaded: BTreeSet<i64>,
    pub restored_deadlines: BTreeMap<i64, i64>,
    pub token_sequence: u64,
}

impl Default for StationBook {
    fn default() -> Self {
        Self {
            next_robot_id: 1,
            stations: BTreeMap::new(),
            resources: BTreeMap::new(),
            packed: BTreeMap::new(),
            controllers: BTreeMap::new(),
            loaded: BTreeSet::new(),
            unloaded: BTreeSet::new(),
            restored_deadlines: BTreeMap::new(),
            token_sequence: 0,
        }
    }
}

impl StationBook {
    pub fn next_robot_id(&mut self) -> i64 {
        let id = self.next_robot_id.max(1);
        self.next_robot_id = id + 1;
        id
    }

    pub fn register_station(&mut self, key: StationKey) {
        self.stations.entry(key).or_insert_with(|| Station::new(key));
    }

    pub fn station(&self, key: StationKey) -> Option<&Station> {
        self.stations.get(&key)
    }

    pub fn station_state(&self, key: StationKey) -> StationState {
        match self.stations.get(&key) {
            Some(station) => station.state(true),
            None => StationState::None,
        }
    }

    /// `registerRobot`: a robot appears in the level under `robot_id`.
    pub fn register_robot(&mut self, robot_id: i64) {
        if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
            return;
        }
        if self.next_robot_id <= robot_id {
            self.next_robot_id = robot_id.saturating_add(1);
        }
        self.loaded.insert(robot_id);
        self.unloaded.remove(&robot_id);
        self.restored_deadlines.remove(&robot_id);
    }

    /// `unloadRobot`: keep generic resources and the main station; release only temporary
    /// stations that are not where the robot is currently docked.
    pub fn unload_robot(&mut self, robot_id: i64, docked: Option<StationKey>) {
        if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
            return;
        }
        self.loaded.remove(&robot_id);
        self.unloaded.insert(robot_id);
        self.restored_deadlines.remove(&robot_id);
        let keys: Vec<StationKey> = self
            .stations
            .iter()
            .filter(|(_, station)| station.robot_id == robot_id)
            .filter(|(key, station)| !station.is_main && docked != Some(**key))
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            if let Some(station) = self.stations.get_mut(&key) {
                station.robot_id = NULL_ROBOT_ID;
                station.is_main = false;
            }
            self.resources.remove(&station_resource_key(key));
        }
    }

    /// `killRobot`: drop every resource and station claim of `robot_id`.
    pub fn kill_robot(&mut self, robot_id: i64) {
        if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
            return;
        }
        self.loaded.remove(&robot_id);
        self.unloaded.remove(&robot_id);
        self.restored_deadlines.remove(&robot_id);
        self.release_resources(robot_id, true);
        for station in self.stations.values_mut() {
            if station.robot_id == robot_id {
                station.robot_id = NULL_ROBOT_ID;
                station.is_main = false;
            }
        }
    }

    /// `removeStation`: undock/clear home, clear occupancy and any station resource lease, then
    /// remove the station. Returns the robot that occupied it (if any) and whether it was the
    /// main station so the caller can clear the robot's references.
    pub fn remove_station(&mut self, key: StationKey) -> Option<(i64, bool)> {
        let station = self.stations.remove(&key)?;
        let robot_id = station.robot_id;
        let was_main = station.is_main;
        self.resources.remove(&station_resource_key(key));
        Some((robot_id, was_main))
    }

    /// `takeAsMain`: reserve the station before the robot's home pointer is committed.
    pub fn take_as_main(&mut self, key: StationKey, robot_id: i64) -> bool {
        if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
            return false;
        }
        let Some(station) = self.stations.get_mut(&key) else { return false };
        if station.robot_id != NULL_ROBOT_ID && station.robot_id != robot_id {
            return false;
        }
        station.robot_id = robot_id;
        station.is_main = true;
        station.manually_released_id = NULL_ROBOT_ID;
        self.resources.insert(station_resource_key(key), robot_id);
        self.keep_only_home(robot_id, key);
        true
    }

    /// `DockingStation.take`: temporary docking/charging reservation; it does not become the
    /// robot's home station.
    pub fn take_reserved(&mut self, key: StationKey, robot_id: i64) -> bool {
        if robot_id <= 0 || robot_id == NULL_ROBOT_ID {
            return false;
        }
        let Some(station) = self.stations.get_mut(&key) else { return false };
        if station.robot_id == NULL_ROBOT_ID {
            station.robot_id = robot_id;
            station.is_main = false;
        } else if station.robot_id != robot_id {
            return false;
        }
        self.resources.insert(station_resource_key(key), robot_id);
        true
    }

    /// `DockingStation.release`: only a non-main claim is released.
    pub fn release_dock(&mut self, key: StationKey, robot_id: i64) -> bool {
        let Some(station) = self.stations.get_mut(&key) else { return false };
        if station.robot_id != robot_id || station.is_main {
            return false;
        }
        station.robot_id = NULL_ROBOT_ID;
        self.resources.remove(&station_resource_key(key));
        true
    }

    /// `DockingStation.forceRelease`: free the station even if it is a main station and record
    /// the robot id so an unloaded robot cannot silently reclaim it.
    pub fn force_release(&mut self, key: StationKey) -> i64 {
        let Some(station) = self.stations.get_mut(&key) else { return NULL_ROBOT_ID };
        let released = station.robot_id;
        station.manually_released_id = released;
        station.is_main = false;
        station.robot_id = NULL_ROBOT_ID;
        self.resources.remove(&station_resource_key(key));
        released
    }

    pub fn was_manually_released(&self, key: StationKey, robot_id: i64) -> bool {
        robot_id != NULL_ROBOT_ID
            && self.stations.get(&key).is_some_and(|station| station.manually_released_id == robot_id)
    }

    /// `RobotHomeLinks.keepOnly`: one robot owns at most one main station.
    pub fn keep_only_home(&mut self, robot_id: i64, home: StationKey) {
        let keys: Vec<StationKey> = self
            .stations
            .iter()
            .filter(|(key, station)| **key != home && station.is_main && station.robot_id == robot_id)
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            if let Some(station) = self.stations.get_mut(&key) {
                station.is_main = false;
                station.robot_id = NULL_ROBOT_ID;
            }
            self.resources.remove(&station_resource_key(key));
        }
    }

    /// `releaseMainStationForPlayer`: the player freed the home station; remember it and clear
    /// the current main link.
    pub fn release_main_for_player(&mut self, key: StationKey, robot_id: i64) {
        self.force_release(key);
        if let Some(station) = self.stations.get_mut(&key) {
            station.manually_released_id = robot_id;
        }
    }

    pub fn take_resource(&mut self, resource: &str, robot_id: i64) -> bool {
        if resource.is_empty() || robot_id <= 0 || robot_id == NULL_ROBOT_ID {
            return false;
        }
        match self.resources.get(resource) {
            Some(current) if *current != robot_id => false,
            _ => {
                self.resources.insert(resource.to_owned(), robot_id);
                true
            }
        }
    }

    pub fn resource_owner(&self, resource: &str) -> i64 {
        self.resources.get(resource).copied().unwrap_or(NULL_ROBOT_ID)
    }

    pub fn release_resource(&mut self, resource: &str) -> bool {
        self.resources.remove(resource).is_some()
    }

    /// `releaseResources`: generic leases plus, when `force_all`, every station claim.
    pub fn release_resources(&mut self, robot_id: i64, force_all: bool) {
        self.resources.retain(|resource, owner| {
            if *owner != robot_id {
                return true;
            }
            if resource.starts_with("station:") {
                // Stations release through their own state below.
                return true;
            }
            false
        });
        let keys: Vec<StationKey> = self
            .stations
            .iter()
            .filter(|(_, station)| station.robot_id == robot_id)
            .filter(|(_, station)| force_all || !station.is_main)
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            if let Some(station) = self.stations.get_mut(&key) {
                station.robot_id = NULL_ROBOT_ID;
                station.is_main = false;
            }
            self.resources.remove(&station_resource_key(key));
        }
    }

    pub fn reserve_identity(&mut self, id: i64, owner: &str, name: &str, seed: u64) -> String {
        if id <= 0 || id == NULL_ROBOT_ID {
            return String::new();
        }
        self.token_sequence = self.token_sequence.wrapping_add(1);
        let token = format!("{:016x}-{:016x}-{:08x}", seed, id as u64, self.token_sequence as u32);
        self.packed.insert(id, format!("{token}:{owner}:{name}"));
        token
    }

    pub fn identity_matches(&self, id: i64, token: &str, owner: &str, name: &str) -> bool {
        id > 0 && !token.is_empty() && self.packed.get(&id).is_some_and(|proof| proof == &format!("{token}:{owner}:{name}"))
    }

    pub fn consume_identity(&mut self, id: i64, token: &str, owner: &str, name: &str) -> bool {
        if !self.identity_matches(id, token, owner, name) {
            return false;
        }
        self.packed.remove(&id);
        true
    }

    pub fn restore_identity(&mut self, id: i64, token: &str, owner: &str, name: &str) {
        if id > 0 && id < NULL_ROBOT_ID && !token.is_empty() {
            self.packed.entry(id).or_insert_with(|| format!("{token}:{owner}:{name}"));
        }
    }

    /// A save restored a robot/resource lease; expire it when the robot does not come back
    /// within the grace window. Returns the affected stations to force-release.
    pub fn expire_restored_lease(&mut self, robot_id: i64, game_time: i64) -> bool {
        let Some(deadline) = self.restored_deadlines.get(&robot_id).copied() else { return false };
        if game_time < deadline || self.loaded.contains(&robot_id) {
            return false;
        }
        self.restored_deadlines.remove(&robot_id);
        self.unloaded.remove(&robot_id);
        self.resources.retain(|_, owner| *owner != robot_id);
        for station in self.stations.values_mut() {
            if station.robot_id == robot_id {
                station.manually_released_id = robot_id;
                station.robot_id = NULL_ROBOT_ID;
                station.is_main = false;
            }
        }
        true
    }

    pub fn init_restored_deadlines(&mut self, deadline: i64) {
        for id in &self.unloaded {
            self.restored_deadlines.entry(*id).or_insert(deadline);
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_i64(&mut out, self.next_robot_id);
        put_u64(&mut out, self.token_sequence);
        put_len(&mut out, self.stations.len());
        for station in self.stations.values() {
            put_station(&mut out, station);
        }
        put_len(&mut out, self.resources.len());
        for (key, owner) in &self.resources {
            put_str(&mut out, key);
            put_i64(&mut out, *owner);
        }
        put_len(&mut out, self.packed.len());
        for (id, proof) in &self.packed {
            put_i64(&mut out, *id);
            put_str(&mut out, proof);
        }
        put_len(&mut out, self.controllers.len());
        for (id, disk) in &self.controllers {
            put_i64(&mut out, *id);
            put_str(&mut out, disk);
        }
        put_len(&mut out, self.loaded.len());
        for id in &self.loaded {
            put_i64(&mut out, *id);
        }
        put_len(&mut out, self.unloaded.len());
        for id in &self.unloaded {
            put_i64(&mut out, *id);
        }
        put_len(&mut out, self.restored_deadlines.len());
        for (id, deadline) in &self.restored_deadlines {
            put_i64(&mut out, *id);
            put_i64(&mut out, *deadline);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() {
            return Some(Self::default());
        }
        let mut reader = Bytes { bytes, at: 0 };
        let mut book = Self::default();
        book.next_robot_id = reader.i64()?.max(1);
        book.token_sequence = reader.u64()?;
        for _ in 0..reader.len()? {
            let station = reader.station()?;
            book.stations.insert(station.key, station);
        }
        for _ in 0..reader.len()? {
            let key = reader.string()?;
            let owner = reader.i64()?;
            book.resources.insert(key, owner);
        }
        for _ in 0..reader.len()? {
            let id = reader.i64()?;
            let proof = reader.string()?;
            book.packed.insert(id, proof);
        }
        for _ in 0..reader.len()? {
            let id = reader.i64()?;
            let disk = reader.string()?;
            book.controllers.insert(id, disk);
        }
        for _ in 0..reader.len()? {
            book.loaded.insert(reader.i64()?);
        }
        for _ in 0..reader.len()? {
            book.unloaded.insert(reader.i64()?);
        }
        for _ in 0..reader.len()? {
            let id = reader.i64()?;
            let deadline = reader.i64()?;
            book.restored_deadlines.insert(id, deadline);
        }
        reader.finished().then_some(book)
    }
}

pub fn station_resource_key(key: StationKey) -> String {
    format!("station:{}:{}:{}:{}", key.pos[0], key.pos[1], key.pos[2], key.side)
}

fn put_len(out: &mut Vec<u8>, len: usize) {
    out.extend_from_slice(&(len as u32).to_le_bytes());
}

fn put_i64(out: &mut Vec<u8>, value: i64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_str(out: &mut Vec<u8>, value: &str) {
    put_len(out, value.len());
    out.extend_from_slice(value.as_bytes());
}

fn put_station(out: &mut Vec<u8>, station: &Station) {
    for axis in 0..3 {
        out.extend_from_slice(&station.key.pos[axis].to_le_bytes());
    }
    out.push(station.key.side as u8);
    put_i64(out, station.robot_id);
    out.push(u8::from(station.is_main));
    put_i64(out, station.manually_released_id);
}

struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn len(&mut self) -> Option<usize> {
        let value = u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize;
        (value <= 1_000_000).then_some(value)
    }

    fn string(&mut self) -> Option<String> {
        let len = self.len()?;
        String::from_utf8(self.take(len)?.to_vec()).ok()
    }

    fn station(&mut self) -> Option<Station> {
        let pos = [self.i32()?, self.i32()?, self.i32()?];
        let side = self.u8()? as i8;
        let robot_id = self.i64()?;
        let is_main = self.u8()? != 0;
        let manually_released_id = self.i64()?;
        let key = StationKey { pos, side };
        Some(Station { key, robot_id, is_main, manually_released_id })
    }

    fn finished(&self) -> bool {
        self.at == self.bytes.len()
    }
}

// ---------------------------------------------------------------------------------------
// Movement
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub pos: [f64; 3],
    pub arrived: bool,
}

/// One server tick of straight-line movement at `speed` blocks per tick. Used by the debug
/// straight-line command and by tests; work package 27 supplies its own path and calls
/// [`Self::step`] for the final travel step.
pub fn step_toward(pos: [f64; 3], target: [f64; 3], speed: f64) -> Step {
    let delta: [f64; 3] = std::array::from_fn(|axis| target[axis] - pos[axis]);
    let distance = delta.iter().map(|value| value * value).sum::<f64>().sqrt();
    if !distance.is_finite() || distance <= 1e-9 || speed >= distance {
        return Step { pos: target, arrived: true };
    }
    if speed <= 0.0 {
        return Step { pos, arrived: false };
    }
    let scale = speed / distance;
    Step { pos: std::array::from_fn(|axis| pos[axis] + delta[axis] * scale), arrived: false }
}

/// Linear interpolation with the host's `partial` tick, for host tests of the client step.
pub fn interpolate(from: [f64; 3], to: [f64; 3], partial: f64) -> [f64; 3] {
    let t = partial.clamp(0.0, 1.0);
    std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * t)
}

// ---------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderLook {
    /// The red side overlay and the cyan bottom overlay are drawn at all.
    pub overlays: bool,
    /// Red side overlay brightness, 0..=255 (continuous storage percentage).
    pub red: u8,
    /// Bottom overlay is fixed full white.
    pub cyan: bool,
}

/// BCCE `RenderRobot.render`: overlays are shown only while awake and with energy above zero;
/// the red overlay's brightness is `clamp(energy / capacity, 0, 1)`, with no discrete steps.
pub fn render_look(energy: i64, capacity: i64, asleep: bool) -> RenderLook {
    if asleep || energy <= 0 || capacity <= 0 {
        return RenderLook { overlays: false, red: 0, cyan: false };
    }
    let ratio = (energy as f64 / capacity as f64).clamp(0.0, 1.0);
    let red = (ratio * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8;
    RenderLook { overlays: true, red, cyan: true }
}

/// The tint passed to `BlockEntityDrawContext::quad` for the red side overlay.
pub fn red_overlay_tint(red: u8) -> u32 {
    let red = u32::from(red);
    red | (red << 8) | (red << 16)
}

/// The six faces of BCCE `RenderRobot.renderRobotCube` in Horizon's corner order and UV layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubeFace {
    pub corners: [[f32; 3]; 4],
    pub uv: [f32; 4],
}

const MIN: f32 = -4.0 / 16.0;
const MAX: f32 = 4.0 / 16.0;

pub const CUBE_FACES: [CubeFace; 6] = [
    CubeFace {
        corners: [[MIN, MAX, MIN], [MIN, MAX, MAX], [MAX, MAX, MAX], [MAX, MAX, MIN]],
        uv: [8.0, 4.0, 12.0, 0.0],
    },
    CubeFace {
        corners: [[MIN, MIN, MAX], [MIN, MIN, MIN], [MAX, MIN, MIN], [MAX, MIN, MAX]],
        uv: [4.0, 4.0, 8.0, 0.0],
    },
    CubeFace {
        corners: [[MIN, MIN, MIN], [MIN, MAX, MIN], [MAX, MAX, MIN], [MAX, MIN, MIN]],
        uv: [4.0, 8.0, 8.0, 4.0],
    },
    CubeFace {
        corners: [[MAX, MIN, MAX], [MAX, MAX, MAX], [MIN, MAX, MAX], [MIN, MIN, MAX]],
        uv: [12.0, 8.0, 16.0, 4.0],
    },
    CubeFace {
        corners: [[MIN, MIN, MAX], [MIN, MAX, MAX], [MIN, MAX, MIN], [MIN, MIN, MIN]],
        uv: [0.0, 8.0, 4.0, 4.0],
    },
    CubeFace {
        corners: [[MAX, MIN, MIN], [MAX, MAX, MIN], [MAX, MAX, MAX], [MAX, MIN, MAX]],
        uv: [8.0, 8.0, 12.0, 4.0],
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderLayerKind {
    Body,
    RedOverlay,
    CyanOverlay,
}

/// One cube layer the renderer submits: its texture under `entity/`, its 0xRRGGBB tint, and
/// whether it is drawn at full bright. The only inputs are the robot's board and
/// [`RenderLook`]; BCCE `RenderRobot` does not draw held items, wearables, lasers or fluid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderLayer {
    pub kind: RenderLayerKind,
    pub texture: &'static str,
    pub tint: u32,
    pub full_bright: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderLayers {
    pub body: RenderLayer,
    pub red: Option<RenderLayer>,
    pub cyan: Option<RenderLayer>,
}

pub fn render_layers(view: &RobotView) -> RenderLayers {
    let look = view.look();
    let body = RenderLayer {
        kind: RenderLayerKind::Body,
        texture: view.board().robot_texture,
        tint: 0xFFFFFF,
        full_bright: false,
    };
    if !look.overlays {
        return RenderLayers { body, red: None, cyan: None };
    }
    RenderLayers {
        body,
        red: Some(RenderLayer {
            kind: RenderLayerKind::RedOverlay,
            texture: "overlay_side",
            tint: red_overlay_tint(look.red),
            full_bright: true,
        }),
        cyan: look.cyan.then_some(RenderLayer {
            kind: RenderLayerKind::CyanOverlay,
            texture: "overlay_bottom",
            tint: 0xFFFFFF,
            full_bright: true,
        }),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RobotView {
    pub board_index: u8,
    pub energy: i64,
    pub capacity: i64,
    pub asleep: bool,
    pub docked: bool,
    pub dock_pos: [i32; 3],
    pub dock_side: i8,
    pub aim_yaw: f32,
    pub aim_pitch: f32,
}

impl Default for RobotView {
    fn default() -> Self {
        Self {
            board_index: 0,
            energy: 0,
            capacity: crate::config::get().robot_capacity,
            asleep: false,
            docked: false,
            dock_pos: [0; 3],
            dock_side: -1,
            aim_yaw: 0.0,
            aim_pitch: 0.0,
        }
    }
}

impl RobotView {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(40);
        out.push(self.board_index);
        out.extend_from_slice(&self.energy.to_le_bytes());
        out.extend_from_slice(&self.capacity.to_le_bytes());
        out.push(u8::from(self.asleep));
        out.push(u8::from(self.docked));
        for value in self.dock_pos {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.push(self.dock_side as u8);
        out.extend_from_slice(&self.aim_yaw.to_bits().to_le_bytes());
        out.extend_from_slice(&self.aim_pitch.to_bits().to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 40 {
            return None;
        }
        let i64_at = |at: usize| i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let i32_at = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let f32_at = |at: usize| f32::from_bits(u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
        Some(Self {
            board_index: bytes[0],
            energy: i64_at(1),
            capacity: i64_at(9),
            asleep: bytes[17] != 0,
            docked: bytes[18] != 0,
            dock_pos: [i32_at(19), i32_at(23), i32_at(27)],
            dock_side: bytes[31] as i8,
            aim_yaw: f32_at(32),
            aim_pitch: f32_at(36),
        })
    }

    pub fn look(&self) -> RenderLook {
        render_look(self.energy, self.capacity, self.asleep)
    }

    pub fn board(&self) -> &'static Board {
        BOARDS.get(usize::from(self.board_index)).unwrap_or(EMPTY_BOARD)
    }
}
