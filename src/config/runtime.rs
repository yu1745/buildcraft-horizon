//! 一次性将已校验的字符串编译为供模拟和绘制使用的数值。
use super::model::*;
use std::cell::Cell;
#[derive(Clone, Copy)]
pub struct Runtime {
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
thread_local! {static ACTIVE:Cell<Runtime>=Cell::new(Runtime::from(&defaults()));}
pub fn get() -> Runtime {
    ACTIVE.get()
}
pub(super) fn publish(v: &Values) {
    ACTIVE.set(Runtime::from(v));
}
