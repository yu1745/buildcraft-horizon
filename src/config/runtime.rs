//! 一次性将已校验的字符串编译为供模拟和绘制使用的数值。
use super::model::*;
use std::cell::Cell;
#[derive(Clone, Copy)]
pub struct Runtime {
    pub builder_capacity: i64,
    pub builder_work: i64,
    pub builder_tank: u32,
    pub builder_checks: usize,
    pub builder_initial: usize,
    pub builder_tasks: usize,
    pub builder_progress: i64,
    pub builder_place: i64,
    pub builder_break: f64,
    pub laser_range: i32,
    pub laser_capacity: i64,
    pub laser_output: i64,
    pub laser_fraction: f64,
    pub assembly_cost: f64,
    pub robot_panel: bool,
    pub processor_capacity: i64,
    pub processor_base: i64,
    pub processor_per_robot: i64,
    pub classic_oil: bool,
    pub display_fe: bool,
    // None 允许切换，Some 强制旧版或新版。
    pub zone_legacy: Option<bool>,
    pub library_legacy: Option<bool>,
    pub robot_capacity: i64,
    pub robot_charge: i64,
    pub robot_speed: f64,
    pub robot_damage: f64,
    pub robot_multiplier: f64,
    pub robot_tank: u32,
    pub robot_stack: u32,
    pub robot_slots: usize,
    pub oil_burns: bool,
    pub oil_is_dense: bool,
    pub chunk_rule: u8,
    pub hard_tickets: bool,
    pub soft_tickets: bool,
    pub logging: u8,
    pub robot_trace: bool,
    pub stirling_explodes: bool,
    pub block_damage: bool,
    pub distiller_battery: i64,
    pub distiller_work: i64,
    pub distiller_fraction: f64,
    pub distiller_cost: f64,
    pub pipe_items: usize,
    pub rotation: u8,
    pub pipe_distance: i32,
    pub fluid_animation: bool,
    pub fe_rate: i64,
    pub fluid_rate: u32,
    pub extraction_item: i64,
    pub extraction_mb: i64,
    pub hide_power: bool,
    pub hide_fluid: bool,
    pub buckets: bool,
    pub seconds: bool,
    pub long_names: bool,
    pub micro_per_fe: i64,
    pub update_factor: i32,
    pub shards: bool,
    pub wrench: bool,
    pub tank_capacity: u32,
    pub heat_capacity: u32,
    pub distiller_tanks: [u32; 3],
    pub numbers: u8,
    pub temperature: u8,
    pub heat_warmup: i32,
    pub throughput: [u32; 3],
    pub marker_range: i32,
}
impl Runtime {
    fn from(v: &Values) -> Self {
        let s = |k: &str| v.get(k).map(String::as_str).unwrap_or_default();
        let b = |k: &str| s(k) == "true";
        let n = |k: &str| s(k).parse::<f64>().unwrap_or_default();
        let mode = |k| match s(k) {
            "LEGACY_ONLY" => Some(true),
            "MODERN_ONLY" => Some(false),
            _ => None,
        };
        let processor = |k: &str| {
            (n(&format!("buildcraft:balance/machine/buildcraftrobotics/robot_processor/{k}"))
                * 1_000_000.0).round() as i64
        };
        let dist = |k: &str| {
            n(&format!(
                "buildcraft:balance/machine/buildcraftfactory/distiller/{k}"
            ))
        };
        let heat = |k: &str| {
            n(&format!(
                "buildcraft:balance/machine/buildcraftfactory/heat_exchanger/{k}"
            ))
        };
        Self {
            builder_capacity: (n("buildcraft:balance/machine/buildcraftbuilders/builder/battery_capacity_mj") * 1000000.0).round() as i64,
            builder_work: (n("buildcraft:balance/machine/buildcraftbuilders/builder/max_work_mj_per_tick") * 1000000.0).round() as i64,
            builder_tank: n("buildcraft:balance/machine/buildcraftbuilders/builder/fluid_tank_capacity_mb") as u32,
            builder_checks: n("buildcraft:balance/machine/buildcraftbuilders/builder/checks_per_tick") as usize,
            builder_initial: n("buildcraft:balance/machine/buildcraftbuilders/builder/initial_checks_per_tick") as usize,
            builder_tasks: n("buildcraft:balance/machine/buildcraftbuilders/builder/max_queued_tasks") as usize,
            builder_progress: n("buildcraft:balance/machine/buildcraftbuilders/builder/progress_per_mj") as i64,
            builder_place: (n("buildcraft:balance/machine/buildcraftbuilders/builder/placement_energy_mj_per_block") * 1000000.0).round() as i64,
            builder_break: n("buildcraft:balance/machine/buildcraftbuilders/builder/breaking_energy_multiplier"),
            laser_range: n("buildcraft:balance/machine/buildcraftsilicon/laser/target_range_blocks") as i32,
            laser_capacity: (n("buildcraft:balance/machine/buildcraftsilicon/laser/battery_capacity_mj") * 1000000.0).round() as i64,
            laser_output: (n("buildcraft:balance/machine/buildcraftsilicon/laser/max_output_mj_per_tick") * 1000000.0).round() as i64,
            laser_fraction: n("buildcraft:balance/machine/buildcraftsilicon/laser/full_power_buffer_fraction"),
            assembly_cost: n("buildcraft:balance/machine/buildcraftsilicon/assembly_table/energy_cost_multiplier"),
            robot_panel: b("buildcraftrobotics:general/robotPanelEnabled"),
            processor_capacity: processor("battery_capacity_mj"),
            processor_base: processor("base_mj_per_tick"),
            processor_per_robot: processor("per_robot_mj_per_tick"),
            classic_oil: s("buildcraftenergy:oilIndustry/mode") == "CLASSIC",
            display_fe: s("buildcraftcore:power/powerMode") == "DISPLAY_FE",
            zone_legacy: mode("buildcraftcore:display/zonePlannerMode"),
            library_legacy: mode("buildcraftcore:display/electronicLibraryMode"),
            robot_capacity: (n("buildcraft:balance/robot/general/battery_capacity_mj") * 100.0).round() as i64,
            robot_charge: (n("buildcraft:balance/robot/general/max_charge_mj_per_tick") * 1000000.0).round() as i64,
            robot_speed: n("buildcraft:balance/robot/general/movement_blocks_per_tick"),
            robot_damage: n("buildcraft:balance/robot/general/damage_mj_per_hit_point"),
            robot_multiplier: n("buildcraft:balance/robot/general/unarmored_equipment_damage_multiplier"),
            robot_tank: n("buildcraft:balance/robot/general/fluid_capacity_mb") as u32,
            robot_stack: n("buildcraft:balance/robot/general/cargo_stack_limit") as u32,
            robot_slots: n("buildcraft:balance/robot/general/cargo_slots") as usize,
            oil_burns: b("buildcraftenergy:worldgen/oil/can_burn"),
            oil_is_dense: b("buildcraftenergy:worldgen/oil/oilIsDense"),
            chunk_rule: match s("buildcraftcore:general/chunkLoading") { "OFF"=>0, "ON"=>2, _=>1 },
            hard_tickets: s("buildcraftcore:general/chunkLoadLevel") != "NONE",
            soft_tickets: s("buildcraftcore:general/chunkLoadLevel") == "SELF_TILES",
            logging: match s("buildcraftcore:debug/loggingProfile") {
                "DEBUG" => 1,
                "HARD_DEBUGGING" => 2,
                "VERBOSE" => 3,
                _ => 0,
            },
            robot_trace: b("buildcraftcore:debug/verboseRobotLogging"),
            stirling_explodes: b("buildcraftenergy:engines/stirlingExplosion"),
            block_damage: b("buildcraftenergy:engines/engineExplosionBlockDamage"),
            distiller_battery: (dist("battery_capacity_mj") * 1e6).round() as i64,
            distiller_work: (dist("max_work_mj_per_tick") * 1e6).round() as i64,
            distiller_fraction: dist("full_power_buffer_fraction"),
            distiller_cost: dist("energy_cost_multiplier"),
            tank_capacity: n("buildcraft:balance/machine/buildcraftfactory/tank/tank_capacity_mb")
                as u32,
            heat_capacity: heat("tank_capacity_mb") as u32,
            distiller_tanks: ["input", "gas", "liquid"]
                .map(|k| dist(&format!("{k}_tank_capacity_mb")) as u32),
            numbers: match s("buildcraftcore:display/numberFormat") {
                "PLAIN" => 0,
                "COMPACT" => 2,
                _ => 1,
            },
            temperature: match s("buildcraftcore:display/temperatureUnit") {
                "KELVIN" => 1,
                "FAHRENHEIT" => 2,
                _ => 0,
            },
            heat_warmup: heat("warmup_ticks") as i32,
            throughput: [1, 2, 3]
                .map(|i| heat(&format!("throughput_{i}_sections_mb_per_tick")) as u32),
            pipe_items: match s("buildcraftcore:display/pipes/itemDisplay") {
                "DISABLED" => 0,
                "SIMPLIFIED" => 1,
                _ => n("buildcraftcore:display/pipes/maxRenderedItems") as usize,
            },
            rotation: match s("buildcraftcore:display/itemRenderRotation") {
                "DISABLED" => 0,
                "HORIZONTALS_ONLY" => 1,
                _ => 2,
            },
            pipe_distance: n("buildcraftcore:display/pipes/contentRenderDistance") as i32,
            fluid_animation: b("buildcraftcore:display/pipes/fluidAnimation"),
            fe_rate: n("buildcrafttransport:general/pipes/baseFeRate") as i64,
            fluid_rate: n("buildcrafttransport:general/pipes/baseFluidRate") as u32,
            extraction_item: n("buildcrafttransport:general/pipes/mjPerItem") as i64,
            extraction_mb: n("buildcrafttransport:general/pipes/mjPerMillibucket") as i64,
            hide_power: b("buildcraftcore:display/hidePowerValues"),
            hide_fluid: b("buildcraftcore:display/hideFluidValues"),
            buckets: s("buildcraftcore:display/fluidVolumeUnit") == "BUCKETS",
            seconds: s("buildcraftcore:display/timeGap") == "SECONDS",
            long_names: b("buildcraftcore:display/useLongLocalizedName"),
            micro_per_fe: (n("buildcraftcore:power/mjPerFe") * 1e4).round() as i64 * 100,
            update_factor: n("buildcraftcore:general/updateFactor") as i32,
            shards: b("buildcraftcore:general/enableFragileFluidShards"),
            wrench: b("buildcraftcore:general/useWrenchTag"),
            marker_range: n("buildcraft:balance/machine/markers/max_distance_blocks") as i32,
        }
    }
}
// 大块、低频使用的配置单独发布，避免给所有 get() 增加复制成本。
#[derive(Clone, Copy)]
pub struct Oil {
    pub enabled: bool,
    pub multiplier: f64,
    pub spouts: bool,
    pub small: (i32, i32),
    pub large: (i32, i32),
}
impl Oil {
    fn from(v: &Values) -> Self {
        let read = |key: &str| v[&*format!("buildcraftenergy:worldgen/oil/{key}")].as_str();
        let range = |size| {
            let a: i32 = read(&format!("spouts/{size}_min_height")).parse().unwrap();
            let b: i32 = read(&format!("spouts/{size}_max_height")).parse().unwrap();
            (a.min(b), a.max(b))
        };
        Self {
            enabled: read("enable") == "true",
            multiplier: match read("generationProfile") {
                "HIGH" => 0.6,
                "VERY_HIGH" => 1.0,
                "CUSTOM" => read("customGenerationRate").parse().unwrap(),
                _ => 0.3,
            } / 0.3,
            spouts: read("spouts/enable") == "true",
            small: range("small"),
            large: range("large"),
        }
    }
}

#[derive(Clone, Copy)]
pub struct RobotCosts {
    pub safety: i64,
    pub initial: i64,
    pub margin: i64,
    pub reserve: i64,
    pub movement: i64,
    pub speed: f64,
    actions: [i64; 11],
}
impl RobotCosts {
    fn from(v: &Values) -> Self {
        let read = |key: &str| v[&*format!("buildcraft:balance/robot/{key}")].parse::<f64>().unwrap();
        let cost = |key| (read(&format!("actions/{key}_mj_per_tick")) * 100.0).round() as i64;
        Self {
            safety: (read("general/battery_capacity_mj") * 100.0 * read("general/recharge_reserve_fraction")).round() as i64,
            initial: (read("general/battery_capacity_mj") * 100.0 * read("general/initial_charge_fraction")).round() as i64,
            margin: read("general/recharge_completion_margin_mj") as i64 * 100,
            reserve: read("general/return_reserve_mj") as i64 * 100,
            movement: cost("movement"),
            speed: read("general/movement_blocks_per_tick"),
            actions: ["fish", "pump", "attack", "shear", "pickup", "stripes", "harvest",
                      "plant", "break_block", "harvest_beehive", "use_tool"].map(cost),
        }
    }
    pub fn threshold(&self, distance: i64, capacity: i64) -> i64 {
        let movement = ((distance as f64 / self.speed).ceil() as i64).saturating_mul(self.movement);
        let budget = movement.saturating_add(movement / 2).saturating_add(self.reserve);
        self.safety.max(budget).min(capacity - 1)
    }
    pub fn work(&self, board: &str) -> i64 {
        self.actions[match board {
            "builder" => return 0, // 建造者按实际计划扣费。
            "fisher" => 0,
            "pump" => 1,
            "knight" | "butcher" => 2,
            "shepherd" => 3,
            "picker" => 4,
            "stripes" => 5,
            "harvester" => 6,
            "planter" => 7,
            "beekeeper" => 9,
            "farmer" => 10,
            _ => 8,
        }]
    }
}

/// BCCE 中自增在比较前后的位置不同，缓存到实际触发的那一刻。
#[derive(Clone, Copy)]
pub struct RobotWork {
    pub shear: u16,
    pub hive: u16,
    pub stripes: u16,
    pub tool: u16,
    pub plant: u16,
    pub harvest: u16,
    pub cast: u16,
    pub break_speed: f32,
    pub place_min: i64,
    pub place_per_block: f64,
    pub break_min: i64,
    pub break_max_extra: i64,
    pub break_multiplier: f64,
}
impl RobotWork {
    fn from(v: &Values) -> Self {
        let read = |key: &str| v[&*format!("buildcraft:balance/robot/{key}")].parse::<f64>().unwrap();
        let ticks = |key: &str| read(&format!("actions/{key}_delay_ticks")) as u16;
        let units = |key: &str| (100.0 * read(&format!("builder/{key}_mj"))).round() as i64;
        Self {
            shear: ticks("shear"),
            hive: ticks("beehive") + 1,
            stripes: ticks("stripes") + 2,
            tool: ticks("tool") + 2,
            plant: ticks("plant") + 2,
            harvest: ticks("harvest") + 2,
            cast: read("actions/cast_windup_ticks") as u16,
            break_speed: read("actions/breaking_speed_multiplier") as f32,
            place_min: units("placement_min"),
            place_per_block: read("builder/placement_mj_per_block") * 100.0,
            break_min: units("breaking_min"),
            break_max_extra: units("breaking_max_extra"),
            break_multiplier: read("builder/breaking_energy_multiplier"),
        }
    }
}

// BCEnergyConfig.parseResourceLocations: invalid entries do not activate a whitelist.
#[derive(Default)]
struct IdFilter {
    denied: Vec<String>,
    allowed: Vec<String>,
}
impl IdFilter {
    fn parse(raw: &str) -> Vec<String> {
        raw.split(',').map(str::trim).filter(|s| !s.is_empty()).filter_map(|s| {
            let (ns, path) = s.split_once(':').unwrap_or(("minecraft", s));
            let ns = if ns.is_empty() { "minecraft" } else { ns };
            let valid = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b);
            (ns.bytes().all(valid) && path.bytes().all(|b| valid(b) || b == b'/'))
                .then(|| format!("{ns}:{path}"))
        }).collect()
    }
    fn accepts(&self, id: &str) -> bool {
        !self.denied.iter().any(|d| d == id)
            && (self.allowed.is_empty() || self.allowed.iter().any(|a| a == id))
    }
}
#[derive(Default)]
struct OilFilter {
    dimension: IdFilter,
    biome: IdFilter,
}
impl OilFilter {
    fn from(v: &Values) -> Self {
        let filter = |kind| {
            let ids = |suffix| IdFilter::parse(&v[&*format!("buildcraftenergy:worldgen/oil/{kind}{suffix}")]);
            IdFilter { denied: ids("Blacklist"), allowed: ids("Whitelist") }
        };
        Self { dimension: filter("dimension"), biome: filter("biome") }
    }
}
pub fn oil_allowed(dimension: &str, biome: Option<&str>) -> bool {
    FILTER.with_borrow(|f| {
        dimension == "minecraft:overworld" && f.dimension.accepts(dimension)
            && biome.map_or(f.biome.allowed.is_empty() && f.biome.denied.is_empty(), |id| f.biome.accepts(id))
    })
}
thread_local! {
    static FILTER: std::cell::RefCell<OilFilter> = Default::default();
    static WORK: Cell<RobotWork> = Cell::new(RobotWork::from(&defaults()));
    static ACTIVE: Cell<Runtime> = Cell::new(Runtime::from(&defaults()));
    static OIL: Cell<Oil> = Cell::new(Oil::from(&defaults()));
    static COSTS: Cell<RobotCosts> = Cell::new(RobotCosts::from(&defaults()));
}
pub fn get() -> Runtime {
    ACTIVE.get()
}
pub fn oil() -> Oil {
    OIL.get()
}
pub fn robot_work() -> RobotWork {
    WORK.get()
}
pub fn robot_costs() -> RobotCosts {
    COSTS.get()
}
pub(super) fn publish(v: &Values) {
    ACTIVE.set(Runtime::from(v));
    FILTER.set(OilFilter::from(v));
    OIL.set(Oil::from(v));
    COSTS.set(RobotCosts::from(v));
    WORK.set(RobotWork::from(v));
}

impl Runtime {
    pub fn tickets(&self, hard: bool, integrated: bool) -> bool {
        (self.chunk_rule == 2 || (self.chunk_rule == 1 && integrated))
            && if hard {
                self.hard_tickets
            } else {
                self.soft_tickets
            }
    }
    /// 仅供面板和提示使用，所有剂量用整数毫桶传入。
    pub fn fluid_number(&self, mb: u64) -> String {
        let mut scale: u128 = if self.buckets { 1000 } else { 1 };
        let raw = u128::from(mb);
        if self.numbers == 2 && raw >= 1000 * scale {
            let suffix = ["", "K", "M", "B", "T", "P", "E"];
            let mut i = 0;
            while i < 6 && raw >= scale * 1000 {
                scale *= 1000;
                i += 1;
            }
            let mut cents = (raw * 100 + scale / 2) / scale;
            if cents >= 100000 && i < 6 {
                cents = (cents + 500) / 1000;
                i += 1;
            }
            return format!("{}{}", decimal(cents, 100, false), suffix[i]);
        }
        decimal(raw, scale, self.numbers == 1)
    }
    pub fn fluid_key(&self, form: &str) -> String {
        let unit = match (self.buckets, form == "flow", self.seconds) {
            (true, true, false) => "bucket.ticks",
            (true, _, _) => "bucket",
            (false, true, true) => "milli.seconds",
            _ => "milli",
        };
        let length = if self.long_names { "long" } else { "short" };
        format!("buildcraft.fluid.{form}.{unit}.{length}")
    }
    pub fn fluid_amount(&self, amount: i64, capacity: i64, tr: &dyn Fn(&str) -> String) -> String {
        if self.hide_fluid {
            return tr("buildcraft.value.hidden");
        }
        let cap = self.fluid_number(capacity.max(0) as u64);
        if amount <= 0 {
            return if capacity > 0 {
                tr(&self.fluid_key("empty")).replacen("%s", &cap, 1)
            } else {
                tr("buildcraft.fluid.empty")
            };
        }
        let form = if amount == capacity {
            "full"
        } else if capacity > 0 {
            "static.cap"
        } else {
            "static"
        };
        let number = self.fluid_number(amount as u64);
        tr(&self.fluid_key(form))
            .replace("%1$s", &number)
            .replacen("%s", &number, 1)
            .replacen("%s", &cap, 1)
    }
}

fn decimal(raw: u128, scale: u128, grouped: bool) -> String {
    let digits = (raw / scale).to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if grouped && i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    if raw % scale != 0 {
        let tail = (scale + raw % scale).to_string();
        out.push('.');
        out.push_str(tail[1..].trim_end_matches('0'));
    }
    out
}
