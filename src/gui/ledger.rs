//! BuildCraft's ledger: the tab beside a menu that opens into a panel (`Ledger_Neptune`). A menu
//! keeps a stack of them on each side of its panel; a closed ledger is a 22 by 24 tab with an icon,
//! an open one a panel of its title and lines that slides out over a few ticks.
//!
//! Everything is in GUI pixels, as `screen_draw` draws: the origin is the menu panel's top left.
//! A ledger is client state, kept between frames; what it shows is given anew with every draw.

use mod_api::*;

/// `CLOSED_WIDTH`: the tab's icon (16), 2 before and a gap (4) after.
pub const CLOSED_WIDTH: f32 = 22.0;
/// `CLOSED_HEIGHT`: a gap, the icon, a gap.
pub const CLOSED_HEIGHT: f32 = 24.0;
/// `LEDGER_GAP`.
pub const GAP: f32 = 4.0;
/// `LEDGER_CHANGE_DIFF`: how far a ledger moves in a tick at least and at most.
const STEP: (f32, f32) = (1.0, 15.0);
/// What one `append` leaves between two lines: 3 above the line, 9 for the line.
const ADVANCE: f32 = 12.0;
/// A line's own height: `GuiElementText.getHeight` is the font's line height.
const LINE_HEIGHT: f32 = 9.0;

/// Which side of the panel a ledger hangs from, and which way it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// At the panel's right edge, opening rightward (`expandPositive`).
    Right,
    /// At the panel's left edge, opening leftward: the help ledger.
    Left,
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

/// A line of a ledger: its text, its colour (0xAARRGGBB; an opaque black is `0`) and whether it
/// drops a shadow.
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
}

/// One ledger: what it shows, and how far open it is.
pub struct Ledger {
    pub side: Side,
    /// The panel's colour, 0xAARRGGBB (`Ledger_Neptune`'s `colour`).
    pub colour: u32,
    /// The tab's icon, a 16 by 16 sprite.
    pub icon: String,
    /// The tab's icon when the ledger is open (the help ledger's is another then).
    pub icon_open: Option<String>,
    pub title: String,
    pub title_colour: u32,
    pub lines: Vec<Line>,
    /// The help ledger's: the colour of the control it explains.
    pub first_line_colour: Option<u32>,
    open: bool,
    difference: i32,
    width: f32,
    height: f32,
    last_width: f32,
    last_height: f32,
    max_width: f32,
    max_height: f32,
    /// The help ledger's (`fitToScreen`): never wider than the screen has room for.
    fit_screen: bool,
}

impl Ledger {
    /// A closed ledger. `measure` gives it its open size before it is first drawn.
    pub fn new(side: Side, colour: u32, icon: &str, title: impl Into<String>, title_colour: u32) -> Self {
        Self {
            side,
            colour,
            icon: icon.to_owned(),
            icon_open: None,
            title: title.into(),
            title_colour,
            lines: Vec::new(),
            first_line_colour: None,
            open: false,
            difference: -1,
            width: CLOSED_WIDTH,
            height: CLOSED_HEIGHT,
            last_width: CLOSED_WIDTH,
            last_height: CLOSED_HEIGHT,
            max_width: CLOSED_WIDTH,
            max_height: CLOSED_HEIGHT,
            fit_screen: false,
        }
    }

    /// The help ledger's rule (`fitToScreen`).
    pub fn fit_to_screen(&mut self) {
        self.fit_screen = true;
    }

    /// Whether the ledger is open, as the player last left it (BCCE keeps the choice in a client
    /// setting): restoring it opens the ledger at once, as `setOpenProperty` does.
    pub fn restore(&mut self, open: bool) {
        self.open = open;
        self.difference = if open { 1 } else { -1 };
    }

    /// `calculateMaxSize`: how far the ledger opens, from the widest and lowest of what it
    /// shows. A ledger that fits the screen takes the width it has (`HelpLedgerLayout`).
    pub fn measure(&mut self, draw: &dyn DrawContext, origin: [f32; 2], panel: [f32; 2], screen: [f32; 2]) {
        let (_, text_x, first_y) = self.text_origin(0.0, 0.0);
        let texts = std::iter::once(&self.title).chain(self.lines.iter().map(|line| &line.text));
        let widest = texts.map(|text| draw.text_width(text)).fold(0.0, f32::max);
        let end_x = text_x + widest;
        // The last line's bottom, not where a further one would start (`calculateMaxSize` takes
        // the end of each element).
        let end_y = first_y + ADVANCE * self.lines.len() as f32 + LINE_HEIGHT;
        let closed = (CLOSED_WIDTH, CLOSED_HEIGHT);
        let reached = (end_x.max(closed.0), end_y.max(closed.1));
        let mut width = reached.0 + GAP * 2.0;
        if self.fit_screen {
            let anchor_x = match self.side {
                Side::Right => origin[0] + panel[0],
                Side::Left => origin[0],
            };
            width = width.min(self.available_width(anchor_x, screen[0]));
        }
        self.max_width = width;
        self.max_height = reached.1 + GAP * 2.0;
    }

    /// `HelpLedgerLayout.availableWidth`: the room from the ledger's anchor to the screen's
    /// edge less two.
    pub fn available_width(&self, anchor_x: f32, screen_width: f32) -> f32 {
        let room = match self.side {
            Side::Right => screen_width - anchor_x,
            Side::Left => anchor_x,
        };
        CLOSED_WIDTH.max(room - 2.0)
    }

    /// `HelpLedgerLayout.textWidth`: where its text wraps.
    pub fn text_width(available: f32) -> f32 {
        10.0_f32.max(150.0_f32.min(available.floor() - 32.0))
    }

    /// `tick`: the ledger slides toward open or closed.
    pub fn tick(&mut self) {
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

    /// `onMouseClicked` on the ledger itself: open becomes closed and closed open.
    pub fn click(&mut self, at: [f32; 2], origin: [f32; 2], panel: [f32; 2], before: f32) -> bool {
        let [x, y, width, height] = self.rect(origin, panel, before, 0.0);
        let inside = at[0] >= x && at[0] < x + width && at[1] >= y && at[1] < y + height;
        if inside {
            self.open = self.difference != 1;
            self.difference = if self.open { 1 } else { -1 };
        }
        inside
    }

    /// Whether the ledger is open or opening, as the player left it.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the ledger is open far enough to show its lines (`shouldDrawOpen`).
    pub fn draws_open(&self) -> bool {
        self.width > CLOSED_WIDTH || self.height > CLOSED_HEIGHT
    }

    /// Whether the ledger is not yet as open or closed as it is going (`addToolTips` asks).
    pub fn moving(&self) -> bool {
        self.width != self.max_width || self.height != self.max_height
    }

    /// `getWidth` and `getHeight`: this tick's size, between last tick's and the next's.
    pub fn size(&self, partial: f32) -> (f32, f32) {
        (blend(self.last_width, self.width, partial), blend(self.last_height, self.height, partial))
    }

    /// Where the ledger is drawn: `[x, y, width, height]` from the screen's top left, for the
    /// ledger drawn `before` GUI pixels below the first of its side.
    pub fn rect(&self, origin: [f32; 2], panel: [f32; 2], before: f32, partial: f32) -> [f32; 4] {
        let (width, height) = self.size(partial);
        // The right stack hangs from the panel's right edge, the left from its left. The anchor
        // is `rootElement.getPosition(1, -1)`: past the last column, on the top row.
        let anchor_x = match self.side {
            Side::Right => origin[0] + panel[0],
            Side::Left => origin[0],
        };
        let x = match self.side {
            Side::Right => anchor_x,
            Side::Left => anchor_x - width,
        };
        [x, origin[1] + GAP + 1.0 + before, width, height]
    }

    /// The tab's icon's top left, and where the lines start: `(icon, first line)`.
    fn text_origin(&self, x: f32, y: f32) -> (f32, f32, f32) {
        let icon = match self.side {
            Side::Right => [x + 2.0, y + GAP],
            Side::Left => [x + GAP, y + GAP],
        };
        let inner = [icon[0] + 16.0 + GAP, icon[1]];
        (inner[0], inner[0], inner[1] + 3.0)
    }

    /// `drawBackground`: the panel, then the icon and the lines, clipped to the panel.
    pub fn draw(&self, draw: &mut dyn DrawContext, origin: [f32; 2], panel: [f32; 2], before: f32, partial: f32) {
        let [x, y, width, height] = self.rect(origin, panel, before, partial);
        nine_slice(draw, self.side.sprite(), [x, y, width, height], twice(self.colour));
        let icon_at = match self.side {
            Side::Right => [x + 2.0, y + GAP],
            Side::Left => [x + GAP, y + GAP],
        };
        let clipped = draw.push_clip([icon_at[0], icon_at[1], width - 2.0 * GAP, height - 2.0 * GAP]).is_ok();
        let shown = if self.draws_open() { self.icon_open.as_ref().unwrap_or(&self.icon) } else { &self.icon };
        draw.sprite(shown, [0.0, 0.0, 16.0, 16.0], [icon_at[0], icon_at[1], 16.0, 16.0], None);
        if self.draws_open() {
            let (_, text_x, first_y) = self.text_origin(x, y);
            let opaque = |colour: u32| if colour & 0xff_00_00_00 == 0 { colour | 0xff_00_00_00 } else { colour };
            draw.text(&self.title, [text_x, first_y], opaque(self.title_colour), true);
            for (index, line) in self.lines.iter().enumerate() {
                // A help entry's first line takes the colour of the control it explains.
                let colour = (index == 0).then_some(line.colour).filter(|_| self.first_line_colour.is_some()).unwrap_or(line.colour);
                draw.text(&line.text, [text_x, first_y + ADVANCE * (index + 1) as f32], opaque(colour), line.shadow);
            }
        }
        if clipped {
            let _ = draw.pop_clip();
        }
    }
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

/// A menu's ledgers, one stack a side, and what is between frames.
#[derive(Default)]
pub struct Ledgers {
    pub right: Vec<Ledger>,
    pub left: Vec<Ledger>,
}

impl Ledgers {
    /// A tick: every ledger slides.
    pub fn tick(&mut self) {
        for ledger in &mut self.right {
            ledger.tick();
        }
        for ledger in &mut self.left {
            ledger.tick();
        }
    }

    /// `drawElementBackgrounds`: each stack from the top of its side, a gap of five between ledgers.
    pub fn draw(&self, draw: &mut dyn DrawContext, origin: [f32; 2], panel: [f32; 2], partial: f32) {
        for stack in [&self.right, &self.left] {
            let mut before = 0.0;
            for ledger in stack {
                ledger.draw(draw, origin, panel, before, partial);
                before += ledger.size(partial).1 + 5.0;
            }
        }
    }

    /// `onMouseClicked`: the first ledger the click is on toggles; whether any did.
    pub fn click(&mut self, at: [f32; 2], origin: [f32; 2], panel: [f32; 2]) -> bool {
        let mut hit = false;
        for stack in [&mut self.right, &mut self.left] {
            let mut before = 0.0;
            for ledger in stack.iter_mut() {
                if !hit {
                    hit = ledger.click(at, origin, panel, before);
                }
                before += ledger.size(0.0).1 + 5.0;
            }
        }
        hit
    }

    /// `addToolTips`: a ledger not yet where it is going names itself.
    pub fn tooltip(&self, at: [f32; 2], origin: [f32; 2], panel: [f32; 2], lines: &mut Vec<String>) {
        for stack in [&self.right, &self.left] {
            let mut before = 0.0;
            for ledger in stack {
                let [x, y, width, height] = ledger.rect(origin, panel, before, 0.0);
                if ledger.moving() && at[0] >= x && at[0] < x + width && at[1] >= y && at[1] < y + height {
                    lines.push(ledger.title.clone());
                }
                before += ledger.size(0.0).1 + 5.0;
            }
        }
    }
}
