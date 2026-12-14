//! `GuiElectronicLibrary` and its legacy atlas: the search field, the scrollable list, the four
//! transfer slots and the two progress arrows.

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::*;

use crate::gui::frame::{Button, Fill, Menu, Tip, Ui};
use crate::gui::pos::Rect;
use crate::gui::scroll::{Scroll, Thumb};
use crate::gui::widget::{Click, Id, Look};

use super::library::{self, MENU};

const PANEL: &str = "buildcraftbuilders:gui/electronic_library";
const PANEL_LEGACY: &str = "buildcraftbuilders:gui/electronic_library_legacy";
const SIZE: [f32; 2] = [244.0, 230.0];
const LIST: Rect = Rect::new(8.0, 32.0, 154.0, 108.0);
const SEARCH: Rect = Rect::new(7.0, 15.0, 155.0, 14.0);
const DELETE: Rect = Rect::new(174.0, 119.0, 50.0, 15.0);
const ROW_HEIGHT: f32 = 20.0;
const VISIBLE: i32 = 5;
const SEARCH_ID: Id = Id(1);
const LIST_ID: Id = Id(2);
const DELETE_ID: Id = Id(3);
const LEGACY_ID: Id = Id(4);
const ROW_BASE: i32 = 100;
const INK: u32 = 0xff_40_40_40;

static LEGACY: AtomicBool = AtomicBool::new(false);

pub static SCREEN: LibraryMenu = LibraryMenu;

pub struct LibraryMenu;

impl Menu for LibraryMenu {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        SIZE
    }

    fn inventory_y(&self) -> f32 {
        if LEGACY.load(Ordering::Relaxed) { 138.0 } else { 148.0 }
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        let dy = if LEGACY.load(Ordering::Relaxed) { -10.0 } else { 0.0 };
        vec![
            Some([175.0, 67.0 + dy]),
            Some([219.0, 67.0 + dy]),
            Some([175.0, 89.0 + dy]),
            Some([219.0, 89.0 + dy]),
        ]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        let panel = if LEGACY.load(Ordering::Relaxed) { PANEL_LEGACY } else { PANEL };
        ui.sprite(Rect::new(0.0, 0.0, SIZE[0], SIZE[1]), panel, [0.0, 0.0, SIZE[0], SIZE[1]]);
        ui.text([8.0, 5.0], &ui.tr("gui.buildcraftbuilders.library.title"), INK, false);
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let entries = library::client_entries();
        let typed = ui.field(SEARCH_ID, SEARCH, 256);
        let query = typed.trim().to_lowercase();
        let filtered: Vec<_> = entries
            .iter()
            .filter(|entry| query.is_empty() || entry.name.to_lowercase().contains(&query))
            .collect();
        let scroll = Scroll::proportional(filtered.len() as i32, VISIBLE, LIST.h, 12.0);
        let track = Rect::new(LIST.x + LIST.w - 7.0, LIST.y, 7.0, LIST.h);
        let offset = ui.scroll(LIST_ID, track, LIST, scroll, Thumb::Plain);
        for row in 0..VISIBLE {
            let index = offset + row;
            let Some(entry) = filtered.get(index as usize) else { break };
            let rect = Rect::new(LIST.x, LIST.y + row as f32 * ROW_HEIGHT, LIST.w - 10.0, ROW_HEIGHT);
            let selected = ui.data().get(2).copied().unwrap_or(-1) == index;
            if selected {
                ui.fill(rect, 0x60_66_aa_ff);
            }
            let name = if entry.name.is_empty() || entry.name == "<unnamed>" {
                ui.tr("item.blueprint.unnamed")
            } else {
                entry.name.clone()
            };
            ui.text([rect.x + 2.0, rect.y + 3.0], &name, INK, false);
            let kind = ui.tr(if entry.kind == 0 {
                "item.buildcraftbuilders.template"
            } else {
                "item.buildcraftbuilders.blueprint"
            });
            ui.text([rect.x + 2.0, rect.y + 11.0], &kind, INK, false);
            ui.ghost(Id((ROW_BASE + index) as u16), rect, None);
            ui.tip(rect, Tip::text(format!("{} — {}", name, entry.owner_name)));
        }
        let dy = if LEGACY.load(Ordering::Relaxed) { -10.0 } else { 0.0 };
        let down = ui.data().first().copied().unwrap_or(0).clamp(0, library::TRANSFER_TIME) as f32 / library::TRANSFER_TIME as f32;
        let up = ui.data().get(1).copied().unwrap_or(0).clamp(0, library::TRANSFER_TIME) as f32 / library::TRANSFER_TIME as f32;
        ui.gauge(Rect::new(194.0, 68.0 + dy, 22.0, 16.0), PANEL, [234.0, 240.0, 22.0, 16.0], down, Fill::Right);
        ui.gauge(Rect::new(194.0, 89.0 + dy, 22.0, 16.0), PANEL, [234.0, 224.0, 22.0, 16.0], up, Fill::Right);
        ui.button(DELETE_ID, DELETE, Look::Vanilla, Button::new(ui.tr("gui.buildcraftbuilders.library.delete")));
        ui.button(
            LEGACY_ID,
            Rect::new(206.0, 5.0, 32.0, 12.0),
            Look::Vanilla,
            Button::new(if LEGACY.load(Ordering::Relaxed) { "old" } else { "new" }),
        );
    }

    fn press_client(&self, id: Id) -> bool {
        if id != LEGACY_ID {
            return false;
        }
        LEGACY.fetch_xor(true, Ordering::Relaxed);
        true
    }

    fn press(
        &self,
        host: &mut dyn ServerHost,
        event: &mut MenuButtonEvent<'_>,
        id: Id,
        _: Click,
    ) -> bool {
        if i32::from(id.0) >= ROW_BASE {
            let index = i32::from(id.0) - ROW_BASE;
            let entries = super::storage::list(host);
            if let Some(key) = entries.get(index as usize) {
                event.entity.nbt.insert("Selected".into(), Tag::String(key.hex().as_str().into()));
                return true;
            }
            return false;
        }
        if id == DELETE_ID {
            let selected = event.entity.nbt.get(&"Selected".into()).and_then(|tag| match tag {
                Tag::String(text) => text.to_string().ok(),
                _ => None,
            });
            if let Some(hex) = selected
                && let Some(hash) = super::snapshot::sha256::from_hex(&hex)
                && let Some(snapshot) = super::storage::get(host, &super::snapshot::snap::Key { hash, header: None })
                && let Some(player) = host.player(event.context.player)
                && (snapshot.key.header.as_ref().is_some_and(|header| header.owner == player.uuid())
                    || player.is_creative(&*host) == Some(true))
            {
                super::storage::remove(host, &snapshot.key);
                return true;
            }
        }
        false
    }
}
