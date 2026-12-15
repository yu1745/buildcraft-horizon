//! Pure rules of `TileHeatExchange`: chain geometry, section reassignment, heat-balanced integer
//! flow, the warm-up state machine and saved fields.

pub const TANK_CAPACITY: u32 = 2_000;
pub const DEFAULT_WARMUP: i32 = 120;
pub const THROUGHPUT: [u32; 3] = [5, 10, 20];
pub const AUTO_OUTPUT_LIMIT: u32 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    North = 0,
    East = 1,
    South = 2,
    West = 3,
}

impl Face {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "north" => Some(Self::North),
            "east" => Some(Self::East),
            "south" => Some(Self::South),
            "west" => Some(Self::West),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::North => "north",
            Self::East => "east",
            Self::South => "south",
            Self::West => "west",
        }
    }

    pub fn normal(self) -> [i32; 3] {
        match self {
            Self::North => [0, 0, -1],
            Self::East => [1, 0, 0],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
        }
    }

    /// `Direction.getClockWise` for a horizontal facing.
    pub fn clockwise(self) -> Self {
        match self {
            Self::North => Self::East,
            Self::East => Self::South,
            Self::South => Self::West,
            Self::West => Self::North,
        }
    }

    /// `Direction.getCounterClockWise` for a horizontal facing.
    pub fn counter_clockwise(self) -> Self {
        self.clockwise().clockwise().clockwise()
    }

    pub fn opposite(self) -> Self {
        self.clockwise().clockwise()
    }

    /// `VanillaRotationHandlers.ROTATE_HORIZONTAL.next`.
    pub fn rotate_next(self) -> Self {
        self.clockwise()
    }

    pub fn offset(self, pos: [i32; 3], steps: i32) -> [i32; 3] {
        let normal = self.normal();
        [pos[0] + normal[0] * steps, pos[1] + normal[1] * steps, pos[2] + normal[2] * steps]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbor {
    Unloaded,
    Other,
    Exchanger(Face),
}

/// `TileHeatExchange.findAdjacentExchangers`: up to five toward `facing.getClockWise()` form the
/// start side, five toward the counter-clockwise side the end side. `None` when a chunk on either
/// scanned side is unloaded, so the caller waits rather than dismantling.
pub fn scan_chain(
    origin: [i32; 3],
    facing: Face,
    mut at: impl FnMut([i32; 3]) -> Neighbor,
) -> Option<Vec<[i32; 3]>> {
    let mut before = Vec::new();
    let toward_start = facing.clockwise();
    for step in 1..=5 {
        let pos = toward_start.offset(origin, step);
        match at(pos) {
            Neighbor::Unloaded => return None,
            Neighbor::Other => break,
            Neighbor::Exchanger(other) if other == facing => before.push(pos),
            Neighbor::Exchanger(_) => break,
        }
    }
    before.reverse();
    let mut chain = before;
    chain.push(origin);
    let toward_end = facing.counter_clockwise();
    for step in 1..=5 {
        let pos = toward_end.offset(origin, step);
        match at(pos) {
            Neighbor::Unloaded => return None,
            Neighbor::Other => break,
            Neighbor::Exchanger(other) if other == facing => chain.push(pos),
            Neighbor::Exchanger(_) => break,
        }
    }
    Some(chain)
}

pub fn valid_length(length: usize) -> bool {
    (3..=5).contains(&length)
}

pub fn middle_count(length: usize) -> Option<u8> {
    valid_length(length).then(|| (length - 2) as u8)
}

pub fn throughput(middle_count: u8) -> Option<u32> {
    THROUGHPUT.get(usize::from(middle_count).checked_sub(1)?).copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionKind {
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructurePlan {
    Invalid {
        /// Chain indices whose section is dropped and whose two tanks must be emptied as drops.
        clear: Vec<usize>,
    },
    Valid {
        /// Existing Start sections in chain order; the first is retained.
        start_sources: Vec<usize>,
        /// Existing End sections in chain order; the first is retained.
        end_sources: Vec<usize>,
        start_dest: usize,
        end_dest: usize,
        middle_count: u8,
    },
}

/// `TileHeatExchange.update`'s section rebuild for a scanned chain. Tank merging and drops are
/// performed by the host from this plan, preserving every millibucket.
pub fn plan_structure(kinds: &[Option<SectionKind>]) -> StructurePlan {
    if !valid_length(kinds.len()) {
        return StructurePlan::Invalid {
            clear: kinds
                .iter()
                .enumerate()
                .filter_map(|(index, kind)| kind.is_some().then_some(index))
                .collect(),
        };
    }
    let mut start_sources = Vec::new();
    let mut end_sources = Vec::new();
    for (index, kind) in kinds.iter().enumerate() {
        match kind {
            Some(SectionKind::Start) => start_sources.push(index),
            Some(SectionKind::End) => end_sources.push(index),
            None => {}
        }
    }
    StructurePlan::Valid {
        start_sources,
        end_sources,
        start_dest: 0,
        end_dest: kinds.len() - 1,
        middle_count: kinds.len() as u8 - 2,
    }
}

pub fn rotation(facing: Face, length: usize) -> (Face, bool) {
    if length == 1 {
        (facing.rotate_next(), false)
    } else {
        (facing.opposite(), true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressState {
    Off = 0,
    Preparing = 1,
    Running = 2,
    Stopping = 3,
}

impl ProgressState {
    pub fn ordinal(self) -> u8 {
        self as u8
    }

    pub fn from_ordinal(value: i64) -> Self {
        match value.clamp(0, 3) {
            0 => Self::Off,
            1 => Self::Preparing,
            2 => Self::Running,
            _ => Self::Stopping,
        }
    }

    pub fn from_ordinal_i32(value: i32) -> Self {
        Self::from_ordinal(i64::from(value))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeatStartState {
    pub progress: i32,
    pub progress_state: ProgressState,
    pub middle_count: u8,
    pub coolant_charge: i32,
    pub heatant_charge: i32,
}

impl Default for HeatStartState {
    fn default() -> Self {
        Self {
            progress: 0,
            progress_state: ProgressState::Off,
            middle_count: 0,
            coolant_charge: 0,
            heatant_charge: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeatTileState {
    pub kind: Option<SectionKind>,
    pub start: HeatStartState,
}

impl Default for HeatTileState {
    fn default() -> Self {
        Self { kind: None, start: HeatStartState::default() }
    }
}

pub trait SavedFields {
    fn i64(&self, key: &str) -> Option<i64>;
    fn string(&self, key: &str) -> Option<String>;
}

pub trait SavedFieldsMut {
    fn set_i64(&mut self, key: &str, value: i64);
    fn set_string(&mut self, key: &str, value: &str);
}

pub fn load_state(fields: &dyn SavedFields) -> HeatTileState {
    let kind = match fields.string("section.kind").as_deref() {
        Some("start") => Some(SectionKind::Start),
        Some("end") => Some(SectionKind::End),
        _ => None,
    };
    HeatTileState {
        kind,
        start: HeatStartState {
            progress: fields.i64("progress").unwrap_or(0).clamp(0, i64::from(DEFAULT_WARMUP)) as i32,
            progress_state: ProgressState::from_ordinal(fields.i64("progressState").unwrap_or(0)),
            middle_count: fields.i64("middleCount").unwrap_or(0).clamp(0, 3) as u8,
            coolant_charge: fields.i64("coolantCharge").unwrap_or(0).clamp(0, i64::from(i32::MAX)) as i32,
            heatant_charge: fields.i64("heatantCharge").unwrap_or(0).clamp(0, i64::from(i32::MAX)) as i32,
        },
    }
}

pub fn save_state(state: &HeatTileState, fields: &mut dyn SavedFieldsMut) {
    fields.set_string(
        "section.kind",
        match state.kind {
            Some(SectionKind::Start) => "start",
            Some(SectionKind::End) => "end",
            None => "",
        },
    );
    fields.set_i64("progress", i64::from(state.start.progress));
    fields.set_i64("progressState", i64::from(state.start.progress_state.ordinal()));
    fields.set_i64("middleCount", i64::from(state.start.middle_count));
    fields.set_i64("coolantCharge", i64::from(state.start.coolant_charge));
    fields.set_i64("heatantCharge", i64::from(state.start.heatant_charge));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TankView<'a> {
    pub fluid: Option<&'a str>,
    pub amount: u32,
    pub capacity: u32,
    pub components: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeatRecipeView<'a> {
    pub input_fluid: &'a str,
    pub input_mb: u32,
    pub output: Option<(&'a str, u32)>,
    pub heat_from: i32,
    pub heat_to: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExchangeView<'a> {
    pub cooling: Option<&'a HeatRecipeView<'a>>,
    pub heating: Option<&'a HeatRecipeView<'a>>,
    pub c_in: TankView<'a>,
    pub c_out: TankView<'a>,
    pub h_in: TankView<'a>,
    pub h_out: TankView<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExchangeAmounts {
    pub cooling_input: u32,
    pub heating_input: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeatTransfer<'a> {
    pub cooling_input_fluid: &'a str,
    pub cooling_input_mb: u32,
    pub cooling_output: Option<(&'a str, u32)>,
    pub heating_input_fluid: &'a str,
    pub heating_input_mb: u32,
    pub heating_output: Option<(&'a str, u32)>,
}

fn can_take(tank: TankView<'_>, fluid: &str, amount: u32) -> bool {
    amount > 0 && tank.fluid == Some(fluid) && tank.amount >= amount
}

fn can_fill(tank: TankView<'_>, fluid: &str, amount: u32) -> bool {
    if amount == 0 {
        return true;
    }
    if tank.amount > 0 && (tank.fluid != Some(fluid) || tank.components) {
        return false;
    }
    tank.amount.saturating_add(amount) <= tank.capacity
}

fn scaled_output(recipe: HeatRecipeView<'_>, input_amount: u32) -> Option<Option<(&str, u32)>> {
    let Some((fluid, recipe_output)) = recipe.output else {
        return Some(None);
    };
    if recipe.input_mb == 0 || recipe_output == 0 {
        return None;
    }
    let numerator = u64::from(recipe_output) * u64::from(input_amount);
    if numerator % u64::from(recipe.input_mb) != 0 {
        return None;
    }
    let scaled = numerator / u64::from(recipe.input_mb);
    if scaled == 0 || scaled > u64::from(u32::MAX) {
        return None;
    }
    Some(Some((fluid, scaled as u32)))
}

/// `findExchangeAmounts`: the largest exact integer-mB pair satisfying both heat balance and both
/// recipe input/output ratios.
pub fn find_exchange_amounts(
    cooling: HeatRecipeView<'_>,
    c_in: TankView<'_>,
    c_out: TankView<'_>,
    heating: HeatRecipeView<'_>,
    h_in: TankView<'_>,
    h_out: TankView<'_>,
    max_amount: u32,
) -> Option<ExchangeAmounts> {
    let c_diff = i64::from(cooling.heat_from) - i64::from(cooling.heat_to);
    let h_diff = i64::from(heating.heat_to) - i64::from(heating.heat_from);
    if c_diff < 1 || h_diff < 1 || max_amount == 0 {
        return None;
    }
    for cooling_input in (1..=max_amount).rev() {
        let heat = i64::from(cooling_input) * c_diff;
        if heat % h_diff != 0 {
            continue;
        }
        let heating_input = heat / h_diff;
        if heating_input <= 0 || heating_input > i64::from(max_amount) || heating_input > i64::from(u32::MAX) {
            continue;
        }
        let heating_input = heating_input as u32;
        if !can_take(c_in, cooling.input_fluid, cooling_input)
            || !can_take(h_in, heating.input_fluid, heating_input)
        {
            continue;
        }
        let Some(c_output) = scaled_output(cooling, cooling_input) else { continue };
        let Some(h_output) = scaled_output(heating, heating_input) else { continue };
        let c_ok = c_output.is_none_or(|(fluid, amount)| can_fill(c_out, fluid, amount));
        let h_ok = h_output.is_none_or(|(fluid, amount)| can_fill(h_out, fluid, amount));
        if c_ok && h_ok {
            return Some(ExchangeAmounts { cooling_input, heating_input });
        }
    }
    None
}

pub fn update_progress(state: &mut HeatStartState, warmup: i32) {
    let warmup = warmup.max(1);
    match state.progress_state {
        ProgressState::Stopping => {
            state.progress -= 1;
            if state.progress <= 0 {
                state.progress = 0;
                state.progress_state = ProgressState::Off;
            }
        }
        ProgressState::Preparing | ProgressState::Running => {
            state.progress += 1;
            if state.progress >= warmup {
                state.progress = warmup;
                state.progress_state = ProgressState::Running;
            }
        }
        ProgressState::Off => {}
    }
}

pub fn progress_fraction(state: &HeatStartState, warmup: i32) -> f64 {
    state.progress as f64 / f64::from(warmup.max(1))
}

pub fn packed_progress(state: &HeatStartState, warmup: i32) -> i32 {
    let frames = (progress_fraction(state, warmup) * 120.0).round().clamp(0.0, 120.0) as i32;
    i32::from(state.progress_state.ordinal()) * 128 + frames
}

/// `ExchangeSectionStart.tick` + `craft`: updates the warm-up first, then returns an actual
/// transfer only while the previous state is `RUNNING`.
pub fn tick<'a>(
    state: &mut HeatStartState,
    view: &ExchangeView<'a>,
    end_present: bool,
    warmup: i32,
    throughputs: [u32; 3],
) -> Option<HeatTransfer<'a>> {
    update_progress(state, warmup);
    if !end_present {
        if state.progress_state != ProgressState::Off {
            state.progress_state = ProgressState::Stopping;
        }
        return None;
    }
    let (Some(cooling), Some(heating)) = (view.cooling, view.heating) else {
        state.progress_state = ProgressState::Stopping;
        return None;
    };
    if cooling.heat_from <= heating.heat_from {
        state.progress_state = ProgressState::Stopping;
        return None;
    }
    let c_diff = i64::from(cooling.heat_from) - i64::from(cooling.heat_to);
    let h_diff = i64::from(heating.heat_to) - i64::from(heating.heat_from);
    if c_diff < 1 || h_diff < 1 || !(1..=3).contains(&state.middle_count) {
        state.progress_state = ProgressState::Stopping;
        return None;
    }
    let max_amount = throughputs
        .get(usize::from(state.middle_count - 1))
        .copied()
        .unwrap_or(0);
    let Some(amounts) = find_exchange_amounts(
        *cooling,
        view.c_in,
        view.c_out,
        *heating,
        view.h_in,
        view.h_out,
        max_amount,
    ) else {
        state.progress_state = ProgressState::Stopping;
        return None;
    };
    match state.progress_state {
        ProgressState::Off => {
            state.progress_state = ProgressState::Preparing;
            None
        }
        ProgressState::Running => {
            let c_output = scaled_output(*cooling, amounts.cooling_input).flatten();
            let h_output = scaled_output(*heating, amounts.heating_input).flatten();
            Some(HeatTransfer {
                cooling_input_fluid: view.c_in.fluid.unwrap_or(cooling.input_fluid),
                cooling_input_mb: amounts.cooling_input,
                cooling_output: c_output,
                heating_input_fluid: view.h_in.fluid.unwrap_or(heating.input_fluid),
                heating_input_mb: amounts.heating_input,
                heating_output: h_output,
            })
        }
        ProgressState::Preparing | ProgressState::Stopping => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tank<'a>(fluid: &'a str, amount: u32) -> TankView<'a> {
        TankView { fluid: Some(fluid), amount, capacity: TANK_CAPACITY, components: false }
    }

    fn oil_recipes<'a>() -> (HeatRecipeView<'a>, HeatRecipeView<'a>) {
        let cooling = HeatRecipeView {
            input_fluid: "buildcraftenergy:oil_heat_1",
            input_mb: 10,
            output: Some(("buildcraftenergy:oil", 10)),
            heat_from: 1,
            heat_to: 0,
        };
        let heating = HeatRecipeView {
            input_fluid: "buildcraftenergy:oil",
            input_mb: 10,
            output: Some(("buildcraftenergy:oil_heat_1", 10)),
            heat_from: 0,
            heat_to: 1,
        };
        (cooling, heating)
    }

    #[test]
    fn facing_and_rotation_match_bcce() {
        assert_eq!(Face::North.clockwise(), Face::East);
        assert_eq!(Face::North.counter_clockwise(), Face::West);
        assert_eq!(Face::North.opposite(), Face::South);
        assert_eq!(Face::North.rotate_next(), Face::East);
        assert_eq!(Face::West.rotate_next(), Face::North);
        assert_eq!(rotation(Face::North, 1), (Face::East, false));
        assert_eq!(rotation(Face::North, 5), (Face::South, true));
    }

    #[test]
    fn scan_order_and_unloaded_neighbours() {
        let origin = [0, 0, 0];
        // Facing north: the start side is east (+X), the end side west (-X).
        let chain = scan_chain(origin, Face::North, |pos| match pos {
            [1, 0, 0] | [-1, 0, 0] | [-2, 0, 0] => Neighbor::Exchanger(Face::North),
            _ => Neighbor::Other,
        })
        .unwrap();
        assert_eq!(chain, vec![[1, 0, 0], [0, 0, 0], [-1, 0, 0], [-2, 0, 0]]);
        let unloaded = scan_chain(origin, Face::North, |pos| {
            if pos == [-1, 0, 0] { Neighbor::Unloaded } else { Neighbor::Other }
        });
        assert_eq!(unloaded, None);
        assert_eq!(scan_chain(origin, Face::North, |_| Neighbor::Other), Some(vec![origin]));
    }

    #[test]
    fn structure_plan_keeps_retained_order_and_clears_invalid_chains() {
        let kinds = [
            Some(SectionKind::End),
            None,
            Some(SectionKind::Start),
            None,
            Some(SectionKind::Start),
        ];
        assert_eq!(
            plan_structure(&kinds),
            StructurePlan::Valid {
                start_sources: vec![2, 4],
                end_sources: vec![0],
                start_dest: 0,
                end_dest: 4,
                middle_count: 3,
            }
        );
        assert_eq!(
            plan_structure(&[Some(SectionKind::Start), Some(SectionKind::End)]),
            StructurePlan::Invalid { clear: vec![0, 1] }
        );
        assert_eq!(middle_count(3), Some(1));
        assert_eq!(middle_count(4), Some(2));
        assert_eq!(middle_count(5), Some(3));
        assert_eq!(middle_count(2), None);
        assert_eq!(middle_count(6), None);
        assert_eq!(throughput(1), Some(5));
        assert_eq!(throughput(2), Some(10));
        assert_eq!(throughput(3), Some(20));
    }

    #[test]
    fn three_four_and_five_segment_throughputs() {
        let (cooling, heating) = oil_recipes();
        for (middle, expected) in [(1, 5), (2, 10), (3, 20)] {
            let c_in = tank("buildcraftenergy:oil_heat_1", 100);
            let c_out = TankView { capacity: TANK_CAPACITY, ..Default::default() };
            let h_in = tank("buildcraftenergy:oil", 100);
            let h_out = TankView { capacity: TANK_CAPACITY, ..Default::default() };
            let amount = find_exchange_amounts(
                cooling,
                c_in,
                c_out,
                heating,
                h_in,
                h_out,
                throughput(middle).unwrap(),
            )
            .unwrap();
            assert_eq!(amount.cooling_input, expected);
            assert_eq!(amount.heating_input, expected);
        }
    }

    #[test]
    fn lava_water_consumed_balances_at_ten_and_twenty() {
        let cooling = HeatRecipeView {
            input_fluid: "minecraft:lava",
            input_mb: 5,
            output: None,
            heat_from: 4,
            heat_to: 2,
        };
        let heating = HeatRecipeView {
            input_fluid: "minecraft:water",
            input_mb: 10,
            output: None,
            heat_from: 0,
            heat_to: 1,
        };
        let amount = find_exchange_amounts(
            cooling,
            tank("minecraft:lava", 100),
            TankView { capacity: 0, ..Default::default() },
            heating,
            tank("minecraft:water", 100),
            TankView { capacity: 0, ..Default::default() },
            20,
        )
        .unwrap();
        assert_eq!(amount, ExchangeAmounts { cooling_input: 10, heating_input: 20 });
    }

    #[test]
    fn scaling_ratios_and_shortage_shrink_the_exchange() {
        let cooling = HeatRecipeView {
            input_fluid: "a:c",
            input_mb: 2,
            output: Some(("a:c_cool", 1)),
            heat_from: 2,
            heat_to: 1,
        };
        let heating = HeatRecipeView {
            input_fluid: "a:h",
            input_mb: 2,
            output: Some(("a:h_hot", 1)),
            heat_from: 0,
            heat_to: 1,
        };
        let amount = find_exchange_amounts(
            cooling,
            tank("a:c", 6),
            TankView { capacity: 100, ..Default::default() },
            heating,
            tank("a:h", 100),
            TankView { capacity: 100, ..Default::default() },
            20,
        )
        .unwrap();
        assert_eq!(amount, ExchangeAmounts { cooling_input: 6, heating_input: 6 });
        assert_eq!(scaled_output(cooling, 6), Some(Some(("a:c_cool", 3))));
        assert_eq!(scaled_output(cooling, 5), None);
        // A full output tank prevents the largest value and selects the next valid one.
        let blocked = find_exchange_amounts(
            cooling,
            tank("a:c", 6),
            TankView {
                fluid: Some("a:c_cool"),
                amount: 100,
                capacity: 100,
                components: false,
            },
            heating,
            tank("a:h", 6),
            TankView { capacity: 100, ..Default::default() },
            6,
        );
        assert_eq!(blocked, None);
    }

    #[test]
    fn warmup_runs_for_120_ticks_and_stopping_never_transfers() {
        let (cooling, heating) = oil_recipes();
        let c_out = TankView { capacity: TANK_CAPACITY, ..Default::default() };
        let h_out = TankView { capacity: TANK_CAPACITY, ..Default::default() };
        let view = ExchangeView {
            cooling: Some(&cooling),
            heating: Some(&heating),
            c_in: tank("buildcraftenergy:oil_heat_1", 1000),
            c_out,
            h_in: tank("buildcraftenergy:oil", 1000),
            h_out,
        };
        let mut state = HeatStartState { middle_count: 1, ..Default::default() };
        for _ in 0..120 {
            assert!(tick(&mut state, &view, true, 120, THROUGHPUT).is_none());
            assert_eq!(state.progress_state, ProgressState::Preparing);
        }
        let transfer = tick(&mut state, &view, true, 120, THROUGHPUT).unwrap();
        assert_eq!(transfer.cooling_input_mb, 5);
        assert_eq!(state.progress_state, ProgressState::Running);
        assert_eq!(packed_progress(&state, 120), 2 * 128 + 120);

        assert!(tick(&mut state, &ExchangeView { cooling: None, ..view }, true, 120, THROUGHPUT).is_none());
        assert_eq!(state.progress_state, ProgressState::Stopping);
        assert!(tick(&mut state, &view, true, 120, THROUGHPUT).is_none(), "stopping keeps cooling");
        assert_eq!(state.progress_state, ProgressState::Stopping);
        let no_recipe = ExchangeView { cooling: None, ..view };
        for _ in 0..130 {
            if state.progress_state == ProgressState::Off {
                break;
            }
            tick(&mut state, &no_recipe, false, 120, THROUGHPUT);
        }
        assert_eq!(state.progress, 0);
        assert_eq!(state.progress_state, ProgressState::Off);
    }

    #[test]
    fn heat_exchange_save_fields_round_trip() {
        #[derive(Default)]
        struct Map {
            ints: std::collections::BTreeMap<String, i64>,
            strings: std::collections::BTreeMap<String, String>,
        }
        impl SavedFields for Map {
            fn i64(&self, key: &str) -> Option<i64> {
                self.ints.get(key).copied()
            }
            fn string(&self, key: &str) -> Option<String> {
                self.strings.get(key).cloned()
            }
        }
        impl SavedFieldsMut for Map {
            fn set_i64(&mut self, key: &str, value: i64) {
                self.ints.insert(key.to_owned(), value);
            }
            fn set_string(&mut self, key: &str, value: &str) {
                self.strings.insert(key.to_owned(), value.to_owned());
            }
        }
        let state = HeatTileState {
            kind: Some(SectionKind::Start),
            start: HeatStartState {
                progress: 77,
                progress_state: ProgressState::Running,
                middle_count: 2,
                coolant_charge: 3,
                heatant_charge: 4,
            },
        };
        let mut map = Map::default();
        save_state(&state, &mut map);
        assert_eq!(load_state(&map), state);
    }
}
