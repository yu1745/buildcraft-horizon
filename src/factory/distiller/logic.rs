//! Pure simulation of `TileDistiller_BC8`: battery ramp, recipe progress, cancellation escrow and
//! the saved fields. No Horizon type is used here.

pub const TANK_CAPACITY: u32 = 4_000;
pub const BATTERY_CAPACITY: i64 = 1_024_000_000;
pub const MAX_MJ_PER_TICK: i64 = 6_000_000;
pub const FULL_POWER_BUFFER_FRACTION: f64 = 0.5;
pub const AVERAGE_LENGTH: usize = 100;

pub const BATTERY_KEY: &str = "battery.stored";
pub const DISTILL_POWER_KEY: &str = "distillPower";
pub const RECIPE_KEY: &str = "distillRecipeKey";
pub const PENDING_REFUND_KEY: &str = "pendingPowerRefund";
pub const POWER_AVERAGE_KEY: &str = "powerAvg";

/// A read-only view of saved fields, so the codec below is exercised without Horizon's NBT.
pub trait SavedFields {
    fn i64(&self, key: &str) -> Option<i64>;
    fn string(&self, key: &str) -> Option<String>;
    fn i32_array(&self, key: &str) -> Option<Vec<i32>>;
}

pub trait SavedFieldsMut {
    fn set_i64(&mut self, key: &str, value: i64);
    fn set_string(&mut self, key: &str, value: &str);
    fn set_i32_array(&mut self, key: &str, value: &[i32]);
}

/// `BalanceConfig.rampedPower` with the same integer boundaries and overflow fallback.
pub fn ramped_power(max: i64, stored: i64, capacity: i64, full_fraction: f64) -> i64 {
    if max <= 0 {
        return 0;
    }
    let denominator = ((capacity as f64 * full_fraction) as i64).max(1);
    if stored >= denominator || max >= denominator.saturating_sub(stored) {
        return max;
    }
    let numerator = stored.saturating_add(max);
    if max <= i64::MAX / numerator.max(1) {
        max * numerator / denominator
    } else {
        (max as f64 * (numerator as f64 / denominator as f64)) as i64
    }
}

/// `BalanceConfig.scaleEnergy`: zero cost stays zero, another cost never rounds down to zero.
pub fn scale_energy(base: i64, multiplier: f64) -> i64 {
    if base <= 0 || multiplier == 1.0 {
        return base;
    }
    ((base as f64 * multiplier).round() as i64).max(1)
}

/// BCCE's `AverageLong(100)`: a ring whose current tick's pushed value is folded in by the next
/// `tick()`. The saved form is the same `i32` array of low/high words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AverageLong {
    data: Vec<i64>,
    pos: usize,
    average_raw: i64,
    tick_value: i64,
}

impl Default for AverageLong {
    fn default() -> Self {
        Self { data: vec![0; AVERAGE_LENGTH], pos: 0, average_raw: 0, tick_value: 0 }
    }
}

impl AverageLong {
    pub fn settled(&self) -> bool {
        self.data.iter().all(|value| *value == self.tick_value)
    }

    pub fn tick(&mut self) {
        self.pos = (self.pos + 1) % self.data.len();
        let old = self.data[self.pos];
        self.data[self.pos] = self.tick_value;
        self.tick_value = 0;
        self.average_raw = self.average_raw.saturating_sub(old).saturating_add(self.data[self.pos]);
    }

    pub fn push(&mut self, value: i64) {
        self.tick_value = self.tick_value.saturating_add(value);
    }

    pub fn average(&self) -> f64 {
        self.average_raw as f64 / self.data.len() as f64
    }

    pub fn average_long(&self) -> i64 {
        self.average_raw / self.data.len() as i64
    }

    fn runs(&self) -> Option<Vec<i32>> {
        let mut words = Vec::new();
        for run in self.data.chunk_by(|left, right| left == right) {
            if words.len() + 2 >= AVERAGE_LENGTH * 2 {
                return None;
            }
            words.extend([run.len() as i32, i32::try_from(run[0]).ok()?]);
        }
        Some(words)
    }

    fn from_runs(words: &[i32]) -> Option<Self> {
        let mut average = Self::default();
        let mut offset = 0;
        let mut pairs = words.chunks_exact(2);
        for pair in &mut pairs {
            let count = usize::try_from(pair[0]).ok()?;
            if count == 0 || count > AVERAGE_LENGTH - offset {
                return None;
            }
            let value = i64::from(pair[1]);
            average.data[offset..offset + count].fill(value);
            average.average_raw += value * count as i64;
            offset += count;
        }
        (offset == AVERAGE_LENGTH && pairs.remainder().is_empty()).then_some(average)
    }

    pub fn to_i32s(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.data.len() * 2);
        for value in &self.data {
            out.push((*value as u64 as u32) as i32);
            out.push(((*value as u64 >> 32) as u32) as i32);
        }
        out
    }

    pub fn from_i32s(words: &[i32]) -> Self {
        if words.len() < AVERAGE_LENGTH * 2 {
            return Self::default();
        }
        let mut out = Self::default();
        out.average_raw = 0;
        for index in 0..AVERAGE_LENGTH {
            let low = u32::from_ne_bytes(words[index * 2].to_ne_bytes()) as u64;
            let high = u32::from_ne_bytes(words[index * 2 + 1].to_ne_bytes()) as u64;
            let value = (low | (high << 32)) as i64;
            out.data[index] = value;
            out.average_raw = out.average_raw.saturating_add(value);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistillerState {
    pub battery: i64,
    pub distill_power: i64,
    pub recipe_key: String,
    pub pending_refund: i64,
    pub average: AverageLong,
}

impl Default for DistillerState {
    fn default() -> Self {
        Self {
            battery: 0,
            distill_power: 0,
            recipe_key: String::new(),
            pending_refund: 0,
            average: AverageLong::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TankView<'a> {
    pub fluid: Option<&'a str>,
    pub amount: u32,
    pub capacity: u32,
    pub components: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DistillJob<'a> {
    pub key: &'a str,
    pub input_fluid: &'a str,
    pub input_mb: u32,
    pub gas: Option<(&'a str, u32)>,
    pub liquid: Option<(&'a str, u32)>,
    pub power_required: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistillerResult {
    pub battery: i64,
    pub distill_power: i64,
    pub pending_refund: i64,
    pub recipe_key: String,
    pub input_after: u32,
    pub gas_after: u32,
    pub liquid_after: u32,
    pub active: bool,
    pub has_work: bool,
    pub completed: bool,
    pub pushed_to_average: i64,
    pub power_average: i64,
}

fn can_fill(tank: TankView<'_>, fluid: &str, amount: u32) -> bool {
    if amount == 0 {
        return true;
    }
    if tank.amount > 0 && tank.components {
        return false;
    }
    if tank.amount > 0 && tank.fluid != Some(fluid) {
        return false;
    }
    tank.amount.saturating_add(amount) <= tank.capacity
}

fn refund(state: &mut DistillerState, capacity: i64) {
    if state.pending_refund <= 0 {
        return;
    }
    let free = (capacity - state.battery).max(0);
    let returned = free.min(state.pending_refund);
    state.battery = state.battery.saturating_add(returned);
    state.pending_refund -= returned;
}

fn cancel_progress(state: &mut DistillerState) {
    if state.distill_power > 0 {
        state.pending_refund = state.pending_refund.saturating_add(state.distill_power);
        state.distill_power = 0;
    }
}

/// One server tick of `TileDistiller_BC8.update` after the host has resolved `job` from the input
/// tank's canonical fluid. All tank fluid ids passed here are canonical.
pub fn tick(
    state: &mut DistillerState,
    input: TankView<'_>,
    gas_out: TankView<'_>,
    liquid_out: TankView<'_>,
    job: Option<&DistillJob<'_>>,
    battery_capacity: i64,
    max_mj_per_tick: i64,
    full_power_fraction: f64,
    energy_cost_multiplier: f64,
) -> DistillerResult {
    state.battery = state.battery.clamp(0, battery_capacity.saturating_mul(2));
    state.distill_power = state.distill_power.max(0);
    state.pending_refund = state.pending_refund.max(0);
    state.average.tick();
    refund(state, battery_capacity);

    let active_key = job.map_or("", |job| job.key);
    let mut selected = job;
    if state.distill_power > 0 && active_key != state.recipe_key {
        cancel_progress(state);
        selected = None;
    }
    state.recipe_key = active_key.to_owned();

    let mut active = false;
    let mut has_work = false;
    let mut completed = false;
    let mut pushed = 0;
    let mut input_after = input.amount;
    let mut gas_after = gas_out.amount;
    let mut liquid_after = liquid_out.amount;

    if let Some(job) = selected {
        let can_extract = input.amount >= job.input_mb && input.fluid == Some(job.input_fluid);
        let gas = job.gas.unwrap_or(("", 0));
        let liquid = job.liquid.unwrap_or(("", 0));
        let can_fill_gas = can_fill(gas_out, gas.0, gas.1);
        let can_fill_liquid = can_fill(liquid_out, liquid.0, liquid.1);
        if can_extract && can_fill_gas && can_fill_liquid {
            has_work = true;
            let max = ramped_power(
                max_mj_per_tick,
                state.battery,
                battery_capacity,
                full_power_fraction,
            );
            let power = state.battery.min(max).max(0);
            state.battery -= power;
            state.average.push(max);
            pushed = max;
            state.distill_power = state.distill_power.saturating_add(power);
            active = power > 0;
            let required = scale_energy(job.power_required, energy_cost_multiplier);
            if state.distill_power >= required {
                active = true;
                state.distill_power -= required;
                input_after -= job.input_mb;
                if let Some((_, amount)) = job.gas {
                    gas_after = gas_after.saturating_add(amount);
                }
                if let Some((_, amount)) = job.liquid {
                    liquid_after = liquid_after.saturating_add(amount);
                }
                completed = true;
            }
        } else {
            cancel_progress(state);
            active = false;
        }
    } else {
        cancel_progress(state);
    }

    refund(state, battery_capacity);
    DistillerResult {
        battery: state.battery,
        distill_power: state.distill_power,
        pending_refund: state.pending_refund,
        recipe_key: state.recipe_key.clone(),
        input_after,
        gas_after,
        liquid_after,
        active,
        has_work,
        completed,
        pushed_to_average: pushed,
        power_average: state.average.average_long(),
    }
}

pub fn load_state(fields: &dyn SavedFields) -> DistillerState {
    let mut average = fields.i32_array("powerAvgRuns")
        .and_then(|words| AverageLong::from_runs(&words))
        .or_else(|| fields.i32_array(POWER_AVERAGE_KEY).map(|words| AverageLong::from_i32s(&words)))
        .unwrap_or_default();
    average.pos = fields.i64("powerAvgPos").unwrap_or(0).rem_euclid(AVERAGE_LENGTH as i64) as usize;
    average.tick_value = fields.i64("powerAvgPending").unwrap_or(0).max(0);
    #[cfg(test)]
    let capacity = BATTERY_CAPACITY;
    #[cfg(not(test))]
    let capacity = crate::config::get().distiller_battery;
    DistillerState {
        battery: fields
            .i64(BATTERY_KEY)
            .unwrap_or(0)
            .clamp(0, capacity.saturating_mul(2)),
        distill_power: fields.i64(DISTILL_POWER_KEY).unwrap_or(0).max(0),
        recipe_key: from_saved(&fields.string(RECIPE_KEY).unwrap_or_default()),
        pending_refund: fields.i64(PENDING_REFUND_KEY).unwrap_or(0).max(0),
        average,
    }
}

pub fn save_state(state: &DistillerState, fields: &mut dyn SavedFieldsMut) {
    fields.set_i64(BATTERY_KEY, state.battery);
    fields.set_i64(DISTILL_POWER_KEY, state.distill_power);
    fields.set_string(RECIPE_KEY, &state.recipe_key);
    fields.set_i64(PENDING_REFUND_KEY, state.pending_refund);
    if let Some(words) = state.average.runs() {
        fields.set_i32_array("powerAvgRuns", &words);
    } else {
        fields.set_i32_array(POWER_AVERAGE_KEY, &state.average.to_i32s());
    }
    fields.set_i64("powerAvgPos", state.average.pos as i64);
    fields.set_i64("powerAvgPending", state.average.tick_value);
}

pub fn from_saved(identity: &str) -> String {
    if identity.contains("|dynamic@") { String::new() } else { identity.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job<'a>(key: &'a str) -> DistillJob<'a> {
        DistillJob {
            key,
            input_fluid: "buildcraftenergy:oil",
            input_mb: 8,
            gas: Some(("buildcraftenergy:fuel_gaseous", 16)),
            liquid: Some(("buildcraftenergy:oil_heavy", 3)),
            power_required: 32_000_000,
        }
    }

    fn view<'a>(fluid: Option<&'a str>, amount: u32) -> TankView<'a> {
        TankView { fluid, amount, capacity: TANK_CAPACITY, components: false }
    }

    #[test]
    fn power_ramp_matches_the_balance_formula() {
        assert_eq!(ramped_power(0, 100, 1024, 0.5), 0);
        assert_eq!(ramped_power(6, 512, 1024, 0.5), 6);
        assert_eq!(ramped_power(6, 0, 1024, 0.5), 0);
        assert_eq!(ramped_power(6_000_000, 0, 1_024_000_000, 0.5), 70_312);
        assert_eq!(ramped_power(6_000_000, 510_000_000, 1_024_000_000, 0.5), 6_000_000);
        assert_eq!(ramped_power(6_000_000, 511_000_000, 1_024_000_000, 0.5), 6_000_000);
        assert_eq!(ramped_power(6_000_000, 400_000_000, 1_024_000_000, 0.5), 4_757_812);
        assert_eq!(scale_energy(0, 2.0), 0);
        assert_eq!(scale_energy(1, 0.1), 1);
        assert_eq!(scale_energy(32_000_000, 1.5), 48_000_000);
    }

    #[test]
    fn a_full_buffer_pays_and_transforms_inside_the_same_tick() {
        let mut state = DistillerState { battery: 1_024_000_000, ..Default::default() };
        let cheap = DistillJob { power_required: 5_000_000, ..job("r") };
        let result = tick(
            &mut state,
            view(Some("buildcraftenergy:oil"), 8),
            view(None, 0),
            view(None, 0),
            Some(&cheap),
            BATTERY_CAPACITY,
            MAX_MJ_PER_TICK,
            FULL_POWER_BUFFER_FRACTION,
            1.0,
        );
        assert!(result.has_work && result.active && result.completed);
        assert_eq!(result.input_after, 0);
        assert_eq!(result.gas_after, 16);
        assert_eq!(result.liquid_after, 3);
        assert_eq!(result.battery, 1_024_000_000 - 6_000_000);
        assert_eq!(result.distill_power, 6_000_000 - 5_000_000);
    }

    #[test]
    fn energy_is_conserved_across_several_ticks() {
        let mut state = DistillerState { battery: 512_000_000, ..Default::default() };
        let mut input = 8;
        for tick_index in 0..20 {
            let result = tick(
                &mut state,
                view(Some("buildcraftenergy:oil"), input),
                view(None, 0),
                view(None, 0),
                Some(&job("r")),
                BATTERY_CAPACITY,
                MAX_MJ_PER_TICK,
                FULL_POWER_BUFFER_FRACTION,
                1.0,
            );
            if result.completed {
                input = result.input_after;
                assert_eq!(tick_index + 1, 6, "32 MJ at the ramp needs six ticks");
                break;
            }
        }
        assert_eq!(input, 0);
        let total = state.battery + state.distill_power + state.pending_refund;
        assert_eq!(total, 512_000_000 - 32_000_000, "all supplied power was spent or returned");
    }

    #[test]
    fn changing_recipe_refunds_escrow_before_new_work() {
        let mut state = DistillerState { battery: 1_000_000, ..Default::default() };
        let first = tick(
            &mut state,
            view(Some("buildcraftenergy:oil"), 8),
            view(None, 0),
            view(None, 0),
            Some(&job("first")),
            BATTERY_CAPACITY,
            MAX_MJ_PER_TICK,
            FULL_POWER_BUFFER_FRACTION,
            1.0,
        );
        assert_eq!(first.distill_power, 82_031);
        let mut other = job("second");
        other.power_required = 1_000_000;
        // The first tick after a recipe change cancels and does no new work.
        let changed = tick(
            &mut state,
            view(Some("buildcraftenergy:oil"), 8),
            view(None, 0),
            view(None, 0),
            Some(&other),
            BATTERY_CAPACITY,
            MAX_MJ_PER_TICK,
            FULL_POWER_BUFFER_FRACTION,
            1.0,
        );
        assert!(!changed.completed);
        assert_eq!(changed.battery, 1_000_000);
        assert_eq!(changed.distill_power, 0);
        assert_eq!(changed.pending_refund, 0);
        assert_eq!(changed.recipe_key, "second");
    }

    #[test]
    fn blocked_outputs_cancel_and_a_full_battery_keeps_the_refund_as_escrow() {
        let mut state = DistillerState {
            battery: BATTERY_CAPACITY,
            distill_power: 100,
            pending_refund: 0,
            recipe_key: "r".to_owned(),
            ..Default::default()
        };
        let result = tick(
            &mut state,
            view(Some("buildcraftenergy:oil"), 8),
            view(Some("buildcraftenergy:fuel_gaseous"), TANK_CAPACITY),
            view(None, 0),
            Some(&job("r")),
            BATTERY_CAPACITY,
            MAX_MJ_PER_TICK,
            FULL_POWER_BUFFER_FRACTION,
            1.0,
        );
        assert!(!result.has_work && !result.completed);
        assert_eq!(result.distill_power, 0);
        assert_eq!(result.pending_refund, 100, "no room in a full battery");
        assert_eq!(result.battery, BATTERY_CAPACITY);
        // Once a tick's work opens room, the escrow is returned before the tick ends.
        let mut next = job("r");
        next.gas = None;
        next.liquid = Some(("buildcraftenergy:oil_heavy", 1));
        next.power_required = 32_000_000;
        let result = tick(
            &mut state,
            view(Some("buildcraftenergy:oil"), 8),
            view(None, 0),
            view(None, 0),
            Some(&next),
            BATTERY_CAPACITY,
            MAX_MJ_PER_TICK,
            FULL_POWER_BUFFER_FRACTION,
            1.0,
        );
        assert_eq!(result.pending_refund, 0);
        assert_eq!(result.battery, BATTERY_CAPACITY - 6_000_000 + 100);
    }

    #[test]
    fn average_and_save_fields_round_trip() {
        let mut avg = AverageLong::default();
        for tick_index in 0..100 {
            avg.push(i64::from(tick_index));
            avg.tick();
        }
        assert_eq!(avg.average_long(), 49);
        let restored = AverageLong::from_i32s(&avg.to_i32s());
        assert_eq!(restored.average_long(), 49);
        assert_eq!(restored.to_i32s(), avg.to_i32s());

        #[derive(Default)]
        struct Map {
            ints: std::collections::BTreeMap<String, i64>,
            strings: std::collections::BTreeMap<String, String>,
            arrays: std::collections::BTreeMap<String, Vec<i32>>,
        }
        impl SavedFields for Map {
            fn i64(&self, key: &str) -> Option<i64> {
                self.ints.get(key).copied()
            }
            fn string(&self, key: &str) -> Option<String> {
                self.strings.get(key).cloned()
            }
            fn i32_array(&self, key: &str) -> Option<Vec<i32>> {
                self.arrays.get(key).cloned()
            }
        }
        impl SavedFieldsMut for Map {
            fn set_i64(&mut self, key: &str, value: i64) {
                self.ints.insert(key.to_owned(), value);
            }
            fn set_string(&mut self, key: &str, value: &str) {
                self.strings.insert(key.to_owned(), value.to_owned());
            }
            fn set_i32_array(&mut self, key: &str, value: &[i32]) {
                self.arrays.insert(key.to_owned(), value.to_vec());
            }
        }
        let state = DistillerState {
            battery: 123,
            distill_power: 456,
            recipe_key: "id|dynamic@1".to_owned(),
            pending_refund: 789,
            average: avg,
        };
        let mut map = Map::default();
        save_state(&state, &mut map);
        let loaded = load_state(&map);
        assert_eq!(loaded.battery, 123);
        assert_eq!(loaded.distill_power, 456);
        assert_eq!(loaded.pending_refund, 789);
        assert_eq!(loaded.recipe_key, "", "dynamic identities are cleared on load");
        assert_eq!(loaded.average.to_i32s(), state.average.to_i32s());
        assert!(map.arrays.contains_key(POWER_AVERAGE_KEY));
        let mut steady = DistillerState::default();
        for _ in 0..73 {
            steady.average.tick();
            steady.average.push(MAX_MJ_PER_TICK);
        }
        let mut compact = Map::default();
        save_state(&steady, &mut compact);
        assert_eq!(compact.arrays["powerAvgRuns"].len(), 6);
        assert_eq!(load_state(&compact), steady);
        assert!(AverageLong::from_runs(&[101, 2]).is_none());
        assert!(AverageLong::from_runs(&[100, 2, 1]).is_none());
    }
}
