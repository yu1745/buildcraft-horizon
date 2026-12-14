//! The operator-only statement test menu: `buildcraftlib:statement_demo`. It is in no creative
//! tab and has no recipe; `/bc statement menu <player> <pos>` opens it, and a player of
//! permission 2 or more may also open it with an empty hand. It shows every statement control
//! (slots, parameters, both source lists, the value popup and the drag), one trigger/action rule,
//! and the machine controls (`Control`, `Work`) the packages after 04 use.
//!
//! The panel is the GUI demo's; the statement slots and source icons are BCCE's own, so a
//! screenshot can be cropped to the 18×18 slots and compared with `ui-baseline/bcce/gate`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::gui::frame::{Button, Menu, Ui};
use crate::gui::pos::Rect;
use crate::gui::statement::Drag;
use crate::gui::widget::{Click, Id, Sheet};
use crate::statement::core::{
    self, ControlMode, FullStatement, Parameter, Rule, StackParam, StatementClass, Wrapper,
};
use crate::statement::host::{self, Container};
use crate::util::{self, Pos};

pub const BLOCK: &str = "buildcraftlib:statement_demo";
pub const MENU: &str = "buildcraftlib:statement_demo";
pub static SCREEN: Demo = Demo;

const SIZE: [f32; 2] = [268.0, 236.0];
const PANEL: &str = "buildcraftlib:gui/gui_demo";
const INK: u32 = 0xff_40_40_40;

const TRIG: Rect = Rect::at(8.0, 26.0);
const TP0: Rect = Rect::at(28.0, 26.0);
const TP1: Rect = Rect::at(48.0, 26.0);
const ACT: Rect = Rect::at(8.0, 54.0);
const AP0: Rect = Rect::at(28.0, 54.0);
const AP1: Rect = Rect::at(48.0, 54.0);
const SRC_T: Rect = Rect::new(198.0, 22.0, 72.0, 18.0);
const SRC_A: Rect = Rect::new(198.0, 78.0, 72.0, 18.0);
const CONTROL_BTN: Rect = Rect::new(78.0, 26.0, 60.0, 15.0);
const WORK_BTN: Rect = Rect::new(78.0, 44.0, 60.0, 15.0);
const TITLE: [f32; 2] = [8.0, 6.0];
const TRIG_LABEL: [f32; 2] = [8.0, 15.0];
const ACT_LABEL: [f32; 2] = [8.0, 43.0];
const SRC_T_LABEL: [f32; 2] = [198.0, 12.0];
const SRC_A_LABEL: [f32; 2] = [198.0, 68.0];
const MODE_TEXT: [f32; 2] = [142.0, 30.0];
const WORK_TEXT: [f32; 2] = [142.0, 48.0];

const TRIGGER: Id = Id(1);
const ACTION: Id = Id(2);
const CONTROL: Id = Id(7);
const WORK: Id = Id(8);
const SRC_T_ID: Id = Id(100);
const SRC_A_ID: Id = Id(400);

const D_T: usize = 0;
const D_A: usize = 2;
const D_TP: [usize; 2] = [4, 8];
const D_AP: [usize; 2] = [12, 16];
const D_CONTROL: usize = 20;
const D_WORK: usize = 21;
const D_TCOUNT: usize = 22;

/// The test block's redstone output, by dimension and position, by face and then all sides
/// (`6`). It is recomputed every tick, as a gate's output is, so it is not saved.
static OUTPUTS: LazyLock<Mutex<HashMap<(String, Pos), [i32; 7]>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The source lists, by the six blocks around the demo: they change only when a neighbour does.
static SOURCES: LazyLock<Mutex<HashMap<(String, Pos), ([Option<BlockKey>; 6], Vec<i32>)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub struct Demo;

impl Menu for Demo {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        // The menu declares one container slot for its block entity but draws none: `None` keeps
        // the host from laying out or clicking a hidden slot in the middle of the controls.
        vec![None]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        ui.inventory();
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let data = ui.data().to_vec();
        let trigger = wrapper_at(&data, D_T);
        let action = wrapper_at(&data, D_A);
        let triggers = available(&data, D_TCOUNT, StatementClass::Trigger);
        let trigger_count = data.get(D_TCOUNT).copied().unwrap_or(0).max(0) as usize;
        let actions = available(&data, D_TCOUNT + 1 + trigger_count * 2, StatementClass::Action);
        ui.text(TITLE, "wp04: statement controls", INK, false);
        ui.text(TRIG_LABEL, "Trigger", INK, false);
        ui.text(ACT_LABEL, "Action", INK, false);
        ui.statement_slot(TRIGGER, TRIG, trigger, StatementClass::Trigger, &triggers, true);
        ui.statement_slot(ACTION, ACT, action, StatementClass::Action, &actions, true);
        for (index, at) in [TP0, TP1].into_iter().enumerate() {
            ui.statement_param(Id(3 + index as u16), at, param_at(ui.host(), &data, D_TP[index]), trigger, index, true);
        }
        for (index, at) in [AP0, AP1].into_iter().enumerate() {
            ui.statement_param(Id(5 + index as u16), at, param_at(ui.host(), &data, D_AP[index]), action, index, true);
        }
        // The source lists, grouped by the side they came from.
        let (tgroups, tcount) = source_groups(&data, D_TCOUNT);
        let (agroups, acount) = source_groups(&data, D_TCOUNT + 1 + tcount * 2);
        ui.text(SRC_T_LABEL, "Triggers", INK, false);
        ui.text(SRC_A_LABEL, "Actions", INK, false);
        ui.statement_source(SRC_T_ID, true, SRC_T, &tgroups);
        ui.statement_source(SRC_A_ID, false, SRC_A, &agroups);
        // The debug machine's own controls.
        let control = data.get(D_CONTROL).copied().unwrap_or(0).clamp(0, 2);
        let work = data.get(D_WORK).copied().unwrap_or(0) != 0;
        ui.button(CONTROL, CONTROL_BTN, Sheet::Quarter, Button::new(format!("Control: {}", ["off", "on", "loop"][control as usize])));
        ui.button(WORK, WORK_BTN, Sheet::Quarter, Button::new("Work").active(work));
        ui.text(MODE_TEXT, &format!("mode {}", ["off", "on", "loop"][control as usize]), INK, false);
        ui.text(WORK_TEXT, &format!("work {}", if work { "yes" } else { "no" }), INK, false);
        ui.text([8.0, 80.0], "Drag a value from the lists onto a slot; click a slot for its values;", INK, false);
        ui.text([8.0, 91.0], "click a parameter with an item on the cursor to put it in (right: take one).", INK, false);
        ui.tip(SRC_T, "Drag a trigger onto the trigger slot, or click a slot for its values.");
        ui.tip(SRC_A, "Drag an action onto the action slot.");
        ui.help_ledger();
        let _ = acount;
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, _: Click) -> bool {
        let _ = host;
        let nbt = &mut event.entity.nbt;
        match id {
            CONTROL => {
                let next = (i32::from(util::byte(nbt, "Control")) + 1).rem_euclid(3);
                util::put(nbt, "Control", Tag::Byte(next as i8));
                true
            }
            WORK => {
                let next = i8::from(util::byte(nbt, "Work") == 0);
                util::put(nbt, "Work", Tag::Byte(next));
                true
            }
            _ => false,
        }
    }
}

fn wrapper_at(data: &[i32], at: usize) -> Option<Wrapper> {
    let index = data.get(at).copied().unwrap_or(0);
    let part = data.get(at + 1).copied().unwrap_or(6).clamp(0, 6) as u8;
    if index <= 0 {
        return None;
    }
    let statement = core::statement_at(usize::try_from(index - 1).ok()?)?;
    Wrapper::wrap(statement, (part < 6).then_some(part))
}

fn available(data: &[i32], at: usize, class: StatementClass) -> Vec<Wrapper> {
    let count = data.get(at).copied().unwrap_or(0).max(0) as usize;
    (0..count)
        .filter_map(|index| data.get(at + 1 + index * 2..at + 3 + index * 2))
        .filter_map(|entry| {
            let statement = entry[0].checked_sub(1).and_then(|index| core::statement_at(index as usize))?;
            let side = entry[1].clamp(0, 6) as u8;
            Wrapper::wrap(statement, (side < 6).then_some(side))
        })
        .filter(|wrapper| wrapper.statement.class() == class)
        .collect()
}

fn param_at(host: &dyn ClientHost, data: &[i32], at: usize) -> Option<Parameter> {
    let kind = data.get(at).copied().unwrap_or(0);
    match kind {
        1 | 2 => {
            let param = crate::gui::items::read(host, data.get(at + 1..at + 3))
                .map(|stack| host::stack_param(host, &stack))
                .unwrap_or_else(StackParam::empty);
            Some(if kind == 2 { Parameter::StackExact(param) } else { Parameter::Stack(param) })
        }
        3 => Some(Parameter::GateSideOnly(data.get(at + 1).copied().unwrap_or(0) != 0)),
        _ => None,
    }
}

fn source_groups(data: &[i32], at: usize) -> (Vec<Vec<Drag>>, usize) {
    let count = data.get(at).copied().unwrap_or(0).max(0) as usize;
    let mut groups: Vec<Vec<Drag>> = Vec::new();
    let mut part = 255u8;
    for index in 0..count {
        let Some(entry) = data.get(at + 1 + index * 2..at + 3 + index * 2) else { break };
        let (id, side) = (entry[0], entry[1].clamp(0, 6) as u8);
        if side != part {
            groups.push(Vec::new());
            part = side;
        }
        if let Some(statement) = id.checked_sub(1).and_then(|id| core::statement_at(id as usize))
            && let Some(wrapper) = Wrapper::wrap(statement, (side < 6).then_some(side))
            && let Some(group) = groups.last_mut()
        {
            group.push(Drag::Statement(Some(wrapper)));
        }
    }
    (groups, count)
}

fn next_to(pos: Pos, side: u8) -> Pos {
    std::array::from_fn(|axis| pos[axis] + util::NORMAL[usize::from(side)][axis])
}

/// What the server publishes for the menu.
fn publish(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, nbt: &Compound, out: &mut Vec<i32>) {
    out.clear();
    let trigger = host::read_full(nbt, "T", StatementClass::Trigger, 1);
    let action = host::read_full(nbt, "A", StatementClass::Action, 1);
    put_wrapper(trigger.statement, out);
    put_wrapper(action.statement, out);
    for index in 0..2 {
        put_param(host, trigger.params.get(index).and_then(Option::as_ref), out);
    }
    for index in 0..2 {
        put_param(host, action.params.get(index).and_then(Option::as_ref), out);
    }
    out.push(i32::from(util::byte(nbt, "Control")).clamp(0, 2));
    out.push(i32::from(util::byte(nbt, "Work") != 0));

    out.extend(source_data(host, level, pos));
}

/// The trigger and action lists for the six neighbours. Rebuilt only when one of those blocks
/// changes: a demo opens its menu for as long as a player leaves it open, and asking every
/// capability of every neighbour every tick is what stopped the mod's group under load.
fn source_data(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Vec<i32> {
    let neighbours: [Option<BlockKey>; 6] =
        std::array::from_fn(|side| level.block_state(host, next_to(pos, side as u8)).map(|state| state.block()));
    let key = (host.dimension().to_owned(), pos);
    if let Some((known, data)) = SOURCES.lock().unwrap().get(&key)
        && *known == neighbours
    {
        return data.clone();
    }
    let (triggers, actions) = sources(host, level, pos);
    let mut out = Vec::new();
    out.push(triggers.len() as i32);
    for wrapper in &triggers {
        out.push(registry_index(wrapper));
        out.push(i32::from(wrapper.part));
    }
    out.push(actions.len() as i32);
    for wrapper in &actions {
        out.push(registry_index(wrapper));
        out.push(i32::from(wrapper.part));
    }
    SOURCES.lock().unwrap().insert(key, (neighbours, out.clone()));
    out
}

/// The statements the demo at `pos` offers, grouped by the side they came from as the source
/// lists draw them. `/bc statement sources` prints this for the acceptance tests.
pub fn sources(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> (Vec<Wrapper>, Vec<Wrapper>) {
    let mut container = DemoContainer::new(host.dimension().to_owned(), pos, Some(1), true);
    let mut cache = host::Cache::default();
    let mut world = host::ServerWorld { host, level, container: &mut container, cache: &mut cache };
    (core::available_triggers(&mut world, 1), core::available_actions(&mut world, 1))
}

fn registry_index(wrapper: &Wrapper) -> i32 {
    core::statement_index(wrapper.statement).map_or(0, |index| index as i32 + 1)
}

fn put_wrapper(wrapper: Option<Wrapper>, out: &mut Vec<i32>) {
    match wrapper {
        Some(wrapper) => out.extend([registry_index(&wrapper), i32::from(wrapper.part)]),
        None => out.extend([0, 6]),
    }
}

fn put_param(host: &dyn ServerHost, param: Option<&Parameter>, out: &mut Vec<i32>) {
    match param {
        Some(Parameter::Stack(stack)) => {
            out.push(1);
            crate::gui::items::publish(host, host::stack_of_shared(host, stack).as_ref(), out);
            out.push(0);
        }
        Some(Parameter::StackExact(stack)) => {
            out.push(2);
            crate::gui::items::publish(host, host::stack_of_shared(host, stack).as_ref(), out);
            out.push(0);
        }
        Some(Parameter::GateSideOnly(specific)) => {
            out.extend([3, i32::from(*specific), 0, 0]);
        }
        _ => out.extend([0, 0, 0, 0]),
    }
}


/// Applies the statement edits the menu sent. Answers whether anything changed.
fn apply_edits(dimension: &str, pos: Pos, nbt: &mut Compound) -> bool {
    let edits = crate::statement::wire::drain(dimension, pos);
    if edits.is_empty() {
        return false;
    }
    let mut trigger = host::read_full(nbt, "T", StatementClass::Trigger, 1);
    let mut action = host::read_full(nbt, "A", StatementClass::Action, 1);
    let mut changed = false;
    for (target, kind, data) in edits {
        match target {
            1 => changed |= edit_statement(&mut trigger, kind, &data),
            2 => changed |= edit_statement(&mut action, kind, &data),
            3 => changed |= edit_param(&mut trigger, kind, &data, 0),
            4 => changed |= edit_param(&mut trigger, kind, &data, 1),
            5 => changed |= edit_param(&mut action, kind, &data, 0),
            6 => changed |= edit_param(&mut action, kind, &data, 1),
            _ => {}
        }
    }
    if changed {
        host::write_full(nbt, "T", &trigger);
        host::write_full(nbt, "A", &action);
    }
    changed
}

fn edit_statement(full: &mut FullStatement, kind: u8, data: &core::Nbt) -> bool {
    match kind {
        crate::statement::wire::SET_STATEMENT => {
            let Some(wrapper) = core::read_wrapper(data, full.class) else { return false };
            if !full.can_set(Some(wrapper)) {
                return false;
            }
            full.set(Some(wrapper));
            true
        }
        crate::statement::wire::CLEAR_STATEMENT => {
            full.set(None);
            true
        }
        _ => false,
    }
}

fn edit_param(full: &mut FullStatement, kind: u8, data: &core::Nbt, index: usize) -> bool {
    match kind {
        crate::statement::wire::SET_PARAM => {
            let Some(param) = data.get("param").and_then(core::read_parameter) else { return false };
            full.set_param(index, Some(param));
            true
        }
        crate::statement::wire::CLEAR_PARAM => {
            full.set_param(index, None);
            true
        }
        _ => false,
    }
}

/// The test block's container: its redstone output goes to the static map `block_signal` reads.
pub struct DemoContainer {
    dimension: String,
    pos: Pos,
    side: Option<u8>,
    redstone: bool,
    changed: bool,
}

impl DemoContainer {
    fn new(dimension: String, pos: Pos, side: Option<u8>, redstone: bool) -> Self {
        Self { dimension, pos, side, redstone, changed: false }
    }
}

impl Container for DemoContainer {
    fn pos(&self) -> Pos {
        self.pos
    }
    fn side(&self) -> Option<u8> {
        self.side
    }
    fn is_redstone(&self) -> bool {
        self.redstone
    }
    fn redstone_input(&mut self, host: &mut dyn ServerHost, side: Option<u8>) -> i32 {
        let name = host.dimension();
        let Some(level) = host.level(name) else { return 0 };
        match side {
            None => level.best_neighbor_signal(host, self.pos).unwrap_or(0),
            Some(side) if side < 6 => {
                let at = std::array::from_fn(|axis| self.pos[axis] + util::NORMAL[usize::from(side)][axis]);
                level.signal(host, at, Direction::ALL[usize::from(side) ^ 1]).unwrap_or(0)
            }
            Some(_) => 0,
        }
    }
    fn set_redstone_output(&mut self, _: &mut dyn ServerHost, side: Option<u8>, value: i32) -> bool {
        let mut outputs = OUTPUTS.lock().unwrap();
        let entry = outputs.entry((self.dimension.clone(), self.pos)).or_insert([0; 7]);
        match side {
            Some(side) if side < 6 => entry[usize::from(side)] = value,
            _ => {
                entry[6] = value;
                for slot in &mut entry[..6] {
                    *slot = value;
                }
            }
        }
        self.changed = true;
        true
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let rules = crate::gui::menu::Rules::default();
    crate::gui::menu::declare(BLOCK, MENU, rules);
    let entity = r.block_entity_type("statement_demo").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, DemoPart).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, DemoBlock);
    r.block_container(&block, rules.container(1, MENU));
    r.block_capability(&super::CONTROLLABLE, &block, |host, at, _, _| {
        host.block_entity(at.level, at.pos).map(|entity| Box::new(Control { entity }) as Box<dyn super::Controllable>)
    });
    r.block_capability(&super::HAS_WORK, &block, |host, at, _, _| {
        host.block_entity(at.level, at.pos).map(|entity| Box::new(Work { entity }) as Box<dyn super::Work>)
    });
    Ok(())
}

pub fn reset() {
    OUTPUTS.lock().unwrap().clear();
    SOURCES.lock().unwrap().clear();
}

/// A new level on the client: nothing is open.
pub fn client_reset() {}

struct Control {
    entity: BlockEntityRef,
}

impl super::Controllable for Control {
    fn mode(&self, host: &mut dyn ServerHost) -> Option<ControlMode> {
        match util::byte(&self.entity.data(host)?, "Control") {
            0 => Some(ControlMode::Off),
            1 => Some(ControlMode::On),
            _ => Some(ControlMode::Loop),
        }
    }
    fn accepts(&self, _: ControlMode) -> bool {
        true
    }
    fn set_mode(&self, host: &mut dyn ServerHost, mode: ControlMode) -> bool {
        let value = match mode {
            ControlMode::Off => 0,
            ControlMode::On => 1,
            ControlMode::Loop => 2,
        };
        self.entity
            .merge_data(host, Compound::from([("Control".into(), Tag::Byte(value))]))
            .unwrap_or(false)
    }
}

struct Work {
    entity: BlockEntityRef,
}

impl super::Work for Work {
    fn has_work(&self, host: &mut dyn ServerHost) -> bool {
        self.entity.data(host).is_some_and(|nbt| util::byte(&nbt, "Work") != 0)
    }
}

pub struct DemoPart;

#[mod_api::horizon_part]
impl BlockPart for DemoPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for DemoPart {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        crate::gui::menu::on_load(side, event);
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let name = host.dimension().to_owned();
        let pos = event.pos;
        let Some(level) = host.level(&name) else { return };
        let mut changed = apply_edits(&name, pos, &mut event.entity.nbt);
        // A gate starts every tick with its redstone outputs off; an action that is no longer
        // active must not leave the last tick's signal behind.
        let previous = {
            let mut outputs = OUTPUTS.lock().unwrap();
            outputs.insert((name.clone(), pos), [0; 7]).unwrap_or([0; 7])
        };
        let mut container = DemoContainer::new(name.clone(), pos, Some(1), true);
        container.changed = previous != [0; 7];
        let on = {
            let mut trigger = host::read_full(&event.entity.nbt, "T", StatementClass::Trigger, 1);
            let mut action = host::read_full(&event.entity.nbt, "A", StatementClass::Action, 1);
            let mut rules = vec![Rule { trigger, action, action_active: false }];
            let mut cache = host::Cache::default();
            let mut world = host::ServerWorld { host: &mut *host, level, container: &mut container, cache: &mut cache };
            let result = core::resolve(&mut world, &mut rules, &[], false);
            let on = result.is_on;
            let rule = rules.remove(0);
            trigger = rule.trigger;
            action = rule.action;
            host::write_full(&mut event.entity.nbt, "T", &trigger);
            host::write_full(&mut event.entity.nbt, "A", &action);
            on
        };
        if container.changed {
            changed = true;
            host.block_entity_sync(pos);
            if let Some(state) = level.block_state(&*host, pos) {
                let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
            }
        }
        if util::byte(&event.entity.nbt, "On") != i8::from(on) {
            util::put(&mut event.entity.nbt, "On", Tag::Byte(i8::from(on)));
            changed = true;
            host.block_entity_sync(pos);
        }
        let mut data = Vec::with_capacity(512);
        publish(host, level, pos, &event.entity.nbt, &mut data);
        if data != event.entity.data {
            event.entity.data = data;
            changed = true;
        }
        if changed {
            *event.reply = BlockEntityTickReply::Changed;
        }
        crate::gui::menu::grown(host, event);
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &SCREEN);
    }
}

pub struct DemoBlock;

#[mod_api::horizon_part]
impl BlockPart for DemoBlock {
    fn block_signal(&self, _: &dyn LevelHost, event: &mut BlockSignalEvent) {
        let outputs = OUTPUTS.lock().unwrap();
        let Some(values) = outputs.get(&(event.dimension.key().id().to_owned(), [event.pos.x, event.pos.y, event.pos.z])) else { return };
        let side = event.face as usize;
        let value = values.get(side).copied().unwrap_or(0);
        event.signal = if value != 0 { value } else { values[6] };
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        if host.player(event.click.player).and_then(|player| player.permission_level(host)).unwrap_or(0) < 2 {
            return None;
        }
        let level = host.player(event.click.player)?.level(host)?;
        crate::gui::menu::open(host, event.click, level)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        if host.player(event.click.player).and_then(|player| player.permission_level(host)).unwrap_or(0) < 2 {
            return None;
        }
        host.player(event.click.player)?.level(host)?;
        Some(InteractionResult::TryWithEmptyHand)
    }
}

/// Opens the menu for `player` at `pos` (`/bc statement menu`).
pub fn open_for(host: &mut dyn ServerHost, player: PlayerRef, pos: Pos) -> Result<(), String> {
    let level = player.level(host).ok_or("no level")?;
    if level.block(host, pos) != host.block_key(BLOCK) {
        return Err("no statement demo block there".into());
    }
    let entity = host.block_entity(level, pos).ok_or("no statement demo block there")?;
    match player.open_menu(host, entity) {
        Ok(true) => Ok(()),
        _ => Err("the menu did not open".into()),
    }
}
