//! `ScreenHeatExchange` and `MenuHeatExchange`: BCCE's 176×171 heat-exchanger panel, its four
//! one-item fluid-container slots, four tank gauges, the centre exchange wipe, help, and ledgers.

use mod_api::*;

use crate::factory::heat_exchange::{
    end_position, fluid_from_code, load_state, read_tanks, read_visible, spec_for, stored_fluid,
    unpack_i32, BLOCK, MENU,
};
use crate::fluid::store;
use crate::fluid::table;
use crate::gui::frame::{Menu, Tip, Ui};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::gui::widget::Id;
use crate::util::Pos;
use crate::factory::heat_exchange::logic::{SectionKind};

const PANEL: &str = "buildcraftfactory:gui/heat_exchanger";
const SIZE: [f32; 2] = [176.0, 171.0];
pub const DATA_SLOTS: usize = 57;
const TANK_STRIDE: usize = 14;

pub const SLOT_POSITIONS: [(f32, f32); 4] = [(8.0, 23.0), (8.0, 64.0), (152.0, 12.0), (152.0, 54.0)];

const COLD_IN: Rect = Rect::new(44.0, 64.0, 34.0, 17.0);
const COOLED_OUT: Rect = Rect::new(116.0, 43.0, 16.0, 38.0);
const HOT_IN: Rect = Rect::new(44.0, 12.0, 16.0, 38.0);
const HEATED_OUT: Rect = Rect::new(98.0, 12.0, 34.0, 17.0);
const PROGRESS: Rect = Rect::new(73.0, 36.0, 30.0, 21.0);
const WIPE_X: f32 = 61.0;
const WIPE_Y: f32 = 11.0;
const WIPE_U: f32 = 176.0;
const WIPE_V: f32 = 71.0;
const WIPE_WIDTH: f32 = 54.0;
const WIPE_HEIGHT: f32 = 71.0;

const ID_COLD_IN: Id = Id(1);
const ID_COOLED_OUT: Id = Id(2);
const ID_HOT_IN: Id = Id(3);
const ID_HEATED_OUT: Id = Id(4);

pub static SCREEN: HeatMenu = HeatMenu;

pub struct HeatMenu;

impl Menu for HeatMenu {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        SLOT_POSITIONS.iter().map(|(x, y)| Some([*x, *y])).collect()
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let data = ui.data();
        let tanks: [(Option<String>, i64, i64); 4] = std::array::from_fn(|index| {
            let base = index * TANK_STRIDE;
            let code = unpack_i32(data, base);
            let amount = i64::from(unpack_i32(data, base + 2)).max(0);
            let capacity = i64::from(unpack_i32(data, base + 8)).max(0);
            (fluid_from_code(code), amount, capacity)
        });

        let draw_tank = |ui: &mut Ui<'_>, index: usize, rect: Rect, id: Id| {
            let (fluid, amount, capacity) = &tanks[index];
            let share = if *capacity > 0 {
                (*amount as f32 / *capacity as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.tank(rect, fluid.as_deref(), share);
            let text = if *amount <= 0 {
                let capacity_text = tr(ui, "buildcraft.fluid.static.milli.long")
                    .replacen("%s", &group(*capacity as u64), 1);
                tr(ui, "buildcraft.tank.empty").replacen("%s", &capacity_text, 1)
            } else {
                let name = fluid
                    .as_deref()
                    .map(|id| tr(ui, &table::name_key_of(id)))
                    .unwrap_or_default();
                let amount_line = static_amount(*amount, *capacity, &|key| tr(ui, key));
                if name.is_empty() {
                    amount_line
                } else {
                    format!("{name}\n§7{amount_line}")
                }
            };
            ui.tip(rect, Tip::text(text));
            ui.ghost(id, rect, None);
        };

        draw_tank(ui, 0, COLD_IN, ID_COLD_IN);
        draw_tank(ui, 1, COOLED_OUT, ID_COOLED_OUT);
        draw_tank(ui, 2, HOT_IN, ID_HOT_IN);
        draw_tank(ui, 3, HEATED_OUT, ID_HEATED_OUT);

        // `renderHeatSchematic`: tank glass over the fill, then the centre exchange wipe.
        ui.sprite(HOT_IN, PANEL, [0.0, 171.0, 16.0, 38.0]);
        ui.sprite(COLD_IN, PANEL, [17.0, 171.0, 34.0, 17.0]);
        ui.sprite(HEATED_OUT, PANEL, [17.0, 171.0, 34.0, 17.0]);
        ui.sprite(COOLED_OUT, PANEL, [0.0, 171.0, 16.0, 38.0]);

        let packed = data.get(DATA_SLOTS - 1).copied().unwrap_or(0);
        let state = packed >> 7;
        if (1..=3).contains(&state) {
            let frames = (packed & 127).clamp(0, 120);
            let progress = (frames as f32 / crate::config::get().heat_warmup as f32).clamp(0.0, 1.0);
            let left = if state == 3 {
                ((1.0 - progress) * WIPE_WIDTH).round()
            } else {
                0.0
            };
            let visible = if state == 1 {
                (progress * WIPE_WIDTH).round()
            } else {
                WIPE_WIDTH - left
            };
            if visible > 0.0 {
                ui.sprite(
                    Rect::new(WIPE_X + left, WIPE_Y, visible, WIPE_HEIGHT),
                    PANEL,
                    [WIPE_U + left, WIPE_V, visible, WIPE_HEIGHT],
                );
            }
        }

        ui.help(Help::new(
            HOT_IN,
            0xff_ff_55_55,
            "buildcraft.help.heat_exchange.hot_in.title",
            "buildcraft.help.heat_exchange.hot_in.desc",
        ));
        ui.help(Help::new(
            COLD_IN,
            0xff_55_aa_ff,
            "buildcraft.help.heat_exchange.cold_in.title",
            "buildcraft.help.heat_exchange.cold_in.desc",
        ));
        ui.help(Help::new(
            HEATED_OUT,
            0xff_ff_aa_55,
            "buildcraft.help.heat_exchange.heated_out.title",
            "buildcraft.help.heat_exchange.heated_out.desc",
        ));
        ui.help(Help::new(
            COOLED_OUT,
            0xff_aa_cc_ff,
            "buildcraft.help.heat_exchange.cooled_out.title",
            "buildcraft.help.heat_exchange.cooled_out.desc",
        ));
        ui.help(Help::many(
            PROGRESS,
            0xff_88_cc_88,
            "buildcraft.help.heat_exchange.progress.title",
            &[
                "buildcraft.help.heat_exchange.progress.desc1",
                "buildcraft.help.heat_exchange.progress.desc2",
            ],
        ));
        let owner = menu_owner(ui);
        ui.ledger(Ledger::ownership(&owner, &|key| tr(ui, key)));
        ui.help_ledger();
    }

    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, _click: crate::gui::widget::Click) -> bool {
        let start = event.context.pos;
        let Some(level) = host.level(&host.dimension()) else { return false };
        let state = load_state(host, start);
        let end = end_position(host, level, start, &state);
        let target = match id {
            ID_COLD_IN => Some((start, SectionKind::Start, 0)),
            ID_COOLED_OUT => Some((start, SectionKind::Start, 1)),
            ID_HOT_IN => end.map(|pos| (pos, SectionKind::End, 0)),
            ID_HEATED_OUT => end.map(|pos| (pos, SectionKind::End, 1)),
            _ => None,
        };
        let Some((tank_pos, kind, tank_index)) = target else { return false };
        let Some(carried) = event.carried.clone() else { return false };
        match transfer_carried(host, &carried, tank_pos, kind, tank_index) {
            Some(next) => {
                *event.carried = next;
                true
            }
            None => false,
        }
    }
}

/// The Start position the server put after the menu's session token, and its synced owner.
fn menu_owner(ui: &Ui<'_>) -> String {
    let session = ui.session();
    if session.len() < 16 {
        return String::new();
    }
    let pos = [
        i32::from_le_bytes(session[4..8].try_into().unwrap_or([0; 4])),
        i32::from_le_bytes(session[8..12].try_into().unwrap_or([0; 4])),
        i32::from_le_bytes(session[12..16].try_into().unwrap_or([0; 4])),
    ];
    read_visible(ui.host(), pos).owner
}

fn tr(ui: &Ui<'_>, key: &str) -> String {
    ui.tr(key)
}

fn group(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(' ');
        }
        out.push(character);
    }
    out
}

fn static_amount(amount: i64, capacity: i64, tr: &dyn Fn(&str) -> String) -> String {
    let amount = group(amount.max(0) as u64);
    let capacity = group(capacity.max(0) as u64);
    if amount == capacity {
        return tr("buildcraft.fluid.full.milli.long").replacen("%s", &amount, 1);
    }
    if capacity.is_empty() || capacity == "0" {
        tr("buildcraft.fluid.static.milli.long").replacen("%s", &amount, 1)
    } else {
        tr("buildcraft.fluid.static.cap.milli.long")
            .replacen("%s", &amount, 1)
            .replacen("%s", &capacity, 1)
    }
}

/// One container transfer between the cursor stack and one tank, as `Tank.transferStackToTank`.
fn transfer_carried(
    host: &mut dyn ServerHost,
    held: &ItemStack,
    tank_pos: Pos,
    kind: SectionKind,
    tank_index: usize,
) -> Option<Option<ItemStack>> {
    let creative = host.players().acting_player().and_then(|player| player.is_creative(&*host)).unwrap_or(false);
    let mut one = held.clone();
    let _ = one.set_count(1);
    let poured = pour_tank(host, tank_pos, kind, tank_index, &one, creative);
    let result = match poured {
        Some(container) => (container, true),
        None if creative => return None,
        None => {
            let container = draw_tank_into(host, tank_pos, kind, tank_index, &one)?;
            (container, false)
        }
    };
    let (container, into_tank) = result;
    if creative {
        return Some(Some(held.clone()));
    }
    let _ = into_tank;
    match held.clone().shrink(1) {
        None => Some(container),
        Some(rest) => {
            if let Some(container) = container
                && let Some(player) = host.players().acting_player()
            {
                let _ = player.give_stack(host, container);
            }
            Some(Some(rest))
        }
    }
}

fn tank_room(host: &mut dyn ServerHost, pos: Pos, kind: SectionKind, tank_index: usize, fluid: &store::FluidId, components: &Option<Compound>) -> u64 {
    let stored = read_tanks(host, pos);
    let Some(spec) = spec_for(kind).tanks.get(tank_index) else { return 0 };
    let name = spec.name;
    let held = stored_fluid(&stored, name);
    let room = match held {
        Some(stack) if stack.fluid == *fluid && stack.components == *components => {
            u64::from(crate::config::get().heat_capacity).saturating_sub(stack.amount)
        }
        Some(_) => 0,
        None => u64::from(crate::config::get().heat_capacity),
    };
    room
}

fn pour_tank(
    host: &mut dyn ServerHost,
    pos: Pos,
    kind: SectionKind,
    tank_index: usize,
    one: &ItemStack,
    creative: bool,
) -> Option<Option<ItemStack>> {
    let _ = creative;
    host.transaction(|host, tx| -> Result<Option<ItemStack>, ()> {
        let place = host.scratch_slots(tx, one.clone()).map_err(|_| ())?.ok_or(())?;
        let cap = place.capability(host, &ITEM_FLUIDS).ok_or(())?;
        let resource = cap.resource(host, 0).ok_or(())?;
        let fluid = store::fluid_of(host, &resource).ok_or(())?;
        if !crate::factory::heat_exchange::can_accept_input(host, kind, tank_index, &fluid.0) {
            return Err(());
        }
        let components = store::components_of(&resource);
        let room = tank_room(host, pos, kind, tank_index, &fluid, &components);
        if room == 0 {
            return Err(());
        }
        let want = u32::try_from(u64::from(cap.amount(host, 0)).min(room)).unwrap_or(u32::MAX);
        if want == 0 {
            return Err(());
        }
        let extracted = cap.extract(host, tx, 0, &resource, want);
        if extracted == 0 {
            return Err(());
        }
        let stack = store::GameStack { fluid, components, amount: u64::from(extracted) };
        let filled = crate::factory::heat_exchange::fill_tank(host, pos, kind, tank_index, &stack, u64::from(extracted));
        if filled < u64::from(extracted) {
            let remainder = extracted - u32::try_from(filled).unwrap_or(u32::MAX);
            let _ = cap.insert(host, tx, 0, &resource, remainder);
        }
        if filled == 0 {
            return Err(());
        }
        let (first, second) = host.scratch_take_slots(tx, &place).ok_or(())?;
        Ok(first.or(second))
    })
    .ok()
}

fn draw_tank_into(
    host: &mut dyn ServerHost,
    pos: Pos,
    kind: SectionKind,
    tank_index: usize,
    one: &ItemStack,
) -> Option<Option<ItemStack>> {
    let stored = read_tanks(host, pos);
    let name = spec_for(kind).tanks.get(tank_index)?.name;
    let stack = stored_fluid(&stored, name)?;
    host.transaction(|host, tx| -> Result<Option<ItemStack>, ()> {
        let place = host.scratch_slots(tx, one.clone()).map_err(|_| ())?.ok_or(())?;
        let cap = place.capability(host, &ITEM_FLUIDS).ok_or(())?;
        let resource = store::resource_of(host, &store::GameStack { amount: 1, ..stack.clone() }).ok_or(())?;
        let want = u32::try_from(stack.amount).unwrap_or(u32::MAX);
        let filled = cap.insert(host, tx, 0, &resource, want);
        if filled == 0 {
            return Err(());
        }
        let drained = crate::factory::heat_exchange::drain_tank(host, pos, kind, tank_index, &stack, u64::from(filled));
        if drained != u64::from(filled) {
            return Err(());
        }
        let (first, second) = host.scratch_take_slots(tx, &place).ok_or(())?;
        Ok(first.or(second))
    })
    .ok()
}

/// `BCMenuUtil.quickMoveStack`: machine slots go to the player; a stack in the player's inventory
/// moves up to one item into the first empty machine slot (BCCE's `ItemHandlerSimple` takes any
/// single item). Only fluid containers are consumed by the exchanger's own slot automation.
pub fn quick_move(host: &mut dyn ServerHost, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
    let player = host.players().acting_player();
    if event.slot < event.container_slots {
        if let Some(player) = player {
            let _ = player.give_stack(host, event.stack.clone());
            if event.entity.items.len() <= event.slot {
                event.entity.items.resize(event.slot + 1, None);
            }
            event.entity.items[event.slot] = None;
        }
        return Flow::Cancel;
    }
    if event.entity.items.len() < 4 {
        event.entity.items.resize(4, None);
    }
    if event.stack.count() == 0 {
        return Flow::Cancel;
    }
    let mut one = event.stack.clone();
    let _ = one.set_count(1);
    for slot in 0..4usize {
        if event.entity.items[slot].is_none() {
            event.entity.items[slot] = Some(one);
            if event.stack.count() == 1 {
                if let Some(player) = player {
                    let inventory_slot = event
                        .slot
                        .checked_sub(event.container_slots)
                        .and_then(|n| if n < 27 { Some((9 + n) as u32) } else { n.checked_sub(27).map(|s| s as u32) });
                    if let Some(inventory_slot) = inventory_slot {
                        crate::factory::tank::empty_slot(player.uuid(), inventory_slot, event.stack.clone());
                    }
                }
            } else {
                let _ = event.stack.set_count(event.stack.count() - 1);
            }
            return Flow::Cancel;
        }
    }
    Flow::Cancel
}

pub struct HeatSlots;

#[mod_api::horizon_part]
impl MenuPart for HeatSlots {
    fn menu_slot_rules(&self, _: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main && event.slot < 4 {
            event.max_stack = 1;
        }
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let rules = crate::gui::menu::Rules::default();
    crate::gui::menu::declare(BLOCK, MENU, rules);
    let mut container = rules.container(4, MENU);
    container.faces = Default::default();
    container.inputs.clear();
    container.outputs.clear();
    r.block_container(&block, container);
    r.menu_part(MENU, HeatSlots);
    Ok(())
}
