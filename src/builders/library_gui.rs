//! `GuiElectronicLibrary` and its legacy atlas: the search field, the scrollable list, the four
//! transfer slots and the two progress arrows.
//!
//! Both screens list the same snapshots and drive the same four slots. Their geometry is BCCE's:
//! the modern panel is 244 by 230 with a search box and 20-pixel rows; the legacy one is 244 by
//! 220, has no search box and lists names in 8-pixel rows. The L and M buttons switch between
//! them: the client picks the atlas, then the press also reaches the server, which reopens the
//! same menu so the host lays its slots out for the chosen panel (`GuiElectronicLibrary
//! .switchMode` reopening the screen).

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::*;

use crate::gui::frame::{Button, Fill, Menu, Tip, Ui};
use crate::gui::pos::Rect;
use crate::gui::scroll::{Scroll, Thumb};
use crate::gui::widget::{Click, Id, Look};

use super::items;
use super::library::{self, MENU};

const PANEL: &str = "buildcraftbuilders:gui/electronic_library";
const PANEL_LEGACY: &str = "buildcraftbuilders:gui/electronic_library_legacy";
const MODERN_SIZE: [f32; 2] = [244.0, 230.0];
const LEGACY_SIZE: [f32; 2] = [244.0, 220.0];
const SEARCH: Rect = Rect::new(7.0, 15.0, 155.0, 14.0);
const FIELD: Rect = Rect::new(11.0, 18.0, 147.0, 12.0);
const MODERN_LIST: Rect = Rect::new(8.0, 32.0, 154.0, 108.0);
const MODERN_DELETE: Rect = Rect::new(174.0, 119.0, 50.0, 15.0);
const LEGACY_DELETE: Rect = Rect::new(174.0, 114.0, 25.0, 15.0);
const ROW_HEIGHT: f32 = 20.0;
const LEGACY_ROW_HEIGHT: f32 = 8.0;
const MODERN_VISIBLE: i32 = 5;
const LEGACY_VISIBLE: i32 = 13;
const SEARCH_ID: Id = Id(1);
const LIST_ID: Id = Id(2);
const DELETE_ID: Id = Id(3);
const LEGACY_ID: Id = Id(4);
const MODERN_ID: Id = Id(5);
const ROW_BASE: i32 = 100;
const INK: u32 = 0xff_40_40_40;
const SEARCH_INK: u32 = 0xff_ff_ff_ff;
const TRACK: u32 = 0xff_33_33_33;
const THUMB: u32 = 0xff_b8_b8_b8;
const SELECTED_BG: u32 = 0xff_55_55_55;
const SELECTED_TITLE: u32 = 0xff_ff_ff_a0;
const TITLE: u32 = 0xff_f4_f4_f4;
const SELECTED_SUBTITLE: u32 = 0xff_e0_d3_a5;
const SUBTITLE: u32 = 0xff_bb_bb_bb;
const LEGACY_SELECTED: u32 = 0xff_ff_ff_a0;
const LEGACY_TEXT: u32 = 0xff_e0_e0_e0;

static LEGACY: AtomicBool = AtomicBool::new(false);

pub static SCREEN: LibraryMenu = LibraryMenu;

pub struct LibraryMenu;

impl LibraryMenu {
    fn legacy(&self) -> bool {
        crate::config::get().library_legacy.unwrap_or_else(|| LEGACY.load(Ordering::Relaxed))
    }

    fn list(&self) -> Rect {
        if self.legacy() { Rect::new(8.0, 27.0, 154.0, 108.0) } else { MODERN_LIST }
    }

    fn row_height(&self) -> f32 {
        if self.legacy() { LEGACY_ROW_HEIGHT } else { ROW_HEIGHT }
    }

    fn visible(&self) -> i32 {
        if self.legacy() { LEGACY_VISIBLE } else { MODERN_VISIBLE }
    }

    /// The clean item a snapshot of this kind looks like in the list, as BCCE draws its icon.
    fn icon(&self, ui: &Ui<'_>, kind: u8) -> Option<ItemStack> {
        let kind = if kind == 0 { super::snapshot::snap::Kind::Template } else { super::snapshot::snap::Kind::Blueprint };
        items::clean_stack(ui.host(), kind)
    }
}

impl Menu for LibraryMenu {
    fn name(&self) -> &'static str {
        MENU
    }

    fn size(&self) -> [f32; 2] {
        // The host lays a menu's slots out once, when it opens: the legacy atlas is its 220 high
        // texture drawn 10 pixels down inside the 230 high panel, so its slot holes sit where
        // the host always puts the slots and L/M can switch without reopening the menu.
        MODERN_SIZE
    }

    fn inventory_y(&self) -> f32 {
        148.0
    }

    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([175.0, 67.0]), Some([219.0, 67.0]), Some([175.0, 89.0]), Some([219.0, 89.0])]
    }

    fn background(&self, ui: &mut Ui<'_>) {
        if self.legacy() {
            // The atlas is 220 high; drawn 5 down inside the 230 panel it sits exactly where the
            // baseline's 220-high panel does (the host keeps the 230 panel's slots).
            ui.sprite(Rect::new(0.0, 5.0, LEGACY_SIZE[0], LEGACY_SIZE[1]), PANEL_LEGACY, [0.0, 0.0, LEGACY_SIZE[0], LEGACY_SIZE[1]]);
        } else {
            ui.sprite(Rect::new(0.0, 0.0, MODERN_SIZE[0], MODERN_SIZE[1]), PANEL, [0.0, 0.0, MODERN_SIZE[0], MODERN_SIZE[1]]);
            // `drawForegroundLayer`: the machine's own name, centred over the panel.
            let title = ui.tr("block.buildcraftbuilders.library");
            let width = ui.text_width(&title);
            ui.text([(MODERN_SIZE[0] - width) / 2.0, 5.0], &title, INK, false);
        }
    }

    fn controls(&self, ui: &mut Ui<'_>) {
        let legacy = self.legacy();
        let entries = library::client_entries();
        let query = if legacy {
            String::new()
        } else {
            // `drawSearchBackground`: a dark frame round a lighter plate, then the unbordered box.
            ui.fill(SEARCH, 0xff_40_40_40);
            ui.fill(Rect::new(SEARCH.x + 1.0, SEARCH.y + 1.0, SEARCH.w - 2.0, SEARCH.h - 2.0), 0xff_6c_6c_6c);
            let typed = ui.field_plain(SEARCH_ID, FIELD, 256, SEARCH_INK, None);
            if typed.is_empty() {
                // `drawSearchBackground`'s suggestion, in its light grey.
                ui.text([SEARCH.x + 5.0, SEARCH.y + 4.0], &ui.tr("gui.buildcraftbuilders.library.search"), 0xff_c8_c8_c8, false);
            }
            typed.trim().to_lowercase()
        };
        // Filtering only picks rows; the press carries the entry's place in the unfiltered list,
        // which is the order the server keeps, so a search never selects the wrong snapshot.
        let filtered: Vec<(i32, &library::Entry)> = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| query.is_empty() || entry.name.to_lowercase().contains(&query))
            .map(|(index, entry)| (index as i32, entry))
            .collect();
        let selected = ui.data().get(2).copied().unwrap_or(-1);
        let list = self.list();
        let row = self.row_height();
        let visible = self.visible();
        let scroll = Scroll::proportional(filtered.len() as i32, visible, list.h, 12.0);
        let track = Rect::new(list.x + list.w - 7.0, list.y, 7.0, list.h);
        let offset = ui.scroll(LIST_ID, track, list, scroll, Thumb::Colours { track: TRACK, thumb: THUMB });
        ui.clip(list, |ui| {
            for line in 0..visible {
                let Some((index, entry)) = filtered.get((offset + line) as usize) else { break };
                let rect = Rect::new(list.x, list.y + line as f32 * row, list.w - 10.0, row);
                let is_selected = *index == selected;
                let name = if entry.name.is_empty() || entry.name == "<unnamed>" {
                    ui.tr("item.blueprint.unnamed")
                } else {
                    entry.name.clone()
                };
                if is_selected {
                    ui.fill(rect, SELECTED_BG);
                }
                if legacy {
                    ui.text([rect.x, rect.y], &name, if is_selected { LEGACY_SELECTED } else { LEGACY_TEXT }, false);
                } else {
                    if let Some(icon) = self.icon(ui, entry.kind) {
                        ui.preview(Rect::new(rect.x + 2.0, rect.y + 2.0, 16.0, 16.0), Some(icon));
                    }
                    ui.text([rect.x + 22.0, rect.y + 1.0], &name, if is_selected { SELECTED_TITLE } else { TITLE }, false);
                    let kind = ui.tr(if entry.kind == 0 {
                        "item.buildcraftbuilders.template"
                    } else {
                        "item.buildcraftbuilders.blueprint"
                    });
                    ui.text(
                        [rect.x + 22.0, rect.y + 12.0],
                        &kind,
                        if is_selected { SELECTED_SUBTITLE } else { SUBTITLE },
                        false,
                    );
                    ui.fill(Rect::new(list.x, rect.y + row - 1.0, list.w, 1.0), 0xff_77_77_77);
                }
                ui.ghost(Id((ROW_BASE + *index) as u16), rect, None);
                ui.tip(rect, Tip::text(format!("{} — {}", name, entry.owner_name)));
            }
        });
        let down = ui.data().first().copied().unwrap_or(0).clamp(0, library::TRANSFER_TIME) as f32 / library::TRANSFER_TIME as f32;
        let up = ui.data().get(1).copied().unwrap_or(0).clamp(0, library::TRANSFER_TIME) as f32 / library::TRANSFER_TIME as f32;
        let (down_y, up_y) = if legacy { (63.0, 84.0) } else { (68.0, 89.0) };
        ui.gauge(Rect::new(194.0, down_y, 22.0, 16.0), PANEL, [234.0, 240.0, 22.0, 16.0], down, Fill::Right);
        ui.gauge(Rect::new(194.0, up_y, 22.0, 16.0), PANEL, [234.0, 224.0, 22.0, 16.0], up, Fill::Right);
        let (delete, label) = if legacy {
            (LEGACY_DELETE, ui.tr("gui.del"))
        } else {
            (MODERN_DELETE, ui.tr("gui.buildcraftbuilders.library.delete"))
        };
        ui.button(DELETE_ID, delete, Look::Vanilla, Button::new(label).active(selected >= 0));
        // `initModeButtons`: 17 by 17, above the panel's right edge, the current one pressed.
        if crate::config::get().library_legacy.is_some() { return; }
        let mode_y = if legacy { -11.0 } else { -16.0 };
        ui.button(LEGACY_ID, Rect::new(206.0, mode_y, 17.0, 17.0), Look::Vanilla, Button::new("L").active(legacy));
        ui.button(MODERN_ID, Rect::new(225.0, mode_y, 17.0, 17.0), Look::Vanilla, Button::new("M").active(!legacy));
    }

    fn press_client(&self, id: Id) -> bool {
        if crate::config::get().library_legacy.is_some() { return false; }
        match id {
            LEGACY_ID => LEGACY.store(true, Ordering::Relaxed),
            MODERN_ID => LEGACY.store(false, Ordering::Relaxed),
            _ => return false,
        }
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
            // The row is the place in the list this player was sent, so a library that changed
            // since their screen drew it cannot make the press select another entry.
            if let Some(player) = host.player(event.context.player)
                && let Some(hash) = super::library::row_key(player, index as usize)
            {
                event.entity.nbt.insert(
                    "Selected".into(),
                    Tag::String(super::snapshot::sha256::hex(&hash).as_str().into()),
                );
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
                && let Some(key) = super::storage::key(host, &hash)
                && let Some(player) = host.player(event.context.player)
                && (key.header.as_ref().is_some_and(|header| header.owner == player.uuid())
                    || player.is_creative(&*host) == Some(true))
            {
                super::storage::remove(host, &key);
                event.entity.nbt.insert("Selected".into(), Tag::String("".into()));
                super::library::broadcast_list(host);
                return true;
            }
        }
        false
    }
}
