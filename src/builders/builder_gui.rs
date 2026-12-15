//! `GuiBuilder`: BCCE's 256x222 builder panel — the blueprint slot, the 27 resource slots,
//! the 24 read-only requirement cells, four fluid tanks, the three switches and the shared 3D
//! preview. The panel's two textures are drawn at the coordinates BCCE's `GuiBuilder` gives.

use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::fluid::store as fluid_store;
use crate::fluid::table;
use crate::gui::data;
use crate::gui::frame::{Button, Menu, Tip, Ui};
use crate::gui::help::Help;
use crate::gui::ledger::Ledger;
use crate::gui::pos::Rect;
use crate::gui::widget::{Click, Id, Look};
use crate::util::Pos;

use super::builder::{self, MENU};
use super::ghost;
use super::items;
use super::snapshot::rules;
use super::task;

const PANEL: &str = "buildcraftbuilders:gui/builder";
const BLUEPRINT_SHEET: &str = "buildcraftbuilders:gui/builder_blueprint";
const SIZE: [f32; 2] = [256.0, 222.0];
const BLUEPRINT_W: f32 = 176.0;
const BLUEPRINT_SHEET_X: f32 = 169.0;
const BLUEPRINT_SHEET_W: f32 = 87.0;
const SNAPSHOT_SLOT: Rect = Rect::new(79.0, 26.0, 18.0, 18.0);
const RESOURCE_X: f32 = 8.0;
const RESOURCE_Y: f32 = 72.0;
const REQUIRED_X: f32 = 179.0;
const REQUIRED_Y: f32 = 18.0;
const TANK_X: f32 = 179.0;
const TANK_Y: f32 = 145.0;
const TANK_W: f32 = 16.0;
const TANK_H: f32 = 47.0;
const TANK_STRIDE: f32 = 18.0;
const PREVIEW: Rect = Rect::new(6.0, 4.0, 70.0, 64.0);
const SWITCH_X: f32 = 178.0;
const SWITCH_Y: f32 = 196.0;
const SWITCH_SIZE: f32 = 18.0;

/// The switches the server reads from the builder's NBT.
const NEED_MATERIAL: Id = Id(1);
const CAN_ROTATE: Id = Id(2);
const CAN_EXCAVATE: Id = Id(3);

/// Data slot layout (every value is kept inside an i16; the host's data slots are 16 bit).
pub const DATA_SLOTS: usize = 205;
pub const D_POS: usize = 0;
pub const D_FLAGS: usize = 3;
pub const D_STATUS: usize = 4;
pub const D_BATTERY_MJ: usize = 5;
pub const D_BASE_INDEX: usize = 6;
pub const D_BASE_COUNT: usize = 7;
pub const D_PLACED: usize = 8;
pub const D_BROKEN: usize = 9;
pub const D_SKIPPED: usize = 10;
pub const D_STUCK: usize = 11;
pub const D_OWNER: usize = 12;
pub const OWNER_SLOTS: usize = 32;
pub const D_REQUIRED: usize = 44;
pub const REQUIRED_CELLS: usize = 24;
pub const D_FLUID: usize = 92;
pub const FLUID_TANKS: usize = 4;

const KEY_BLUEPRINT_TITLE: &str = "buildcraft.help.builder.blueprint.title";
const KEY_BLUEPRINT_DESC: &str = "buildcraft.help.builder.blueprint.desc";
const KEY_RESOURCES_TITLE: &str = "buildcraft.help.builder.resources.title";
const KEY_RESOURCES_DESC: &str = "buildcraft.help.builder.resources.desc";
const KEY_REQUIRED_TITLE: &str = "buildcraft.help.builder.required.title";
const KEY_REQUIRED_DESC: &str = "buildcraft.help.builder.required.desc";
const KEY_FLUIDS_TITLE: &str = "buildcraft.help.builder.fluids.title";
const KEY_FLUIDS_DESC: &str = "buildcraft.help.builder.fluids.desc";
const KEY_PREVIEW_TITLE: &str = "buildcraft.help.builder.preview.title";
const KEY_PREVIEW_DESC: &str = "buildcraft.help.builder.preview.desc";
const TRANSLATION_KEYS: [&str; 18] = [
    "gui.ledger.ownership",
    "gui.ledger.ownership.none",
    KEY_BLUEPRINT_TITLE,
    KEY_BLUEPRINT_DESC,
    KEY_RESOURCES_TITLE,
    KEY_RESOURCES_DESC,
    KEY_REQUIRED_TITLE,
    KEY_REQUIRED_DESC,
    KEY_FLUIDS_TITLE,
    KEY_FLUIDS_DESC,
    KEY_PREVIEW_TITLE,
    KEY_PREVIEW_DESC,
    "block.architect.needMaterial",
    "block.architect.noMaterial",
    "block.architect.rotate",
    "block.architect.excavate",
    "gui.on",
    "gui.off",
];

/// What the server's builder state contributes to the menu; `menu_data` also works without a
/// live runtime (the frame after the block entity appeared or after a failed snapshot lookup).
#[derive(Clone, Default)]
pub struct MenuView {
    pub need_material: bool,
    pub can_rotate: bool,
    pub can_excavate: bool,
    pub paused: bool,
    pub done: bool,
    pub status: i32,
    pub battery_mj: i32,
    pub base_index: i32,
    pub base_count: i32,
    pub placed: i32,
    pub broken: i32,
    pub skipped: i32,
    pub stuck: i32,
    pub owner: String,
    pub display_items: Vec<rules::Stack>,
    pub display_fluids: Vec<rules::FluidAmount>,
}

/// One drag of the shared preview; kept per client between frames.
#[derive(Clone, Copy)]
struct Drag {
    active: bool,
    yaw: f32,
    pitch: f32,
}

static DRAG: LazyLock<Mutex<Drag>> = LazyLock::new(|| Mutex::new(Drag { active: false, yaw: 35.0, pitch: 20.0 }));

pub fn client_reset() {
    if let Ok(mut drag) = DRAG.lock() {
        *drag = Drag { active: false, yaw: 35.0, pitch: 20.0 };
    }
}

fn bucket(x: f32, y: f32) -> Rect {
    Rect::new(x, y, 18.0, 18.0)
}

fn resource_at(index: usize) -> Rect {
    bucket(RESOURCE_X + (index % 9) as f32 * 18.0, RESOURCE_Y + (index / 9) as f32 * 18.0)
}

fn required_at(index: usize) -> Rect {
    bucket(REQUIRED_X + (index % 4) as f32 * 18.0, REQUIRED_Y + (index / 4) as f32 * 18.0)
}

fn tank_at(index: usize) -> Rect {
    Rect::new(TANK_X + index as f32 * TANK_STRIDE, TANK_Y, TANK_W, TANK_H)
}

fn switch_at(index: usize) -> Rect {
    Rect::new(SWITCH_X + index as f32 * SWITCH_SIZE, SWITCH_Y, SWITCH_SIZE, SWITCH_SIZE)
}

fn i16_value(value: i32) -> i32 {
    i32::from(value as i16)
}

fn flag(nbt: &Compound, key: &str, default: bool) -> bool {
    match nbt.get(&key.into()) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => default,
    }
}

fn long(nbt: &Compound, key: &str) -> i64 {
    match nbt.get(&key.into()) {
        Some(Tag::Long(value)) => *value,
        Some(Tag::Int(value)) => i64::from(*value),
        _ => 0,
    }
}

fn int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        Some(Tag::Short(value)) => i32::from(*value),
        Some(Tag::Byte(value)) => i32::from(*value),
        _ => 0,
    }
}

fn fluid_code(fluid: Option<&fluid_store::FluidId>) -> i32 {
    match fluid.map(|fluid| fluid.0.as_str()) {
        None => -2,
        Some("minecraft:water") => -1,
        Some("minecraft:lava") => -3,
        Some(id) => table::FLUIDS
            .iter()
            .position(|fluid| fluid.id() == id)
            .map_or(-2, |index| index as i32),
    }
}

fn fluid_of(data: &[i32], index: usize) -> Option<String> {
    let code = data.get(D_FLUID + index * 2 + 1).copied().unwrap_or(-2);
    match code {
        -1 => Some("minecraft:water".into()),
        -3 => Some("minecraft:lava".into()),
        -2 => None,
        index if index >= 0 => table::FLUIDS.get(index as usize).map(|fluid| fluid.id()),
        _ => None,
    }
}

fn pack_text(data: &mut [i32], at: usize, slots: usize, text: &str) {
    let mut packed = Vec::new();
    data::pack_text(text, slots, &mut packed);
    for (index, value) in packed.into_iter().enumerate() {
        if let Some(slot) = data.get_mut(at + index) {
            *slot = i16_value(value);
        }
    }
}

fn pack_item(host: &dyn ServerHost, item: &str, count: i32, data: &mut [i32], at: usize) {
    let index = Identifier::parse(item)
        .ok()
        .and_then(|id| host.item_key(&id))
        .and_then(|key| crate::gui::items::server_index(host, key))
        .map_or(0, i32::from);
    if let Some(slot) = data.get_mut(at) {
        *slot = i16_value(index);
    }
    if let Some(slot) = data.get_mut(at + 1) {
        *slot = i16_value(count.clamp(0, i16::MAX as i32));
    }
}

/// The menu's data slots from the block entity's NBT and item slots, and the live runtime view
/// when one exists.
pub fn menu_data(
    host: &mut dyn ServerHost,
    at: Pos,
    nbt: &Compound,
    items: &[Option<ItemStack>],
    view: Option<&MenuView>,
) -> Vec<i32> {
    let mut out = vec![0i32; DATA_SLOTS];
    for (axis, value) in out.iter_mut().zip(at) {
        *axis = i16_value(value);
    }
    let default_view;
    let view = match view {
        Some(view) => view,
        None => {
            let owner = items
                .first()
                .and_then(Option::as_ref)
                .and_then(|stack| items::key_of(&*host, stack))
                .and_then(|(_, key)| key.header)
                .map(|header| header.owner_name)
                .unwrap_or_default();
            default_view = MenuView {
                need_material: flag(nbt, "NeedMaterial", true),
                can_rotate: flag(nbt, "CanRotate", true),
                can_excavate: flag(nbt, "CanExcavate", true),
                paused: flag(nbt, "Paused", false),
                done: flag(nbt, "Done", false),
                status: int(nbt, "Status"),
                battery_mj: (long(nbt, "battery") / 1_000_000) as i32,
                base_index: int(nbt, "BaseIndex"),
                base_count: 1,
                placed: 0,
                broken: 0,
                skipped: 0,
                stuck: 0,
                owner,
                display_items: Vec::new(),
                display_fluids: Vec::new(),
            };
            &default_view
        }
    };
    let flags = i32::from(view.need_material)
        | (i32::from(view.can_rotate) << 1)
        | (i32::from(view.can_excavate) << 2)
        | (i32::from(view.paused) << 3)
        | (i32::from(view.done) << 4);
    out[D_FLAGS] = flags;
    out[D_STATUS] = view.status;
    out[D_BATTERY_MJ] = view.battery_mj.clamp(0, i16::MAX as i32);
    out[D_BASE_INDEX] = view.base_index.clamp(0, i16::MAX as i32);
    out[D_BASE_COUNT] = view.base_count.clamp(0, i16::MAX as i32);
    out[D_PLACED] = view.placed.clamp(0, i16::MAX as i32);
    out[D_BROKEN] = view.broken.clamp(0, i16::MAX as i32);
    out[D_SKIPPED] = view.skipped.clamp(0, i16::MAX as i32);
    out[D_STUCK] = view.stuck.clamp(0, i16::MAX as i32);
    pack_text(&mut out, D_OWNER, OWNER_SLOTS, &view.owner);
    for index in 0..REQUIRED_CELLS {
        if let Some(stack) = view.display_items.get(index) {
            pack_item(host, &stack.item, stack.count, &mut out, D_REQUIRED + index * 2);
        }
    }
    let contents = fluid_store::contents(host, at, builder::tank_spec());
    for index in 0..FLUID_TANKS {
        let (fluid, amount) = contents.get(index).cloned().unwrap_or((None, 0));
        out[D_FLUID + index * 2] = i16_value(amount.min(8000) as i32);
        out[D_FLUID + index * 2 + 1] = fluid_code(fluid.as_ref());
    }
    out
}

pub static SCREEN: BuilderMenu = BuilderMenu;

pub struct BuilderMenu;

impl Menu for BuilderMenu {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        let mut slots = Vec::with_capacity(builder::SLOTS);
        slots.push(Some([80.0, 27.0]));
        for index in 0..task::RESOURCE_SLOTS {
            let rect = resource_at(index);
            slots.push(Some([rect.x + 1.0, rect.y + 1.0]));
        }
        slots
    }

    fn inventory_y(&self) -> f32 {
        140.0
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0.0, 0.0, BLUEPRINT_W, SIZE[1]),
            PANEL,
            [0.0, 0.0, BLUEPRINT_W, SIZE[1]],
        );
        ui.sprite(
            Rect::new(BLUEPRINT_SHEET_X, 0.0, BLUEPRINT_SHEET_W, SIZE[1]),
            BLUEPRINT_SHEET,
            [BLUEPRINT_SHEET_X, 0.0, BLUEPRINT_SHEET_W, SIZE[1]],
        );
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let data = ui.data();
        let flags = data.get(D_FLAGS).copied().unwrap_or(0);
        let need_material = flags & 1 != 0;
        let can_rotate = flags & 2 != 0;
        let can_excavate = flags & 4 != 0;
        let t = ui.translations(&TRANSLATION_KEYS);

        // The 3D preview in the panel's blank upper-left area.
        let pos: Pos = ui.host().screen_pos().unwrap_or([
            data.get(D_POS).copied().unwrap_or(0),
            data.get(D_POS + 1).copied().unwrap_or(0),
            data.get(D_POS + 2).copied().unwrap_or(0),
        ]);
        if let Some(entry) = ghost::machine_scene(pos) {
            let (yaw, pitch) = DRAG.lock().map(|drag| (drag.yaw, drag.pitch)).unwrap_or((35.0, 20.0));
            ui.fill(PREVIEW, 0xff_10_17_20);
            let view = ghost::preview_view(entry.shown, PREVIEW.array(), yaw, pitch);
            let _ = ui.scene_box(PREVIEW, &entry.scene, view);
        }

        // The four fluid tanks: fluid first, then BCCE's tube overlay.
        for index in 0..FLUID_TANKS {
            let rect = tank_at(index);
            let amount = data.get(D_FLUID + index * 2).copied().unwrap_or(0).max(0) as f32;
            let fluid = fluid_of(data, index);
            ui.tank(rect, fluid.as_deref(), amount / crate::config::get().builder_tank as f32);
            ui.sprite(rect, BLUEPRINT_SHEET, [0.0, 54.0, 16.0, 47.0]);
            let name = match fluid.as_deref() {
                Some("minecraft:water") => ui.tr("block.minecraft.water"),
                Some("minecraft:lava") => ui.tr("block.minecraft.lava"),
                Some(id) => ui.tr(&table::name_key_of(id)),
                None => String::new(),
            };
            let text = if name.is_empty() {
                format!("{amount:.0} mB")
            } else {
                format!("{name}: {amount:.0} mB")
            };
            ui.tip(rect, Tip::text(text));
        }

        // The 24 requirement display cells (read-only; BCCE's SlotDisplay).
        for index in 0..REQUIRED_CELLS {
            let rect = required_at(index);
            ui.preview_at(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), D_REQUIRED + index * 2);
        }

        // The three switches occupy the first three icons BCCE's right panel already draws.
        for (index, (id, on, title)) in [
            (NEED_MATERIAL, need_material, "block.architect.needMaterial"),
            (CAN_ROTATE, can_rotate, "block.architect.rotate"),
            (CAN_EXCAVATE, can_excavate, "block.architect.excavate"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = switch_at(index);
            let src = [SWITCH_X + index as f32 * SWITCH_SIZE, SWITCH_Y, SWITCH_SIZE, SWITCH_SIZE];
            ui.button(
                id,
                rect,
                Look::Sprite { sheet: BLUEPRINT_SHEET, normal: src, active: None },
                Button::default(),
            );
            let state = if on { "gui.on" } else { "gui.off" };
            ui.tip(rect, Tip::text(format!("{}: {}", ui.tr(title), ui.tr(state))));
        }

        ui.help(Help::new(SNAPSHOT_SLOT, 0xff_66_aa_ff, KEY_BLUEPRINT_TITLE, KEY_BLUEPRINT_DESC));
        ui.help(Help::new(
            Rect::new(RESOURCE_X, RESOURCE_Y, 162.0, 54.0),
            0xff_88_cc_88,
            KEY_RESOURCES_TITLE,
            KEY_RESOURCES_DESC,
        ));
        ui.help(Help::new(
            Rect::new(REQUIRED_X, REQUIRED_Y, 72.0, 108.0),
            0xff_dd_cc_55,
            KEY_REQUIRED_TITLE,
            KEY_REQUIRED_DESC,
        ));
        ui.help(Help::new(
            Rect::new(TANK_X, TANK_Y, 72.0, TANK_H),
            0xff_55_bb_dd,
            KEY_FLUIDS_TITLE,
            KEY_FLUIDS_DESC,
        ));
        ui.help(Help::new(PREVIEW, 0xff_cc_aa_ff, KEY_PREVIEW_TITLE, KEY_PREVIEW_DESC));
        let owner = data::unpack_text(data, D_OWNER, OWNER_SLOTS);
        ui.ledger(Ledger::ownership(&owner, &|key| t.get(key)));
        ui.help_ledger();
    }

    fn press(&self, _: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, _: Click) -> bool {
        let key = match id {
            NEED_MATERIAL => "NeedMaterial",
            CAN_ROTATE => "CanRotate",
            CAN_EXCAVATE => "CanExcavate",
            _ => return false,
        };
        let current = flag(&event.entity.nbt, key, true);
        event.entity.nbt.insert(key.into(), Tag::Byte(i8::from(!current)));
        true
    }
}

/// The preview area's press claims the mouse for dragging; outside it, the menu's normal
/// slot/button handling runs.
pub fn mouse_pressed(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    let _ = host;
    if button != 0 || screen.menu != Some(MENU) {
        return false;
    }
    let at = [
        screen.mouse[0] - screen.rect[0],
        screen.mouse[1] - screen.rect[1],
    ];
    if !PREVIEW.contains(at) {
        return false;
    }
    if let Ok(mut drag) = DRAG.lock() {
        drag.active = true;
    }
    true
}

pub fn mouse_dragged(screen: &ScreenView<'_>, button: i32, delta: [f32; 2]) -> bool {
    if button != 0 || screen.menu != Some(MENU) {
        return false;
    }
    let Ok(mut drag) = DRAG.lock() else { return false };
    if !drag.active {
        return false;
    }
    drag.yaw = (drag.yaw + delta[0] * 0.9).rem_euclid(360.0);
    drag.pitch = (drag.pitch + delta[1] * 0.6).clamp(-80.0, 80.0);
    true
}

pub fn mouse_released(screen: &ScreenView<'_>, button: i32) -> bool {
    if button != 0 || screen.menu != Some(MENU) {
        return false;
    }
    let Ok(mut drag) = DRAG.lock() else { return false };
    let was = drag.active;
    drag.active = false;
    was
}
