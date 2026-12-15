//! The pure half of the power pipes: BCCE's `PipeFlowPower` and `PipeFlowForgeEnergy`
//! arithmetic, sections, allocation, loss, limits, display averages, the deterministic
//! one-pipe-a-tick tick, and the shape of the saved buffers. Nothing here names a Horizon type,
//! so `tests/powerpipe.rs` checks the numbers on the host.
//!
//! MJ amounts are microMJ (`i64`); FE amounts are whole FE (`i32`). The two share the six-face
//! layout, the sequential `WeightedAllocation` and the display average, but keep their own
//! buffering, loss and request rules, as BCCE does.
#![allow(dead_code)]

use std::fmt;

/// A pipe has six face sections and no centre section.
pub const FACES: usize = 6;
/// `MjAmount.MICRO_MJ_PER_MJ`.
pub const MICRO: i64 = 1_000_000;
/// BCCE's default 1 MJ = 10 FE.
pub const MICRO_PER_FE: i64 = MICRO / 10;
/// `PipeBehaviourLimiter.MAX_SHIFT`; 6 disables the pipe.
pub const MAX_SHIFT: u8 = 6;
/// `PipeEnergyLoss.SCALE`.
pub const SCALE: i64 = 1_000_000;
/// `AverageInt`'s sample count for the power display.
pub const AVERAGE_TICKS: usize = 10;
/// `PipeFlowPower.NET_POWER_AMOUNTS` and `PipeFlowForgeEnergy.NET_POWER_AMOUNTS`.
pub const NET_POWER_AMOUNTS: u8 = 2;

/// Direction steps in `Direction` order (down, up, north, south, west, east).
pub const NORMAL: [[i32; 3]; FACES] =
    [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
pub const AXIS_STEP: [i32; FACES] = [-1, 1, -1, 1, -1, 1];
pub const SIDES: [&str; FACES] = ["down", "up", "north", "south", "west", "east"];
/// `EnumFlow`'s values: BCCE's `IN(-1)`, `STATIONARY(0)`, `OUT(1)`.
pub const FLOW_IN: i8 = -1;
pub const FLOW_STATIONARY: i8 = 0;
pub const FLOW_OUT: i8 = 1;

pub fn opposite(side: usize) -> usize {
    side ^ 1
}

pub fn axis_of(side: usize) -> usize {
    match side {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 0,
    }
}

pub fn offset(pos: [i32; 3], side: usize) -> [i32; 3] {
    std::array::from_fn(|axis| pos[axis] + NORMAL[side][axis])
}

/// The four-family connection layer of BCCE's power pipe behaviours (`PipeBehaviourWoodPower`,
/// `Cobble`, `Stone`, `Quartz`, and the open behaviours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Open,
    Wood,
    Stone,
    Cobble,
    Quartz,
}

pub fn connects(a: Family, b: Family) -> bool {
    match (a, b) {
        (Family::Wood, Family::Wood) => false,
        (Family::Stone, Family::Stone)
        | (Family::Cobble, Family::Cobble)
        | (Family::Quartz, Family::Quartz) => true,
        (Family::Stone | Family::Cobble | Family::Quartz, Family::Stone | Family::Cobble | Family::Quartz) => false,
        _ => true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Mj,
    Fe,
}

/// One of the eighteen power pipes, as `BCTransportConfig.reloadConfig` and
/// `PipeEnergyLoss.resistancePpm` define it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub name: &'static str,
    pub medium: Medium,
    pub family: Family,
    /// MicroMJ a tick for MJ, whole FE a tick for FE.
    pub base_rate: i64,
    pub resistance_ppm: i64,
    /// `PipeBehaviourWoodPower`: a receiver and an active extractor.
    pub extracts: bool,
    /// `PipeBehaviourLimiter`: the wrench's seven limits scale `maxPower`.
    pub limiter: bool,
}

const fn p(
    name: &'static str,
    medium: Medium,
    family: Family,
    base_rate: i64,
    resistance_ppm: i64,
    extracts: bool,
    limiter: bool,
) -> Params {
    Params { name, medium, family, base_rate, resistance_ppm, extracts, limiter }
}

pub const PARAMS: [Params; 18] = [
    p("wood_power", Medium::Mj, Family::Wood, 16_000_000, 5_000, true, false),
    p("cobblestone_power", Medium::Mj, Family::Cobble, 4_000_000, 20_000, false, false),
    p("stone_power", Medium::Mj, Family::Stone, 8_000_000, 10_000, false, false),
    p("sandstone_power", Medium::Mj, Family::Open, 16_000_000, 10_000, false, false),
    p("quartz_power", Medium::Mj, Family::Quartz, 32_000_000, 5_000, false, false),
    p("iron_power", Medium::Mj, Family::Open, 32_000_000, 5_000, false, true),
    p("gold_power", Medium::Mj, Family::Open, 64_000_000, 2_500, false, false),
    p("diamond_power", Medium::Mj, Family::Open, 256_000_000, 1_000, false, true),
    p("diamond_wood_power", Medium::Mj, Family::Wood, 256_000_000, 1_000, true, false),
    p("wood_fe", Medium::Fe, Family::Wood, 160, 5_000, true, false),
    p("cobblestone_fe", Medium::Fe, Family::Cobble, 40, 20_000, false, false),
    p("stone_fe", Medium::Fe, Family::Stone, 80, 10_000, false, false),
    p("sandstone_fe", Medium::Fe, Family::Open, 160, 10_000, false, false),
    p("quartz_fe", Medium::Fe, Family::Quartz, 320, 5_000, false, false),
    p("iron_fe", Medium::Fe, Family::Open, 320, 5_000, false, true),
    p("gold_fe", Medium::Fe, Family::Open, 1_280, 2_500, false, false),
    p("diamond_fe", Medium::Fe, Family::Open, 2_560, 1_000, false, true),
    p("diamond_wood_fe", Medium::Fe, Family::Wood, 2_560, 1_000, true, false),
];

pub fn params_named(name: &str) -> Option<&'static Params> {
    let name = canonical_kind(name);
    PARAMS.iter().find(|params| params.name == name)
}

/// BCCE's legacy `*_rf` ids are read aliases for the canonical `*_fe` definitions. No new
/// definition or item is registered under an alias.
pub fn canonical_kind(name: &str) -> &str {
    match name {
        "wood_rf" => "wood_fe",
        "cobblestone_rf" => "cobblestone_fe",
        "stone_rf" => "stone_fe",
        "sandstone_rf" => "sandstone_fe",
        "quartz_rf" => "quartz_fe",
        "iron_rf" => "iron_fe",
        "gold_rf" => "gold_fe",
        "diamond_rf" => "diamond_fe",
        "diamond_wood_rf" => "diamond_wood_fe",
        other => other,
    }
}

pub fn connects_kinds(a: &str, b: &str) -> bool {
    let (Some(a), Some(b)) = (params_named(a), params_named(b)) else {
        return false;
    };
    a.medium == b.medium && connects(a.family, b.family)
}

// ---------------------------------------------------------------------------------------
// Shared arithmetic
// ---------------------------------------------------------------------------------------

pub fn saturating_add_i64(a: i64, b: i64) -> i64 {
    if b <= 0 {
        a
    } else {
        a.saturating_add(b)
    }
}

pub fn saturating_add_i32(a: i32, b: i32) -> i32 {
    if b <= 0 {
        a
    } else {
        a.saturating_add(b)
    }
}

/// `EnergyMath.applyResistance`: `max(1, input * (scale - resistance) / scale)`.
pub fn apply_resistance(input: i64, resistance: i64, scale: i64) -> i64 {
    if input <= 0 || scale <= 0 {
        return 0;
    }
    if resistance <= 0 {
        return input;
    }
    if resistance >= scale {
        return 0;
    }
    let retained = (scale - resistance) as i128;
    let product = (input as i128).saturating_mul(retained);
    let value = product / (scale as i128);
    (value.max(1)).min(i64::MAX as i128) as i64
}

/// `EnergyMath.inputForDelivered`: `min(maxInput, ceil(delivered * scale / (scale - r)))`.
pub fn input_for_delivered(delivered: i64, max_input: i64, resistance: i64, scale: i64) -> i64 {
    if delivered <= 0 || max_input <= 0 || scale <= 0 {
        return 0;
    }
    if resistance <= 0 {
        return delivered.min(max_input);
    }
    let retained = scale - resistance;
    if retained <= 0 {
        return max_input;
    }
    let numerator = (delivered as i128).saturating_mul(scale as i128);
    let required = (numerator + retained as i128 - 1) / retained as i128;
    required.min(max_input as i128) as i64
}

/// `PipeEnergyLoss.delivered`: whole FE after the fractional loss is taken.
pub fn fe_delivered(input: i32, resistance: i32, remainder: i32) -> i32 {
    if input <= 0 {
        return 0;
    }
    if resistance <= 0 {
        return input;
    }
    let lost = ((i64::from(input) * i64::from(resistance) + i64::from(remainder)) / SCALE) as i32;
    input - lost
}

/// `PipeEnergyLoss.inputForDelivered`: the smallest input that delivers `delivered` with the
/// current fractional remainder.
pub fn fe_input_for_delivered(delivered: i32, maximum: i32, resistance: i32, remainder: i32) -> i32 {
    if delivered <= 0 || maximum <= 0 {
        return 0;
    }
    if resistance <= 0 {
        return delivered.min(maximum);
    }
    if resistance >= SCALE as i32 {
        return maximum;
    }
    let retained = i64::from(SCALE as i32) - i64::from(resistance);
    let required = ((i64::from(delivered) - 1) * SCALE + i64::from(remainder)) / retained + 1;
    required.min(i64::from(maximum)) as i32
}

/// `PipeEnergyLoss.grossDemand`: the rounded-up input for requests and allocation caps.
pub fn fe_gross_demand(delivered: i32, maximum: i32, resistance: i32) -> i32 {
    if delivered <= 0 || maximum <= 0 {
        return 0;
    }
    if resistance <= 0 {
        return delivered.min(maximum);
    }
    if resistance >= SCALE as i32 {
        return maximum;
    }
    let retained = i64::from(SCALE as i32) - i64::from(resistance);
    let required = (i64::from(delivered) * SCALE + retained - 1) / retained;
    required.min(i64::from(maximum)) as i32
}

/// `PipeEnergyLoss.remainderAfter`: only called when an input was actually debited.
pub fn fe_remainder_after(input: i32, resistance: i32, remainder: i32) -> i32 {
    if input <= 0 || resistance <= 0 {
        return remainder;
    }
    (((i64::from(input) * i64::from(resistance) + i64::from(remainder)) % SCALE) as i32).clamp(0, 999_999)
}

pub fn sanitize_remainder(remainder: i32) -> i32 {
    remainder.clamp(0, 999_999)
}

/// `WeightedAllocation`: sequential proportional allocation, integer arithmetic with an exact
/// denominator. The caller adds every eligible demand first, then visits the same entries in
/// allocation order. An entry's demand leaves the denominator even when its send is refused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeightedAllocation {
    remaining: u128,
}

impl WeightedAllocation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, demand: i64, weight: i64) {
        if demand <= 0 || weight <= 0 {
            return;
        }
        self.remaining = self.remaining.saturating_add((demand as u128).saturating_mul(weight as u128));
    }

    pub fn has_demand(&self) -> bool {
        self.remaining > 0
    }

    pub fn offer(&mut self, available: i64, demand: i64, weight: i64) -> i64 {
        if available <= 0 || demand <= 0 || weight <= 0 || self.remaining == 0 {
            return 0;
        }
        let term = (demand as u128).saturating_mul(weight as u128);
        let offered = if term == self.remaining {
            available as u128
        } else {
            (available as u128).saturating_mul(term) / self.remaining
        };
        self.remaining = self.remaining.saturating_sub(term);
        offered.min(available as u128) as i64
    }

    pub fn offer_int(&mut self, available: i32, demand: i64, weight: i64) -> i32 {
        self.offer(i64::from(available.max(0)), demand, weight).min(i32::MAX as i64) as i32
    }
}

/// BCCE's `AverageInt`: pushes accumulate into the current tick's sample; `tick` writes the
/// accumulated sample into a ten-entry ring. `getAverage` divides the ring's sum by ten,
/// including the zero entries left by an idle window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AverageInt {
    data: [i64; AVERAGE_TICKS],
    pos: usize,
    average_raw: i64,
    tick_value: i64,
    non_zero_samples: u32,
}

impl Default for AverageInt {
    fn default() -> Self {
        Self::new()
    }
}

impl AverageInt {
    pub const fn new() -> Self {
        Self { data: [0; AVERAGE_TICKS], pos: 0, average_raw: 0, tick_value: 0, non_zero_samples: 0 }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn average(&self) -> f64 {
        self.average_raw as f64 / AVERAGE_TICKS as f64
    }

    pub fn is_empty(&self) -> bool {
        self.non_zero_samples == 0 && self.tick_value == 0
    }

    pub fn push(&mut self, value: i64) {
        if value > 0 {
            self.tick_value = self.tick_value.saturating_add(value).min(i32::MAX as i64);
        }
    }

    pub fn tick(&mut self) {
        let value = self.tick_value;
        self.tick_value = 0;
        self.pos = (self.pos + 1) % AVERAGE_TICKS;
        let old = self.data[self.pos];
        self.data[self.pos] = value;
        if old == 0 && value != 0 {
            self.non_zero_samples += 1;
        } else if old != 0 && value == 0 {
            self.non_zero_samples -= 1;
        }
        self.average_raw = self.average_raw - old + value;
    }
}

/// `new BigDecimal(ppm, 4).stripTrailingZeros().toPlainString()`: 20000 -> `2`, 5000 -> `0.5`.
pub fn format_loss_ppm(ppm: i64) -> String {
    let value = ppm.max(0);
    let whole = value / 10_000;
    let mut fraction = format!("{:04}", value % 10_000);
    while fraction.ends_with('0') {
        fraction.pop();
    }
    if fraction.is_empty() { whole.to_string() } else { format!("{whole}.{fraction}") }
}

/// The next limit shift of a wrench click: 0 → 1 → … → 6 → 0.
pub fn next_shift(shift: u8) -> u8 {
    if shift >= MAX_SHIFT { 0 } else { shift + 1 }
}

/// The face texture index of a limiter pipe (`PipeBehaviourLimiter.getTextureIndex`):
/// `MAX_SHIFT - limitShift`, i.e. `_m128`, `_m64`, …, `_m0`.
pub fn limiter_texture_index(shift: u8) -> u8 {
    MAX_SHIFT.saturating_sub(shift.min(MAX_SHIFT))
}

/// The texture suffix number for a limiter shift: 0 → 128, 1 → 64, …, 5 → 4, 6 → 0.
pub fn limiter_texture_value(shift: u8) -> u32 {
    match shift.min(MAX_SHIFT) {
        0 => 128,
        1 => 64,
        2 => 32,
        3 => 16,
        4 => 8,
        5 => 4,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------------------
// MJ
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct MjSection {
    pub power_query: i64,
    pub next_power_query: i64,
    pub internal_power: i64,
    pub internal_next_power: i64,
    pub display_power: i32,
    pub display_flow: i8,
    pub average: AverageInt,
    pub debug_output: i64,
}

impl Default for MjSection {
    fn default() -> Self {
        Self {
            power_query: 0,
            next_power_query: 0,
            internal_power: 0,
            internal_next_power: 0,
            display_power: 0,
            display_flow: FLOW_STATIONARY,
            average: AverageInt::new(),
            debug_output: 0,
        }
    }
}

impl MjSection {
    pub fn has_pending_state(&self) -> bool {
        self.power_query != 0 || self.next_power_query != 0 || self.internal_power != 0 || self.internal_next_power != 0
    }

    fn step(&mut self, max_power: i64) {
        self.power_query = self.next_power_query.clamp(0, max_power);
        self.next_power_query = 0;
        let next = self.internal_power.clamp(0, max_power);
        self.internal_power = self.internal_next_power.clamp(0, max_power);
        self.internal_next_power = next;
    }

    pub fn can_receive(&self, receiver: bool, disabled: bool) -> bool {
        receiver && !disabled
    }
}

#[derive(Clone, Debug)]
pub struct MjPipe {
    pub params: &'static Params,
    pub is_receiver: bool,
    pub limit_shift: u8,
    pub max_power: i64,
    pub disabled: bool,
    pub loss_enabled: bool,
    pub current_time: Option<i64>,
    pub sections: [MjSection; FACES],
    pub network_update_pending: bool,
    pub last_mark: i64,
    pub send_delay: u32,
    pub rng: u32,
    pub last_observed_flow: [i8; FACES],
    pub last_observed_power: [i32; FACES],
}

impl MjPipe {
    pub fn new(params: &'static Params) -> Self {
        let mut pipe = Self {
            params,
            is_receiver: params.extracts,
            limit_shift: 0,
            max_power: params.base_rate,
            disabled: false,
            loss_enabled: false,
            current_time: None,
            sections: std::array::from_fn(|_| MjSection::default()),
            network_update_pending: false,
            last_mark: i64::MIN,
            send_delay: 0,
            rng: 0x9e37_79b9,
            last_observed_flow: [FLOW_STATIONARY; FACES],
            last_observed_power: [0; FACES],
        };
        pipe.reconfigure();
        pipe
    }

    pub fn reconfigure(&mut self) {
        let shift = self.limit_shift.min(MAX_SHIFT);
        if shift == MAX_SHIFT {
            self.max_power = self.params.base_rate;
            self.disabled = true;
        } else {
            self.max_power = self.params.base_rate >> shift;
            self.disabled = false;
        }
    }

    pub fn set_limit_shift(&mut self, shift: u8) {
        self.limit_shift = shift.min(MAX_SHIFT);
        self.reconfigure();
    }

    pub fn set_loss_enabled(&mut self, enabled: bool) {
        self.loss_enabled = enabled;
    }

    pub fn effective_resistance(&self) -> i64 {
        if self.loss_enabled { self.params.resistance_ppm } else { 0 }
    }

    pub fn gross_for_loss(&self, delivered: i64) -> i64 {
        input_for_delivered(delivered, self.max_power, self.effective_resistance(), SCALE)
    }

    pub fn apply_resistance(&self, input: i64) -> i64 {
        apply_resistance(input, self.effective_resistance(), SCALE)
    }

    pub fn step(&mut self, now: i64) {
        if self.current_time == Some(now) {
            return;
        }
        self.current_time = Some(now);
        let max_power = self.max_power;
        for section in &mut self.sections {
            if section.has_pending_state() {
                section.step(max_power);
            }
        }
    }

    fn effective_query(&self, face: usize, now: i64) -> i64 {
        if self.current_time == Some(now) {
            self.sections[face].power_query
        } else {
            self.sections[face].next_power_query
        }
    }

    fn effective_pending_power(&self, face: usize, now: i64) -> i64 {
        if self.current_time == Some(now) {
            self.sections[face].internal_next_power
        } else {
            self.sections[face].internal_power
        }
    }

    /// `PipeFlowPower.getPowerRequested(side)`: the other five faces' live requests, grossed up
    /// for the pipe's own resistance. It does not cap the sum before grossing; the gross cap is
    /// `maxPower`, as in `EnergyMath.inputForDelivered`.
    pub fn get_power_requested(&self, side: Option<usize>, now: i64) -> i64 {
        if self.disabled {
            return 0;
        }
        let mut requested = 0i64;
        for face in 0..FACES {
            if side.is_none_or(|excluded| excluded != face) {
                requested = saturating_add_i64(requested, self.effective_query(face, now));
            }
        }
        self.gross_for_loss(requested)
    }

    pub fn receive_power_internal(&mut self, face: usize, sent: i64) -> i64 {
        if self.disabled || sent <= 0 {
            return sent;
        }
        let section = &mut self.sections[face];
        let free = (self.max_power - section.internal_next_power).max(0);
        let accepted = sent.min(free);
        section.internal_next_power += accepted;
        sent - accepted
    }

    /// `Section.receivePower` (MJ, an external MJ receiver) converted to "how much was accepted".
    /// It asks for the other five faces' requests and the free buffer room, both before and
    /// after the lazy step, exactly as BCCE does.
    pub fn external_receive(&mut self, now: i64, side: usize, offered: i64, simulate: bool) -> i64 {
        if !self.is_receiver || self.disabled || offered <= 0 {
            return 0;
        }
        let requested = self.max_power.min(self.get_power_requested(Some(side), now));
        let free = (self.max_power - self.effective_pending_power(side, now)).max(0);
        let mut accepted = offered.min(requested.min(free));
        if simulate {
            return accepted;
        }
        self.step(now);
        let requested = self.max_power.min(self.get_power_requested(Some(side), now));
        let free = (self.max_power - self.sections[side].internal_next_power).max(0);
        accepted = offered.min(requested.min(free));
        if accepted <= 0 {
            return 0;
        }
        let leftover = self.receive_power_internal(side, accepted);
        accepted - leftover
    }

    pub fn request_power(&mut self, now: i64, from: usize, amount: i64) {
        if self.disabled || amount <= 0 {
            return;
        }
        self.step(now);
        let section = &mut self.sections[from];
        section.next_power_query = self.max_power.min(saturating_add_i64(section.next_power_query, amount));
    }

    /// `propagatePowerRequests`' transfer queries: the other five faces' current queries for each
    /// connected face, capped to `maxPower` and grossed for loss. `connected` is the pipe's six
    /// joined faces; an unjoined face gets zero.
    pub fn transfer_queries(&self, connected: u8) -> [i64; FACES] {
        if self.disabled {
            return [0; FACES];
        }
        let mut total = 0i64;
        for section in &self.sections {
            total = saturating_add_i64(total, section.power_query);
        }
        if total <= 0 {
            return [0; FACES];
        }
        let mut queries = [0i64; FACES];
        for face in 0..FACES {
            if connected >> face & 1 == 0 {
                continue;
            }
            let query = if total == i64::MAX {
                let mut sum = 0i64;
                for (other, section) in self.sections.iter().enumerate() {
                    if other != face {
                        sum = self.max_power.min(saturating_add_i64(sum, section.power_query));
                    }
                }
                sum
            } else {
                (total - self.sections[face].power_query).clamp(0, self.max_power)
            };
            queries[face] = self.gross_for_loss(query);
        }
        queries
    }

    /// What `tryExtractPower` would ask a passive provider on `face` for.
    pub fn extract_request(&mut self, now: i64, face: usize, max_extracted: i64) -> i64 {
        if !self.is_receiver || self.disabled || max_extracted <= 0 {
            return 0;
        }
        self.step(now);
        let free = (self.max_power - self.sections[face].internal_next_power).max(0);
        let requested = max_extracted.min(self.max_power).min(self.get_power_requested(Some(face), now)).min(free);
        requested.max(0)
    }

    pub fn receive_extracted(&mut self, now: i64, face: usize, extracted: i64) -> i64 {
        self.step(now);
        let leftover = self.receive_power_internal(face, extracted.max(0));
        (extracted.max(0) - leftover).max(0)
    }

    /// One pipe's part of `distributePower`. `send(face, offered_after_loss)` pushes out of
    /// `face` and returns how much the recipient actually took (0 when nothing took it).
    pub fn distribute_power(&mut self, mut send: impl FnMut(usize, i64) -> i64) {
        for input_face in 0..FACES {
            if self.sections[input_face].internal_power <= 0 {
                continue;
            }
            let mut candidates = 0u8;
            for output_face in 0..FACES {
                if output_face != input_face && self.sections[output_face].power_query > 0 {
                    candidates |= 1 << output_face;
                }
            }
            if candidates == 0 {
                continue;
            }
            let mut allocation = WeightedAllocation::new();
            for output_face in 0..FACES {
                if candidates >> output_face & 1 != 0 {
                    allocation.add(self.sections[output_face].power_query, 1);
                }
            }
            if !allocation.has_demand() {
                continue;
            }
            for output_face in 0..FACES {
                if candidates >> output_face & 1 == 0 {
                    continue;
                }
                let demand = self.sections[output_face].power_query;
                if demand <= 0 || self.sections[input_face].internal_power <= 0 {
                    continue;
                }
                let offered_input = allocation
                    .offer(self.sections[input_face].internal_power, demand, 1)
                    .min(self.gross_for_loss(demand));
                let offered_after_loss = self.apply_resistance(offered_input);
                if offered_after_loss <= 0 {
                    continue;
                }
                let delivered = send(output_face, offered_after_loss).clamp(0, offered_after_loss);
                let consumed = if delivered == offered_after_loss {
                    offered_input
                } else {
                    input_for_delivered(
                        delivered,
                        offered_input,
                        self.effective_resistance(),
                        SCALE,
                    )
                };
                if consumed <= 0 {
                    continue;
                }
                self.sections[input_face].internal_power -= consumed;
                self.sections[output_face].debug_output =
                    saturating_add_i64(self.sections[output_face].debug_output, delivered);
                self.sections[input_face].average.push(consumed.min(i32::MAX as i64));
                self.sections[output_face].average.push(delivered.min(i32::MAX as i64));
                self.sections[input_face].display_flow = FLOW_OUT;
                self.sections[output_face].display_flow = FLOW_IN;
            }
        }
    }

    pub fn update_power_display(&mut self) {
        for section in &mut self.sections {
            if section.average.is_empty() && section.display_power == 0 {
                continue;
            }
            section.average.tick();
            let normalized = if self.max_power > 0 {
                (section.average.average() / self.max_power as f64).max(0.0)
            } else {
                0.0
            };
            section.display_power = (normalized.sqrt() * MICRO as f64) as i32;
        }
    }

    pub fn is_idle(&self) -> bool {
        if self.network_update_pending {
            return false;
        }
        for (index, section) in self.sections.iter().enumerate() {
            if section.has_pending_state()
                || !section.average.is_empty()
                || section.display_power != 0
                || self.last_observed_power[index] != 0
                || self.last_observed_flow[index] != section.display_flow
            {
                return false;
            }
        }
        true
    }

    fn mark_time_if_delay(&mut self, now: i64) -> bool {
        if now < self.last_mark {
            self.last_mark = now;
            return false;
        }
        #[cfg(test)]
        let factor = 10;
        #[cfg(not(test))]
        let factor = crate::config::get().update_factor;
        let delay = i64::from(factor) + i64::from(self.send_delay);
        if self.last_mark == i64::MIN || self.last_mark.saturating_add(delay) <= now {
            self.last_mark = now;
            self.rng = self.rng.rotate_left(7);
            self.send_delay = self.rng % 2;
            true
        } else {
            false
        }
    }

    /// `syncPowerDisplay`: observe changes and send when the `SafeTimeTracker(10, 2)` allows.
    /// Returns true when this tick should send the pipe's display payload.
    pub fn sync_network(&mut self, now: i64) -> bool {
        let mut changed = false;
        for (index, section) in self.sections.iter().enumerate() {
            if self.last_observed_flow[index] != section.display_flow
                || self.last_observed_power[index] != section.display_power
            {
                changed = true;
            }
            self.last_observed_flow[index] = section.display_flow;
            self.last_observed_power[index] = section.display_power;
        }
        if changed {
            self.network_update_pending = true;
        }
        if self.network_update_pending && self.mark_time_if_delay(now) {
            self.network_update_pending = false;
            true
        } else {
            false
        }
    }

    pub fn saved(&self) -> SavedMj {
        SavedMj {
            is_receiver: self.is_receiver,
            buffers: std::array::from_fn(|index| {
                (
                    self.sections[index].internal_power.max(0),
                    self.sections[index].internal_next_power.max(0),
                )
            }),
        }
    }

    pub fn apply_saved(&mut self, saved: &SavedMj) {
        self.is_receiver = saved.is_receiver;
        for (section, (power, next)) in self.sections.iter_mut().zip(saved.buffers) {
            section.internal_power = power.max(0);
            section.internal_next_power = next.max(0);
        }
    }
}

// ---------------------------------------------------------------------------------------
// Forge Energy
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct FeSection {
    pub power_query: i32,
    pub next_power_query: i32,
    pub internal_power: i32,
    pub internal_next_power: i32,
    pub display_power: i32,
    pub display_flow: i8,
    pub average: AverageInt,
    pub debug_output: i32,
}

impl Default for FeSection {
    fn default() -> Self {
        Self {
            power_query: 0,
            next_power_query: 0,
            internal_power: 0,
            internal_next_power: 0,
            display_power: 0,
            display_flow: FLOW_STATIONARY,
            average: AverageInt::new(),
            debug_output: 0,
        }
    }
}

impl FeSection {
    pub fn has_pending_state(&self) -> bool {
        self.power_query != 0 || self.next_power_query != 0 || self.internal_power != 0 || self.internal_next_power != 0
    }

    fn step(&mut self, max_power: i32) {
        self.power_query = self.next_power_query.clamp(0, max_power);
        self.next_power_query = 0;
        self.internal_power = saturating_add_i32(self.internal_power.max(0), self.internal_next_power.max(0)).min(max_power);
        self.internal_next_power = 0;
    }
}

#[derive(Clone, Debug)]
pub struct FePipe {
    pub params: &'static Params,
    pub is_receiver: bool,
    pub limit_shift: u8,
    pub max_power: i32,
    pub disabled: bool,
    pub loss_enabled: bool,
    pub loss_remainder: i32,
    pub current_time: Option<i64>,
    pub sections: [FeSection; FACES],
    pub network_update_pending: bool,
    pub last_mark: i64,
    pub send_delay: u32,
    pub rng: u32,
    pub last_observed_flow: [i8; FACES],
    pub last_observed_power: [i32; FACES],
}

impl FePipe {
    pub fn new(params: &'static Params) -> Self {
        let mut pipe = Self {
            params,
            is_receiver: params.extracts,
            limit_shift: 0,
            max_power: params.base_rate as i32,
            disabled: false,
            loss_enabled: false,
            loss_remainder: 0,
            current_time: None,
            sections: std::array::from_fn(|_| FeSection::default()),
            network_update_pending: false,
            last_mark: i64::MIN,
            send_delay: 0,
            rng: 0x85eb_ca6b,
            last_observed_flow: [FLOW_STATIONARY; FACES],
            last_observed_power: [0; FACES],
        };
        pipe.reconfigure();
        pipe
    }

    pub fn reconfigure(&mut self) {
        let shift = self.limit_shift.min(MAX_SHIFT);
        #[cfg(test)]
        let rate = self.params.base_rate as i32;
        #[cfg(not(test))]
        let rate = (self.params.base_rate / 40 * crate::config::get().fe_rate) as i32;
        if shift == MAX_SHIFT {
            self.max_power = rate;
            self.disabled = true;
        } else {
            self.max_power = rate >> shift;
            self.disabled = false;
        }
    }

    pub fn set_limit_shift(&mut self, shift: u8) {
        self.limit_shift = shift.min(MAX_SHIFT);
        self.reconfigure();
    }

    pub fn set_loss_enabled(&mut self, enabled: bool) {
        self.loss_enabled = enabled;
    }

    pub fn effective_resistance(&self) -> i32 {
        if self.loss_enabled { self.params.resistance_ppm as i32 } else { 0 }
    }

    pub fn gross_for_loss(&self, delivered: i32) -> i32 {
        fe_gross_demand(delivered, self.max_power, self.effective_resistance())
    }

    pub fn step(&mut self, now: i64) {
        if self.current_time == Some(now) {
            return;
        }
        self.current_time = Some(now);
        let max_power = self.max_power;
        for section in &mut self.sections {
            if section.has_pending_state() {
                section.step(max_power);
            }
        }
    }

    fn effective_query(&self, face: usize, now: i64) -> i32 {
        if self.current_time == Some(now) {
            self.sections[face].power_query
        } else {
            self.sections[face].next_power_query
        }
    }

    pub fn get_power_requested(&self, side: Option<usize>, now: i64) -> i32 {
        if self.disabled {
            return 0;
        }
        let mut requested = 0i32;
        for face in 0..FACES {
            if side.is_none_or(|excluded| excluded != face) {
                requested = saturating_add_i32(requested, self.effective_query(face, now));
            }
        }
        self.gross_for_loss(requested)
    }

    fn receive_power_internal_at(&mut self, now: i64, face: usize, sent: i32) -> i32 {
        if self.disabled || sent <= 0 {
            return sent;
        }
        self.step(now);
        let section = &mut self.sections[face];
        let buffered = saturating_add_i32(section.internal_power.max(0), section.internal_next_power.max(0));
        let free = (self.max_power - buffered).max(0);
        let accepted = sent.min(free);
        section.internal_next_power = saturating_add_i32(section.internal_next_power, accepted);
        sent - accepted
    }

    /// `PipeFlowForgeEnergy.Section.receivePowerInternal(sent)` returns the sent remainder.
    pub fn receive_power_internal(&mut self, now: i64, face: usize, sent: i32) -> i32 {
        self.receive_power_internal_at(now, face, sent)
    }

    /// `EnergyStorage.receiveEnergy` (the capability insert): how much went in.
    pub fn receive_energy(&mut self, now: i64, side: usize, max_receive: i32, simulate: bool) -> i32 {
        if !self.is_receiver || self.disabled || max_receive <= 0 {
            return 0;
        }
        let requested = self.get_power_requested(Some(side), now).max(0);
        if requested <= 0 {
            return 0;
        }
        let section = &self.sections[side];
        let buffered = saturating_add_i32(section.internal_power.max(0), section.internal_next_power.max(0));
        let free = (self.max_power - buffered).max(0);
        let accepted = max_receive.min(free.min(requested));
        if simulate || accepted <= 0 {
            return accepted;
        }
        let leftover = self.receive_power_internal_at(now, side, accepted);
        accepted - leftover
    }

    /// `Section.getEnergyStored`: one face's own buffer, capped at `maxPower`.
    pub fn energy_stored(&self, face: usize) -> i32 {
        let section = &self.sections[face];
        saturating_add_i32(section.internal_power.max(0), section.internal_next_power.max(0)).min(self.max_power)
    }

    pub fn capacity(&self) -> i32 {
        self.max_power
    }

    pub fn request_power(&mut self, now: i64, from: usize, amount: i32) {
        if self.disabled || amount <= 0 {
            return;
        }
        self.step(now);
        let section = &mut self.sections[from];
        section.next_power_query = self.max_power.min(saturating_add_i32(section.next_power_query, amount));
    }

    pub fn transfer_queries(&self, connected: u8) -> [i32; FACES] {
        if self.disabled {
            return [0; FACES];
        }
        let mut total = 0i64;
        for section in &self.sections {
            total += i64::from(section.power_query);
        }
        if total <= 0 {
            return [0; FACES];
        }
        let mut queries = [0i32; FACES];
        for face in 0..FACES {
            if connected >> face & 1 == 0 {
                continue;
            }
            let query = (total - i64::from(self.sections[face].power_query)).clamp(0, i32::MAX as i64) as i32;
            queries[face] = self.gross_for_loss(query);
        }
        queries
    }

    pub fn extract_request(&mut self, now: i64, face: usize, max_extracted: i32) -> i32 {
        if !self.is_receiver || self.disabled || max_extracted <= 0 {
            return 0;
        }
        self.step(now);
        let buffered = saturating_add_i32(
            self.sections[face].internal_power.max(0),
            self.sections[face].internal_next_power.max(0),
        );
        let free = (self.max_power - buffered).max(0);
        max_extracted
            .min(self.max_power)
            .min(self.get_power_requested(Some(face), now))
            .min(free)
            .max(0)
    }

    pub fn receive_extracted(&mut self, now: i64, face: usize, extracted: i32) -> i32 {
        let extracted = extracted.max(0);
        let leftover = self.receive_power_internal_at(now, face, extracted);
        extracted - leftover
    }

    /// One pipe's part of `distributePower`. `send(face, offered_after_loss)` transfers out of
    /// `face` and returns the delivered FE. When `offered_after_loss == 0`, it probes whether
    /// the recipient can accept one FE and returns `(0, can_take_one)`.
    pub fn distribute_power(&mut self, mut send: impl FnMut(usize, i32) -> (i32, bool)) {
        for input_face in 0..FACES {
            if self.sections[input_face].internal_power <= 0 {
                continue;
            }
            let mut candidates = 0u8;
            for output_face in 0..FACES {
                if output_face != input_face && self.sections[output_face].power_query > 0 {
                    candidates |= 1 << output_face;
                }
            }
            if candidates == 0 && self.sections[input_face].power_query > 0 {
                candidates = 1 << input_face;
            }
            if candidates == 0 {
                continue;
            }
            let mut allocation = WeightedAllocation::new();
            for output_face in 0..FACES {
                if candidates >> output_face & 1 != 0 {
                    allocation.add(i64::from(self.sections[output_face].power_query), 1);
                }
            }
            if !allocation.has_demand() {
                continue;
            }
            for output_face in 0..FACES {
                if candidates >> output_face & 1 == 0 {
                    continue;
                }
                let demand = self.sections[output_face].power_query;
                if demand <= 0 || self.sections[input_face].internal_power <= 0 {
                    continue;
                }
                let resistance = self.effective_resistance();
                if i64::from(resistance) >= SCALE {
                    continue;
                }
                let offered = allocation
                    .offer_int(self.sections[input_face].internal_power, i64::from(demand), 1)
                    .min(fe_input_for_delivered(demand, self.max_power, resistance, self.loss_remainder));
                if offered <= 0 {
                    continue;
                }
                let offered_after_loss = fe_delivered(offered, resistance, self.loss_remainder);
                let (mut delivered, loss_only_probe) = if offered_after_loss == 0 {
                    let (_, can_take_one) = send(output_face, 0);
                    (0, can_take_one)
                } else {
                    let (delivered, _) = send(output_face, offered_after_loss);
                    (delivered.clamp(0, offered_after_loss), false)
                };
                let _ = &mut delivered;
                let loss_only = offered_after_loss == 0 && loss_only_probe;
                let delivered = delivered.clamp(0, offered_after_loss);
                let used = if loss_only || (delivered > 0 && delivered == offered_after_loss) {
                    offered
                } else {
                    fe_input_for_delivered(delivered, offered, resistance, self.loss_remainder)
                };
                if used <= 0 {
                    continue;
                }
                self.sections[input_face].internal_power = (self.sections[input_face].internal_power - used).max(0);
                self.loss_remainder = fe_remainder_after(used, resistance, self.loss_remainder);
                self.sections[output_face].debug_output =
                    saturating_add_i32(self.sections[output_face].debug_output, delivered);
                self.sections[input_face].average.push(i64::from(used));
                self.sections[output_face].average.push(i64::from(delivered));
                self.sections[input_face].display_flow = FLOW_OUT;
                self.sections[output_face].display_flow = FLOW_IN;
            }
        }
    }

    pub fn update_power_display(&mut self) {
        for section in &mut self.sections {
            if section.average.is_empty() && section.display_power == 0 {
                continue;
            }
            section.average.tick();
            let normalized = if self.max_power > 0 {
                (section.average.average() / f64::from(self.max_power)).max(0.0)
            } else {
                0.0
            };
            section.display_power = (normalized.sqrt() * MICRO as f64) as i32;
        }
    }

    pub fn is_idle(&self) -> bool {
        if self.network_update_pending {
            return false;
        }
        for (index, section) in self.sections.iter().enumerate() {
            if section.has_pending_state()
                || !section.average.is_empty()
                || section.display_power != 0
                || self.last_observed_power[index] != 0
                || self.last_observed_flow[index] != section.display_flow
            {
                return false;
            }
        }
        true
    }

    fn mark_time_if_delay(&mut self, now: i64) -> bool {
        if now < self.last_mark {
            self.last_mark = now;
            return false;
        }
        #[cfg(test)]
        let factor = 10;
        #[cfg(not(test))]
        let factor = crate::config::get().update_factor;
        let delay = i64::from(factor) + i64::from(self.send_delay);
        if self.last_mark == i64::MIN || self.last_mark.saturating_add(delay) <= now {
            self.last_mark = now;
            self.rng = self.rng.rotate_left(7);
            self.send_delay = self.rng % 2;
            true
        } else {
            false
        }
    }

    pub fn sync_network(&mut self, now: i64) -> bool {
        let mut changed = false;
        for (index, section) in self.sections.iter().enumerate() {
            if self.last_observed_flow[index] != section.display_flow
                || self.last_observed_power[index] != section.display_power
            {
                changed = true;
            }
            self.last_observed_flow[index] = section.display_flow;
            self.last_observed_power[index] = section.display_power;
        }
        if changed {
            self.network_update_pending = true;
        }
        if self.network_update_pending && self.mark_time_if_delay(now) {
            self.network_update_pending = false;
            true
        } else {
            false
        }
    }

    pub fn saved(&self) -> SavedFe {
        SavedFe {
            is_receiver: self.is_receiver,
            loss_remainder: sanitize_remainder(self.loss_remainder),
            buffers: std::array::from_fn(|index| {
                (
                    self.sections[index].internal_power.max(0),
                    self.sections[index].internal_next_power.max(0),
                )
            }),
        }
    }

    pub fn apply_saved(&mut self, saved: &SavedFe) {
        self.is_receiver = saved.is_receiver;
        self.loss_remainder = sanitize_remainder(saved.loss_remainder);
        for (section, (power, next)) in self.sections.iter_mut().zip(saved.buffers) {
            section.internal_power = power.max(0);
            section.internal_next_power = next.max(0);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedMj {
    pub is_receiver: bool,
    pub buffers: [(i64, i64); FACES],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedFe {
    pub is_receiver: bool,
    pub loss_remainder: i32,
    pub buffers: [(i32, i32); FACES],
}

/// The wrapper the world table stores for a power pipe of either medium.
#[derive(Clone, Debug)]
pub enum PowerPipe {
    Mj(MjPipe),
    Fe(FePipe),
}

impl PowerPipe {
    pub fn params(&self) -> &'static Params {
        match self {
            PowerPipe::Mj(pipe) => pipe.params,
            PowerPipe::Fe(pipe) => pipe.params,
        }
    }

    pub fn medium(&self) -> Medium {
        self.params().medium
    }

    pub fn set_loss_enabled(&mut self, enabled: bool) {
        match self {
            PowerPipe::Mj(pipe) => pipe.set_loss_enabled(enabled),
            PowerPipe::Fe(pipe) => pipe.set_loss_enabled(enabled),
        }
    }

    pub fn set_limit_shift(&mut self, shift: u8) {
        match self {
            PowerPipe::Mj(pipe) => pipe.set_limit_shift(shift),
            PowerPipe::Fe(pipe) => pipe.set_limit_shift(shift),
        }
    }

    pub fn limit_shift(&self) -> u8 {
        match self {
            PowerPipe::Mj(pipe) => pipe.limit_shift,
            PowerPipe::Fe(pipe) => pipe.limit_shift,
        }
    }

    pub fn disabled(&self) -> bool {
        match self {
            PowerPipe::Mj(pipe) => pipe.disabled,
            PowerPipe::Fe(pipe) => pipe.disabled,
        }
    }

    pub fn max_power(&self) -> i64 {
        match self {
            PowerPipe::Mj(pipe) => pipe.max_power,
            PowerPipe::Fe(pipe) => i64::from(pipe.max_power),
        }
    }

    pub fn display(&self) -> ([i32; FACES], [i8; FACES]) {
        match self {
            PowerPipe::Mj(pipe) => (
                std::array::from_fn(|index| pipe.sections[index].display_power),
                std::array::from_fn(|index| pipe.sections[index].display_flow),
            ),
            PowerPipe::Fe(pipe) => (
                std::array::from_fn(|index| pipe.sections[index].display_power),
                std::array::from_fn(|index| pipe.sections[index].display_flow),
            ),
        }
    }

    pub fn step(&mut self, now: i64) {
        match self {
            PowerPipe::Mj(pipe) => pipe.step(now),
            PowerPipe::Fe(pipe) => pipe.step(now),
        }
    }

    pub fn update_power_display(&mut self) {
        match self {
            PowerPipe::Mj(pipe) => pipe.update_power_display(),
            PowerPipe::Fe(pipe) => pipe.update_power_display(),
        }
    }

    pub fn sync_network(&mut self, now: i64) -> bool {
        match self {
            PowerPipe::Mj(pipe) => pipe.sync_network(now),
            PowerPipe::Fe(pipe) => pipe.sync_network(now),
        }
    }

    pub fn is_idle(&self) -> bool {
        match self {
            PowerPipe::Mj(pipe) => pipe.is_idle(),
            PowerPipe::Fe(pipe) => pipe.is_idle(),
        }
    }
}

impl fmt::Display for Medium {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Medium::Mj => f.write_str("mj"),
            Medium::Fe => f.write_str("fe"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn mj(name: &'static str) -> MjPipe {
        MjPipe::new(params_named(name).unwrap())
    }

    fn fe(name: &'static str) -> FePipe {
        FePipe::new(params_named(name).unwrap())
    }

    #[test]
    fn the_eighteen_power_pipes_match_bcce_s_table() {
        let expected = [
            ("wood_power", Medium::Mj, 16_000_000, 5_000, true, false),
            ("cobblestone_power", Medium::Mj, 4_000_000, 20_000, false, false),
            ("stone_power", Medium::Mj, 8_000_000, 10_000, false, false),
            ("sandstone_power", Medium::Mj, 16_000_000, 10_000, false, false),
            ("quartz_power", Medium::Mj, 32_000_000, 5_000, false, false),
            ("iron_power", Medium::Mj, 32_000_000, 5_000, false, true),
            ("gold_power", Medium::Mj, 64_000_000, 2_500, false, false),
            ("diamond_power", Medium::Mj, 256_000_000, 1_000, false, true),
            ("diamond_wood_power", Medium::Mj, 256_000_000, 1_000, true, false),
            ("wood_fe", Medium::Fe, 160, 5_000, true, false),
            ("cobblestone_fe", Medium::Fe, 40, 20_000, false, false),
            ("stone_fe", Medium::Fe, 80, 10_000, false, false),
            ("sandstone_fe", Medium::Fe, 160, 10_000, false, false),
            ("quartz_fe", Medium::Fe, 320, 5_000, false, false),
            ("iron_fe", Medium::Fe, 320, 5_000, false, true),
            ("gold_fe", Medium::Fe, 1_280, 2_500, false, false),
            ("diamond_fe", Medium::Fe, 2_560, 1_000, false, true),
            ("diamond_wood_fe", Medium::Fe, 2_560, 1_000, true, false),
        ];
        assert_eq!(PARAMS.len(), expected.len());
        for (name, medium, rate, resistance, extracts, limiter) in expected {
            let params = params_named(name).unwrap();
            assert_eq!(params.medium, medium, "{name}");
            assert_eq!(params.base_rate, rate, "{name}");
            assert_eq!(params.resistance_ppm, resistance, "{name}");
            assert_eq!(params.extracts, extracts, "{name}");
            assert_eq!(params.limiter, limiter, "{name}");
        }
    }

    #[test]
    fn connection_families_keep_flows_and_wooden_pipes_apart() {
        assert!(connects_kinds("wood_power", "gold_power"));
        assert!(!connects_kinds("wood_power", "wood_power"));
        assert!(!connects_kinds("wood_power", "diamond_wood_power"));
        assert!(!connects_kinds("wood_fe", "wood_fe"));
        assert!(connects_kinds("wood_fe", "gold_fe"));
        assert!(!connects_kinds("iron_fe", "gold_power"));
        assert!(connects_kinds("stone_power", "stone_power"));
        assert!(!connects_kinds("stone_power", "cobblestone_power"));
        assert!(!connects_kinds("quartz_power", "stone_power"));
        assert!(connects_kinds("sandstone_power", "gold_power"));
        assert_eq!(canonical_kind("iron_rf"), "iron_fe");
        assert_eq!(canonical_kind("diamond_wood_rf"), "diamond_wood_fe");
        assert_eq!(canonical_kind("gold_fe"), "gold_fe");
        for params in PARAMS.iter().filter(|params| params.medium == Medium::Fe) {
            let alias = params.name.replace("_fe", "_rf");
            assert_eq!(params_named(&alias).unwrap().name, params.name);
        }
        assert!(connects_kinds("iron_rf", "gold_fe"));
    }

    #[test]
    fn the_mj_loss_arithmetic_is_bcce_s() {
        assert_eq!(apply_resistance(100, 50_000, SCALE), 95);
        assert_eq!(apply_resistance(1, 999_999, SCALE), 1);
        assert_eq!(apply_resistance(100, 0, SCALE), 100);
        assert_eq!(apply_resistance(100, SCALE, SCALE), 0);
        assert_eq!(input_for_delivered(95, 1_000, 50_000, SCALE), 100);
        assert_eq!(input_for_delivered(1, 2, 50_000, SCALE), 2);
        assert_eq!(input_for_delivered(0, 100, 50_000, SCALE), 0);
        assert_eq!(input_for_delivered(100, 100, 50_000, SCALE), 100);
    }

    #[test]
    fn the_fe_loss_and_remainder_arithmetic_is_bcce_s() {
        assert_eq!(fe_delivered(100, 20_000, 0), 98);
        assert_eq!(fe_delivered(25, 20_000, 0), 25);
        assert_eq!(fe_remainder_after(25, 20_000, 0), 500_000);
        assert_eq!(fe_delivered(25, 20_000, 500_000), 24);
        assert_eq!(fe_remainder_after(25, 20_000, 500_000), 0);
        assert_eq!(fe_input_for_delivered(1, 100, 20_000, 0), 1);
        assert_eq!(fe_input_for_delivered(1, 100, 20_000, 800_000), 1);
        assert_eq!(fe_input_for_delivered(98, 100, 20_000, 0), 99);
        assert_eq!(fe_gross_demand(98, 100, 20_000), 100);
        assert_eq!(fe_gross_demand(100, 40, 20_000), 40);
        assert_eq!(sanitize_remainder(-5), 0);
        assert_eq!(sanitize_remainder(999_999), 999_999);
        assert_eq!(sanitize_remainder(1_000_000), 999_999);
        // A one-FE transmission can be wholly dissipated by the carried fraction.
        assert_eq!(fe_delivered(1, 20_000, 990_000), 0);
        assert_eq!(fe_input_for_delivered(1, 100, 20_000, 990_000), 2);
    }

    #[test]
    fn weighted_allocation_is_sequential_and_keeps_its_denominator_on_refusal() {
        let mut allocation = WeightedAllocation::new();
        allocation.add(2, 1);
        allocation.add(1, 1);
        assert!(allocation.has_demand());
        let first = allocation.offer(90, 2, 1);
        assert_eq!(first, 60);
        let second = allocation.offer(30, 1, 1);
        assert_eq!(second, 30);
        assert!(!allocation.has_demand());

        let mut refused = WeightedAllocation::new();
        refused.add(1, 1);
        refused.add(1, 1);
        assert_eq!(refused.offer(10, 1, 1), 5);
        // The receiver refused the first 5, so no energy was debited; the next offer is half
        // of the full available, and the denominator is then exhausted.
        assert_eq!(refused.offer(10, 1, 1), 10);
        assert!(!refused.has_demand());
    }

    #[test]
    fn mj_section_step_swaps_and_clamps_buffers_and_queries() {
        let mut pipe = mj("gold_power");
        let max = pipe.max_power;
        let section = &mut pipe.sections[0];
        section.next_power_query = max + 10;
        section.internal_power = max + 7;
        section.internal_next_power = 123;
        pipe.step(5);
        assert_eq!(pipe.sections[0].power_query, max);
        assert_eq!(pipe.sections[0].next_power_query, 0);
        assert_eq!(pipe.sections[0].internal_power, 123);
        assert_eq!(pipe.sections[0].internal_next_power, max);
        // A second step in the same world tick is a no-op.
        pipe.step(5);
        assert_eq!(pipe.sections[0].internal_power, 123);
        assert_eq!(pipe.sections[0].internal_next_power, max);
    }

    #[test]
    fn fe_section_step_merges_buffers_into_the_current_tick() {
        let mut pipe = fe("diamond_fe");
        let max = pipe.max_power;
        pipe.sections[0].internal_power = max - 10;
        pipe.sections[0].internal_next_power = 40;
        pipe.sections[0].next_power_query = max + 100;
        pipe.step(7);
        assert_eq!(pipe.sections[0].internal_power, max);
        assert_eq!(pipe.sections[0].internal_next_power, 0);
        assert_eq!(pipe.sections[0].power_query, max);
        assert_eq!(pipe.sections[0].next_power_query, 0);
        pipe.step(7);
        assert_eq!(pipe.sections[0].internal_power, max);
    }

    #[test]
    fn mj_external_receive_needs_a_request_and_room_and_only_moves_on_execute() {
        let mut pipe = mj("wood_power");
        // No request anywhere: an engine's push is refused, so it keeps its power.
        assert_eq!(pipe.external_receive(1, 4, 5 * MICRO, false), 0);
        pipe.request_power(10, 5, 3 * MICRO);
        assert_eq!(pipe.get_power_requested(Some(5), 11), 0);
        assert_eq!(pipe.get_power_requested(Some(4), 11), 3 * MICRO);
        pipe.step(11);
        assert_eq!(pipe.get_power_requested(Some(5), 11), 0);
        assert_eq!(pipe.sections[5].power_query, 3 * MICRO);
        let simulated = pipe.external_receive(11, 4, 5 * MICRO, true);
        assert_eq!(simulated, 3 * MICRO);
        assert_eq!(pipe.sections[4].internal_next_power, 0);
        let accepted = pipe.external_receive(11, 4, 5 * MICRO, false);
        assert_eq!(accepted, 3 * MICRO);
        assert_eq!(pipe.sections[4].internal_next_power, 3 * MICRO);
        // The same tick has no room for more than the capacity left.
        pipe.sections[5].power_query = pipe.max_power;
        let accepted = pipe.external_receive(11, 4, 100 * MICRO, false);
        assert_eq!(accepted, pipe.max_power - 3 * MICRO);
        pipe.step(12);
        assert_eq!(pipe.sections[4].internal_power, pipe.max_power);
        assert_eq!(pipe.sections[4].internal_next_power, 0);
    }

    #[test]
    fn mj_stone_and_gold_pipes_refuse_external_pushes_while_wooden_ones_take_them() {
        let mut stone = mj("stone_power");
        stone.request_power(1, 5, MICRO);
        stone.step(2);
        assert_eq!(stone.external_receive(2, 4, MICRO, false), 0);
        let mut wood = mj("wood_power");
        wood.request_power(1, 5, MICRO);
        wood.step(2);
        assert_eq!(wood.external_receive(2, 4, MICRO, false), MICRO);
    }

    #[test]
    fn mj_distribution_splits_by_demand_and_only_consumes_what_was_delivered() {
        let mut pipe = mj("gold_power");
        pipe.step(1);
        pipe.sections[4].internal_power = 90;
        pipe.sections[3].power_query = 60;
        pipe.sections[1].power_query = 30;
        let mut sent = Vec::new();
        pipe.distribute_power(|face, offered| {
            sent.push((face, offered));
            offered
        });
        assert_eq!(sent, vec![(1, 30), (3, 60)]);
        assert_eq!(pipe.sections[4].internal_power, 0);
        assert_eq!(pipe.sections[3].display_flow, FLOW_IN);
        assert_eq!(pipe.sections[4].display_flow, FLOW_OUT);
        assert_eq!(pipe.sections[3].average.tick_value, 60);
        assert_eq!(pipe.sections[4].average.tick_value, 90);
        pipe.update_power_display();
        // One sample out of ten: the ring still holds nine zeroes.
        assert_eq!(pipe.sections[3].average.average(), 6.0);
        let expected = ((6.0f64 / pipe.max_power as f64).sqrt() * MICRO as f64) as i32;
        assert_eq!(pipe.sections[3].display_power, expected);
    }

    #[test]
    fn blocking_plug_can_request_on_an_unjoined_face_and_get_a_partial_delivery() {
        let mut pipe = mj("gold_power");
        pipe.request_power(1, 2, 700_000);
        pipe.sections[4].internal_next_power = 900_000;
        pipe.step(2);
        assert_eq!(pipe.transfer_queries(1 << 4), [0, 0, 0, 0, 700_000, 0]);
        pipe.distribute_power(|face, offered| {
            assert_eq!((face, offered), (2, 700_000));
            300_000
        });
        assert_eq!(pipe.sections[2].debug_output, 300_000);
        assert_eq!(pipe.sections[4].internal_power, 600_000);
    }

    #[test]
    fn mj_distribution_with_loss_consumes_the_gross_input_for_a_full_delivery() {
        let mut pipe = mj("gold_power");
        pipe.set_loss_enabled(true);
        pipe.step(1);
        // gold resistance is 2,500 ppm: 1000 offered becomes 997 delivered.
        pipe.sections[4].internal_power = 1_000;
        pipe.sections[3].power_query = 1_000;
        let mut seen = 0;
        pipe.distribute_power(|_, offered| {
            seen = offered;
            offered
        });
        assert_eq!(seen, apply_resistance(1_000, 2_500, SCALE));
        assert_eq!(seen, 997);
        assert_eq!(pipe.sections[4].internal_power, 0);
        assert_eq!(pipe.sections[3].debug_output, 997);
    }

    #[test]
    fn mj_partial_acceptance_reconstructs_only_the_consumed_input() {
        let mut pipe = mj("gold_power");
        pipe.set_loss_enabled(true);
        pipe.step(1);
        pipe.sections[4].internal_power = 1_000;
        pipe.sections[3].power_query = 1_000;
        pipe.distribute_power(|_, _| 500);
        let expected_used = input_for_delivered(500, apply_resistance(1_000, 2_500, SCALE), 2_500, SCALE);
        assert_eq!(pipe.sections[4].internal_power, 1_000 - expected_used);
        assert_eq!(pipe.sections[3].debug_output, 500);
    }

    #[test]
    fn fe_external_receive_checks_the_other_faces_request_and_the_per_face_free_room() {
        let mut pipe = fe("wood_fe");
        assert_eq!(pipe.receive_energy(1, 4, 50, false), 0);
        pipe.request_power(1, 5, 30);
        pipe.step(2);
        assert_eq!(pipe.receive_energy(2, 4, 50, true), 30);
        assert_eq!(pipe.sections[4].internal_next_power, 0);
        assert_eq!(pipe.receive_energy(2, 4, 50, false), 30);
        assert_eq!(pipe.sections[4].internal_next_power, 30);
        assert_eq!(pipe.energy_stored(4), 30);
        assert_eq!(pipe.capacity(), 160);
        pipe.step(3);
        assert_eq!(pipe.sections[4].internal_power, 30);
        assert_eq!(pipe.sections[4].internal_next_power, 0);
        // A receiver asks for the other faces only: the face itself does not feed itself.
        pipe.request_power(3, 4, 50);
        pipe.step(4);
        assert_eq!(pipe.receive_energy(4, 4, 50, false), 0);
    }

    #[test]
    fn fe_wooden_pipes_accept_while_non_wooden_ones_do_not_expose_a_receiver() {
        let mut stone = fe("stone_fe");
        assert_eq!(stone.receive_energy(1, 4, 10, false), 0);
        let mut wood = fe("wood_fe");
        wood.request_power(1, 5, 100);
        wood.step(2);
        assert_eq!(wood.receive_energy(2, 4, 10, false), 10);
    }

    #[test]
    fn fe_distribution_splits_by_demand_and_falls_back_to_the_input_face() {
        let mut pipe = fe("gold_fe");
        pipe.step(1);
        pipe.sections[4].internal_power = 90;
        pipe.sections[3].power_query = 60;
        pipe.sections[1].power_query = 30;
        let mut sent = Vec::new();
        pipe.distribute_power(|face, offered| {
            sent.push((face, offered));
            (offered, false)
        });
        assert_eq!(sent, vec![(1, 30), (3, 60)]);
        assert_eq!(pipe.sections[4].internal_power, 0);

        // With only the input face requesting, the pipe sends the energy back out that face.
        let mut fallback = fe("gold_fe");
        fallback.step(1);
        fallback.sections[4].internal_power = 20;
        fallback.sections[4].power_query = 15;
        let mut sent = Vec::new();
        fallback.distribute_power(|face, offered| {
            sent.push((face, offered));
            (offered, false)
        });
        assert_eq!(sent, vec![(4, 15)]);
        assert_eq!(fallback.sections[4].internal_power, 5);
    }

    #[test]
    fn fe_loss_carries_a_fractional_remainder_and_loss_only_consumes_when_the_recipient_can_take_one() {
        let mut pipe = fe("cobblestone_fe");
        pipe.set_loss_enabled(true);
        pipe.step(1);
        // 25 FE at 20 000 ppm is 0.5 FE lost, carried; the next packet dissipates a whole FE.
        let mut delivered = 0;
        pipe.sections[4].internal_power = 25;
        pipe.sections[3].power_query = 25;
        pipe.loss_remainder = 0;
        pipe.distribute_power(|_, offered| {
            delivered = offered;
            (offered, false)
        });
        assert_eq!(delivered, 25);
        assert_eq!(pipe.loss_remainder, 500_000);
        assert_eq!(pipe.sections[4].internal_power, 0);

        // A packet of 1 FE with a 990 000 remainder loses all of it. If the receiver says it can
        // take one FE, the input is spent as loss and the remainder advances; if not, it stays.
        let mut loss = fe("cobblestone_fe");
        loss.set_loss_enabled(true);
        loss.step(1);
        loss.loss_remainder = 990_000;
        loss.sections[4].internal_power = 1;
        loss.sections[3].power_query = 1;
        loss.distribute_power(|_, offered| {
            assert_eq!(offered, 0);
            (0, false)
        });
        assert_eq!(loss.sections[4].internal_power, 1);
        assert_eq!(loss.loss_remainder, 990_000);
        loss.distribute_power(|_, offered| {
            assert_eq!(offered, 0);
            (0, true)
        });
        assert_eq!(loss.sections[4].internal_power, 0);
        assert_eq!(loss.loss_remainder, 10_000);
        assert_eq!(loss.sections[3].debug_output, 0);
        assert_eq!(loss.sections[4].display_flow, FLOW_OUT);
    }

    #[test]
    fn fe_global_remainder_is_shared_by_the_six_faces() {
        let mut pipe = fe("cobblestone_fe");
        pipe.set_loss_enabled(true);
        pipe.step(1);
        pipe.sections[4].internal_power = 50;
        pipe.sections[3].power_query = 25;
        pipe.sections[1].power_query = 25;
        let mut total = 0;
        pipe.distribute_power(|_, offered| {
            total += offered;
            (offered, false)
        });
        // 25 -> 25 (rem 500000), then 25 -> 24 (rem 0): 49 delivered from 50 sent.
        assert_eq!(total, 49);
        assert_eq!(pipe.loss_remainder, 0);
        assert_eq!(pipe.sections[4].internal_power, 0);
    }

    #[test]
    fn requests_propagate_to_next_power_query_and_only_step_into_power_query_next_tick() {
        let mut pipe = mj("gold_power");
        pipe.step(1);
        pipe.request_power(1, 1, 50 * MICRO);
        assert_eq!(pipe.sections[1].next_power_query, 50 * MICRO);
        assert_eq!(pipe.sections[1].power_query, 0);
        // The requested face itself is excluded from its own transfer query.
        let queries = pipe.transfer_queries(0b11_1111);
        assert_eq!(queries[1], 0);
        pipe.step(2);
        assert_eq!(pipe.sections[1].power_query, 50 * MICRO);
        assert_eq!(pipe.sections[1].next_power_query, 0);
        let queries = pipe.transfer_queries(0b11_1111);
        assert_eq!(queries[2], 50 * MICRO);
        assert_eq!(queries[1], 0);
        // The capped request cannot exceed maxPower.
        pipe.request_power(2, 1, 1_000 * MICRO);
        pipe.step(3);
        assert_eq!(pipe.sections[1].power_query, pipe.max_power);
    }

    #[test]
    fn the_mj_and_fe_limit_shifts_scale_capacity_and_disable_at_six() {
        for (name, base) in [("iron_power", 32_000_000i64), ("diamond_power", 256_000_000), ("iron_fe", 320), ("diamond_fe", 2_560)] {
            let params = params_named(name).unwrap();
            let mut pipe = match params.medium {
                Medium::Mj => PowerPipe::Mj(MjPipe::new(params)),
                Medium::Fe => PowerPipe::Fe(FePipe::new(params)),
            };
            for shift in 0..=MAX_SHIFT {
                pipe.set_limit_shift(shift);
                if shift == MAX_SHIFT {
                    assert!(pipe.disabled(), "{name} shift 6");
                    assert_eq!(pipe.max_power(), base);
                } else {
                    assert!(!pipe.disabled(), "{name} shift {shift}");
                    assert_eq!(pipe.max_power(), base >> shift, "{name} shift {shift}");
                }
            }
            assert_eq!(next_shift(0), 1);
            assert_eq!(next_shift(5), 6);
            assert_eq!(next_shift(6), 0);
            assert_eq!(limiter_texture_value(0), 128);
            assert_eq!(limiter_texture_value(6), 0);
            assert_eq!(limiter_texture_index(0), 6);
            assert_eq!(limiter_texture_index(6), 0);
        }
    }

    #[test]
    fn the_display_average_uses_the_square_root_and_empties_after_ten_ticks() {
        let mut pipe = mj("gold_power");
        pipe.step(1);
        for _ in 0..AVERAGE_TICKS {
            pipe.sections[3].average.push(pipe.max_power / 4);
            pipe.update_power_display();
        }
        assert_eq!(pipe.sections[3].display_power, 500_000);
        // Nine idle samples leave one full one in the ring: sqrt(1/10) = 0.3162.
        for _ in 0..AVERAGE_TICKS - 1 {
            pipe.update_power_display();
        }
        assert_eq!(pipe.sections[3].display_power, 158_113);
        pipe.update_power_display();
        assert_eq!(pipe.sections[3].display_power, 0);
        assert!(pipe.sections[3].average.is_empty());
    }

    #[test]
    fn display_changes_are_coalesced_to_the_ten_plus_two_tick_tracker() {
        let mut pipe = fe("gold_fe");
        pipe.step(1);
        pipe.sections[3].display_power = 10;
        assert!(pipe.sync_network(1));
        assert!(!pipe.network_update_pending);
        // A second change within the delay is remembered but not sent yet.
        pipe.sections[3].display_power = 20;
        assert!(!pipe.sync_network(2));
        assert!(pipe.network_update_pending);
        let due = pipe.last_mark + 10 + i64::from(pipe.send_delay);
        assert!(pipe.sync_network(due));
        assert!(!pipe.sync_network(due + 1));
        // No change means no message, even after the delay.
        assert!(!pipe.sync_network(due + 100));
    }

    #[test]
    fn saved_buffers_and_the_fe_remainder_round_trip_and_clamp() {
        let mut pipe = mj("diamond_power");
        pipe.sections[0].internal_power = 123;
        pipe.sections[0].internal_next_power = 456;
        pipe.sections[5].internal_power = -5;
        let saved = pipe.saved();
        assert_eq!(saved.buffers[0], (123, 456));
        assert_eq!(saved.buffers[5], (0, 0));
        let mut restored = mj("diamond_power");
        restored.apply_saved(&saved);
        assert_eq!(restored.saved(), saved);
        assert_eq!(restored.sections[0].internal_power, 123);

        let mut fe_pipe = fe("diamond_fe");
        fe_pipe.sections[2].internal_power = 40;
        fe_pipe.sections[2].internal_next_power = 50;
        fe_pipe.loss_remainder = 2_000_000;
        let saved = fe_pipe.saved();
        assert_eq!(saved.loss_remainder, 999_999);
        assert_eq!(saved.buffers[2], (40, 50));
        let mut restored = fe("diamond_fe");
        restored.apply_saved(&saved);
        assert_eq!(restored.loss_remainder, 999_999);
        assert_eq!(restored.sections[2].internal_next_power, 50);
    }

    #[test]
    fn loss_tooltip_values_strip_the_trailing_zeros() {
        assert_eq!(format_loss_ppm(20_000), "2");
        assert_eq!(format_loss_ppm(10_000), "1");
        assert_eq!(format_loss_ppm(5_000), "0.5");
        assert_eq!(format_loss_ppm(2_500), "0.25");
        assert_eq!(format_loss_ppm(1_000), "0.1");
        assert_eq!(format_loss_ppm(0), "0");
        assert_eq!(format_loss_ppm(-1), "0");
    }

    #[test]
    fn a_single_energy_never_moves_more_than_one_pipe_a_tick_in_a_chain() {
        const LEN: usize = 64;
        let mut pipes: BTreeMap<usize, MjPipe> = (0..LEN)
            .map(|index| (index, mj("cobblestone_power")))
            .collect();
        // Steady demand from east to west is already present in every face.
        for index in 0..LEN {
            let pipe = pipes.get_mut(&index).unwrap();
            pipe.step(0);
        }
        pipes.get_mut(&0).unwrap().sections[4].internal_next_power = 100;
        let mut sink = 0i64;
        let mut first_arrival = None;
        for now in 1..=LEN as i64 + 2 {
            for pipe in pipes.values_mut() {
                pipe.step(now);
                pipe.sections[5].power_query = pipe.max_power;
            }
            // Each pipe sends to its east neighbour in the same tick it ticks. A pipe already
            // stepped this tick cannot pass what it just received onward until the next tick.
            for index in 0..LEN {
                let mut pipe = pipes.remove(&index).unwrap();
                let mut send_sink = 0;
                pipe.distribute_power(|face, offered| {
                    if face == 5 && index + 1 < LEN {
                        let other = pipes.get_mut(&(index + 1)).unwrap();
                        let leftover = other.receive_power_internal(4, offered);
                        offered - leftover
                    } else if face == 5 {
                        send_sink += offered;
                        offered
                    } else {
                        0
                    }
                });
                pipes.insert(index, pipe);
                if index + 1 == LEN {
                    sink += send_sink;
                    if first_arrival.is_none() && sink > 0 {
                        first_arrival = Some(now);
                    }
                }
            }
        }
        assert_eq!(sink, 100, "all 100 microMJ arrive at the end");
        assert_eq!(first_arrival, Some(LEN as i64));
    }

    #[test]
    fn a_loop_does_not_multiply_the_energy_it_holds() {
        let mut pipes: Vec<MjPipe> = (0..4).map(|_| mj("gold_power")).collect();
        // Four pipes in a ring, each with two demand faces. One pipe holds 100 microMJ.
        for pipe in &mut pipes {
            pipe.step(0);
        }
        pipes[0].sections[4].internal_next_power = 100;
        let mut outside = 0i64;
        for now in 1..=200 {
            for pipe in &mut pipes {
                pipe.step(now);
                pipe.sections[4].power_query = pipe.max_power;
                pipe.sections[5].power_query = pipe.max_power;
            }
            for index in 0..4 {
                let next = (index + 1) % 4;
                let (mut to_next, mut to_out) = (0i64, 0i64);
                let mut pipe = std::mem::replace(&mut pipes[index], mj("gold_power"));
                pipe.distribute_power(|face, offered| {
                    if face == 5 {
                        if index == 3 {
                            // East of the last pipe is outside the ring: a lossless sink.
                            to_out += offered;
                            offered
                        } else {
                            let leftover = pipes[next].receive_power_internal(4, offered);
                            to_next += offered - leftover;
                            offered - leftover
                        }
                    } else {
                        0
                    }
                });
                pipes[index] = pipe;
                outside += to_out;
                let _ = to_next;
            }
        }
        let held: i64 = pipes.iter().map(|pipe| {
            pipe.sections.iter().map(|s| s.internal_power + s.internal_next_power).sum::<i64>()
        }).sum();
        assert_eq!(held + outside, 100);
    }

    #[test]
    fn when_one_consumer_stops_accepting_the_other_takes_the_next_tick_s_offer() {
        let mut pipe = mj("gold_power");
        pipe.step(1);
        pipe.sections[4].internal_power = 100;
        pipe.sections[3].power_query = 50;
        pipe.sections[1].power_query = 50;
        // East accepts nothing (full); south accepts everything: south gets its half and the
        // unconsumed half stays in the pipe for the next tick.
        let mut got = [0i64; 6];
        pipe.distribute_power(|face, offered| {
            if face == 3 {
                0
            } else {
                got[face as usize] += offered;
                offered
            }
        });
        assert_eq!(got[3], 0);
        assert_eq!(got[1], 50);
        assert_eq!(pipe.sections[4].internal_power, 50);
        // The MJ buffer swaps each step, so the refused half returns as current two ticks later.
        pipe.step(2);
        pipe.distribute_power(|_, _| panic!("the leftover is in the next buffer this tick"));
        pipe.step(3);
        pipe.sections[3].power_query = 50;
        pipe.sections[1].power_query = 0;
        pipe.distribute_power(|face, offered| {
            got[face as usize] += offered;
            offered
        });
        assert_eq!(got[3], 50);
        assert_eq!(pipe.sections[4].internal_power, 0);
    }
}
