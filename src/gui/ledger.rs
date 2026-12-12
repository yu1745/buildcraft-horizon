//! BuildCraft's ledger: the tab beside a menu that opens into a panel (`Ledger_Neptune`). A menu
//! keeps a stack of them on each side of its panel; a closed ledger is a 22 by 24 tab with an icon,
//! an open one a panel of its title and lines that slides out over a few ticks.
//!
//! What a ledger shows is given anew with every draw ([`Ledger`]); how far open it is, is client
//! state kept from frame to frame ([`Open`]). The ledgers every machine shares are made here too:
//! the owner's (`LedgerOwnership`), power (`LedgerEngine`, `LedgerDynamoMJ` and `LedgerTablePower`,
//! one look between them) and the help ledger's colours.
//!
//! Everything is in GUI pixels: the origin is the menu panel's top left.

use mod_api::*;

use crate::gui::pos::{Rect, Side, available_width, text_width, upward_shift};

/// `CLOSED_WIDTH`: the tab's icon (16), 2 before and a gap (4) after.
pub const CLOSED_WIDTH: f32 = 22.0;
/// `CLOSED_HEIGHT`: a gap, the icon, a gap.
pub const CLOSED_HEIGHT: f32 = 24.0;
/// `LEDGER_GAP`.
pub const GAP: f32 = 4.0;
/// What lies between two ledgers of a stack (`+ 5`).
pub const STACK: f32 = 5.0;
/// `LEDGER_CHANGE_DIFF`: how far a ledger moves in a tick at least and at most.
const STEP: (f32, f32) = (1.0, 15.0);
/// The title this far below the icon's top (`positionAppending`).
const TITLE_TOP: f32 = 3.0;
/// What one `append` leaves between two lines: 3 above the line, 9 for the line.
const APPEND: f32 = 12.0;
/// The help ledger's text is a container of its own (`GuiElementContainerHelp`): its first line
/// this far below the icon's top, and 9 for a line and 5 after it from one to the next.
const HELP_TOP: f32 = 20.0;
const HELP_STEP: f32 = 14.0;
/// A line's own height: `GuiElementText.getHeight` is the font's line height.
const LINE_HEIGHT: f32 = 9.0;
/// Where BCCE's ledger sprites are (`BCLibSprites`), as the GUI atlas names them.
pub const ICONS: &str = "buildcraftlib:gui/icons/";

/// The power ledgers' colour (`LedgerEngine.OVERLAY_COLOUR`).
pub const POWER_COLOUR: u32 = 0xff_d4_6c_1f;
/// `Ledger_Neptune.getTitleColour`.
pub const TITLE_COLOUR: u32 = 0xff_e1_c9_2f;
/// The power ledgers' sub-headers.
pub const SUB_HEADER_COLOUR: u32 = 0xff_aa_af_b8;
/// The power ledgers' values.
pub const VALUE_COLOUR: u32 = 0xff_00_00_00;
/// `LedgerOwnership`'s panel.
pub const OWNER_COLOUR: u32 = 0xff_e0_f0_ff;
/// `LedgerHelp`'s panel.
pub const HELP_COLOUR: u32 = 0xff_cc_99_ff;

/// A line of a ledger: its text, its colour (0xAARRGGBB; one without alpha is drawn opaque) and
/// whether it drops a shadow.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub colour: u32,
    pub shadow: bool,
}

impl Line {
    pub fn new(text: impl Into<String>, colour: u32, shadow: bool) -> Self {
        Self { text: text.into(), colour, shadow }
    }

    /// A sub-header of a power ledger: the translated `key` and a colon, with a shadow.
    pub fn header(key: &str, tr: &dyn Fn(&str) -> String) -> Self {
        Self::new(format!("{}:", tr(key)), SUB_HEADER_COLOUR, true)
    }
}

/// What a ledger shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Ledger {
    /// Which of the player's choices this is (`GuiConfigManager`'s boolean): the tab is open or
    /// closed as they last left the ledger of this name, in any menu.
    pub key: &'static str,
    pub side: Side,
    /// The panel's colour, 0xAARRGGBB.
    pub colour: u32,
    /// The tab's icon, a 16 by 16 sprite.
    pub icon: String,
    pub title: String,
    pub title_colour: u32,
    pub lines: Vec<Line>,
    /// Where each of `lines` is drawn: this far below the icon's top, and so much from one to the
    /// next. The lines a ledger appends lie as [`Ledger::new`]'s do; the help ledger's in another
    /// container ([`Ledger::help`]).
    pub text_start: f32,
    pub text_step: f32,
    /// Measured again whenever what it shows changes: the help ledger's alone.
    pub remeasure: bool,
    /// Whether it fits the window: no wider than the room the screen has on its side, and moved up
    /// from the screen's bottom edge (`Ledger_Neptune.fitToScreen`). The help ledger's alone: every
    /// machine's ledger keeps its layout, whatever the window (`fitToScreen` is false for them).
    pub fit: bool,
}

impl Ledger {
    /// A closed ledger of the game's title colour. [`Ledgers::show`] opens it as the player last
    /// left the ledger of this `key`.
    pub fn new(key: &'static str, side: Side, colour: u32, icon: &str, title: impl Into<String>) -> Self {
        Self {
            key,
            side,
            colour,
            icon: icon.to_owned(),
            title: title.into(),
            title_colour: TITLE_COLOUR,
            lines: Vec::new(),
            text_start: TITLE_TOP + APPEND,
            text_step: APPEND,
            remeasure: false,
            fit: false,
        }
    }

    /// `LedgerHelp`: a ledger at the panel's left whose text lies in a container of its own, 20
    /// under the icon's top and 14 from one line to the next, measured again whenever what it
    /// explains changes, and kept to the window. `ui.help_ledger` makes the menu's
    /// (`crate::gui::frame::Ui::help_ledger`).
    pub fn help(key: &'static str, icon: &str, title: impl Into<String>) -> Self {
        let mut ledger = Self::new(key, Side::Left, HELP_COLOUR, icon, title);
        ledger.text_start = HELP_TOP;
        ledger.text_step = HELP_STEP;
        ledger.remeasure = true;
        ledger.fit = true;
        ledger
    }

    /// `LedgerOwnership`: whose machine it is, `owner` empty for nobody. The icon is the lock
    /// when there is an owner and BCCE's help sprite when there is none (1878df8 cannot draw the
    /// owner's face). The ledger is measured again when the owner changes (`LedgerOwnership.tick`).
    pub fn ownership(owner: &str, tr: &dyn Fn(&str) -> String) -> Self {
        let mut ledger = Self::new(
            "buildcraftlib:base/ledger.owner.is_open",
            Side::Right,
            OWNER_COLOUR,
            &format!("{ICONS}{}", if owner.is_empty() { "help" } else { "lock" }),
            tr("gui.ledger.ownership"),
        );
        ledger.lines = vec![Line::new(
            if owner.is_empty() { tr("gui.ledger.ownership.none") } else { owner.to_owned() },
            0,
            false,
        )];
        ledger.remeasure = true;
        ledger
    }

    /// `LedgerEngine`, `LedgerDynamoMJ` and `LedgerTablePower`: the orange ledger titled "Power",
    /// each row a sub-header with a shadow and its value in black. `icon` follows the machine's
    /// stage, `key` is the module's own (`ledger.power.is_open`).
    pub fn power(key: &'static str, icon: &str, tr: &dyn Fn(&str) -> String, rows: &[(&str, String)]) -> Self {
        let mut ledger = Self::new(key, Side::Right, POWER_COLOUR, icon, tr("gui.power"));
        ledger.lines = rows
            .iter()
            .flat_map(|(header, value)| [Line::header(header, tr), Line::new(value.clone(), VALUE_COLOUR, false)])
            .collect();
        ledger
    }

    /// The engine ledgers' icon by heat stage (`LedgerEngine.drawIcon`).
    pub fn engine_icon(stage: usize, pumping: bool) -> String {
        let icon = match stage {
            4 => "engine_overheat",
            2 | 3 => "engine_warm",
            _ if pumping => "engine_active",
            _ => "engine_inactive",
        };
        format!("{ICONS}{icon}")
    }

    /// What decides its size: its title and lines.
    fn text(&self) -> String {
        std::iter::once(self.title.as_str()).chain(self.lines.iter().map(|line| line.text.as_str())).collect::<Vec<_>>().join("\n")
    }
}

/// How far open one ledger is, and where it was last laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    /// The player's choice (`isOpenProperty`).
    wanted: bool,
    /// 1 opening, -1 closing, 0 where it is going.
    difference: i32,
    width: f32,
    height: f32,
    last_width: f32,
    last_height: f32,
    max_width: f32,
    max_height: f32,
    /// The title and lines it was measured for.
    measured: String,
    /// The side it was last measured for.
    side: Side,
    /// One the player left open starts open at once (`setOpenProperty`), at its first measure;
    /// the others slide there.
    snap: bool,
}

impl Open {
    fn new(wanted: bool) -> Self {
        Self {
            wanted,
            difference: if wanted { 1 } else { -1 },
            width: CLOSED_WIDTH,
            height: CLOSED_HEIGHT,
            last_width: CLOSED_WIDTH,
            last_height: CLOSED_HEIGHT,
            max_width: 0.0,
            max_height: CLOSED_HEIGHT,
            measured: String::new(),
            side: Side::Right,
            snap: wanted,
        }
    }

    /// `tick`: the ledger slides toward open or closed.
    fn tick(&mut self) {
        self.last_width = self.width;
        self.last_height = self.height;
        let (target_width, target_height) = match self.difference {
            1 => (self.max_width, self.max_height),
            -1 => (CLOSED_WIDTH, CLOSED_HEIGHT),
            _ => return,
        };
        let step = ((self.max_width - CLOSED_WIDTH).max(self.max_height - CLOSED_HEIGHT) / 5.0).clamp(STEP.0, STEP.1);
        self.width = slide(self.width, target_width, step);
        self.height = slide(self.height, target_height, step);
    }

    /// `getWidth` and `getHeight`: this tick's size, between last tick's and the next's.
    pub fn size(&self, partial: f32) -> (f32, f32) {
        (blend(self.last_width, self.width, partial), blend(self.last_height, self.height, partial))
    }

    /// Whether the ledger is open, as the player left it.
    pub fn is_open(&self) -> bool {
        self.wanted
    }

    /// Whether the ledger is open far enough to show its lines (`shouldDrawOpen`).
    pub fn draws_open(&self) -> bool {
        self.width > CLOSED_WIDTH || self.height > CLOSED_HEIGHT
    }

    /// Whether the ledger is not yet as open or closed as it is going (`addToolTips` asks).
    pub fn moving(&self) -> bool {
        self.width != self.max_width || self.height != self.max_height
    }

    /// `calculateMaxSize`: how far the ledger opens, from the widest and lowest of what it
    /// shows; one that fits the window no wider than `room`, the screen's room on its side.
    fn measure(&mut self, ledger: &Ledger, draw: &dyn DrawContext, side: Side, room: Option<f32>) {
        let text = ledger.text();
        if self.max_width > 0.0 && (!ledger.remeasure || text == self.measured) {
            self.side = side;
            return;
        }
        let (_, text_x, icon_y) = self.text_origin(0.0, 0.0);
        let widest = std::iter::once(&ledger.title).chain(ledger.lines.iter().map(|line| &line.text))
            .map(|text| draw.text_width(text))
            .fold(0.0, f32::max);
        // The title's bottom, or the last line's: not where a further one would start
        // (`calculateMaxSize` takes the end of each element).
        let end_y = icon_y + TITLE_TOP + LINE_HEIGHT;
        let end_y = ledger.lines.last().map_or(end_y, |_| icon_y + ledger.text_start + ledger.text_step * (ledger.lines.len() - 1) as f32 + LINE_HEIGHT);
        let closed = (CLOSED_WIDTH, CLOSED_HEIGHT);
        let reached = ((text_x + widest).max(closed.0), end_y.max(closed.1));
        self.max_width = (reached.0 + GAP * 2.0).min(room.map_or(f32::MAX, |room| room.max(CLOSED_WIDTH)));
        self.max_height = reached.1 + GAP * 2.0;
        self.measured = text;
        self.side = side;
        if self.snap {
            let (width, height) = (self.max_width, self.max_height);
            self.width = width;
            self.height = height;
            self.last_width = width;
            self.last_height = height;
            self.snap = false;
        }
    }

    /// Where the ledger is drawn: `[x, y, width, height]` from the screen's top left, for the
    /// ledger drawn `before` GUI pixels below the first of its side.
    fn rect(&self, fit: bool, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2], before: f32, partial: f32) -> [f32; 4] {
        let (width, height) = self.size(partial);
        // The right stack hangs from the panel's right edge, the left from its left. The anchor
        // is `rootElement.getPosition(1, -1)`: past the last column, on the top row.
        let anchor_x = self.side.anchor_x(origin, panel);
        let x = if self.side.rightward() { anchor_x } else { anchor_x - width };
        let anchor_y = origin[1] + GAP + 1.0 + before;
        // `verticalShift`: one that fits the window and would run off the screen's bottom is
        // drawn higher (`updateScreenShift`).
        let shift = if fit { upward_shift(anchor_y, height, screen[1]) } else { 0.0 };
        [x, anchor_y - shift, width, height]
    }

    /// Where the tab's icon and the text start: `(icon x, text x, icon y)`. The title is drawn at
    /// `(text x, icon y + 3)` and the lines as `Ledger::text_start` and `Ledger::text_step` say.
    fn text_origin(&self, x: f32, y: f32) -> (f32, f32, f32) {
        let icon = if self.side.rightward() { [x + 2.0, y + GAP] } else { [x + GAP, y + GAP] };
        (icon[0], icon[0] + 16.0 + GAP, icon[1])
    }

    /// `drawBackground`: the panel, then the icon and the lines, clipped to the panel.
    fn draw(&self, ledger: &Ledger, draw: &mut dyn DrawContext, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2], before: f32, partial: f32) {
        let [x, y, width, height] = self.rect(ledger.fit, origin, panel, screen, before, partial);
        nine_slice(draw, self.side.sprite(), [x, y, width, height], twice(ledger.colour));
        let icon_at = if self.side.rightward() { [x + 2.0, y + GAP] } else { [x + GAP, y + GAP] };
        let clipped = draw.push_clip([icon_at[0], icon_at[1], width - 2.0 * GAP, height - 2.0 * GAP]).is_ok();
        draw.sprite(&ledger.icon, [0.0, 0.0, 16.0, 16.0], [icon_at[0], icon_at[1], 16.0, 16.0], None);
        if self.draws_open() {
            let (_, text_x, icon_y) = self.text_origin(x, y);
            draw.text(&ledger.title, [text_x, icon_y + TITLE_TOP], opaque(ledger.title_colour), true);
            for (index, line) in ledger.lines.iter().enumerate() {
                // An empty line is a gap of one row.
                if !line.text.is_empty() {
                    draw.text(&line.text, [text_x, icon_y + ledger.text_start + ledger.text_step * index as f32], opaque(line.colour), line.shadow);
                }
            }
        }
        if clipped {
            let _ = draw.pop_clip();
        }
    }
}

impl Side {
    /// The nine-slice sprite of the panel (`BCLibSprites.LEDGER_RIGHT` and `LEDGER_LEFT`).
    fn sprite(self) -> &'static str {
        match self {
            Self::Right => "buildcraftlib:gui/icons/ledger_right",
            Self::Left => "buildcraftlib:gui/icons/ledger_left",
        }
    }
}

/// A menu's ledgers, one stack a side, and what is between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ledgers {
    /// In the order the menu lists them.
    pub entries: Vec<(Ledger, Open)>,
}

impl Ledgers {
    /// What the menu shows now, in its order: a ledger seen before keeps how far open it is and
    /// takes what it shows now; a new one starts as the player last left the ledger of its name;
    /// one the menu no longer lists goes.
    pub fn show(&mut self, ledgers: Vec<Ledger>) {
        let mut shown = Vec::with_capacity(ledgers.len());
        for ledger in ledgers {
            let open = match self.entries.iter().find(|(known, _)| known.key == ledger.key) {
                Some((_, open)) => open.clone(),
                None => Open::new(crate::gui::was_open(ledger.key)),
            };
            shown.push((ledger, open));
        }
        self.entries = shown;
    }

    /// The ledger of this key.
    pub fn get(&self, key: &str) -> Option<&(Ledger, Open)> {
        self.entries.iter().find(|(ledger, _)| ledger.key == key)
    }

    /// Whether the ledger of this key is open far enough to show its lines.
    pub fn draws_open(&self, key: &str) -> bool {
        self.get(key).is_some_and(|(_, open)| open.draws_open())
    }

    /// A tick: every ledger slides.
    pub fn tick(&mut self) {
        for (_, open) in &mut self.entries {
            open.tick();
        }
    }

    /// `calculateMaxSize` for every ledger: measured when the menu opens, and again when what it
    /// shows changes if the ledger asks. One that fits the window opens no wider than the screen
    /// has room for on its side.
    pub fn measure(&mut self, draw: &dyn DrawContext, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2]) {
        for (ledger, open) in &mut self.entries {
            let side = ledger.side;
            let room = ledger.fit.then(|| available_width(side.anchor_x(origin, panel), screen[0], side.rightward(), CLOSED_WIDTH));
            open.measure(ledger, draw, side, room);
        }
    }

    /// The width the ledger of this key has to show text in (`availableHelpTextWidth`): the
    /// narrower of what its side has and how far it opens, less the icon and its margins.
    pub fn text_width(&self, key: &str, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2]) -> f32 {
        self.get(key).map_or(10.0, |(ledger, open)| {
            let side = ledger.side;
            let room = available_width(side.anchor_x(origin, panel), screen[0], side.rightward(), CLOSED_WIDTH);
            text_width(room.min(open.max_width.max(CLOSED_WIDTH)), 150.0)
        })
    }

    /// Every ledger with where it is now: what it shows, how far open it is, how far below the
    /// top of its stack, and its `[x, y, width, height]` from the screen's top left. Each stack
    /// starts at the top of its side with a gap of five between ledgers; the right stack first.
    fn placed(&self, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2], partial: f32) -> Vec<(&Ledger, &Open, f32, [f32; 4])> {
        let mut placed = Vec::new();
        for side in [Side::Right, Side::Left] {
            let mut before = 0.0;
            for (ledger, open) in &self.entries {
                if ledger.side == side {
                    placed.push((ledger, open, before, open.rect(ledger.fit, origin, panel, screen, before, partial)));
                    // The next of the stack starts under this one's anchor (`positionAnchor`), not
                    // under where an upward shift moved it.
                    before += open.size(partial).1 + STACK;
                }
            }
        }
        placed
    }

    /// Where every ledger is now: its key and its `[x, y, width, height]`.
    pub fn rects(&self, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2], partial: f32) -> Vec<(&'static str, [f32; 4])> {
        self.placed(origin, panel, screen, partial).into_iter().map(|(ledger, _, _, rect)| (ledger.key, rect)).collect()
    }

    /// `drawElementBackgrounds`.
    pub fn draw(&self, draw: &mut dyn DrawContext, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2], partial: f32) {
        for (ledger, open, before, _) in self.placed(origin, panel, screen, partial) {
            open.draw(ledger, draw, origin, panel, screen, before, partial);
        }
    }

    /// `onMouseClicked`: the first ledger the click is on toggles; which, if any.
    pub fn click(&mut self, at: [f32; 2], origin: [f32; 2], panel: [f32; 2], screen: [f32; 2]) -> Option<&'static str> {
        let hit = self.rects(origin, panel, screen, 0.0).into_iter().find(|(_, rect)| Rect::new(rect[0], rect[1], rect[2], rect[3]).contains(at));
        let key = hit.map(|(key, _)| key)?;
        let open = &mut self.entries.iter_mut().find(|(ledger, _)| ledger.key == key)?.1;
        open.wanted = open.difference != 1;
        open.difference = if open.wanted { 1 } else { -1 };
        Some(key)
    }

    /// `addToolTips`: a ledger not yet where it is going names itself.
    pub fn tooltip(&self, at: [f32; 2], origin: [f32; 2], panel: [f32; 2], screen: [f32; 2], lines: &mut Vec<String>) {
        for (key, rect) in self.rects(origin, panel, screen, 0.0) {
            let moving = self.get(key).is_some_and(|(_, open)| open.moving());
            if moving && Rect::new(rect[0], rect[1], rect[2], rect[3]).contains(at) {
                lines.push(self.get(key).map_or_else(String::new, |(ledger, _)| ledger.title.clone()));
            }
        }
    }

}

fn opaque(colour: u32) -> u32 {
    if colour & 0xff_00_00_00 == 0 { colour | 0xff_00_00_00 } else { colour }
}

/// `SpriteNineSliced.draw` gives the tint both to its vertices and to the shader, so the
/// panel is tinted twice (`SpriteNineSliced`: `setPositionTexColor` under `setShaderColor`):
/// each channel with itself. The alpha is 1 throughout (`setGLColorFromIntPlusAlpha`). The
/// byte is taken a quarter of a unit below the square: the baseline (an AMD GPU) renders the
/// power ledger's fill one green unit below what rounding gives (137, 35, 3 for the tint
/// D46C1F on the sprites' 198), and this lands on it for the three ledger colours.
pub fn twice(colour: u32) -> u32 {
    let channel = |shift: u32| ((colour >> shift & 0xff) as f32 / 255.0).powi(2) * 255.0 + 0.25;
    0xff_00_00_00 | (channel(16).floor() as u32) << 16 | (channel(8).floor() as u32) << 8 | channel(0).floor() as u32
}

fn slide(current: f32, target: f32, step: f32) -> f32 {
    if current < target {
        (current + step).min(target)
    } else if current > target {
        (current - step).max(target)
    } else {
        current
    }
}

fn blend(past: f32, current: f32, partial: f32) -> f32 {
    if past == current || partial <= 0.0 {
        past
    } else if partial >= 1.0 {
        current
    } else {
        past * (1.0 - partial) + current * partial
    }
}

/// `SpriteNineSliced(sprite, 4, 4, 12, 12, 16).draw`: the sprite's four-pixel border at its own
/// size round a middle stretched to fill `rect`, the whole tinted.
pub fn nine_slice(draw: &mut dyn DrawContext, sprite: &str, [x, y, width, height]: [f32; 4], tint: u32) {
    let border = GAP;
    let (middle_width, middle_height) = ((width - 2.0 * border).max(0.0), (height - 2.0 * border).max(0.0));
    let rows = [(y, border, 0.0), (y + border, middle_height, border), (y + border + middle_height, border, 12.0)];
    let columns = [(x, border, 0.0), (x + border, middle_width, border), (x + border + middle_width, border, 12.0)];
    for (row_y, row_h, src_y) in rows {
        for (column_x, column_w, src_x) in columns {
            if row_h > 0.0 && column_w > 0.0 {
                draw.sprite(sprite, [src_x, src_y, GAP, GAP], [column_x, row_y, column_w, row_h], Some(tint));
            }
        }
    }
}
