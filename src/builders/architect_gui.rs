//! `GuiArchitectTable`: BCCE's 256×166 panel, two slots, progress bar, three settings buttons
//! and the name field.

use mod_api::*;

use crate::gui::data;
use crate::gui::frame::{Button, Fill, Menu, Tip, Ui};
use crate::gui::pos::Rect;
use crate::gui::widget::{Id, Look};

use super::architect::MENU;

const PANEL: &str = "buildcraftbuilders:gui/architect";
const SIZE: [f32; 2] = [256.0, 166.0];
const FIELD: Id = Id(1);
const MODE: Id = Id(2);
const ROTATE: Id = Id(3);
const EXCAVATE: Id = Id(4);
const PROGRESS: Rect = Rect::new(159.0, 34.0, 24.0, 17.0);
const NAME_X: usize = 4;
const NAME_SLOTS: usize = 32;

pub static SCREEN: ArchitectMenu = ArchitectMenu;

pub struct ArchitectMenu;

impl Menu for ArchitectMenu {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([135.0, 35.0]), Some([194.0, 35.0])]
    }

    fn inventory_y(&self) -> f32 {
        84.0
    }

    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), PANEL, [0.0, 0.0, SIZE[0], SIZE[1]]);
        let _ = ui.tr("container.inventory");
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let data = ui.data();
        let progress = data.first().copied().unwrap_or(0).clamp(0, 1000) as f32 / 1000.0;
        let settings = data.get(1).copied().unwrap_or(0b110);
        let name = data::unpack_text(data, NAME_X, NAME_SLOTS);
        ui.gauge(PROGRESS, PANEL, [0.0, 166.0, 24.0, 17.0], progress, Fill::Right);
        ui.button(
            MODE,
            Rect::new(6.0, 28.0, 77.0, 20.0),
            Look::Vanilla,
            Button::new(ui.tr(if settings & 1 != 0 {
                "block.architect.allowCreative"
            } else {
                "block.architect.noallowCreative"
            })),
        );
        ui.button(
            ROTATE,
            Rect::new(6.0, 53.0, 77.0, 20.0),
            Look::Vanilla,
            Button::new(format!(
                "{}: {}",
                ui.tr("block.architect.rotate"),
                ui.tr(if settings & 0b10 != 0 { "gui.on" } else { "gui.off" })
            )),
        );
        ui.button(
            EXCAVATE,
            Rect::new(6.0, 78.0, 77.0, 20.0),
            Look::Vanilla,
            Button::new(format!(
                "{}: {}",
                ui.tr("block.architect.excavate"),
                ui.tr(if settings & 0b100 != 0 { "gui.on" } else { "gui.off" })
            )),
        );
        let typed = ui.field(FIELD, Rect::new(90.0, 62.0, 156.0, 12.0), 128);
        if typed.is_empty() && !name.is_empty() && !name.starts_with('<') {
            ui.set_field(FIELD, &name);
        }
        ui.tip(PROGRESS, Tip::key("buildcraft.help.architect.progress.title"));
    }

    fn press(
        &self,
        host: &mut dyn ServerHost,
        event: &mut MenuButtonEvent<'_>,
        id: Id,
        _: crate::gui::widget::Click,
    ) -> bool {
        let settings = match event.entity.nbt.get(&"AllowCreative".into()) {
            Some(Tag::Byte(value)) => i32::from(*value != 0),
            _ => 0,
        } | match event.entity.nbt.get(&"CanRotate".into()) {
            Some(Tag::Byte(value)) => i32::from(*value != 0) << 1,
            _ => 0b10,
        } | match event.entity.nbt.get(&"CanExcavate".into()) {
            Some(Tag::Byte(value)) => i32::from(*value != 0) << 2,
            _ => 0b100,
        };
        let next = match id {
            MODE => settings ^ 1,
            ROTATE => settings ^ 0b10,
            EXCAVATE => settings ^ 0b100,
            _ => return false,
        };
        // BCCE masks `allowCreative` with the acting player's right to use it, on every press:
        // creative mode or permission 2. A player without it can never switch it back on.
        let can_creative = host
            .player(event.context.player)
            .is_some_and(|player| super::architect::can_use_creative(&*host, player));
        let next = if can_creative { next } else { next & !1 };
        event.entity.nbt.insert("AllowCreative".into(), Tag::Byte(i8::from(next & 1 != 0)));
        event.entity.nbt.insert("CanRotate".into(), Tag::Byte(i8::from(next & 0b10 != 0)));
        event.entity.nbt.insert("CanExcavate".into(), Tag::Byte(i8::from(next & 0b100 != 0)));
        true
    }

    fn typed(&self, _: &mut dyn ServerHost, entity: &mut ModBlockEntityView<'_>, id: Id, text: &str) -> bool {
        if id != FIELD {
            return false;
        }
        entity.nbt.insert("Name".into(), Tag::String(text.trim().into()));
        true
    }
}
