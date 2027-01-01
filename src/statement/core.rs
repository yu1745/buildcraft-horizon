//! The statement system without the game: what a statement is, the registry the gate and the
//! GUI read, the wrappers that carry a side, parameters, the saved form, and the formulas the
//! core triggers and actions use. Nothing here names a Horizon type: `tests/statement.rs` runs
//! this module on its own, and `src/statement/host.rs` gives `World` its game.
//!
//! BCCE's classes (`lib/statement`, `lib/internal/statement`, `core/statements`) are the source:
//! `IStatement` -> [`Statement`], `TriggerWrapper`/`ActionWrapper` -> [`Wrapper`],
//! `FullStatement` -> [`FullStatement`], `StatementType` -> [`Wrapper::wrap`] and the
//! `read_*`/`write_*` functions, `IStatementContainer` -> [`World`].

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, Once};

/// A block position, as the level gives it.
pub type Pos = [i32; 3];

/// `EnumPipePart.CENTER`'s index: the statement is on the container itself, not a side.
pub const CENTER: u8 = 6;

/// A saved compound, as the pure side sees it: every tag variant Horizon has, so a stack's
/// components survive a round trip without this module knowing what they mean.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Nbt {
    #[default]
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    /// The float's bits, as `Tag::Float` keeps them.
    Float(u32),
    /// The double's bits, as `Tag::Double` keeps them.
    Double(u64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(BTreeMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    pub fn compound() -> Self {
        Self::Compound(BTreeMap::new())
    }

    pub fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Self::Compound(map) => map.get(key),
            _ => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn get_byte(&self, key: &str) -> Option<i8> {
        match self.get(key)? {
            Self::Byte(value) => Some(*value),
            Self::Short(value) => i8::try_from(*value).ok(),
            Self::Int(value) => i8::try_from(*value).ok(),
            _ => None,
        }
    }

    pub fn get_int(&self, key: &str) -> Option<i32> {
        match self.get(key)? {
            Self::Byte(value) => Some(i32::from(*value)),
            Self::Short(value) => Some(i32::from(*value)),
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn put(&mut self, key: impl Into<String>, value: Nbt) {
        if let Self::Compound(map) = self {
            map.insert(key.into(), value);
        }
    }

    pub fn as_compound(&self) -> Option<&BTreeMap<String, Nbt>> {
        match self {
            Self::Compound(map) => Some(map),
            _ => None,
        }
    }
}

/// An item stack as a statement parameter keeps it: the `ItemStack.to_nbt` compound. `id` and
/// `components` decide which item it is; `count` is kept for `StatementParameterItemStackExact`.
#[derive(Clone, Debug, PartialEq)]
pub struct StackParam(pub Nbt);

impl StackParam {
    pub fn empty() -> Self {
        Self(Nbt::compound())
    }

    pub fn id(&self) -> Option<&str> {
        self.0.get_str("id")
    }

    pub fn count(&self) -> u32 {
        match self.0.get("count") {
            Some(Nbt::Byte(value)) => u32::try_from(*value).unwrap_or(0),
            Some(Nbt::Short(value)) => u32::try_from(*value).unwrap_or(0),
            Some(Nbt::Int(value)) => u32::try_from(*value).unwrap_or(0),
            Some(Nbt::Long(value)) => u32::try_from(*value).unwrap_or(0),
            _ => u32::from(self.id().is_some()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.id().is_none()
    }

    /// The same item with the same components, the count apart (`StackUtil.canMerge`).
    pub fn same_item(&self, other: &Self) -> bool {
        match (self.id(), other.id()) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a == b
                    && self.0.get("components").cloned().unwrap_or(Nbt::End)
                        == other.0.get("components").cloned().unwrap_or(Nbt::End)
            }
            _ => false,
        }
    }

    pub fn with_count(&self, count: u32) -> Self {
        let mut out = self.clone();
        out.set_count(count);
        out
    }

    pub fn set_count(&mut self, count: u32) {
        if count == 0 {
            *self = Self::empty();
        } else if let Nbt::Compound(map) = &mut self.0 {
            map.insert("count".into(), Nbt::Int(count.min(i32::MAX as u32) as i32));
        }
    }
}

/// `BuildCraftApi.ITEM_LISTS.isList`: item lists are not ported yet (no `ItemListAdapter`
/// counterpart on Horizon), so this is the hook a later package replaces.
pub fn stack_is_list(_: &StackParam) -> bool {
    false
}

/// `BuildCraftApi.ITEM_LISTS.matches`: the list hook, with no list registered it never answers.
pub fn item_list_matches(_: &StackParam, _: &StackParam) -> bool {
    false
}

/// `StackUtil.canStacksOrListsMerge`: the same item and components, or a list answering for
/// either side. Until lists are ported the list branch is the documented degradation.
pub fn stacks_or_lists_merge(filter: &StackParam, test: &StackParam) -> bool {
    if stack_is_list(filter) {
        return item_list_matches(filter, test);
    }
    if stack_is_list(test) {
        return item_list_matches(test, filter);
    }
    test.same_item(filter)
}

/// BCCE's `StatementMouseClick`: which button, and Shift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Click {
    /// 0 left, 1 right.
    pub button: u8,
    pub shift: bool,
}

impl Click {
    pub fn left() -> Self {
        Self { button: 0, shift: false }
    }

    pub fn right() -> Self {
        Self { button: 1, shift: false }
    }
}

/// A fluid with its components, as a tank holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct FluidParam {
    pub fluid: String,
    pub components: Option<Nbt>,
}

impl FluidParam {
    pub fn same_fluid(&self, other: &Self) -> bool {
        self.fluid == other.fluid && self.components == other.components
    }
}

/// What a statement parameter is (`IStatementParameter`). The three built-in kinds are the
/// core's; anything a later package registers travels as `Custom`, with its own tag reader and
/// writer in [`ParameterType`].
#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    /// `StatementParameterItemStack`: the item and its components, the count ignored by equality.
    Stack(StackParam),
    /// `StatementParameterItemStackExact`: the item, its components and its count.
    StackExact(StackParam),
    /// `StatementParamGateSideOnly`: all sides or the gate's own side.
    GateSideOnly(bool),
    /// A parameter a later package registered (`ParameterType`).
    Custom { kind: String, data: Nbt },
}

/// `IStatementParameter.DrawType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawType {
    SpriteOnly,
    StackOnly,
    StackOnlyOrQuestionMark,
    SpriteStack,
    SpriteStackOrQuestionMark,
    StackOrQuestionMarkThenSprite,
    StackSprite,
}

impl Parameter {
    pub fn kind(&self) -> &str {
        match self {
            Self::Stack(_) => "buildcraft:stack",
            Self::StackExact(_) => "buildcraft:stackExact",
            Self::GateSideOnly(_) => "buildcraft:redstoneGateSideOnly",
            Self::Custom { kind, .. } => kind,
        }
    }

    pub fn item_stack(&self) -> Option<StackParam> {
        match self {
            Self::Stack(stack) | Self::StackExact(stack) => (!stack.is_empty()).then(|| stack.clone()),
            _ => None,
        }
    }

    pub fn draw_type(&self) -> DrawType {
        match self {
            Self::Stack(_) => DrawType::SpriteStack,
            Self::StackExact(_) => DrawType::SpriteStack,
            Self::GateSideOnly(_) => DrawType::SpriteOnly,
            Self::Custom { kind, .. } => parameter_type(kind).map_or(DrawType::SpriteStack, |ty| (ty.draw_type)(self)),
        }
    }

    pub fn sprite(&self) -> Option<String> {
        match self {
            Self::GateSideOnly(specific) => specific.then(|| "buildcraftcore:gui/triggers/redstone_gate_side_only".to_owned()),
            Self::Custom { kind, .. } if parameter_sprite(kind).is_some() => parameter_sprite(kind)?(self),
            Self::Custom { .. } => None,
            _ => None,
        }
    }

    /// `IStatementParameter.onClick`: the parameter to set, or none to open the possible values.
    pub fn on_click(&self, carried: Option<&StackParam>, click: Click, max_stack: u32) -> Option<Parameter> {
        match self {
            Self::Stack(_) => Some(match carried {
                Some(stack) if !stack.is_empty() => Self::Stack(stack.with_count(1)),
                _ => Self::Stack(StackParam::empty()),
            }),
            Self::StackExact(stack) => {
                let delta = if click.shift { 16 } else { 1 };
                let step = if click.button == 0 { i64::from(delta) } else { -i64::from(delta) };
                let mut next = stack.clone();
                match carried {
                    Some(held) if !held.is_empty() && !held.same_item(stack) => next = held.clone(),
                    Some(held) if !held.is_empty() => {
                        let count = i64::from(next.count()) + step;
                        if count <= 0 || next.is_empty() {
                            return Some(Self::StackExact(StackParam::empty()));
                        }
                        next.set_count(u32::try_from(count).unwrap_or(0).min(max_stack.max(1)));
                    }
                    Some(_) | None => {
                        let count = i64::from(next.count()) + step;
                        if count <= 0 || next.is_empty() {
                            return Some(Self::StackExact(StackParam::empty()));
                        }
                        next.set_count(u32::try_from(count).unwrap_or(0).min(max_stack.max(1)));
                    }
                }
                Some(Self::StackExact(next))
            }
            Self::GateSideOnly(_) => None,
            Self::Custom { kind, .. } => parameter_type(kind).and_then(|ty| (ty.on_click)(self, carried, click, max_stack)),
        }
    }

    /// `IStatementParameter.getPossible`; `None` or an empty list means none.
    pub fn possible(&self) -> Vec<Parameter> {
        match self {
            // `StatementParamGateSideOnly`: the current value first, then the other.
            Self::GateSideOnly(specific) => vec![Self::GateSideOnly(*specific), Self::GateSideOnly(!specific)],
            Self::Custom { kind, .. } => parameter_type(kind).map_or_else(Vec::new, |ty| (ty.possible)(self)),
            _ => Vec::new(),
        }
    }

    /// `IStatementParameter.isPossibleOrdered`.
    pub fn possible_ordered(&self) -> bool {
        match self {
            Self::Custom { kind, .. } => parameter_type(kind).is_some_and(|ty| (ty.possible_ordered)(self)),
            _ => false,
        }
    }

    pub fn rotate_left(&self) -> Parameter {
        match self {
            Self::Custom { kind, .. } => parameter_type(kind).map_or_else(|| self.clone(), |ty| (ty.rotate_left)(self)),
            _ => self.clone(),
        }
    }
}

/// A registered parameter kind a later package adds (`StatementManager.registerParameter`).
#[derive(Clone, Copy)]
pub struct ParameterType {
    pub read: fn(&Nbt) -> Option<Parameter>,
    pub write: fn(&Parameter, &mut Nbt),
    pub on_click: fn(&Parameter, Option<&StackParam>, Click, u32) -> Option<Parameter>,
    pub possible: fn(&Parameter) -> Vec<Parameter>,
    pub possible_ordered: fn(&Parameter) -> bool,
    pub rotate_left: fn(&Parameter) -> Parameter,
    pub draw_type: fn(&Parameter) -> DrawType,
}

/// `StatementType`'s two classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementClass {
    Trigger,
    Action,
}

/// Where a statement is evaluated: `ITriggerInternal`, `ITriggerInternalSided` or
/// `ITriggerExternal` (and the action forms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Internal,
    InternalSided,
    External,
    /// BCCE's `TriggerPower` is both an internal and an external trigger: on the container's own
    /// tile when it has no side, on a neighbour when it has one.
    InternalOrExternal,
}

/// What a wrapper carries besides its statement: the container calls a trigger with this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StmtCtx {
    pub part: u8,
    pub side: Option<u8>,
    pub external: bool,
}

impl StmtCtx {
    pub fn internal() -> Self {
        Self { part: CENTER, side: None, external: false }
    }

    pub fn internal_sided(side: u8) -> Self {
        Self { part: side, side: Some(side), external: false }
    }

    pub fn external(side: u8) -> Self {
        Self { part: side, side: Some(side), external: true }
    }

    /// The face of the target a gate reaches it through: `side.getOpposite()`.
    pub fn target_side(&self) -> Option<u8> {
        self.side.map(opposite)
    }
}

/// How much an inventory trigger needs read from a container. `capacity` asks the slot's limit;
/// `probe` simulates an insert (nothing is written: the transaction is aborted).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemNeed {
    pub capacity: bool,
    pub probe_one: bool,
    pub probe_full: bool,
}

/// One item slot as a trigger sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemSlotView {
    pub held: Option<StackParam>,
    pub count: u32,
    /// The slot's capacity while it holds `held` (`getSlotLimit` capped by the stack's own max).
    pub cap_held: u32,
    /// The slot's capacity for the searched stack, or 64 when nothing is searched.
    pub cap_searched: u32,
    /// Whether simulating an insert of one searched item would take it.
    pub probe_one: bool,
    /// How many searched items a simulated insert of a full stack would take.
    pub probe_full: u32,
}

/// How much a fluid trigger needs read from a tank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FluidNeed {
    pub capacity: bool,
    pub fill_one: bool,
}

/// One tank as a trigger sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct FluidSlotView {
    pub fluid: Option<FluidParam>,
    pub amount: u32,
    pub capacity: u32,
    /// Whether simulating a fill with one mB of the searched fluid would go in.
    pub fill_one: bool,
}

/// What the trigger and action formulas ask of the world. The host gives it the game; the tests
/// give it a plain table. Nothing here allocates beyond the snapshots the caller asks for.
pub trait World {
    fn robot_station(&mut self, _op: &str, _args: &[Option<Parameter>]) -> bool { false }
    fn plug_choices(&mut self, _class: StatementClass, _out: &mut Vec<Wrapper>) {}
    fn pulsar(&mut self, _side: u8, _single: bool) {}
    fn stripes_direction(&mut self, _side: u8) {}
    fn pipe_timer(&mut self, _period: i64) -> bool { false }
    fn pipe_light(&mut self, _side: u8) -> Option<bool> { None }
    fn pipe_has_item(&mut self, _filter: Option<&StackParam>) -> bool { false }
    fn pipe_has_fluid(&mut self, _filter: Option<&FluidParam>) -> bool { false }
    fn pipe_requests_power(&mut self) -> bool { false }
    fn pipe_colour(&mut self, _dye: u8) {}
    fn pipe_preset(&mut self, _slot: usize) {}
    fn pipe_limit(&mut self, _kind: &str, _shift: u8) {}
    fn pipe_signals(&self) -> u16 { 0 }
    fn emit_signals(&mut self, _mask: u16) {}
    fn container_is_redstone(&self) -> bool;
    fn container_side(&self) -> Option<u8>;
    fn redstone_input(&mut self, side: Option<u8>) -> i32;
    fn set_redstone_output(&mut self, side: Option<u8>, value: i32) -> bool;

    fn items(&mut self, ctx: StmtCtx, searched: Option<&StackParam>, need: ItemNeed) -> Option<Vec<ItemSlotView>>;
    fn fluids(&mut self, ctx: StmtCtx, searched: Option<&FluidParam>, need: FluidNeed) -> Option<Vec<FluidSlotView>>;
    fn has_items(&mut self, ctx: StmtCtx) -> bool;
    fn has_fluids(&mut self, ctx: StmtCtx) -> bool;
    fn contained_fluid(&mut self, stack: &StackParam) -> Option<FluidParam>;
    fn mj(&mut self, ctx: StmtCtx) -> Option<(i64, i64)>;
    fn has_mj(&mut self, ctx: StmtCtx) -> bool;
    fn engine_stage(&mut self, ctx: StmtCtx) -> Option<u8>;
    fn work(&mut self, ctx: StmtCtx) -> Option<bool>;
    fn has_work(&mut self, ctx: StmtCtx) -> bool;
    fn machine_accepts(&mut self, ctx: StmtCtx, mode: ControlMode) -> bool;
    fn set_machine_mode(&mut self, ctx: StmtCtx, mode: ControlMode) -> bool;
}

/// `IControllable.Mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlMode {
    On,
    Off,
    Loop,
}

/// A statement (`IStatement`). The registry keeps `&'static` ones; a later package adds its own
/// by calling [`register_statement`].
pub trait Statement: Send + Sync {
    fn id(&self) -> &'static str;
    fn class(&self) -> StatementClass;
    fn scope(&self) -> Scope;

    fn min_parameters(&self) -> usize {
        0
    }

    fn max_parameters(&self) -> usize {
        0
    }

    fn description_key(&self) -> &'static str;

    /// A dye argument for a localized statement description.
    fn description_arg(&self) -> Option<&'static str> {
        None
    }

    /// The icon's texture path under the namespace's `textures/`, e.g.
    /// `buildcraftcore:gui/triggers/trigger_true`.
    fn icon(&self) -> &'static str;

    /// `IStatement.getPossible`: the family, this statement included.
    fn possible(&self) -> &'static [&'static dyn Statement];

    fn create_parameter(&self, index: usize) -> Option<Parameter>;

    /// `IStatement.createParameter(old, index)`: the old parameter when it is still valid, else a
    /// fresh default. An empty slot stays empty.
    fn validate_parameter(&self, index: usize, old: Option<Parameter>) -> Option<Parameter> {
        if index >= self.max_parameters() {
            return None;
        }
        match old {
            Some(old) if Some(old.kind()) == self.create_parameter(index).as_ref().map(Parameter::kind) => Some(old),
            _ => self.create_parameter(index),
        }
    }

    fn on_click_parameter(&self, _index: usize, param: &Parameter, carried: Option<&StackParam>, click: Click, max_stack: u32) -> Option<Parameter> {
        param.on_click(carried, click, max_stack)
    }

    fn is_active(&self, _world: &mut dyn World, _ctx: StmtCtx, _params: &[Option<Parameter>]) -> bool {
        false
    }

    fn activate(&self, _world: &mut dyn World, _ctx: StmtCtx, _params: &[Option<Parameter>]) {}

    fn deactivate(&self, _world: &mut dyn World, _ctx: StmtCtx, _params: &[Option<Parameter>]) {}

    fn single_action_tick(&self) -> bool {
        false
    }

    /// `IStatement.rotateLeft`; `None` leaves the statement as it is.
    fn rotate_left(&self) -> Option<&'static dyn Statement> {
        None
    }
}

/// `EnumPipePart.getIndex`: a face's direction number, CENTER 6.
pub fn part_of(side: Option<u8>) -> u8 {
    side.unwrap_or(CENTER)
}

pub fn opposite(side: u8) -> u8 {
    match side {
        0 => 1,
        1 => 0,
        2 => 3,
        3 => 2,
        4 => 5,
        5 => 4,
        _ => CENTER,
    }
}

/// `EnumPipePart.next`: the order the wrapper's generated sides walk.
pub fn next_part(part: u8) -> u8 {
    match part {
        0 => 5,
        5 => 2,
        2 => 3,
        3 => 1,
        1 => 4,
        4 => 0,
        _ => 0,
    }
}

/// `Direction.getClockWise`, for the faces that have one.
pub fn clockwise(part: u8) -> u8 {
    match part {
        2 => 5,
        5 => 3,
        3 => 4,
        4 => 2,
        _ => part,
    }
}

/// A statement with the side it is on: BCCE's `StatementWrapper`.
#[derive(Clone, Copy)]
pub struct Wrapper {
    pub statement: &'static dyn Statement,
    pub part: u8,
}

impl std::fmt::Debug for Wrapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wrapper").field("id", &self.statement.id()).field("part", &self.part).finish()
    }
}

impl PartialEq for Wrapper {
    fn eq(&self, other: &Self) -> bool {
        self.part == other.part && self.statement.id() == other.statement.id()
    }
}

impl Eq for Wrapper {}

impl Wrapper {
    pub fn id(&self) -> &'static str {
        self.statement.id()
    }

    pub fn ctx(&self) -> StmtCtx {
        match self.statement.scope() {
            Scope::Internal => StmtCtx::internal(),
            Scope::InternalSided => StmtCtx::internal_sided(self.part),
            Scope::External => StmtCtx::external(self.part),
            Scope::InternalOrExternal => {
                if self.part == CENTER {
                    StmtCtx::internal()
                } else {
                    StmtCtx::external(self.part)
                }
            }
        }
    }

    /// `TriggerWrapper.wrap` / `ActionWrapper.wrap`: a statement at a side, or the container's
    /// own. A sided or external statement without a side is not wrapped (BCCE throws).
    pub fn wrap(statement: &'static dyn Statement, side: Option<u8>) -> Option<Self> {
        match statement.scope() {
            Scope::Internal => Some(Self { statement, part: CENTER }),
            Scope::InternalOrExternal => Some(Self {
                statement,
                part: side.filter(|side| *side < 6).unwrap_or(CENTER),
            }),
            Scope::InternalSided | Scope::External => {
                let side = side?;
                (side < 6).then_some(Self { statement, part: side })
            }
        }
    }

    /// `StatementWrapper.getPossible`: the family at this side, then the same statement at the
    /// five other sides.
    pub fn possible(&self) -> Vec<Wrapper> {
        let mut out = Vec::with_capacity(self.statement.possible().len() + 5);
        for statement in self.statement.possible() {
            out.push(Self { statement: *statement, part: self.part });
        }
        if self.part != CENTER {
            let mut part = self.part;
            for _ in 0..5 {
                part = next_part(part);
                out.push(Self { statement: self.statement, part });
            }
        }
        out
    }

    /// `StatementWrapper.rotateLeft`.
    pub fn rotate_left(&self) -> Wrapper {
        let statement = self.statement.rotate_left().unwrap_or(self.statement);
        Self { statement, part: clockwise(self.part) }
    }

    pub fn is_possible_ordered(&self) -> bool {
        false
    }

    /// `ActionWrapper.targetsSameSetting`: two actions writing one logical setting.
    pub fn targets_same_setting(&self, other: &Wrapper) -> bool {
        if self.part != other.part {
            return false;
        }
        if self.statement.id() == other.statement.id() {
            return true;
        }
        contains_variant(self.statement.possible(), other.statement) && contains_variant(other.statement.possible(), self.statement)
    }
}

/// `GuiElementStatement.onMouseClicked`'s candidate list: the wrapper's family, with a leading
/// empty cell when the family is not ordered (`OFFSET_HOVER[0]`), then only those the container
/// offers (`StatementContext.getAllPossible`). The empty cell is kept and is not selectable.
pub fn statement_choices(wrapper: Option<Wrapper>, available: &[Wrapper]) -> Vec<Option<Wrapper>> {
    let Some(wrapper) = wrapper else { return Vec::new() };
    let mut out: Vec<Option<Wrapper>> = Vec::new();
    if !wrapper.is_possible_ordered() {
        out.push(None);
    }
    for candidate in wrapper.possible() {
        if available.contains(&candidate) {
            out.push(Some(candidate));
        }
    }
    out
}

fn contains_variant(variants: &'static [&'static dyn Statement], candidate: &'static dyn Statement) -> bool {
    variants.iter().any(|variant| std::ptr::eq(*variant, candidate) || variant.id() == candidate.id())
}

/// BCCE's `StatementWrapper.compareTo`: the container's own statements first, then the sides by
/// descending direction number; within one delegate, the order of its `getPossible` array; else
/// the id.
pub fn compare_wrappers(a: &Wrapper, b: &Wrapper) -> std::cmp::Ordering {
    if a.part != b.part {
        return b.part.cmp(&a.part);
    }
    if std::ptr::eq(a.statement, b.statement) {
        return std::cmp::Ordering::Equal;
    }
    let (pa, pb) = (a.statement.possible(), b.statement.possible());
    if std::ptr::eq(pa.as_ptr(), pb.as_ptr()) {
        let ia = pa.iter().position(|s| std::ptr::eq(*s, a.statement));
        let ib = pb.iter().position(|s| std::ptr::eq(*s, b.statement));
        if let (Some(ia), Some(ib)) = (ia, ib)
            && ia != ib
        {
            return ia.cmp(&ib);
        }
    }
    a.id().cmp(b.id())
}

/// A gate's `StatementPair`: a trigger and an action, each with its parameters.
#[derive(Clone, Debug)]
pub struct Rule {
    pub trigger: FullStatement,
    pub action: FullStatement,
    /// `ActionWrapper.isActive`: `IActionSingle` actions skip a repeat while it is set.
    pub action_active: bool,
}

impl Rule {
    pub fn new(trigger_params: usize, action_params: usize) -> Self {
        Self {
            trigger: FullStatement::new(StatementClass::Trigger, trigger_params),
            action: FullStatement::new(StatementClass::Action, action_params),
            action_active: false,
        }
    }
}

/// What one `resolveActions` pass found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    pub trigger_on: Vec<bool>,
    pub action_on: Vec<bool>,
    pub is_on: bool,
}

/// `GateLogic.resolveActions`, the part that does not need the pipe: groups split by
/// `connections`, AND or OR inside a group, actions deactivated when their group is not active,
/// and the ordered override where a later active row writing the same setting wins.
pub fn resolve(world: &mut dyn World, rules: &mut [Rule], connections: &[bool], and_logic: bool) -> Resolution {
    let mut out = Resolution {
        trigger_on: vec![false; rules.len()],
        action_on: vec![false; rules.len()],
        is_on: false,
    };
    let mut pending: Vec<(usize, Wrapper, StmtCtx, Vec<Option<Parameter>>)> = Vec::new();
    let mut group_count = 0usize;
    let mut group_active = 0usize;

    for index in 0..rules.len() {
        let rule = &rules[index];
        group_count += 1;
        if let Some(wrapper) = rule.trigger.statement {
            let ctx = wrapper.ctx();
            if wrapper.statement.is_active(world, ctx, &rule.trigger.params) {
                group_active += 1;
                out.trigger_on[index] = true;
            }
        }
        let closes = index >= connections.len() || !connections[index];
        if !closes {
            continue;
        }
        let active = if and_logic { group_active == group_count } else { group_active > 0 };
        for offset in (0..group_count).rev() {
            let action_index = index - offset;
            let rule = &mut rules[action_index];
            match rule.action.statement {
                None => out.action_on[action_index] = active,
                Some(wrapper) if active => pending.push((action_index, wrapper, wrapper.ctx(), rule.action.params.clone())),
                Some(wrapper) => {
                    let ctx = wrapper.ctx();
                    wrapper.statement.deactivate(world, ctx, &rule.action.params);
                    rule.action_active = false;
                }
            }
        }
        group_active = 0;
        group_count = 0;
    }

    for index in 0..pending.len() {
        let (slot, wrapper, ctx, params) = pending[index].clone();
        let overridden = pending[index + 1..].iter().any(|(_, later, _, _)| wrapper.targets_same_setting(later));
        if overridden {
            wrapper.statement.deactivate(world, ctx, &params);
            rules[slot].action_active = false;
            continue;
        }
        let rule = &mut rules[slot];
        if rule.action_active && wrapper.statement.single_action_tick() {
            out.action_on[slot] = true;
            continue;
        }
        out.action_on[slot] = true;
        out.is_on = true;
        wrapper.statement.activate(world, ctx, &params);
        rule.action_active = true;
    }
    out
}

/// The saved full statement: BCCE's `FullStatement`. Keys are `s` for the wrapper and `0`, `1`, …
/// for the parameters.
#[derive(Clone, Debug)]
pub struct FullStatement {
    pub class: StatementClass,
    pub statement: Option<Wrapper>,
    pub params: Vec<Option<Parameter>>,
}

impl FullStatement {
    pub fn new(class: StatementClass, max_params: usize) -> Self {
        Self { class, statement: None, params: vec![None; max_params] }
    }

    pub fn get(&self) -> Option<Wrapper> {
        self.statement
    }

    /// `FullStatement.set`: the parameters are re-validated for the new statement.
    pub fn set(&mut self, statement: Option<Wrapper>) {
        self.statement = statement;
        match statement {
            None => self.params.iter_mut().for_each(|param| *param = None),
            Some(wrapper) => {
                for index in 0..self.params.len() {
                    if index >= wrapper.statement.max_parameters() {
                        self.params[index] = None;
                    } else {
                        self.params[index] = wrapper.statement.validate_parameter(index, self.params[index].take());
                    }
                }
            }
        }
    }

    pub fn can_set(&self, statement: Option<Wrapper>) -> bool {
        match statement {
            None => true,
            Some(wrapper) => wrapper.statement.min_parameters() <= self.params.len(),
        }
    }

    pub fn set_param(&mut self, index: usize, param: Option<Parameter>) {
        if index >= self.params.len() {
            return;
        }
        let Some(wrapper) = self.statement else {
            self.params[index] = None;
            return;
        };
        self.params[index] = match param {
            None => None,
            Some(param) => wrapper.statement.validate_parameter(index, Some(param)),
        };
    }

    pub fn read_nbt(&mut self, nbt: &Nbt) {
        let wrapper = nbt.get("s").and_then(|s| read_wrapper(s, self.class));
        self.set(wrapper);
        let Some(wrapper) = wrapper else {
            return;
        };
        for index in 0..self.params.len() {
            let key = index.to_string();
            self.params[index] = nbt
                .get(&key)
                .and_then(read_parameter)
                .and_then(|param| wrapper.statement.validate_parameter(index, Some(param)));
        }
    }

    pub fn write_nbt(&self) -> Nbt {
        let mut nbt = Nbt::compound();
        let Some(wrapper) = self.statement else {
            return nbt;
        };
        nbt.put("s", write_wrapper(wrapper));
        for (index, param) in self.params.iter().enumerate() {
            if let Some(param) = param {
                nbt.put(index.to_string(), write_parameter(param));
            }
        }
        nbt
    }
}

/// `TriggerType.readFromNbt` / `ActionType.readFromNbt`: only a statement of the right class.
pub fn read_wrapper(nbt: &Nbt, class: StatementClass) -> Option<Wrapper> {
    let id = nbt.get_str("kind")?;
    let statement = find_statement(id).or_else(|| alias(id).and_then(find_statement))?;
    if statement.class() != class {
        return None;
    }
    let side = nbt.get_byte("side").map(|value| value as u8).filter(|value| *value < CENTER);
    Wrapper::wrap(statement, side)
}

/// `TriggerType.writeToNbt` / `ActionType.writeToNbt`.
pub fn write_wrapper(wrapper: Wrapper) -> Nbt {
    let mut nbt = Nbt::compound();
    nbt.put("kind", Nbt::String(wrapper.id().to_owned()));
    nbt.put("side", Nbt::Byte(wrapper.part as i8));
    nbt
}

/// `StatementTypeParam.readFromNbt`: the `kind` chooses the reader.
pub fn read_parameter(nbt: &Nbt) -> Option<Parameter> {
    let kind = nbt.get_str("kind")?;
    match kind {
        "buildcraft:stack" => {
            let mut data = nbt.clone();
            if let Nbt::Compound(map) = &mut data {
                map.remove("kind");
            }
            let stack = StackParam(data);
            Some(Parameter::Stack(if stack.id().is_some() { stack } else { StackParam::empty() }))
        }
        "buildcraft:stackExact" => {
            let stack = nbt.get("stack").cloned().map(StackParam).unwrap_or_else(StackParam::empty);
            Some(Parameter::StackExact(if stack.id().is_some() { stack } else { StackParam::empty() }))
        }
        "buildcraft:redstoneGateSideOnly" => Some(Parameter::GateSideOnly(nbt.get_byte("isOn").is_some_and(|value| value != 0))),
        other => parameter_type(other).and_then(|ty| (ty.read)(nbt)),
    }
}

/// `StatementTypeParam.writeToNbt`: the parameter's own fields, then its `kind`.
pub fn write_parameter(param: &Parameter) -> Nbt {
    let mut nbt = match param {
        Parameter::Stack(stack) => {
            if stack.is_empty() {
                Nbt::compound()
            } else {
                stack.0.clone()
            }
        }
        Parameter::StackExact(stack) => {
            let mut nbt = Nbt::compound();
            if !stack.is_empty() {
                nbt.put("stack", stack.0.clone());
            }
            nbt
        }
        Parameter::GateSideOnly(specific) => {
            let mut nbt = Nbt::compound();
            nbt.put("isOn", Nbt::Byte(i8::from(*specific)));
            nbt
        }
        Parameter::Custom { kind, data } => {
            let mut nbt = data.clone();
            if let Some(ty) = parameter_type(kind) {
                (ty.write)(param, &mut nbt);
            }
            nbt
        }
    };
    nbt.put("kind", Nbt::String(param.kind().to_owned()));
    nbt
}

/// The statement registry and the parameter readers: BCCE's `StatementManager`.
struct Registry {
    statements: Vec<&'static dyn Statement>,
    by_id: BTreeMap<&'static str, &'static dyn Statement>,
    parameters: BTreeMap<String, ParameterType>,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(|| {
    Mutex::new(Registry {
        statements: Vec::new(),
        by_id: BTreeMap::new(),
        parameters: BTreeMap::new(),
    })
});
static CORE_REGISTERED: Once = Once::new();

/// Every statement, in registration order: the GUI's registry index is a position here.
pub fn statements() -> Vec<&'static dyn Statement> {
    REGISTRY.lock().unwrap().statements.clone()
}

/// The statement at a registry index, without cloning the table.
pub fn statement_at(index: usize) -> Option<&'static dyn Statement> {
    REGISTRY.lock().unwrap().statements.get(index).copied()
}

/// The registry index of a registered statement, without cloning the table.
pub fn statement_index(statement: &'static dyn Statement) -> Option<usize> {
    REGISTRY.lock().unwrap().statements.iter().position(|known| std::ptr::eq(*known, statement))
}

pub fn find_statement(id: &str) -> Option<&'static dyn Statement> {
    REGISTRY.lock().unwrap().by_id.get(id).copied()
}

/// `StatementManager.registerStatement`.
pub fn register_statement(statement: &'static dyn Statement) {
    let mut registry = REGISTRY.lock().unwrap();
    if registry.by_id.contains_key(statement.id()) {
        return;
    }
    registry.statements.push(statement);
    registry.by_id.insert(statement.id(), statement);
}

/// `StatementManager.registerParameter`.
pub fn register_parameter(kind: &str, ty: ParameterType) {
    REGISTRY.lock().unwrap().parameters.insert(kind.to_owned(), ty);
}

fn parameter_type(kind: &str) -> Option<ParameterType> {
    REGISTRY.lock().unwrap().parameters.get(kind).copied()
}

/// Registers the core statements and parameters once: `BCCoreStatements`' static block.
pub fn register_core() {
    CORE_REGISTERED.call_once(|| {
        register_parameter(
            "buildcraft:redstoneGateSideOnly",
            ParameterType {
                read: |nbt| Some(Parameter::GateSideOnly(nbt.get_byte("isOn").is_some_and(|value| value != 0))),
                write: |param, nbt| {
                    if let Parameter::GateSideOnly(specific) = param {
                        nbt.put("isOn", Nbt::Byte(i8::from(*specific)));
                    }
                },
                on_click: |_, _, _, _| None,
                possible: |param| match param {
                    Parameter::GateSideOnly(specific) => vec![Parameter::GateSideOnly(!specific), Parameter::GateSideOnly(*specific)],
                    _ => Vec::new(),
                },
                possible_ordered: |_| false,
                rotate_left: |param| param.clone(),
                draw_type: |_| DrawType::SpriteOnly,
            },
        );
        register_parameter(
            "buildcraft:stackExact",
            ParameterType {
                read: |nbt| {
                    let stack = nbt.get("stack").cloned().map(StackParam).unwrap_or_else(StackParam::empty);
                    Some(Parameter::StackExact(if stack.id().is_some() { stack } else { StackParam::empty() }))
                },
                write: |param, nbt| {
                    if let Parameter::StackExact(stack) = param
                        && !stack.is_empty()
                    {
                        nbt.put("stack", stack.0.clone());
                    }
                },
                on_click: |param, carried, click, max_stack| param.on_click(carried, click, max_stack),
                possible: |_| Vec::new(),
                possible_ordered: |_| false,
                rotate_left: |param| param.clone(),
                draw_type: |_| DrawType::SpriteStack,
            },
        );

        for statement in ALL_STATEMENTS {
            register_statement(*statement);
        }
    });
}

// ---------------------------------------------------------------------------------------------
// The core statements. `possible` arrays are the `BCCoreStatements` arrays.
// ---------------------------------------------------------------------------------------------

/// `TriggerTrue`: always on.
pub struct TriggerTrue;
pub static TRIGGER_TRUE: TriggerTrue = TriggerTrue;
static TRIGGER_TRUE_POSSIBLE: &[&dyn Statement] = &[&TRIGGER_TRUE];
impl Statement for TriggerTrue {
    fn id(&self) -> &'static str {
        "buildcraftcore:trigger.true"
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn description_key(&self) -> &'static str {
        "gate.trigger.true"
    }
    fn icon(&self) -> &'static str {
        "buildcraftcore:gui/triggers/trigger_true"
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_TRUE_POSSIBLE
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn is_active(&self, _: &mut dyn World, _: StmtCtx, _: &[Option<Parameter>]) -> bool {
        true
    }
}

/// `TriggerRedstoneInput`.
pub struct TriggerRedstoneInput {
    pub active: bool,
}
pub static TRIGGER_REDSTONE_ACTIVE: TriggerRedstoneInput = TriggerRedstoneInput { active: true };
pub static TRIGGER_REDSTONE_INACTIVE: TriggerRedstoneInput = TriggerRedstoneInput { active: false };
static TRIGGER_REDSTONE_POSSIBLE: &[&dyn Statement] = &[&TRIGGER_REDSTONE_ACTIVE, &TRIGGER_REDSTONE_INACTIVE];
impl Statement for TriggerRedstoneInput {
    fn id(&self) -> &'static str {
        if self.active {
            "buildcraft:redstone.input.active"
        } else {
            "buildcraft:redstone.input.inactive"
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn max_parameters(&self) -> usize {
        1
    }
    fn description_key(&self) -> &'static str {
        if self.active {
            "gate.trigger.redstone.input.active"
        } else {
            "gate.trigger.redstone.input.inactive"
        }
    }
    fn icon(&self) -> &'static str {
        if self.active {
            "block/redstone_torch"
        } else {
            "buildcraftcore:gui/triggers/trigger_redstoneinput_inactive"
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_REDSTONE_POSSIBLE
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        (index == 0).then_some(Parameter::GateSideOnly(false))
    }
    fn is_active(&self, world: &mut dyn World, _: StmtCtx, params: &[Option<Parameter>]) -> bool {
        if !world.container_is_redstone() {
            return false;
        }
        let specific = params.first().and_then(Option::as_ref).is_some_and(|param| matches!(param, Parameter::GateSideOnly(true)));
        let level = if specific {
            world.redstone_input(world.container_side())
        } else {
            world.redstone_input(None)
        };
        if self.active { level > 0 } else { level == 0 }
    }
}

pub const REDSTONE_OUTPUT_ICON: &str = "buildcraftcore:gui/triggers/action_redstoneoutput";

/// `ActionRedstoneOutput`.
pub struct ActionRedstoneOutput;
pub static ACTION_REDSTONE: ActionRedstoneOutput = ActionRedstoneOutput;
static ACTION_REDSTONE_POSSIBLE: &[&dyn Statement] = &[&ACTION_REDSTONE];
impl Statement for ActionRedstoneOutput {
    fn id(&self) -> &'static str {
        "buildcraft:redstone.output"
    }
    fn class(&self) -> StatementClass {
        StatementClass::Action
    }
    fn scope(&self) -> Scope {
        Scope::Internal
    }
    fn max_parameters(&self) -> usize {
        1
    }
    fn description_key(&self) -> &'static str {
        "gate.action.redstone.signal"
    }
    fn icon(&self) -> &'static str {
        REDSTONE_OUTPUT_ICON
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        ACTION_REDSTONE_POSSIBLE
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        (index == 0).then_some(Parameter::GateSideOnly(false))
    }
    fn activate(&self, world: &mut dyn World, _: StmtCtx, params: &[Option<Parameter>]) {
        if !world.container_is_redstone() {
            return;
        }
        let specific = params.first().and_then(Option::as_ref).is_some_and(|param| matches!(param, Parameter::GateSideOnly(true)));
        let side = if specific { world.container_side() } else { None };
        world.set_redstone_output(side, 15);
    }
}

/// `ActionMachineControl`.
pub struct ActionMachineControl {
    pub mode: ControlMode,
}
pub static ACTION_MACHINE_OFF: ActionMachineControl = ActionMachineControl { mode: ControlMode::Off };
pub static ACTION_MACHINE_ON: ActionMachineControl = ActionMachineControl { mode: ControlMode::On };
pub static ACTION_MACHINE_LOOP: ActionMachineControl = ActionMachineControl { mode: ControlMode::Loop };
static ACTION_MACHINE_POSSIBLE: &[&dyn Statement] = &[&ACTION_MACHINE_OFF, &ACTION_MACHINE_ON, &ACTION_MACHINE_LOOP];
impl Statement for ActionMachineControl {
    fn id(&self) -> &'static str {
        match self.mode {
            ControlMode::Off => "buildcraft:machine.off",
            ControlMode::On => "buildcraft:machine.on",
            ControlMode::Loop => "buildcraft:machine.loop",
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Action
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn description_key(&self) -> &'static str {
        match self.mode {
            ControlMode::Off => "gate.action.machine.off",
            ControlMode::On => "gate.action.machine.on",
            ControlMode::Loop => "gate.action.machine.loop",
        }
    }
    fn icon(&self) -> &'static str {
        match self.mode {
            ControlMode::Off => "buildcraftcore:gui/triggers/action_machinecontrol_off",
            ControlMode::On => "buildcraftcore:gui/triggers/action_machinecontrol_on",
            ControlMode::Loop => "buildcraftcore:gui/triggers/action_machinecontrol_loop",
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        ACTION_MACHINE_POSSIBLE
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn activate(&self, world: &mut dyn World, ctx: StmtCtx, _: &[Option<Parameter>]) {
        world.set_machine_mode(ctx, self.mode);
    }
}

/// `TriggerInventory`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryState {
    Empty,
    Contains,
    Space,
    Full,
}

pub struct TriggerInventory {
    pub state: InventoryState,
}
pub static TRIGGER_INVENTORY_EMPTY: TriggerInventory = TriggerInventory { state: InventoryState::Empty };
pub static TRIGGER_INVENTORY_CONTAINS: TriggerInventory = TriggerInventory { state: InventoryState::Contains };
pub static TRIGGER_INVENTORY_SPACE: TriggerInventory = TriggerInventory { state: InventoryState::Space };
pub static TRIGGER_INVENTORY_FULL: TriggerInventory = TriggerInventory { state: InventoryState::Full };

/// `TriggerInventoryLevel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryLevel {
    Below25,
    Below50,
    Below75,
}

impl InventoryLevel {
    pub fn level(self) -> f32 {
        match self {
            Self::Below25 => 0.25,
            Self::Below50 => 0.5,
            Self::Below75 => 0.75,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Below25 => "below25",
            Self::Below50 => "below50",
            Self::Below75 => "below75",
        }
    }
}

pub struct TriggerInventoryLevel {
    pub kind: InventoryLevel,
}
pub static TRIGGER_INVENTORY_BELOW_25: TriggerInventoryLevel = TriggerInventoryLevel { kind: InventoryLevel::Below25 };
pub static TRIGGER_INVENTORY_BELOW_50: TriggerInventoryLevel = TriggerInventoryLevel { kind: InventoryLevel::Below50 };
pub static TRIGGER_INVENTORY_BELOW_75: TriggerInventoryLevel = TriggerInventoryLevel { kind: InventoryLevel::Below75 };
static TRIGGER_INVENTORY_POSSIBLE: &[&dyn Statement] = &[
    &TRIGGER_INVENTORY_EMPTY,
    &TRIGGER_INVENTORY_CONTAINS,
    &TRIGGER_INVENTORY_SPACE,
    &TRIGGER_INVENTORY_FULL,
    &TRIGGER_INVENTORY_BELOW_25,
    &TRIGGER_INVENTORY_BELOW_50,
    &TRIGGER_INVENTORY_BELOW_75,
];

impl Statement for TriggerInventory {
    fn id(&self) -> &'static str {
        match self.state {
            InventoryState::Empty => "buildcraft:inventory.empty",
            InventoryState::Contains => "buildcraft:inventory.contains",
            InventoryState::Space => "buildcraft:inventory.space",
            InventoryState::Full => "buildcraft:inventory.full",
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn max_parameters(&self) -> usize {
        matches!(self.state, InventoryState::Contains | InventoryState::Space) as usize
    }
    fn description_key(&self) -> &'static str {
        match self.state {
            InventoryState::Empty => "gate.trigger.inventory.empty",
            InventoryState::Contains => "gate.trigger.inventory.contains",
            InventoryState::Space => "gate.trigger.inventory.space",
            InventoryState::Full => "gate.trigger.inventory.full",
        }
    }
    fn icon(&self) -> &'static str {
        match self.state {
            InventoryState::Empty => "buildcraftcore:gui/triggers/trigger_inventory_empty",
            InventoryState::Contains => "buildcraftcore:gui/triggers/trigger_inventory_contains",
            InventoryState::Space => "buildcraftcore:gui/triggers/trigger_inventory_space",
            InventoryState::Full => "buildcraftcore:gui/triggers/trigger_inventory_full",
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_INVENTORY_POSSIBLE
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        (index < self.max_parameters()).then_some(Parameter::Stack(StackParam::empty()))
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, params: &[Option<Parameter>]) -> bool {
        let searched = params.first().and_then(Option::as_ref).and_then(Parameter::item_stack);
        let need = match self.state {
            // The capacity is not used by these two, but asking for it makes their snapshot
            // share one cache entry with SPACE/FULL/level on the same container.
            InventoryState::Empty | InventoryState::Contains => ItemNeed { capacity: true, ..ItemNeed::default() },
            InventoryState::Space | InventoryState::Full => ItemNeed {
                capacity: true,
                probe_one: searched.is_some(),
                probe_full: false,
            },
        };
        let Some(slots) = world.items(ctx, searched.as_ref(), need) else {
            return false;
        };
        if slots.is_empty() {
            return false;
        }
        let mut found_items = false;
        let mut found_space = false;
        for slot in &slots {
            let merges = searched
                .as_ref()
                .is_none_or(|searched| slot.held.as_ref().is_none_or(|held| stacks_or_lists_merge(searched, held)));
            found_items |= slot.held.is_some() && merges;
            let effective = match &slot.held {
                Some(_) => slot.cap_held,
                None => slot.cap_searched,
            };
            let physically_free = effective > 0 && slot.held.as_ref().is_none_or(|_| slot.count < effective);
            if !physically_free {
                continue;
            }
            match &searched {
                None => found_space = true,
                Some(searched) => {
                    if stack_is_list(searched) {
                        found_space = true;
                    } else if slot.held.as_ref().is_none_or(|held| stacks_or_lists_merge(searched, held)) {
                        found_space |= slot.probe_one;
                    }
                }
            }
        }
        match self.state {
            InventoryState::Empty => !found_items,
            InventoryState::Contains => found_items,
            InventoryState::Space => found_space,
            InventoryState::Full => !found_space,
        }
    }
}

impl Statement for TriggerInventoryLevel {
    fn id(&self) -> &'static str {
        // BCCE registers `buildcraft:inventorylevel.below25` and keeps the filtered buffer's old
        // tag as a second alias; the first is the one written.
        match self.kind {
            InventoryLevel::Below25 => "buildcraft:inventorylevel.below25",
            InventoryLevel::Below50 => "buildcraft:inventorylevel.below50",
            InventoryLevel::Below75 => "buildcraft:inventorylevel.below75",
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn max_parameters(&self) -> usize {
        1
    }
    fn description_key(&self) -> &'static str {
        "gate.trigger.inventorylevel.below"
    }
    fn icon(&self) -> &'static str {
        match self.kind {
            InventoryLevel::Below25 => "buildcraftcore:gui/triggers/trigger_inventory_below25",
            InventoryLevel::Below50 => "buildcraftcore:gui/triggers/trigger_inventory_below50",
            InventoryLevel::Below75 => "buildcraftcore:gui/triggers/trigger_inventory_below75",
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_INVENTORY_POSSIBLE
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        (index == 0).then_some(Parameter::Stack(StackParam::empty()))
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, params: &[Option<Parameter>]) -> bool {
        let searched = params.first().and_then(Option::as_ref).and_then(Parameter::item_stack);
        let need = ItemNeed { capacity: true, probe_one: false, probe_full: searched.is_some() };
        let Some(slots) = world.items(ctx, searched.as_ref(), need) else {
            return false;
        };
        let mut item_space = 0u64;
        let mut found_items = 0u64;
        for slot in &slots {
            match &slot.held {
                None => match &searched {
                    None => item_space += u64::from(slot.cap_searched),
                    Some(_) => item_space += u64::from(slot.probe_full),
                },
                Some(held) => {
                    if searched.as_ref().is_none_or(|searched| stacks_or_lists_merge(searched, held)) {
                        item_space += u64::from(slot.cap_held);
                        found_items += u64::from(slot.count);
                    }
                }
            }
        }
        if item_space == 0 {
            return false;
        }
        (found_items as f32 / item_space as f32) < self.kind.level()
    }
}

/// `TriggerFluidContainer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidState {
    Empty,
    Contains,
    Space,
    Full,
}

pub struct TriggerFluidContainer {
    pub state: FluidState,
}
pub static TRIGGER_FLUID_EMPTY: TriggerFluidContainer = TriggerFluidContainer { state: FluidState::Empty };
pub static TRIGGER_FLUID_CONTAINS: TriggerFluidContainer = TriggerFluidContainer { state: FluidState::Contains };
pub static TRIGGER_FLUID_SPACE: TriggerFluidContainer = TriggerFluidContainer { state: FluidState::Space };
pub static TRIGGER_FLUID_FULL: TriggerFluidContainer = TriggerFluidContainer { state: FluidState::Full };

pub struct TriggerFluidContainerLevel {
    pub kind: InventoryLevel,
}
pub static TRIGGER_FLUID_BELOW_25: TriggerFluidContainerLevel = TriggerFluidContainerLevel { kind: InventoryLevel::Below25 };
pub static TRIGGER_FLUID_BELOW_50: TriggerFluidContainerLevel = TriggerFluidContainerLevel { kind: InventoryLevel::Below50 };
pub static TRIGGER_FLUID_BELOW_75: TriggerFluidContainerLevel = TriggerFluidContainerLevel { kind: InventoryLevel::Below75 };
static TRIGGER_FLUID_POSSIBLE: &[&dyn Statement] = &[
    &TRIGGER_FLUID_EMPTY,
    &TRIGGER_FLUID_CONTAINS,
    &TRIGGER_FLUID_SPACE,
    &TRIGGER_FLUID_FULL,
    &TRIGGER_FLUID_BELOW_25,
    &TRIGGER_FLUID_BELOW_50,
    &TRIGGER_FLUID_BELOW_75,
];

impl Statement for TriggerFluidContainer {
    fn id(&self) -> &'static str {
        match self.state {
            FluidState::Empty => "buildcraft:fluid.empty",
            FluidState::Contains => "buildcraft:fluid.contains",
            FluidState::Space => "buildcraft:fluid.space",
            FluidState::Full => "buildcraft:fluid.full",
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn max_parameters(&self) -> usize {
        matches!(self.state, FluidState::Contains | FluidState::Space) as usize
    }
    fn description_key(&self) -> &'static str {
        match self.state {
            FluidState::Empty => "gate.trigger.fluid.empty",
            FluidState::Contains => "gate.trigger.fluid.contains",
            FluidState::Space => "gate.trigger.fluid.space",
            FluidState::Full => "gate.trigger.fluid.full",
        }
    }
    fn icon(&self) -> &'static str {
        match self.state {
            FluidState::Empty => "buildcraftcore:gui/triggers/trigger_liquidcontainer_empty",
            FluidState::Contains => "buildcraftcore:gui/triggers/trigger_liquidcontainer_contains",
            FluidState::Space => "buildcraftcore:gui/triggers/trigger_liquidcontainer_space",
            FluidState::Full => "buildcraftcore:gui/triggers/trigger_liquidcontainer_full",
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_FLUID_POSSIBLE
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        (index < self.max_parameters()).then_some(Parameter::Stack(StackParam::empty()))
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, params: &[Option<Parameter>]) -> bool {
        let searched = params
            .first()
            .and_then(Option::as_ref)
            .and_then(Parameter::item_stack)
            .and_then(|stack| world.contained_fluid(&stack));
        let need = FluidNeed {
            capacity: true,
            fill_one: searched.is_some(),
        };
        let Some(slots) = world.fluids(ctx, searched.as_ref(), need) else {
            return false;
        };
        if slots.is_empty() {
            return false;
        }
        match self.state {
            FluidState::Empty => slots.iter().all(|slot| slot.fluid.is_none()),
            FluidState::Contains => slots.iter().any(|slot| slot.fluid.as_ref().is_some_and(|fluid| searched.as_ref().is_none_or(|searched| fluid.same_fluid(searched)))),
            FluidState::Space => match &searched {
                None => slots.iter().any(|slot| slot.fluid.is_none() || slot.amount < slot.capacity),
                Some(_) => slots.iter().any(|slot| slot.fill_one),
            },
            FluidState::Full => match &searched {
                None => slots.iter().all(|slot| slot.fluid.is_some() && slot.amount >= slot.capacity),
                Some(_) => !slots.iter().any(|slot| slot.fill_one),
            },
        }
    }
}

impl Statement for TriggerFluidContainerLevel {
    fn id(&self) -> &'static str {
        match self.kind {
            InventoryLevel::Below25 => "buildcraft:fluid.below25",
            InventoryLevel::Below50 => "buildcraft:fluid.below50",
            InventoryLevel::Below75 => "buildcraft:fluid.below75",
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn max_parameters(&self) -> usize {
        1
    }
    fn description_key(&self) -> &'static str {
        "gate.trigger.fluidlevel.below"
    }
    fn icon(&self) -> &'static str {
        match self.kind {
            InventoryLevel::Below25 => "buildcraftcore:gui/triggers/trigger_liquidcontainer_below25",
            InventoryLevel::Below50 => "buildcraftcore:gui/triggers/trigger_liquidcontainer_below50",
            InventoryLevel::Below75 => "buildcraftcore:gui/triggers/trigger_liquidcontainer_below75",
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_FLUID_POSSIBLE
    }
    fn create_parameter(&self, index: usize) -> Option<Parameter> {
        (index == 0).then_some(Parameter::Stack(StackParam::empty()))
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, params: &[Option<Parameter>]) -> bool {
        let searched = params
            .first()
            .and_then(Option::as_ref)
            .and_then(Parameter::item_stack)
            .and_then(|stack| world.contained_fluid(&stack));
        let need = FluidNeed { capacity: true, fill_one: searched.is_some() };
        let Some(slots) = world.fluids(ctx, searched.as_ref(), need) else {
            return false;
        };
        for slot in &slots {
            match &slot.fluid {
                None => {
                    if searched.is_none() || slot.fill_one {
                        return true;
                    }
                }
                Some(fluid) => {
                    if searched.as_ref().is_none_or(|searched| fluid.same_fluid(searched))
                        && slot.capacity > 0
                        && (slot.amount as f32 / slot.capacity as f32) < self.kind.level()
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// `TriggerPower`.
pub struct TriggerPower {
    pub high: bool,
}
pub static TRIGGER_POWER_HIGH: TriggerPower = TriggerPower { high: true };
pub static TRIGGER_POWER_LOW: TriggerPower = TriggerPower { high: false };
static TRIGGER_POWER_POSSIBLE: &[&dyn Statement] = &[&TRIGGER_POWER_LOW, &TRIGGER_POWER_HIGH];
impl Statement for TriggerPower {
    fn id(&self) -> &'static str {
        if self.high { "buildcraft:energyStoredhigh" } else { "buildcraft:energyStoredlow" }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        // BCCE implements both ITriggerInternal and ITriggerExternal; the registry needs one.
        Scope::InternalOrExternal
    }
    fn description_key(&self) -> &'static str {
        if self.high {
            "gate.trigger.machine.energyStored.high"
        } else {
            "gate.trigger.machine.energyStored.low"
        }
    }
    fn icon(&self) -> &'static str {
        if self.high {
            "buildcraftcore:gui/triggers/trigger_energy_storage_high"
        } else {
            "buildcraftcore:gui/triggers/trigger_energy_storage_low"
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_POWER_POSSIBLE
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, _: &[Option<Parameter>]) -> bool {
        let Some((stored, capacity)) = world.mj(ctx) else {
            return false;
        };
        if capacity <= 0 {
            return false;
        }
        let level = stored as f64 / capacity as f64;
        if self.high { level > 0.95 } else { level < 0.05 }
    }
}

/// `TriggerMachine`.
pub struct TriggerMachine {
    pub active: bool,
}
pub static TRIGGER_MACHINE_ACTIVE: TriggerMachine = TriggerMachine { active: true };
pub static TRIGGER_MACHINE_INACTIVE: TriggerMachine = TriggerMachine { active: false };
static TRIGGER_MACHINE_POSSIBLE: &[&dyn Statement] = &[&TRIGGER_MACHINE_ACTIVE, &TRIGGER_MACHINE_INACTIVE];
impl Statement for TriggerMachine {
    fn id(&self) -> &'static str {
        if self.active { "buildcraft:work.scheduled" } else { "buildcraft:work.done" }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn description_key(&self) -> &'static str {
        if self.active {
            "gate.trigger.machine.scheduled"
        } else {
            "gate.trigger.machine.done"
        }
    }
    fn icon(&self) -> &'static str {
        if self.active {
            "buildcraftcore:gui/triggers/trigger_machine_active"
        } else {
            "buildcraftcore:gui/triggers/trigger_machine_inactive"
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_MACHINE_POSSIBLE
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, _: &[Option<Parameter>]) -> bool {
        world.work(ctx) == Some(self.active)
    }
}

/// `TriggerEnginePowerStage`.
pub struct TriggerEnginePowerStage {
    pub stage: u8,
}
pub static TRIGGER_POWER_BLUE: TriggerEnginePowerStage = TriggerEnginePowerStage { stage: 0 };
pub static TRIGGER_POWER_GREEN: TriggerEnginePowerStage = TriggerEnginePowerStage { stage: 1 };
pub static TRIGGER_POWER_YELLOW: TriggerEnginePowerStage = TriggerEnginePowerStage { stage: 2 };
pub static TRIGGER_POWER_RED: TriggerEnginePowerStage = TriggerEnginePowerStage { stage: 3 };
pub static TRIGGER_POWER_OVERHEAT: TriggerEnginePowerStage = TriggerEnginePowerStage { stage: 4 };
static TRIGGER_POWER_STAGE_POSSIBLE: &[&dyn Statement] = &[
    &TRIGGER_POWER_BLUE,
    &TRIGGER_POWER_GREEN,
    &TRIGGER_POWER_YELLOW,
    &TRIGGER_POWER_RED,
    &TRIGGER_POWER_OVERHEAT,
];
impl Statement for TriggerEnginePowerStage {
    fn id(&self) -> &'static str {
        match self.stage {
            0 => "buildcraft:engine.stage.blue",
            1 => "buildcraft:engine.stage.green",
            2 => "buildcraft:engine.stage.yellow",
            3 => "buildcraft:engine.stage.red",
            _ => "buildcraft:engine.stage.overheat",
        }
    }
    fn class(&self) -> StatementClass {
        StatementClass::Trigger
    }
    fn scope(&self) -> Scope {
        Scope::External
    }
    fn description_key(&self) -> &'static str {
        match self.stage {
            0 => "gate.trigger.engine.blue",
            1 => "gate.trigger.engine.green",
            2 => "gate.trigger.engine.yellow",
            3 => "gate.trigger.engine.red",
            _ => "gate.trigger.engine.overheat",
        }
    }
    fn icon(&self) -> &'static str {
        match self.stage {
            0 => "buildcraftcore:gui/triggers/trigger_engineheat_blue",
            1 => "buildcraftcore:gui/triggers/trigger_engineheat_green",
            2 => "buildcraftcore:gui/triggers/trigger_engineheat_yellow",
            3 => "buildcraftcore:gui/triggers/trigger_engineheat_red",
            _ => "buildcraftcore:gui/triggers/trigger_engineheat_overheat",
        }
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        TRIGGER_POWER_STAGE_POSSIBLE
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn is_active(&self, world: &mut dyn World, ctx: StmtCtx, _: &[Option<Parameter>]) -> bool {
        world.engine_stage(ctx) == Some(self.stage)
    }
}

/// Every core statement, in the order `BCCoreStatements` initialises them (which is also the
/// registry order the GUI and the save use).
pub static ALL_STATEMENTS: &[&dyn Statement] = &[
    &TRIGGER_TRUE,
    &TRIGGER_MACHINE_ACTIVE,
    &TRIGGER_MACHINE_INACTIVE,
    &TRIGGER_REDSTONE_ACTIVE,
    &TRIGGER_REDSTONE_INACTIVE,
    &ACTION_REDSTONE,
    &ACTION_MACHINE_OFF,
    &ACTION_MACHINE_ON,
    &ACTION_MACHINE_LOOP,
    &TRIGGER_POWER_LOW,
    &TRIGGER_POWER_HIGH,
    &TRIGGER_INVENTORY_EMPTY,
    &TRIGGER_INVENTORY_CONTAINS,
    &TRIGGER_INVENTORY_SPACE,
    &TRIGGER_INVENTORY_FULL,
    &TRIGGER_INVENTORY_BELOW_25,
    &TRIGGER_INVENTORY_BELOW_50,
    &TRIGGER_INVENTORY_BELOW_75,
    &TRIGGER_FLUID_EMPTY,
    &TRIGGER_FLUID_CONTAINS,
    &TRIGGER_FLUID_SPACE,
    &TRIGGER_FLUID_FULL,
    &TRIGGER_FLUID_BELOW_25,
    &TRIGGER_FLUID_BELOW_50,
    &TRIGGER_FLUID_BELOW_75,
    &TRIGGER_POWER_BLUE,
    &TRIGGER_POWER_GREEN,
    &TRIGGER_POWER_YELLOW,
    &TRIGGER_POWER_RED,
    &TRIGGER_POWER_OVERHEAT,
];

/// The BCCE ids that are aliases of a first tag (`BCStatement`'s varargs and the filtered
/// buffer's old names). A save with one of these reads as the first.
pub fn alias(id: &str) -> Option<&'static str> {
    Some(match id {
        "buildcraft.inventorylevel.below25" => "buildcraft:inventorylevel.below25",
        "buildcraft.inventorylevel.below50" => "buildcraft:inventorylevel.below50",
        "buildcraft.inventorylevel.below75" => "buildcraft:inventorylevel.below75",
        "buildcraft.filteredBuffer.below25" => "buildcraft:inventorylevel.below25",
        "buildcraft.filteredBuffer.below50" => "buildcraft:inventorylevel.below50",
        "buildcraft.filteredBuffer.below75" => "buildcraft:inventorylevel.below75",
        "buildcraft.fluid.below25" => "buildcraft:fluid.below25",
        "buildcraft.fluid.below50" => "buildcraft:fluid.below50",
        "buildcraft.fluid.below75" => "buildcraft:fluid.below75",
        _ => return None,
    })
}

/// `CoreTriggerProvider` / `CoreActionProvider`: the statements a container offers, by what the
/// container and each of its six neighbours answer. `max_params` is the gate variant's parameter
/// room (`numTriggerArgs` / `numActionArgs`); a statement needing more is left out.
pub fn available_triggers(world: &mut dyn World, max_params: usize) -> Vec<Wrapper> {
    let mut out = Vec::new();
    let mut add = |statement: &'static dyn Statement, side: Option<u8>| {
        if statement.class() == StatementClass::Trigger
            && statement.min_parameters() <= max_params
            && let Some(wrapper) = Wrapper::wrap(statement, side)
        {
            out.push(wrapper);
        }
    };
    add(&TRIGGER_TRUE, None);
    if world.container_is_redstone() {
        add(&TRIGGER_REDSTONE_ACTIVE, None);
        add(&TRIGGER_REDSTONE_INACTIVE, None);
    }
    if world.has_mj(StmtCtx::internal()) {
        add(&TRIGGER_POWER_HIGH, None);
        add(&TRIGGER_POWER_LOW, None);
    }
    for side in 0..6u8 {
        let ctx = StmtCtx::external(side);
        if world.has_mj(ctx) {
            add(&TRIGGER_POWER_HIGH, Some(side));
            add(&TRIGGER_POWER_LOW, Some(side));
        }
        if world.has_items(ctx) {
            for statement in [
                &TRIGGER_INVENTORY_EMPTY as &'static dyn Statement,
                &TRIGGER_INVENTORY_SPACE,
                &TRIGGER_INVENTORY_CONTAINS,
                &TRIGGER_INVENTORY_FULL,
                &TRIGGER_INVENTORY_BELOW_25,
                &TRIGGER_INVENTORY_BELOW_50,
                &TRIGGER_INVENTORY_BELOW_75,
            ] {
                add(statement, Some(side));
            }
        }
        if world.has_fluids(ctx) {
            for statement in [
                &TRIGGER_FLUID_EMPTY as &'static dyn Statement,
                &TRIGGER_FLUID_SPACE,
                &TRIGGER_FLUID_CONTAINS,
                &TRIGGER_FLUID_FULL,
                &TRIGGER_FLUID_BELOW_25,
                &TRIGGER_FLUID_BELOW_50,
                &TRIGGER_FLUID_BELOW_75,
            ] {
                add(statement, Some(side));
            }
        }
        if world.has_work(ctx) {
            add(&TRIGGER_MACHINE_ACTIVE, Some(side));
            add(&TRIGGER_MACHINE_INACTIVE, Some(side));
        }
        if world.engine_stage(ctx).is_some() {
            for statement in [
                &TRIGGER_POWER_BLUE as &'static dyn Statement,
                &TRIGGER_POWER_GREEN,
                &TRIGGER_POWER_YELLOW,
                &TRIGGER_POWER_RED,
                &TRIGGER_POWER_OVERHEAT,
            ] {
                add(statement, Some(side));
            }
        }
    }
    world.plug_choices(StatementClass::Trigger, &mut out);
    out.sort_by(compare_wrappers);
    out.dedup();
    out
}

/// The core actions a container offers.
pub fn available_actions(world: &mut dyn World, max_params: usize) -> Vec<Wrapper> {
    let mut out = Vec::new();
    let mut add = |statement: &'static dyn Statement, side: Option<u8>| {
        if statement.class() == StatementClass::Action
            && statement.min_parameters() <= max_params
            && let Some(wrapper) = Wrapper::wrap(statement, side)
        {
            out.push(wrapper);
        }
    };
    if world.container_is_redstone() {
        add(&ACTION_REDSTONE, None);
    }
    for side in 0..6u8 {
        let ctx = StmtCtx::external(side);
        for (mode, statement) in [
            (ControlMode::Off, &ACTION_MACHINE_OFF as &'static dyn Statement),
            (ControlMode::On, &ACTION_MACHINE_ON),
            (ControlMode::Loop, &ACTION_MACHINE_LOOP),
        ] {
            if world.machine_accepts(ctx, mode) {
                add(statement, Some(side));
            }
        }
    }
    world.plug_choices(StatementClass::Action, &mut out);
    out.sort_by(compare_wrappers);
    out.dedup();
    out
}

// 自定义参数图标按需注册，保持已有 ParameterType 的构造方式。
type SpriteFn = fn(&Parameter) -> Option<String>;
static PARAM_SPRITES: LazyLock<Mutex<BTreeMap<&'static str, SpriteFn>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
pub fn register_parameter_sprite(kind: &'static str, sprite: SpriteFn) {
    PARAM_SPRITES.lock().unwrap().insert(kind, sprite);
}
fn parameter_sprite(kind: &str) -> Option<SpriteFn> {
    PARAM_SPRITES.lock().unwrap().get(kind).copied()
}
