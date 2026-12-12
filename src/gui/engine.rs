//! The Stirling engine's menu (`GuiEngineStone_BC8`): BCCE's panel texture, the flame over the
//! fuel slot, and three ledgers: the owner's tab and the power ledger on the right, help on the
//! left. There is no title: BCCE's menus label nothing.

use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::energy::Menu;
use crate::gui::ledger::{Ledger, Ledgers, Line, Side};
use crate::gui::{remember, translated, was_open};
use crate::util;

const PANEL: &str = "buildcraftenergy:gui/steam_engine_gui";
const ICONS: &str = "buildcraftlib:gui/icons/";
/// `LedgerEngine`'s colours: the panel, its title and its sub-headers; its values are black.
const POWER_COLOUR: u32 = 0xff_d4_6c_1f;
const TITLE_COLOUR: u32 = 0xff_e1_c9_2f;
const SUB_HEADER_COLOUR: u32 = 0xff_aa_af_b8;
const VALUE_COLOUR: u32 = 0xff_00_00_00;
const OWNER_COLOUR: u32 = 0xff_e0_f0_ff;
const HELP_COLOUR: u32 = 0xff_cc_99_ff;
/// `GuiEngineStone_BC8`: the fuel slot, the flame above it (`flameRect`), and its two help
/// entries (`ElementHelpInfo`) on the flame's rect grown by two and the fuel slot's.
const FUEL_SLOT: [f32; 4] = [78.0, 39.0, 20.0, 20.0];
const FLAME: [f32; 4] = [81.0, 25.0, 14.0, 14.0];
/// `(rect, colour, title key, text key)`.
const HELP_ENTRIES: [([f32; 4], u32, &str, &str); 2] = [
    ([79.0, 23.0, 18.0, 18.0], 0xff_ff_ff_1f, "buildcraft.help.stone_engine.flame.title", "buildcraft.help.stone_engine.flame"),
    (FUEL_SLOT, 0xff_aa_33_33, "buildcraft.help.stone_engine.fuel.title", "buildcraft.help.stone_engine.fuel"),
];
const PANEL_SIZE: [f32; 2] = [176.0, 166.0];
const OWNER: &str = "buildcraftlib:engine_owner";
const POWER: &str = "buildcraftlib:engine_power";
const HELP: &str = "buildcraftlib:engine_help";

/// What the menu remembers between frames.
struct State {
    ledgers: Ledgers,
    /// The panel's top left on screen, as last drawn.
    origin: Option<[f32; 2]>,
    /// Which opening of the menu is on screen (`gui::menu::session`): another one is a menu
    /// opened anew.
    session: Option<crate::gui::menu::Session>,
    /// Whether the ledgers were measured for the menu on screen. BCCE measures once, when the
    /// menu opens: a value that outgrows its line is clipped, it does not widen the panel.
    measured: bool,
    /// The help entry the mouse last rested on (`LedgerHelp.selected`).
    selected: Option<usize>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State { ledgers: Ledgers::default(), origin: None, session: None, measured: false, selected: None })
});

/// A new level came up: no menu is open.
pub fn reset() {
    STATE.lock().unwrap().session = None;
}

/// A client tick: the ledgers slide (`Ledger_Neptune.tick`).
pub fn tick() {
    STATE.lock().unwrap().ledgers.tick();
}

/// Builds the three ledgers as the menu opens them (`GuiBC8.standardLedgerInit`, then the
/// engine's own), each open or closed as the player last left its kind.
fn open(state: &mut State, owner: bool) {
    let mut ownership = Ledger::new(
        Side::Right,
        OWNER_COLOUR,
        &format!("{ICONS}{}", if owner { "lock" } else { "help" }),
        "Owner",
        TITLE_COLOUR,
    );
    ownership.restore(was_open(OWNER));
    let mut help = Ledger::new(Side::Left, HELP_COLOUR, &format!("{ICONS}help"), "Help", TITLE_COLOUR);
    help.restore(was_open(HELP));
    help.fit_to_screen();
    let mut power = Ledger::new(Side::Right, POWER_COLOUR, &format!("{ICONS}engine_inactive"), "Power", TITLE_COLOUR);
    power.restore(was_open(POWER));
    state.ledgers = Ledgers { right: vec![ownership, power], left: vec![help] };
    state.measured = false;
    state.selected = None;
}

fn contains([x, y, width, height]: [f32; 4], at: [f32; 2]) -> bool {
    at.iter().all(|value| value.is_finite()) && at[0] >= x && at[0] < x + width && at[1] >= y && at[1] < y + height
}

/// Breaks `text` into lines no wider than `width` (`Font.split`).
fn wrap(draw: &dyn DrawContext, text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let joined = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if !line.is_empty() && draw.text_width(&joined) > width {
            lines.push(std::mem::take(&mut line));
        }
        line = if line.is_empty() { word.to_owned() } else { joined };
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Gives the ledgers what they show now.
fn fill(state: &mut State, host: &dyn ClientHost, draw: &dyn DrawContext, menu: &Menu, mouse: [f32; 2], origin: [f32; 2]) {
    let tr = |key: &str| translated(host, key);
    {
        let ownership = &mut state.ledgers.right[0];
        ownership.title = tr("gui.ledger.ownership");
        ownership.lines = vec![Line::new(
            if menu.owner_name.is_empty() { tr("gui.ledger.ownership.none") } else { menu.owner_name.clone() },
            0,
            false,
        )];
    }
    {
        let power = &mut state.ledgers.right[1];
        power.title = tr("gui.power");
        power.icon = format!(
            "{ICONS}{}",
            match menu.stage {
                4 => "engine_overheat",
                2 | 3 => "engine_warm",
                _ if menu.pumping => "engine_active",
                _ => "engine_inactive",
            }
        );
        power.lines = vec![
            Line::new(format!("{}:", tr("gui.currentOutput")), SUB_HEADER_COLOUR, true),
            Line::new(
                util::filled(host.translate("buildcraft.mj.flow.short"), "buildcraft.mj.flow.short", &util::mj_number(menu.output)),
                VALUE_COLOUR,
                false,
            ),
            Line::new(format!("{}:", tr("gui.stored")), SUB_HEADER_COLOUR, true),
            Line::new(
                util::filled(host.translate("buildcraft.mj.static.long"), "buildcraft.mj.static.long", &util::mj_number(menu.power)),
                VALUE_COLOUR,
                false,
            ),
            Line::new(format!("{}:", tr("gui.heat")), SUB_HEADER_COLOUR, true),
            Line::new(util::heat_number(menu.heat), VALUE_COLOUR, false),
        ];
    }
    {
        // The control under the mouse, the smaller of two nested ones first (`drawForeground`).
        let at = [mouse[0] - origin[0], mouse[1] - origin[1]];
        let hovered = HELP_ENTRIES
            .iter()
            .enumerate()
            .filter(|(_, (rect, ..))| contains(*rect, at))
            // Nested ones: the smaller.
            .min_by(|(_, (first, ..)), (_, (second, ..))| (first[2] * first[3]).total_cmp(&(second[2] * second[3])))
            .map(|(index, _)| index);
        match hovered {
            Some(index) => state.selected = Some(index),
            None if !state.ledgers.left[0].draws_open() => state.selected = None,
            None => {}
        }
        let help = &mut state.ledgers.left[0];
        let width = Ledger::text_width(help.available_width(origin[0], draw.size()[0]));
        match state.selected {
            Some(index) => {
                let (_, colour, title, text) = &HELP_ENTRIES[index];
                help.title = util::filled(host.translate("gui.ledger.help.selected"), "gui.ledger.help.selected", &tr(title));
                help.lines = wrap(draw, &tr(text), width).into_iter().map(|line| Line::new(line, *colour, false)).collect();
            }
            // Nothing explained: the title alone (`LedgerHelp`'s own elements).
            None => {
                help.title = tr("gui.ledger.help");
                help.lines.clear();
            }
        }
    }
    // Measured once for the menu, and again when the help ledger changes what it explains.
    let screen = draw.size();
    if !state.measured {
        for ledger in state.ledgers.right.iter_mut().chain(state.ledgers.left.iter_mut()) {
            ledger.measure(draw, origin, PANEL_SIZE, screen);
        }
        state.measured = true;
    } else {
        state.ledgers.left[0].measure(draw, origin, PANEL_SIZE, screen);
    }
}

/// `GuiEngineStone_BC8.renderBg`: vanilla's background, the panel and the flame
/// (`drawBackgroundLayer`), then the ledgers (`drawElementBackgrounds`), then the help ledger's
/// highlights (`drawForeground`).
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, origin: [f32; 2], data: &[i32]) {
    let Some(menu) = Menu::read(data) else { return };
    crate::gui::menu_background(draw);
    let [ox, oy] = origin;
    draw.sprite(PANEL, [0.0, 0.0, PANEL_SIZE[0], PANEL_SIZE[1]], [ox, oy, PANEL_SIZE[0], PANEL_SIZE[1]], None);
    // `deltaFuelLeft`, 0 to 100, is the flame's height; its bottom two rows lie over the slot's
    // rim. Nothing burning shows the smoke the panel texture paints there.
    let left = menu.fuel_left;
    if left > 0 {
        let height = ((left as f32 / 100.0) * FLAME[3]).ceil().max(1.0);
        draw.sprite(
            PANEL,
            [176.0, FLAME[3] - height, FLAME[2], height + 2.0],
            [ox + FLAME[0], oy + FLAME[1] + FLAME[3] - height, FLAME[2], height + 2.0],
            None,
        );
    }
    let mut state = STATE.lock().unwrap();
    let session = crate::gui::menu::session(host);
    if state.session != session {
        open(&mut state, !menu.owner_name.is_empty());
        state.session = session;
    }
    state.origin = Some(origin);
    fill(&mut state, host, &*draw, &menu, host.cursor(), origin);
    state.ledgers.draw(draw, origin, PANEL_SIZE, 0.0);
    if state.ledgers.left[0].draws_open() {
        // Every control with help is outlined; the one explained more so (`help_split`'s quadrants).
        for (index, ([x, y, width, height], colour, ..)) in HELP_ENTRIES.iter().enumerate() {
            highlight(draw, Some(index) == state.selected, [ox + x, oy + y, *width, *height], *colour);
        }
    }
}

/// `SPRITE_HELP_SPLIT`: a quadrant of `help_split` (16 by 16) drawn nine-sliced, its border two
/// texels wide (`SpriteNineSliced(…, 2, 2, 6, 6, 8)`).
fn highlight(draw: &mut dyn DrawContext, selected: bool, [x, y, width, height]: [f32; 4], tint: u32) {
    let (border, far) = (2.0, if selected { 8.0 } else { 0.0 });
    let (middle, middle_height) = ((width - 2.0 * border).max(0.0), (height - 2.0 * border).max(0.0));
    let rows = [(y, border, 0.0), (y + border, middle_height, border), (y + border + middle_height, border, 6.0)];
    let columns = [(x, border, 0.0), (x + border, middle, border), (x + border + middle, border, 6.0)];
    for (row_y, row_height, src_y) in rows {
        for (column_x, column_width, src_x) in columns {
            if row_height > 0.0 && column_width > 0.0 {
                let sprite = format!("{ICONS}help_split");
                // `setGLColorFromInt(colour)`: opaque, and tinted twice like the ledgers.
                draw.sprite(
                    &sprite,
                    [far + src_x, far + src_y, border, border],
                    [column_x, row_y, column_width, row_height],
                    Some(crate::gui::ledger::twice(tint | 0xff_00_00_00)),
                );
            }
        }
    }
}

/// The panel's top left on screen, as last drawn.
fn origin(state: &State) -> Option<[f32; 2]> {
    state.origin
}

/// `Ledger_Neptune.onMouseClicked`: a click on a ledger toggles it, and the player's choice is
/// kept for the next menu of its kind. `at` is where the click was from the panel's top left, as
/// Horizon 1878df8 hands it over (its `native_screen_at` takes the menu's origin off the cursor,
/// whatever the hook's doc says of the screen's top left). Whether a ledger took the click.
pub fn click(host: &dyn ClientHost, at: [f32; 2]) -> bool {
    let mut state = STATE.lock().unwrap();
    if state.session.is_none() || state.session != crate::gui::menu::session(host) {
        return false;
    }
    let Some(origin) = origin(&state) else { return false };
    let hit = state.ledgers.click([at[0] + origin[0], at[1] + origin[1]], origin, PANEL_SIZE);
    if hit {
        let (owner, power, help) = (&state.ledgers.right[0], &state.ledgers.right[1], &state.ledgers.left[0]);
        remember(OWNER, owner.is_open());
        remember(POWER, power.is_open());
        remember(HELP, help.is_open());
        let _ = host;
    }
    hit
}

/// `addToolTips`: a ledger not yet where it is going names itself.
pub fn tooltip(host: &dyn ClientHost, at: [f32; 2], lines: &mut Vec<String>) {
    let state = STATE.lock().unwrap();
    if state.session.is_none() || state.session != crate::gui::menu::session(host) {
        return;
    }
    if let Some([ox, oy]) = origin(&state) {
        state.ledgers.tooltip([at[0] + ox, at[1] + oy], [ox, oy], PANEL_SIZE, lines);
    }
}
