//! Where things are on a menu. Everything a menu lays out is in GUI pixels from the panel's top
//! left (BCCE's `IGuiPosition` relative to `rootElement`); `Rect::on_screen` moves it to where a
//! `screen_draw` draws, from the window's top left.

/// The step between two slots' top left corners (`Slot.x`, 18: the item's 16 and a rim of 2).
pub const SLOT: f32 = 18.0;

/// A rectangle of a menu's panel: its top left, and how wide and high it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// A host slot at `(x, y)`: 18 by 18, the item at `(x + 1, y + 1)`.
    pub const fn at(x: f32, y: f32) -> Self {
        Self::new(x, y, SLOT, SLOT)
    }

    /// From the panel's top left, `w` by `h`.
    pub const fn size(w: f32, h: f32) -> Self {
        Self::new(0.0, 0.0, w, h)
    }

    /// `[x, y, w, h]`, as the host's drawing takes a rectangle.
    pub const fn array(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }

    /// The same rectangle on screen, the panel's top left being at `origin`.
    pub const fn on_screen(self, origin: [f32; 2]) -> [f32; 4] {
        [origin[0] + self.x, origin[1] + self.y, self.w, self.h]
    }

    /// Moved by `(dx, dy)`.
    pub const fn offset(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// Grown by `by` on every side (`IGuiArea.expand`); shrunk when `by` is negative, never
    /// below nothing.
    pub fn grow(self, by: f32) -> Self {
        Self::new(self.x - by, self.y - by, (self.w + 2.0 * by).max(0.0), (self.h + 2.0 * by).max(0.0))
    }

    /// With its top left at `(x, y)`, its size kept.
    pub const fn moved_to(self, x: f32, y: f32) -> Self {
        Self::new(x, y, self.w, self.h)
    }

    /// Just right of `self`, `gap` between them.
    pub const fn right_of(self, gap: f32) -> Self {
        self.moved_to(self.x + self.w + gap, self.y)
    }

    /// Just under `self`, `gap` between them.
    pub const fn under(self, gap: f32) -> Self {
        self.moved_to(self.x, self.y + self.h + gap)
    }

    pub const fn right(self) -> f32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// The point half way across and half way down.
    pub const fn center(self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }

    /// Whether `at` lies on it: its top and left edges are its own, its right and bottom edges
    /// the next rectangle's (`GuiRectangle.contains`).
    pub fn contains(self, at: [f32; 2]) -> bool {
        at[0].is_finite() && at[1].is_finite() && at[0] >= self.x && at[0] < self.right() && at[1] >= self.y && at[1] < self.bottom()
    }
}

impl From<[f32; 4]> for Rect {
    fn from([x, y, w, h]: [f32; 4]) -> Self {
        Self::new(x, y, w, h)
    }
}

/// A column of `count` slots' top left corners, `columns` to a row, `step` apart, the first at
/// `(x, y)`: an inventory, a filter grid.
pub fn grid(x: f32, y: f32, columns: usize, count: usize, step: f32) -> impl Iterator<Item = Rect> {
    (0..count).map(move |index| Rect::at(x + (index % columns) as f32 * step, y + (index / columns) as f32 * step))
}

/// A grid of slots with the usual 18 pixels between them.
pub fn slots(x: f32, y: f32, columns: usize, count: usize) -> impl Iterator<Item = Rect> {
    grid(x, y, columns, count, SLOT)
}

/// Where the player's inventory's first slot is on a panel `size` high: the inventory's label
/// 11 above it (`ContainerScreenBase`: `ySize - 82`).
pub fn inventory_y(height: f32) -> f32 {
    height - 82.0
}

/// BCCE's `GuiAbstractButton.createTextElement`: where a centred label starts on `rect`. The
/// font's width is cut in whole pixels and the line's height (9) likewise, so the label sits
/// half a pixel up and left of the centre.
pub fn centered(rect: Rect, text_width: f32, line_height: f32) -> [f32; 2] {
    let [cx, cy] = rect.center();
    [cx - (text_width / 2.0).floor(), (cy - (line_height / 2.0).floor()).floor()]
}

/// `HelpLedgerLayout.availableWidth`: the room from a ledger's anchor to the screen's edge less
/// two, never less than a closed tab (`closed`).
pub fn available_width(anchor_x: f32, screen_width: f32, rightward: bool, closed: f32) -> f32 {
    let room = if rightward { screen_width - anchor_x } else { anchor_x };
    closed.max(room - 2.0)
}

/// `HelpLedgerLayout.upwardShift`: how far a ledger drawn `height` high from `anchor_y` moves up
/// to stay on a screen `screen_height` high, and no further than to the screen's top.
pub fn upward_shift(anchor_y: f32, height: f32, screen_height: f32) -> f32 {
    let overflow = anchor_y + height - screen_height + 2.0;
    overflow.max(0.0).min((anchor_y - 2.0).max(0.0))
}

/// Where a stack of ledgers hangs from: which side of the panel, which way it opens, and the
/// screen edge it has to fit before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// At the panel's right edge, opening rightward.
    Right,
    /// At the panel's left edge, opening leftward: the help ledger.
    Left,
}

impl Side {
    /// Whether the stack opens away from the panel to the right.
    pub const fn rightward(self) -> bool {
        matches!(self, Self::Right)
    }

    /// The other side.
    pub const fn flipped(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
        }
    }

    /// The screen coordinate a stack on this side hangs from, the panel being at `origin` and
    /// `panel` wide (`rootElement.getPosition(1, -1)` for the right one).
    pub const fn anchor_x(self, origin: [f32; 2], panel: [f32; 2]) -> f32 {
        match self {
            Self::Right => origin[0] + panel[0],
            Self::Left => origin[0],
        }
    }
}

/// `HelpLedgerLayout.textWidth`: where a ledger's text wraps, `preferred` at most, on a panel
/// `panel_width` wide.
pub fn text_width(panel_width: f32, preferred: f32) -> f32 {
    10.0_f32.max(preferred.min(panel_width.floor() - 32.0))
}

/// `Font.split`: `text` broken into lines no wider than `width`, at its spaces.
pub fn wrap(text: &str, width: f32, text_width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let joined = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if !line.is_empty() && text_width(&joined) > width {
            lines.push(std::mem::take(&mut line));
        }
        line = if line.is_empty() { word.to_owned() } else { joined };
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_18_and_its_edges_belong_half_to_it() {
        let slot = Rect::at(80.0, 41.0);
        assert_eq!(slot.array(), [80.0, 41.0, 18.0, 18.0]);
        assert!(slot.contains([80.0, 41.0]) && slot.contains([97.9, 58.9]));
        assert!(!slot.contains([98.0, 50.0]) && !slot.contains([50.0, 59.0]));
        assert!(!slot.contains([f32::NAN, 50.0]));
    }

    #[test]
    fn the_panel_moves_its_rects_onto_the_screen() {
        let rect = Rect::new(78.0, 39.0, 20.0, 20.0);
        assert_eq!(rect.on_screen([232.0, 97.0]), [310.0, 136.0, 20.0, 20.0]);
        assert_eq!(rect.grow(2.0), Rect::new(76.0, 37.0, 24.0, 24.0));
        assert_eq!(Rect::new(1.0, 1.0, 4.0, 4.0).grow(-3.0).array(), [4.0, 4.0, 0.0, 0.0]);
        assert_eq!(rect.right_of(4.0), Rect::new(102.0, 39.0, 20.0, 20.0));
        assert_eq!(rect.under(5.0), Rect::new(78.0, 64.0, 20.0, 20.0));
    }

    #[test]
    fn grids_step_by_columns() {
        let cells: Vec<_> = slots(7.0, 35.0, 3, 7).collect();
        assert_eq!(cells.len(), 7);
        assert_eq!(cells[3], Rect::at(7.0, 53.0));
        assert_eq!(cells[6], Rect::at(43.0, 53.0));
        assert_eq!(inventory_y(166.0), 84.0);
    }

    #[test]
    fn labels_are_centred_in_whole_pixels() {
        // 100 wide, text 37: starts at 50 - 18 = 32, half a pixel right of the middle.
        assert_eq!(centered(Rect::new(0.0, 0.0, 100.0, 20.0), 37.0, 9.0), [32.0, 6.0]);
        assert_eq!(centered(Rect::new(0.0, 0.0, 100.0, 15.0), 40.0, 9.0), [30.0, 3.0]);
    }

    #[test]
    fn ledgers_keep_to_the_screen() {
        // Scale 2, 1280 by 720: the panel's right edge is at 408 of 640.
        assert_eq!(available_width(408.0, 640.0, true, 22.0), 230.0);
        assert_eq!(available_width(232.0, 640.0, false, 22.0), 230.0);
        // A tab at the very edge still has its closed width.
        assert_eq!(available_width(639.0, 640.0, true, 22.0), 22.0);
        // A ledger 97 high from y = 102 on a screen 360 high: 102 + 97 - 360 + 2, under two.
        assert_eq!(upward_shift(102.0, 97.0, 360.0), 0.0);
        assert_eq!(upward_shift(300.0, 97.0, 360.0), 39.0);
        // No further up than the top of the screen.
        assert_eq!(upward_shift(10.0, 97.0, 60.0), 8.0);
        assert_eq!(text_width(230.0, 150.0), 150.0);
        assert_eq!(text_width(100.0, 150.0), 68.0);
        assert_eq!(text_width(20.0, 150.0), 10.0);
    }

    #[test]
    fn text_wraps_at_spaces() {
        // Every character 4 wide less one: "aaa bbb" is 27 and "ccc dddd" 31, both fit, and
        // "aaa bbb ccc" (43) does not.
        let lines = wrap("aaa bbb ccc dddd", 31.0, |text| text.chars().count() as f32 * 4.0 - 1.0);
        assert_eq!(lines, ["aaa bbb", "ccc dddd"]);
        let lines = wrap("one", 3.0, |text| text.len() as f32);
        assert_eq!(lines, ["one"]);
        assert!(wrap("", 10.0, |_| 0.0).is_empty());
    }
}
