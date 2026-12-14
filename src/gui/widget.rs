//! What a control of a menu is made of, without the game: which mouse button did what, how a
//! press on a control becomes the number the server gets, and where BCCE's button sprites have
//! their states.

use crate::gui::pos::{Rect, centered};

/// A control's number on its menu. `0` is no control; a menu gives each of its buttons, ghost
/// slots, scrollbars and text fields its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u16);

impl Id {
    /// The highest number a control can have: a press on it travels as a menu button's number,
    /// which has room for this many above its low four bits.
    pub const MAX: u16 = 2047;
}

/// A press: which mouse button, and whether Shift was held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Click {
    /// The right button (1).
    pub right: bool,
    /// The middle button (2): BCCE's pick-item key.
    pub middle: bool,
    /// Shift (GLFW's bit 1).
    pub shift: bool,
}

impl Click {
    pub const LEFT: Self = Self { right: false, middle: false, shift: false };

    /// The press of `button` (GLFW's number: 0 left, 1 right, 2 middle) with GLFW's `modifiers`.
    pub const fn from_press(button: i32, modifiers: u32) -> Self {
        Self { right: button == 1, middle: button == 2, shift: modifiers & 1 != 0 }
    }

    /// `screen_click`'s own word of the press, when no earlier hook told more: left or right.
    pub const fn from_right(right: bool) -> Self {
        Self { right, middle: false, shift: false }
    }

    pub const fn flags(self) -> u8 {
        (self.right as u8) | (self.middle as u8) << 1 | (self.shift as u8) << 2
    }

    pub const fn from_flags(flags: u8) -> Self {
        Self { right: flags & 1 != 0, middle: flags & 2 != 0, shift: flags & 4 != 0 }
    }
}

/// The number `screen_click` answers for a press on control `id`: the id above the press's
/// flags. It is positive, and no two controls share one. A control numbered above [`Id::MAX`]
/// answers a number the server takes for no control ([`decode`]): better a button that does
/// nothing than one that presses another.
pub fn encode(id: Id, click: Click) -> i32 {
    (i32::from(id.0) << 4) | i32::from(click.flags())
}

/// What the server received: `None` for a number that is no control of ours: no id (the flags
/// only, of a control numbered 0), or one above [`Id::MAX`].
pub fn decode(button: i32) -> Option<(Id, Click)> {
    let (id, flags) = (button >> 4, button & 0xf);
    (button > 0 && (1..=i32::from(Id::MAX)).contains(&id) && flags <= 7).then_some((Id(id as u16), Click::from_flags(flags as u8)))
}

/// BCCE's `StandardSpriteButtons`: what kind of button, by the sheet `buildcraftlib:gui/buttons`
/// (256 by 256) it cuts its states from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// 200 by 20: a row's own button (`LARGE_BUTTON_DRAWABLE`).
    Large,
    /// 200 by 15 (`SMALL_BUTTON_DRAWABLE`).
    Small,
    /// 100 by 15 (`HALF_BUTTON_DRAWABLE`).
    Half,
    /// 50 by 15 (`QUARTER_BUTTON_DRAWABLE`).
    Quarter,
    /// 25 by 15 (`EIGHTH_BUTTON_DRAWABLE`).
    Eighth,
    /// 10 by 16, an arrow pointing left (`LEFT_BUTTON_DRAWABLE`).
    Left,
    /// 10 by 16, an arrow pointing right (`RIGHT_BUTTON_DRAWABLE`).
    Right,
    /// 16 by 16, a padlock that is shut when active (`LOCK_BUTTON_DRAWABLE`).
    Lock,
    /// 10 by 10 (`TINY_BUTTON_DRAWABLE`).
    Tiny,
}

/// The sheet every `Sheet` button draws from.
pub const SHEET: &str = "buildcraftlib:gui/buttons";

impl Sheet {
    /// Every sheet button, in `StandardSpriteButtons`'s order.
    pub const ALL: [Sheet; 9] = [
        Sheet::Large,
        Sheet::Small,
        Sheet::Half,
        Sheet::Quarter,
        Sheet::Eighth,
        Sheet::Left,
        Sheet::Right,
        Sheet::Lock,
        Sheet::Tiny,
    ];

    /// How wide and high a button of this sheet is drawn.
    pub const fn size(self) -> [f32; 2] {
        match self {
            Self::Large => [200.0, 20.0],
            Self::Small => [200.0, 15.0],
            Self::Half => [100.0, 15.0],
            Self::Quarter => [50.0, 15.0],
            Self::Eighth => [25.0, 15.0],
            Self::Left | Self::Right => [10.0, 16.0],
            Self::Lock => [16.0, 16.0],
            Self::Tiny => [10.0, 10.0],
        }
    }

    /// The rectangle at the sheet's top left of the button's disabled state; its other states
    /// lie below or beside it (`source`).
    const fn base(self) -> [f32; 2] {
        match self {
            Self::Large => [0.0, 0.0],
            Self::Small => [0.0, 100.0],
            Self::Half => [0.0, 175.0],
            Self::Quarter => [100.0, 175.0],
            Self::Eighth => [150.0, 175.0],
            Self::Left => [204.0, 0.0],
            Self::Right => [214.0, 0.0],
            Self::Lock => [224.0, 0.0],
            Self::Tiny => [226.0, 48.0],
        }
    }

    /// Where in the sheet the state a `GuiButtonDrawable` draws is: `[x, y, w, h]` in the
    /// sheet's pixels. An enabled button is hovered or not and active or not; one that is not
    /// shows its disabled look, another one again when active (`getFirstNonnull` of the states
    /// the sheet has).
    pub fn source(self, enabled: bool, active: bool, hovered: bool) -> [f32; 4] {
        let [x, y] = self.base();
        let [w, h] = self.size();
        let (px, py) = match self {
            // Five rows of one button: disabled, plain, hovered, active, active and hovered.
            Self::Large | Self::Small | Self::Half | Self::Quarter | Self::Eighth => {
                let row = match (enabled, active, hovered) {
                    (false, false, _) => 0,
                    (true, false, false) => 1,
                    (true, false, true) => 2,
                    (true, true, false) => 3,
                    (true, true, true) => 4,
                    (false, true, _) => 0,
                };
                (x, y + row as f32 * h)
            }
            // Three rows: disabled, plain, hovered; active falls back to plain, active and
            // hovered to hovered.
            Self::Left | Self::Right => {
                let row = match (enabled, hovered) {
                    (false, _) => 0,
                    (true, false) => 1,
                    (true, true) => 2,
                };
                (x, y + row as f32 * h)
            }
            // Two columns (plain, active) by three rows (disabled, plain, hovered).
            Self::Lock => {
                let column = match (enabled, active) {
                    (false, true) | (true, true) => 16.0,
                    _ => 0.0,
                };
                let row = match (enabled, hovered) {
                    (false, _) => 0,
                    (true, false) => 1,
                    (true, true) => 2,
                };
                (x + column, y + row as f32 * h)
            }
            // Three of a row: disabled, plain, hovered.
            Self::Tiny => {
                let column = match (enabled, hovered) {
                    (false, _) => 0.0,
                    (true, false) => 10.0,
                    (true, true) => 20.0,
                };
                (x + column, y)
            }
        };
        [px, py, w, h]
    }
}

/// What a button looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// A button off BCCE's button sheet.
    Sheet(Sheet),
    /// `GuiImageButton`: a frame of `size` square from `sheet`, the plain one at `frame` and
    /// its other states to the right of it in the same row, with the `size - 2` square at
    /// `icon` of the same sheet drawn inside it.
    Image { sheet: &'static str, frame: [f32; 2], icon: [f32; 2], size: f32 },
    /// One part of `sheet` while off and another while on: BCCE's `GuiButtonDrawable` with an
    /// `active` drawable, which its Emzuli paint buttons use (the pressed frame is below the
    /// plain one there, not to its right).
    Sprite { sheet: &'static str, normal: [f32; 4], active: Option<[f32; 4]> },
    /// The game's own button (`Button`: the label on `widget/button`).
    Vanilla,
}

impl From<Sheet> for Look {
    fn from(sheet: Sheet) -> Self {
        Self::Sheet(sheet)
    }
}

impl Look {
    /// `GuiButtonDrawable.drawBackground`'s tint: the sprite as it is (`RenderSystem.disableBlend`).
    pub const NONE: u32 = 0xff_ff_ff_ff;

    /// Where a `GuiImageButton` takes its frame: state 0 of a disabled button, 1 plain, 2
    /// hovered, 3 active, 4 active and hovered (`getButtonState`), each one `size` right of
    /// the last.
    pub fn image_frame(self, enabled: bool, active: bool, hovered: bool) -> Option<[f32; 4]> {
        let Self::Image { frame, size, .. } = self else { return None };
        let state = match (enabled, hovered, active) {
            (false, _, _) => 0,
            (true, true, false) => 2,
            (true, true, true) => 4,
            (true, false, false) => 1,
            (true, false, true) => 3,
        };
        Some([frame[0] + state as f32 * size, frame[1], size, size])
    }

    /// The part of an image's square drawn inside a `GuiImageButton`'s frame: `size - 2`, one
    /// pixel in.
    pub fn image_inner(self) -> Option<([f32; 2], f32)> {
        let Self::Image { icon, size, .. } = self else { return None };
        Some((icon, (size - 2.0).max(0.0)))
    }
}

/// `GuiAbstractButton.getColourForText`: grey when disabled, yellow under the mouse, else
/// light grey.
pub fn button_text_colour(enabled: bool, hovered: bool) -> u32 {
    if !enabled {
        0xa0_a0_a0
    } else if hovered {
        0xff_ff_a0
    } else {
        0xe0_e0_e0
    }
}

/// Where the label of a sheet button starts: centred as BCCE centres it, on the whole
/// rectangle (the sprite has no border of its own).
pub fn label_at(rect: Rect, text_width: f32) -> [f32; 2] {
    centered(rect, text_width, 9.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_becomes_a_button_number_and_back() {
        let id = Id(517);
        for click in [Click::LEFT, Click { right: true, ..Click::LEFT }, Click { middle: true, shift: true, ..Click::LEFT }] {
            let number = encode(id, click);
            assert!(number > 0);
            assert_eq!(decode(number), Some((id, click)));
        }
        // The highest id still carries its flags; a number past it, a negative one and the bare
        // flags are no control.
        let top = Id(Id::MAX);
        assert_eq!(decode(encode(top, Click { shift: true, ..Click::LEFT })), Some((top, Click { shift: true, ..Click::LEFT })));
        assert_eq!(decode(0), None);
        assert_eq!(decode(7), None);
        assert_eq!(decode(-16), None);
        // A control numbered past the maximum presses nothing on the server, not the last one.
        assert_eq!(decode((i32::from(Id::MAX) + 1) << 4), None);
        assert_eq!(decode(encode(Id(Id::MAX + 1), Click::LEFT)), None);
        assert_eq!(decode(encode(Id(u16::MAX), Click { shift: true, ..Click::LEFT })), None);
        // The flags go up to 7.
        assert_eq!(decode(1 << 4 | 8), None);
    }

    #[test]
    fn a_press_is_read_from_the_button_and_the_modifiers() {
        assert_eq!(Click::from_press(0, 0), Click::LEFT);
        assert_eq!(Click::from_press(1, 1), Click { right: true, shift: true, ..Click::LEFT });
        assert_eq!(Click::from_press(2, 4).middle, true);
        assert_eq!(Click::from_press(3, 1), Click { shift: true, ..Click::LEFT });
        assert_eq!(Click::from_right(true), Click { right: true, ..Click::LEFT });
    }

    #[test]
    fn the_sheet_has_every_state_where_bcce_cut_it() {
        assert_eq!(Sheet::Large.size(), [200.0, 20.0]);
        // Large: five rows of 20 from (0, 0); the disabled and the plain one, hovered, active.
        assert_eq!(Sheet::Large.source(false, false, false), [0.0, 0.0, 200.0, 20.0]);
        assert_eq!(Sheet::Large.source(true, false, false), [0.0, 20.0, 200.0, 20.0]);
        assert_eq!(Sheet::Large.source(true, false, true), [0.0, 40.0, 200.0, 20.0]);
        assert_eq!(Sheet::Large.source(true, true, false), [0.0, 60.0, 200.0, 20.0]);
        assert_eq!(Sheet::Large.source(true, true, true), [0.0, 80.0, 200.0, 20.0]);
        assert_eq!(Sheet::Large.source(false, true, true), [0.0, 0.0, 200.0, 20.0]);
        // Small: rows of 15 from (0, 100).
        assert_eq!(Sheet::Small.source(true, true, true), [0.0, 160.0, 200.0, 15.0]);
        assert_eq!(Sheet::Half.source(true, false, true), [0.0, 205.0, 100.0, 15.0]);
        assert_eq!(Sheet::Quarter.source(true, true, false), [100.0, 220.0, 50.0, 15.0]);
        assert_eq!(Sheet::Eighth.source(false, false, false), [150.0, 175.0, 25.0, 15.0]);
        // The arrows have no active state of their own.
        assert_eq!(Sheet::Left.source(true, true, false), [204.0, 16.0, 10.0, 16.0]);
        assert_eq!(Sheet::Right.source(true, true, true), [214.0, 32.0, 10.0, 16.0]);
        assert_eq!(Sheet::Right.source(false, false, false), [214.0, 0.0, 10.0, 16.0]);
        // The padlock: two columns and three rows.
        assert_eq!(Sheet::Lock.source(true, false, false), [224.0, 16.0, 16.0, 16.0]);
        assert_eq!(Sheet::Lock.source(true, true, false), [240.0, 16.0, 16.0, 16.0]);
        assert_eq!(Sheet::Lock.source(true, true, true), [240.0, 32.0, 16.0, 16.0]);
        assert_eq!(Sheet::Lock.source(true, false, true), [224.0, 32.0, 16.0, 16.0]);
        assert_eq!(Sheet::Lock.source(false, true, false), [240.0, 0.0, 16.0, 16.0]);
        assert_eq!(Sheet::Lock.source(false, false, false), [224.0, 0.0, 16.0, 16.0]);
        assert_eq!(Sheet::Tiny.source(true, true, true), [246.0, 48.0, 10.0, 10.0]);
        assert_eq!(Sheet::Tiny.source(false, false, false), [226.0, 48.0, 10.0, 10.0]);
        assert_eq!(Sheet::ALL.len(), 9);
    }

    #[test]
    fn an_image_button_walks_its_states_to_the_right() {
        // GuiList's buttons: 11 square from `buildcraftcore:gui/list_new`, the frame at (176, 16).
        let look = Look::Image { sheet: "buildcraftcore:gui/list_new", frame: [176.0, 16.0], icon: [176.0, 28.0], size: 11.0 };
        assert_eq!(look.image_frame(false, false, false), Some([176.0, 16.0, 11.0, 11.0]));
        assert_eq!(look.image_frame(true, false, false), Some([187.0, 16.0, 11.0, 11.0]));
        assert_eq!(look.image_frame(true, false, true), Some([198.0, 16.0, 11.0, 11.0]));
        assert_eq!(look.image_frame(true, true, false), Some([209.0, 16.0, 11.0, 11.0]));
        assert_eq!(look.image_frame(true, true, true), Some([220.0, 16.0, 11.0, 11.0]));
        assert_eq!(look.image_inner(), Some(([176.0, 28.0], 9.0)));
        assert_eq!(Look::Sheet(Sheet::Tiny).image_frame(true, false, false), None);
        assert_eq!(button_text_colour(false, true), 0xa0_a0_a0);
        assert_eq!(button_text_colour(true, true), 0xffff_a0);
        assert_eq!(button_text_colour(true, false), 0xe0_e0_e0);
        assert_eq!(label_at(Rect::new(8.0, 30.0, 200.0, 20.0), 37.0), [90.0, 36.0]);
    }
}
