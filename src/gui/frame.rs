//! The client's side of a menu while it is open, and the server's side of a press on it.
//!
//! A menu is a `&'static dyn `[`Menu`]. Each frame the host calls [`draw`] with the panel's origin
//! and the menu's data slots; the menu draws its panel and its controls through a [`Ui`], which
//! remembers the controls it drew for the press and tooltip hooks that follow. What lasts from
//! frame to frame (how far each ledger is open, a scrollbar's offset, a text field's text) is one
//! [`Client`] per open menu, taken out of its static for the duration of a hook: no lock is held
//! while the host is called.
//!
//! A control's state is the server's. A press on a button or a ghost slot becomes the number
//! `screen_click` answers, the host sends it to the server as a menu button, and `menu_button`
//! calls the menu's [`Menu::press`] with the block entity to change. What is the client's own (a
//! scrollbar, the text while it is typed, which ledger is open) never leaves the client, except a
//! text field's text when Enter is pressed in it ([`text`]).

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::client::widgets::{Outcome, TextField, WidgetId, Widgets};
use mod_api::*;

use crate::gui::help::{self, Help};
use crate::gui::remember;
use crate::gui::ledger::{ICONS, Ledger, Ledgers, CLOSED_HEIGHT, CLOSED_WIDTH, Line};
use crate::gui::pos::{Rect, Side, available_width, text_width};
use crate::gui::scroll::{Scroll, Thumb};
use crate::gui::statement::{self, Choice, Drag, Popup};
use crate::gui::widget::{self, Click, Id, Look, Sheet};

/// The player's choice of the help ledger (`GuiConfigManager.getOrAddBoolean("buildcraftlib:base",
/// "ledger.help.is_open")`).
pub const HELP_KEY: &str = "buildcraftlib:base/ledger.help.is_open";
/// `LedgerHelp`'s title while it explains a control, with the control's own title in place of `%s`.
const HELP_SELECTED: &str = "gui.ledger.help.selected";
/// What the help ledger says while it explains nothing (`showHint`).
const HELP_HINT: &str = "gui.ledger.help.hint";
/// The player's choice of the owner's ledger.
pub const OWNER_KEY: &str = "buildcraftlib:base/ledger.owner.is_open";
/// `LedgerEngine`'s and `LedgerDynamoMJ`'s choice of the power ledger.
pub const ENGINE_POWER_KEY: &str = "buildcraftlib:engine/ledger.power.is_open";
/// `LedgerTablePower`'s.
pub const TABLE_POWER_KEY: &str = "buildcraftsilicon:all_tables/ledger.power.is_open";

/// A menu: what it shows, and what the server does when a control is pressed. One `static` per
/// menu type; `docs/architecture.md` 3.11 and `docs/wp03.md` show a whole one.
pub trait Menu: Sync {
    /// The menu's type: what the block's `block_container` names and
    /// `data/<ns>/horizon/menu/<name>.json` declares.
    fn name(&self) -> &'static str;
    /// The panel's size, width then height.
    fn size(&self) -> [f32; 2];
    /// The panel size to draw and hang ledgers from, when its real panel differs from the
    /// screen's box (dispatcher menus). Defaults to [`Self::size`].
    fn panel(&self, data: &[i32]) -> [f32; 2] {
        let _ = data;
        self.size()
    }
    /// Where the panel is drawn from the screen's box: a type whose panel is shorter but keeps
    /// the same screen, such as the Stirling engine in the shared engine screen.
    fn shift(&self, data: &[i32]) -> [f32; 2] {
        let _ = data;
        [0.0, 0.0]
    }
    /// Where the player's inventory rows start in the panel: BCCE's `addFullPlayerInventory`,
    /// which a few menus place elsewhere than the usual 82 rows above the bottom.
    fn inventory_y(&self) -> f32 {
        crate::gui::pos::inventory_y(self.size()[1])
    }
    /// Where the host draws the menu's container slots' top left corners, from the panel's; an
    /// empty list for a menu without slots. The host numbers them after the player's 36. `None`
    /// for a slot the host must neither draw nor let be clicked: the menu draws and answers it
    /// itself (a record slot, [`record`]).
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        Vec::new()
    }
    /// The panel, under everything else.
    fn background(&self, ui: &mut Ui<'_>) {
        let _ = ui;
    }
    /// The controls in the order they are drawn, and the menu's ledgers.
    fn controls(&self, ui: &mut Ui<'_>) {
        let _ = ui;
    }
    /// The client: the player pressed control `id`. A button that does something on the client
    /// alone (turns a page of the menu's own, asks the guide for a page) answers true: the press
    /// goes no further. Called from the press hook, where the host is shared: what needs it
    /// mutable is asked for here and done on the next client tick.
    fn press_client(&self, id: Id) -> bool {
        let _ = id;
        false
    }
    /// The server: the player pressed control `id` with `click`. The block entity is out of the
    /// world for the call and may be changed (its `nbt` is what lasts, its `data` what the menu
    /// shows on the next tick); `event.carried` is what the player holds on the cursor.
    fn press(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, id: Id, click: Click) -> bool {
        let _ = (host, event, id, click);
        false
    }
    /// The server: the player pressed Enter in text field `id` after typing `text`
    /// ([`text::drain`]). The block entity is the one being ticked.
    fn typed(&self, host: &mut dyn ServerHost, entity: &mut ModBlockEntityView<'_>, id: Id, text: &str) -> bool {
        let _ = (host, entity, id, text);
        false
    }
}

/// Translations a menu gathered before it draws, to use while it does.
pub struct Translations {
    keys: Vec<&'static str>,
    texts: Vec<String>,
}

impl Translations {
    /// 仅换算账本读数，保留内部微 MJ 及不足 1 FE 的余量。
    pub fn energy(&self, micro: i64, flow: bool) -> String {
        let cfg = crate::config::get();
        let key = match (cfg.display_fe, flow, cfg.seconds) {
            (true, true, true) => "buildcraft.fe.flow.seconds.short",
            (true, true, false) => "buildcraft.fe.flow.short",
            (true, false, _) => "buildcraft.fe.static.long",
            (false, true, true) => "buildcraft.mj.flow.seconds.short",
            (false, true, false) => "buildcraft.mj.flow.short",
            (false, false, _) => "buildcraft.mj.static.long",
        };
        let factor = if flow && cfg.seconds { 20 } else { 1 };
        let number = if cfg.display_fe {
            crate::mj::micro_to_fe(micro).saturating_mul(factor).to_string()
        } else {
            crate::util::mj_number(micro.saturating_mul(factor))
        };
        crate::util::filled(Some(self.get(key)), key, &number)
    }


    /// The translation of `key` (one of those asked for), or the key where the language has none.
    pub fn get(&self, key: &str) -> String {
        self.keys.iter().position(|known| *known == key).and_then(|index| self.texts.get(index)).cloned().unwrap_or_else(|| key.to_owned())
    }
}

/// `BlockEntityPart::screen` for `menu`: the panel the host lays its slots out on. The menu draws
/// the panel and its labels itself.
pub fn screen(menu: &'static dyn Menu) -> Screen {
    Screen {
        width: menu.size()[0],
        height: menu.size()[1],
        slots: menu.slots(),
        inventory_x: 8.0,
        inventory_y: menu.inventory_y(),
        own_background: true,
        own_labels: true,
        ..Default::default()
    }
}

/// A line of a tooltip.
#[derive(Clone, Debug, PartialEq)]
pub enum Tip {
    /// As written; legacy colour codes (`§`) work.
    Text(String),
    /// A language key.
    Key(String),
}

impl From<&str> for Tip {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl Tip {
    /// A tooltip of given text; a newline starts another line.
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    /// A tooltip of one translated line.
    pub fn key(key: impl Into<String>) -> Self {
        Self::Key(key.into())
    }

    fn line(&self, tr: &dyn Fn(&str) -> String) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Key(key) => tr(key),
        }
    }
}

/// A button as the menu shows it now.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    /// Its label, centred: nothing for an icon's own.
    pub text: String,
    /// A toggle's or a radio button's state (`GuiAbstractButton.active`): the server's.
    pub active: bool,
    /// A disabled button shows its disabled look and takes no press.
    pub enabled: bool,
    /// An invisible one is neither drawn nor pressed.
    pub visible: bool,
}

impl Default for Button {
    fn default() -> Self {
        Self { text: String::new(), active: false, enabled: true, visible: true }
    }
}

impl Button {
    /// An enabled button labelled `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// With its state.
    pub fn active(self, active: bool) -> Self {
        Self { active, ..self }
    }

    /// Disabled.
    pub fn disabled(self) -> Self {
        Self { enabled: false, ..self }
    }
}

/// Which way a gauge fills from its sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Upward from the bottom, showing the sprite's top rows at the bottom of the rectangle
    /// (`GuiAssemblyTable`: its progress bar).
    Up,
    /// Downward from the top, showing the sprite's bottom rows at the bottom of the rectangle
    /// (a furnace's flame, the Stirling engine's).
    Down,
    /// Rightward from the left edge, showing the sprite's left columns (a furnace's arrow).
    Right,
    /// Leftward from the right edge, showing the sprite's right columns.
    Left,
}

/// What a control the pointer can act on is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Button { look: Look, button: Button },
    /// A ghost slot and what it shows.
    Ghost { stack: Option<ItemStack> },
    /// A scrollbar: its track is where the thumb is dragged, `wheel` where the wheel turns it.
    Scroll { scroll: Scroll, wheel: Rect },
    /// A text field.
    Field,
    /// A stack shown in a slot frame, never pressed.
    Preview { stack: Option<ItemStack> },
    /// A stack shown in a slot frame that reports a left press with its control id.
    Clickable { stack: Option<ItemStack> },
    /// An invisible rectangle that reports a left press with its control id.
    Hotspot,
    /// A statement slot (`GuiElementStatement`).
    Statement {
        wrapper: Option<crate::statement::core::Wrapper>,
        class: crate::statement::core::StatementClass,
        options: Vec<Option<crate::statement::core::Wrapper>>,
        can_interact: bool,
    },
    /// A statement parameter slot (`GuiElementStatementParam`).
    StatementParam {
        param: Option<crate::statement::core::Parameter>,
        index: usize,
        statement: Option<crate::statement::core::Wrapper>,
        can_interact: bool,
    },
    /// One cell of a source list (`GuiElementStatementSource`).
    StatementSource { value: Drag },
    /// One cell of a value popup (`GuiElementStatementVariant`).
    StatementChoice { choice: Choice, target: Id },
}

/// A control as it was last drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: Id,
    pub rect: Rect,
    pub kind: Kind,
}

impl Element {
    fn hit(&self, at: [f32; 2]) -> bool {
        let shown = match &self.kind {
            Kind::Button { button, .. } => button.visible,
            _ => true,
        };
        shown && self.rect.contains(at)
    }
}

/// What the client keeps between frames of one menu.
#[derive(Default)]
pub struct State {
    /// The press the earlier hook saw, for the one `screen_click` reports.
    click: Option<Click>,
    /// The control under the left button since it went down.
    held: Option<Id>,
    /// Scrollbars' offsets.
    offsets: BTreeMap<Id, i32>,
    /// The scrollbar being dragged, and where the pointer holds its thumb, below the thumb's top.
    drag: Option<(Id, f32)>,
    /// The text fields, as the game edits them, by control.
    fields: Widgets,
    field_ids: BTreeMap<Id, WidgetId>,
    /// The fields the menu drew this frame; the others are put out of sight.
    seen: Vec<Id>,
}

/// One open menu: its controls as last drawn, its ledgers and what else lasts between frames.
pub struct Client {
    menu: &'static dyn Menu,
    session: Option<crate::gui::menu::Session>,
    origin: [f32; 2],
    panel: [f32; 2],
    shift: [f32; 2],
    screen: [f32; 2],
    elements: Vec<Element>,
    tips: Vec<(Rect, Tip)>,
    helps: Vec<Help>,
    /// The control the help ledger explains.
    selected: Option<Help>,
    /// What the menu listed this frame.
    ledgers: Vec<Ledger>,
    shown: Ledgers,
    /// The help ledger's lines, wrapped for what they say and the room they have: (what is
    /// explained, the width, the lines).
    help_lines: Option<(String, f32, Vec<String>)>,
    state: State,
    /// The statement value being dragged, and the popup open on a slot.
    statement_drag: Option<Drag>,
    popup: Option<Popup>,
}

impl Client {
    fn new(menu: &'static dyn Menu, session: Option<crate::gui::menu::Session>) -> Self {
        Self {
            menu,
            session,
            origin: [0.0, 0.0],
            panel: menu.size(),
            shift: [0.0, 0.0],
            screen: [0.0, 0.0],
            elements: Vec::new(),
            tips: Vec::new(),
            helps: Vec::new(),
            selected: None,
            ledgers: Vec::new(),
            shown: Ledgers::default(),
            help_lines: None,
            state: State::default(),
            statement_drag: None,
            popup: None,
        }
    }

    fn panel(&self) -> [f32; 2] {
        self.panel
    }

    fn panel_origin(&self) -> [f32; 2] {
        [self.origin[0] + self.shift[0], self.origin[1] + self.shift[1]]
    }

    /// The control at `at` (from the panel's top left), the last drawn first.
    fn element_at(&self, at: [f32; 2]) -> Option<&Element> {
        self.elements.iter().rev().find(|element| element.hit(at))
    }

    fn offset_of(&self, element: &Element) -> i32 {
        match &element.kind {
            Kind::Scroll { scroll, .. } => self.state.offsets.get(&element.id).copied().unwrap_or(0).clamp(0, scroll.max_offset()),
            _ => 0,
        }
    }
}

static CLIENT: LazyLock<Mutex<Option<Client>>> = LazyLock::new(|| Mutex::new(None));

fn take() -> Option<Client> {
    CLIENT.lock().unwrap().take()
}

fn give(client: Client) {
    *CLIENT.lock().unwrap() = Some(client);
}

/// No menu is open, or a level went away: nothing is remembered.
pub fn reset() {
    *CLIENT.lock().unwrap() = None;
}

/// Whether the menu on screen is one of ours: one that drew this opening of it. False with no mod
/// screen up, behind another mod's, and until a menu of ours has drawn once.
pub fn shown(host: &dyn ClientHost) -> bool {
    let session = crate::gui::menu::session(host);
    let Some(session) = session else { return false };
    CLIENT.lock().unwrap().as_ref().is_some_and(|client| client.session == Some(session))
}

/// A client tick: the ledgers slide.
pub fn tick() {
    if let Some(mut client) = take() {
        client.shown.tick();
        give(client);
    }
}

/// What a menu draws with, for one frame.
pub struct Ui<'a> {
    draw: &'a mut dyn DrawContext,
    host: &'a dyn ClientHost,
    client: &'a mut Client,
    data: &'a [i32],
}

impl<'a> Ui<'a> {
    /// The menu's data slots, as last sent; empty until the first ones arrive.
    pub fn data(&self) -> &'a [i32] {
        self.data
    }

    /// The bytes the server named this opening with ([`crate::gui::menu::session`]); empty when it
    /// named none. A menu that keeps what it shows in the block entity reads the position it put
    /// after the four token bytes here.
    pub fn session(&self) -> &[u8] {
        self.client.session.as_deref().unwrap_or_default()
    }

    /// The translation of `key`, or the key where the language has none.
    pub fn tr(&self, key: &str) -> String {
        self.host.translate(key).unwrap_or_else(|| key.to_owned())
    }

    /// The panel's top left on screen.
    pub fn origin(&self) -> [f32; 2] {
        self.client.panel_origin()
    }

    /// The translations of `keys`, gathered now: a closure cannot use `self` while a control does.
    pub fn translations(&self, keys: &[&'static str]) -> Translations {
        Translations { keys: keys.to_vec(), texts: keys.iter().map(|key| self.tr(key)).collect() }
    }

    /// The pointer, from the panel's top left.
    pub fn mouse(&self) -> [f32; 2] {
        let [x, y] = self.host.cursor();
        let origin = self.client.panel_origin();
        [x - origin[0], y - origin[1]]
    }

    /// The screen's size.
    pub fn screen(&self) -> [f32; 2] {
        self.client.screen
    }

    /// The menu panel's size.
    pub fn size(&self) -> [f32; 2] {
        self.client.panel()
    }

    /// Part `src` of sprite `name`, stretched over `rect`.
    pub fn sprite(&mut self, rect: Rect, name: &str, src: [f32; 4]) {
        self.sprite_tinted(rect, name, src, None);
    }

    pub fn sprite_tinted(&mut self, rect: Rect, name: &str, src: [f32; 4], tint: Option<u32>) {
        let _ = super::art::sprite(self.draw, name, src, rect.on_screen(self.client.panel_origin()), tint);
    }

    /// A flat rectangle, 0xAARRGGBB.
    pub fn fill(&mut self, rect: Rect, colour: u32) {
        self.draw.fill(rect.on_screen(self.client.panel_origin()), colour);
    }

    /// A line of text with its top left at `at`.
    pub fn text(&mut self, at: [f32; 2], text: &str, colour: u32, shadow: bool) {
        let origin = self.client.panel_origin();
        self.draw.text(text, [origin[0] + at[0], origin[1] + at[1]], colour, shadow);
    }

    /// A line of text at `rect`'s top left.
    pub fn label(&mut self, rect: Rect, text: &str, colour: u32, shadow: bool) {
        self.text([rect.x, rect.y], text, colour, shadow);
    }

    /// The machine's metal case and its shared player inventory.
    pub fn machine_panel(&mut self, w: f32, h: f32, inventory_y: f32) {
        let case = Rect::size(w, h);
        self.fill(Rect::new(3.0, 1.0, w - 6.0, h - 2.0), 0xff_3c_47_4d);
        self.fill(Rect::new(1.0, 3.0, w - 2.0, h - 6.0), 0xff_3c_47_4d);
        self.fill(case.grow(-3.0), 0xff_d1_d7_d7);
        self.fill(Rect::new(3.0, 2.0, w - 6.0, 1.0), 0xff_ec_f0_ec);
        self.fill(Rect::new(3.0, h - 3.0, w - 6.0, 1.0), 0xff_80_90_94);
        for (dy, rows) in [(0.0, 3), (58.0, 1)] {
            for rect in crate::gui::pos::slots((w - 162.0) / 2.0, inventory_y + dy - 1.0, 9, rows * 9) {
                self.slot(rect, 0xff_8b_8b_8b);
            }
        }
    }

    /// A slot's frame as the game's panels draw one: a dark edge above and to the left, a light
    /// one below and to the right (`#373737` and `#FFFFFF`), round an inside of `fill` (0xAARRGGBB;
    /// `0xff_8b_8b_8b` is the game's own grey). `rect` is the 18 by 18 of the slot, its item at
    /// its top left.
    pub fn slot(&mut self, rect: Rect, fill: u32) {
        if rect.w == 18.0 && rect.h == 18.0 && fill == 0xff_8b_8b_8b {
            self.sprite(rect, "container/slot", [0.0, 0.0, 18.0, 18.0]);
            return;
        }
        self.fill(Rect::new(rect.x, rect.y, rect.w, 1.0), 0xff_37_37_37);
        self.fill(Rect::new(rect.x, rect.y, 1.0, rect.h), 0xff_37_37_37);
        self.fill(Rect::new(rect.x, rect.bottom() - 1.0, rect.w, 1.0), 0xff_ff_ff_ff);
        self.fill(Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.h), 0xff_ff_ff_ff);
        self.fill(Rect::new(rect.x + 1.0, rect.y + 1.0, rect.w - 2.0, rect.h - 2.0), fill);
    }

    /// Draws what `inside` draws cut to `rect` (`GuiGraphics.enableScissor`): a list that scrolls,
    /// a viewport.
    pub fn clip<R>(&mut self, rect: Rect, inside: impl FnOnce(&mut Self) -> R) -> R {
        let clipped = self.draw.push_clip(rect.on_screen(self.client.panel_origin())).is_ok();
        let drawn = inside(self);
        if clipped {
            let _ = self.draw.pop_clip();
        }
        drawn
    }

    /// The width of `text` as drawn.
    pub fn text_width(&self, text: &str) -> f32 {
        self.draw.text_width(text)
    }

    /// A button. A sheet button's label is centred on it; its look follows `enabled`, `active`
    /// and the pointer, and while the left button is held down on it (`IButtonBehaviour.DEFAULT`).
    pub fn button(&mut self, id: Id, rect: Rect, look: impl Into<Look>, button: Button) {
        if !button.visible {
            return;
        }
        let look = look.into();
        let hovered = rect.contains(self.mouse());
        let active = button.active || self.client.state.held == Some(id);
        match look {
            Look::Sheet(sheet) => {
                let screen = rect.on_screen(self.origin());
                self.draw.gui_nine_slice(
                    Sheet::background(button.enabled, hovered), screen, sheet.face_tint(button.enabled, active),
                );
                let [x, y] = rect.center().map(f32::floor);
                let ink = 0xff_00_00_00 | widget::button_text_colour(button.enabled, hovered);
                match sheet {
                    Sheet::Left | Sheet::Right => {
                        let direction = if sheet == Sheet::Left { 1.0 } else { -1.0 };
                        for step in 0..3 {
                            let d = step as f32;
                            self.fill(Rect::new(x + (d - 1.0) * direction, y - d, 1.0, 2.0 * d + 1.0), ink);
                        }
                    }
                    Sheet::Lock => {
                        let shackle = if active { x - 2.0 } else { x };
                        self.fill(Rect::new(shackle, y - 4.0, 4.0, 1.0), ink);
                        self.fill(Rect::new(shackle + 3.0, y - 3.0, 1.0, 3.0), ink);
                        if active {
                            self.fill(Rect::new(shackle, y - 3.0, 1.0, 3.0), ink);
                        }
                        self.fill(Rect::new(x - 3.0, y, 6.0, 4.0), ink);
                    }
                    _ => {}
                }
                if !button.text.is_empty() {
                    let width = self.text_width(&button.text);
                    let at = widget::label_at(rect, width);
                    self.text(at, &button.text, widget::button_text_colour(button.enabled, hovered) | 0xff_00_00_00, false);
                }
            }
            Look::Icon { sprite, src } => {
                let screen = rect.on_screen(self.origin());
                let tint = Sheet::Small.face_tint(button.enabled, active);
                self.draw.gui_nine_slice(Sheet::background(button.enabled, hovered), screen, tint);
                self.sprite(rect.grow(-1.0), sprite, src);
            }
            Look::Image { .. } => {
                let frame = look.image_frame(button.enabled, active, hovered).expect("an image button has a frame");
                self.sprite(rect, look_image_sheet(look), frame);
                if let Some((icon, inner)) = look.image_inner() {
                    self.sprite(Rect::new(rect.x + 1.0, rect.y + 1.0, inner, inner), look_image_sheet(look), [icon[0], icon[1], inner, inner]);
                }
            }
            Look::Sprite { sheet, normal, active: on } => {
                let src = if active { on.unwrap_or(normal) } else { normal };
                self.sprite(rect, sheet, src);
            }
            Look::Vanilla => {
                let _ = self.draw.widget_button(rect.on_screen(self.client.panel_origin()), &Text::literal(button.text.clone()), button.enabled, hovered && button.enabled);
            }
        }
        self.client.elements.push(Element { id, rect, kind: Kind::Button { look, button } });
    }

    /// A ghost slot: a filter's item, shown but not stored (`WidgetPhantomSlot`). The menu draws
    /// nothing else there; under the pointer it is highlighted and names its stack.
    pub fn ghost(&mut self, id: Id, rect: Rect, stack: Option<ItemStack>) {
        if let Some(stack) = &stack {
            let count = stack.count();
            let text = (count > 1).then(|| count.to_string());
            let origin = self.client.panel_origin();
            self.draw.gui_draw_item_with(stack, [origin[0] + rect.x, origin[1] + rect.y], text.as_deref());
        }
        self.client.elements.push(Element { id, rect, kind: Kind::Ghost { stack } });
    }

    /// A ghost slot whose stack the menu's data slots carry: the item's place in the item
    /// registry's order ([`crate::gui::items::index`], 0 for none) in slot `at`, its count in
    /// the one after.
    pub fn ghost_at(&mut self, id: Id, rect: Rect, at: usize) {
        let stack = crate::gui::items::read(self.host, self.data.get(at..at + 2));
        self.ghost(id, rect, stack);
    }

    /// A stack in a slot frame, only shown: a recipe's result, what a machine is making. Under
    /// the pointer it is lit and names the stack; nothing presses it. (A machine's own read-only
    /// slot is a container slot the host draws: declare it `fixed` in `gui::menu::Rules`.)
    pub fn preview(&mut self, rect: Rect, stack: Option<ItemStack>) {
        if let Some(stack) = &stack {
            let count = stack.count();
            let text = (count > 1).then(|| count.to_string());
            let origin = self.client.panel_origin();
            self.draw.gui_draw_item_with(stack, [origin[0] + rect.x, origin[1] + rect.y], text.as_deref());
        }
        self.client.elements.push(Element { id: Id(0), rect, kind: Kind::Preview { stack } });
    }

    /// [`Self::preview`] of the stack two data slots carry at `at` ([`Self::ghost_at`]).
    pub fn preview_at(&mut self, rect: Rect, at: usize) {
        let stack = crate::gui::items::read(self.host, self.data.get(at..at + 2));
        self.preview(rect, stack);
    }

    /// A slot frame with a stack that reports a left press on `id` (`SlotDisplay` made clickable
    /// for a menu's own recipe list). Nothing is stored; the server validates the press.
    pub fn clickable_preview(&mut self, id: Id, rect: Rect, stack: Option<ItemStack>) {
        if let Some(stack) = &stack {
            let count = stack.count();
            let text = (count > 1).then(|| count.to_string());
            let origin = self.client.panel_origin();
            self.draw.gui_draw_item_with(stack, [origin[0] + rect.x, origin[1] + rect.y], text.as_deref());
        }
        self.client.elements.push(Element { id, rect, kind: Kind::Clickable { stack } });
    }

    /// [`Self::clickable_preview`] of the stack two data slots carry at `at`.
    pub fn clickable_preview_at(&mut self, id: Id, rect: Rect, at: usize) {
        let stack = crate::gui::items::read(self.host, self.data.get(at..at + 2));
        self.clickable_preview(id, rect, stack);
    }

    /// An invisible clickable rectangle, for controls a menu draws itself (page arrows).
    pub fn hotspot(&mut self, id: Id, rect: Rect) {
        self.client.elements.push(Element { id, rect, kind: Kind::Hotspot });
    }

    /// The host, for a control that has to ask it something (an item's stack size, an icon).
    pub fn host(&self) -> &'a dyn ClientHost {
        self.host
    }

    /// A 16×16 texture at `rect`.
    pub fn icon(&mut self, rect: Rect, name: &str) {
        self.sprite(rect, name, [0.0, 0.0, rect.w, rect.h]);
    }

    pub fn statement_icon(&mut self, rect: Rect, name: &str) {
        let screen = rect.on_screen(self.origin());
        statement::draw_icon(self.draw, name, screen, None);
    }

    /// An item stack drawn at `rect`, its count as the game draws it.
    pub fn item(&mut self, rect: Rect, stack: &ItemStack) {
        let count = stack.count();
        let text = (count > 1).then(|| count.to_string());
        let origin = self.client.panel_origin();
        self.draw.gui_draw_item_with(stack, [origin[0] + rect.x, origin[1] + rect.y], text.as_deref());
    }

    /// `GuiElementStatement`: a statement slot, its icon, and a padlock when it cannot change.
    pub fn statement_slot(
        &mut self,
        id: Id,
        rect: Rect,
        wrapper: Option<crate::statement::core::Wrapper>,
        class: crate::statement::core::StatementClass,
        available: &[crate::statement::core::Wrapper],
        can_interact: bool,
    ) {
        let options = crate::statement::core::statement_choices(wrapper, available);
        statement::draw_statement(self, rect, wrapper);
        if !can_interact && wrapper.is_some() {
            self.sprite(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), &format!("{}lock", crate::gui::ledger::ICONS), [0.0, 0.0, 16.0, 16.0]);
        }
        self.client.elements.push(Element { id, rect, kind: Kind::Statement { wrapper, class, options, can_interact } });
    }

    /// `GuiElementStatementParam`: one parameter of the slot's statement.
    pub fn statement_param(
        &mut self,
        id: Id,
        rect: Rect,
        param: Option<crate::statement::core::Parameter>,
        statement: Option<crate::statement::core::Wrapper>,
        index: usize,
        can_interact: bool,
    ) {
        let max = statement.map_or(0, |wrapper| wrapper.statement.max_parameters());
        if index >= max {
            statement::slot(self, rect, true);
        } else {
            statement::draw_param(self, rect, param.as_ref());
        }
        self.client.elements.push(Element {
            id,
            rect,
            kind: Kind::StatementParam { param, index, statement, can_interact },
        });
    }

    /// `GuiElementStatementSource`: the values a gate can drag into a slot, four to a row. The
    /// cells take `base`, `base+1`, …; the next free id is answered.
    pub fn statement_source(&mut self, base: Id, left: bool, rect: Rect, groups: &[Vec<Drag>]) -> u16 {
        let mut next = base.0;
        let mut row = 0usize;
        for group in groups {
            for (column, value) in group.iter().enumerate() {
                let x = if left { rect.x + (3 - (column % 4)) as f32 * 18.0 } else { rect.x + (column % 4) as f32 * 18.0 };
                let y = rect.y + (row + column / 4) as f32 * 18.0;
                let cell = Rect::new(x, y, 18.0, 18.0);
                match value {
                    Drag::Statement(wrapper) => statement::draw_statement(self, cell, *wrapper),
                    Drag::Param(param) => statement::draw_param(self, cell, param.as_ref()),
                }
                self.client.elements.push(Element { id: Id(next), rect: cell, kind: Kind::StatementSource { value: value.clone() } });
                next = next.saturating_add(1);
            }
            row += group.len().div_ceil(4);
        }
        next
    }

    /// The popup open on `target`, drawn after the menu's controls.
    pub(crate) fn draw_popup(&mut self) {
        if let Some(popup) = self.client.popup.clone() {
            statement::draw_popup(self, &popup);
        }
    }

    pub(crate) fn register_choice(&mut self, target: Id, rect: Rect, choice: Choice) {
        self.client.elements.push(Element {
            id: Id(0),
            rect,
            kind: Kind::StatementChoice { choice, target },
        });
    }

    pub(crate) fn popup(&self) -> Option<&Popup> {
        self.client.popup.as_ref()
    }

    pub(crate) fn set_popup(&mut self, popup: Option<Popup>) {
        self.client.popup = popup;
    }

    pub(crate) fn drag(&self) -> Option<&Drag> {
        self.client.statement_drag.as_ref()
    }

    pub(crate) fn set_drag(&mut self, drag: Option<Drag>) {
        self.client.statement_drag = drag;
    }

    /// The frames of the menu's container slots that the host draws ([`Menu::slots`]'s `Some`
    /// ones): with a background of its own (`own_background`) the host draws their items but no
    /// frames, and a panel whose texture has none needs these.
    pub fn host_slots(&mut self) {
        let frames: Vec<[f32; 2]> = self.client.menu.slots().into_iter().flatten().collect();
        for [x, y] in frames {
            self.slot(Rect::at(x - 1.0, y - 1.0), 0xff_8b_8b_8b);
        }
    }

    /// The frames of the player's 36 slots where the host puts them (`inventory_y`): three rows
    /// of nine and the hotbar. For a panel whose texture does not draw them: the game's slot
    /// frame ([`Self::slot`]) round a grey inside.
    pub fn inventory(&mut self) {
        let top = self.client.menu.inventory_y();
        for row in 0..4 {
            for column in 0..9 {
                self.slot(Rect::new(8.0 + 18.0 * column as f32, top + if row == 3 { 54.0 } else { 18.0 * row as f32 }, 18.0, 18.0), 0xff_8b_8b_8b);
            }
        }
    }

    /// A scrollbar: a thumb `scroll.thumb` high that travels `scroll.travel` down `track`, for
    /// `scroll.content` rows of which `scroll.visible` are shown. The wheel turns it while the
    /// pointer is on `wheel` (the list itself), the left button drags it. The offset is the
    /// client's own; it starts at 0 for each opening.
    pub fn scroll(&mut self, id: Id, track: Rect, wheel: Rect, scroll: Scroll, thumb: Thumb) -> i32 {
        let offset = self.client.state.offsets.get(&id).copied().unwrap_or(0).clamp(0, scroll.max_offset());
        self.client.state.offsets.insert(id, offset);
        match thumb {
            Thumb::Plain => {
                self.fill(track, 0xff_00_00_00);
                if scroll.scrollable() {
                    self.fill(scroll.thumb_rect(track, offset), 0xff_c0_c0_c0);
                }
            }
            Thumb::Colours { track: track_colour, thumb: thumb_colour } => {
                if scroll.scrollable() {
                    // BCCE draws no scrollbar at all when every row fits (`drawScrollbar` returns
                    // early): an empty list has no dark track down its right edge.
                    self.fill(track, track_colour);
                    self.fill(scroll.thumb_rect(track, offset), thumb_colour);
                }
            }
            Thumb::Button { size } => {
                let rect = Rect::new(track.x, track.y + scroll.thumb_top(offset), size, size);
                let screen = rect.on_screen(self.origin());
                self.draw.gui_nine_slice(Sheet::background(scroll.scrollable(), false), screen, u32::MAX);
            }
            Thumb::Sprite { sheet, enabled, disabled, size } => {
                // The thumb when there is something to scroll, the other sprite when there is not.
                let src = if scroll.scrollable() { enabled } else { disabled };
                self.sprite(Rect::new(track.x, track.y + scroll.thumb_top(offset), size, size), sheet, src);
            }
        }
        self.client.elements.push(Element { id, rect: track, kind: Kind::Scroll { scroll, wheel } });
        offset
    }

    /// A text field (`EditBox`): one line, up to `max_len` characters. Click in it to type, Enter
    /// sends it to the server ([`Menu::typed`]). What has been typed so far.
    pub fn field(&mut self, id: Id, rect: Rect, max_len: usize) -> String {
        let on_screen = rect.on_screen(self.client.panel_origin());
        let widget = match self.client.state.field_ids.get(&id) {
            Some(widget) => *widget,
            None => {
                let widget = self.client.state.fields.add_text_field(TextField::new(on_screen, max_len));
                self.client.state.field_ids.insert(id, widget);
                widget
            }
        };
        self.client.state.seen.push(id);
        self.client.elements.push(Element { id, rect, kind: Kind::Field });
        self.client.state.fields.text_field_mut(widget).map_or_else(String::new, |field| {
            field.rect = on_screen;
            field.active = true;
            field.value().to_owned()
        })
    }

    /// A text field without the game's frame, in `colour`, with `suggestion` in grey while it is
    /// empty: BCCE's search box (`EditBox.setBordered(false)`, `setTextColor(0xFFFFFFFF)`,
    /// `setSuggestion("Search...")`) over a panel's own grey plate.
    pub fn field_plain(&mut self, id: Id, rect: Rect, max_len: usize, colour: u32, suggestion: Option<&str>) -> String {
        let on_screen = rect.on_screen(self.client.origin);
        let widget = match self.client.state.field_ids.get(&id) {
            Some(widget) => *widget,
            None => {
                let widget = self.client.state.fields.add_text_field(TextField::new(on_screen, max_len));
                self.client.state.field_ids.insert(id, widget);
                widget
            }
        };
        self.client.state.seen.push(id);
        self.client.elements.push(Element { id, rect, kind: Kind::Field });
        self.client.state.fields.text_field_mut(widget).map_or_else(String::new, |field| {
            field.rect = on_screen;
            field.active = true;
            field.bordered = false;
            field.text_color = colour;
            field.suggestion = suggestion.map(str::to_owned);
            field.value().to_owned()
        })
    }

    /// Replaces the text of field `id` (`EditBox.setValue`).
    pub fn set_field(&mut self, id: Id, value: &str) {
        if let Some(field) = self.client.state.field_ids.get(&id).and_then(|widget| self.client.state.fields.text_field_mut(*widget)) {
            field.set_value(value);
        }
    }

    /// A gauge: part of sprite `src` over `rect`, filled to `amount` (0 to 1) as `fill` goes
    /// (`GuiIcon.drawCutInside`). Nothing at 0 or less.
    pub fn gauge(&mut self, rect: Rect, sheet: &str, src: [f32; 4], amount: f32, fill: Fill) {
        if !(amount > 0.0) || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let amount = if amount.is_finite() { amount.min(1.0) } else { 1.0 };
        let [sx, sy, sw, sh] = src;
        let (shown, drawn) = match fill {
            // The sprite's top rows, at the rectangle's bottom.
            Fill::Up => {
                let height = (rect.h * amount).ceil().min(rect.h);
                ([sx, sy, sw, sh * height / rect.h], Rect::new(rect.x, rect.y + rect.h - height, rect.w, height))
            }
            // The sprite's bottom rows, at the rectangle's bottom.
            Fill::Down => {
                let height = (rect.h * amount).ceil().min(rect.h);
                let cut = sh * height / rect.h;
                ([sx, sy + sh - cut, sw, cut], Rect::new(rect.x, rect.y + rect.h - height, rect.w, height))
            }
            // The sprite's left columns, from the rectangle's left.
            Fill::Right => {
                let width = (rect.w * amount).ceil().min(rect.w);
                ([sx, sy, sw * width / rect.w, sh], Rect::new(rect.x, rect.y, width, rect.h))
            }
            // The sprite's right columns, at the rectangle's right.
            Fill::Left => {
                let width = (rect.w * amount).ceil().min(rect.w);
                let cut = sw * width / rect.w;
                ([sx + sw - cut, sy, cut, sh], Rect::new(rect.x + rect.w - width, rect.y, width, rect.h))
            }
        };
        self.sprite(drawn, sheet, shown);
    }

    /// A tank: `fluid` (its id, `minecraft:water`) filled from the bottom to `amount` (0 to 1).
    pub fn tank(&mut self, rect: Rect, fluid: Option<&str>, amount: f32) {
        let Some(fluid) = fluid.filter(|_| amount > 0.0) else { return };
        let filled = Rect::new(rect.x, rect.y + rect.h * (1.0 - amount.clamp(0.0, 1.0)), rect.w, rect.h * amount.clamp(0.0, 1.0));
        self.clip(filled, |ui| {
            let mut y = rect.y;
            while y < rect.bottom() {
                let mut x = rect.x;
                while x < rect.right() {
                    let origin = ui.client.panel_origin();
                    ui.draw.fluid(fluid, [origin[0] + x, origin[1] + y], 16.0);
                    x += 16.0;
                }
                y += 16.0;
            }
        });
    }

    /// A 3D scene in `rect`, converting the GUI framework's `[x, y, w, h]` into the host's
    /// `draw_scene` corner form `[x0, y0, x1, y1]`. WP21's builder panel is the first caller
    /// needing this; the host's `DrawContext::draw_scene` documents `(x0, y0, x1, y1)`.
    pub fn scene_box(&mut self, rect: Rect, scene: &Scene, view: SceneView) -> Result<(), SceneError> {
        let [x, y, width, height] = rect.on_screen(self.client.panel_origin());
        self.draw.draw_scene([x, y, x + width, y + height], scene, view)
    }

    /// A tooltip over `rect`.
    pub fn tip(&mut self, rect: Rect, tip: impl Into<Tip>) {
        self.client.tips.push((rect, tip.into()));
    }

    /// Marks `help.rect` as having help: while the help ledger is open it is outlined in
    /// `help.colour`, and resting the pointer on it shows the help's title and text there.
    pub fn help(&mut self, help: Help) {
        self.client.helps.push(help);
    }

    /// A ledger beside the panel, in the order listed after the last one.
    pub fn ledger(&mut self, ledger: Ledger) {
        self.client.ledgers.push(ledger);
    }

    /// The help ledger, at the left of the panel (`LedgerHelp`): call it after the last `help`.
    /// While it is open it explains the control the pointer rests on (the smallest of those
    /// stacked there): the ledger's title takes the control's and its text follows in black,
    /// wrapped to the room the ledger has. With nothing under the pointer it shows the hint
    /// (`gui.ledger.help.hint`). The control's own colour is its outline's alone.
    pub fn help_ledger(&mut self) {
        self.sync_help();
        let has_any = !self.client.helps.is_empty();
        let Ui { draw, host, client, data: _ } = self;
        let selected = client.selected.clone();
        // `availableHelpTextWidth()`: to the narrower of 150 and what the screen has on this side.
        let room = available_width(Side::Left.anchor_x(client.panel_origin(), client.panel()), client.screen[0], false, CLOSED_WIDTH);
        let width = text_width(room, 150.0);
        let translate = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
        let mut measure = |text: &str| draw.text_width(text);
        // Wrapped once for what it says and the room it has: a help made anew every frame is not
        // wrapped again, and wrapping asks the font the width of every start of every line.
        let mut wrapped = |text: &[String], pre_translated: bool| -> Vec<String> {
            let signature = format!("{pre_translated}\0{}", text.join("\0"));
            if let Some((known, known_width, lines)) = &client.help_lines
                && *known_width == width
                && *known == signature
            {
                return lines.clone();
            }
            let lines = help::lines(text, pre_translated, width, &translate, &mut measure);
            client.help_lines = Some((signature, width, lines.clone()));
            lines
        };
        let shown = |line: String| Line::new(line, 0, false);
        let mut ledger = Ledger::help(HELP_KEY, &format!("{ICONS}{}", if has_any { "help" } else { "warning_minor" }), translate("gui.ledger.help"));
        match &selected {
            Some(selected) => {
                ledger.title = crate::util::filled(host.translate(HELP_SELECTED), HELP_SELECTED, &help::resolve(&selected.title, selected.pre_translated, &translate));
                ledger.lines = wrapped(&selected.text, selected.pre_translated).into_iter().map(shown).collect();
            }
            // `showHint`: how the ledger is used, until the pointer finds a control with help.
            None => ledger.lines = wrapped(&[HELP_HINT.to_owned()], false).into_iter().map(shown).collect(),
        }
        self.ledger(ledger);
    }

    /// `LedgerHelp.tick` and its `drawForeground`: which control is explained follows the
    /// pointer while the ledger is open, is read again each frame (a help made anew each frame),
    /// and is forgotten when the ledger closes.
    fn sync_help(&mut self) {
        let closed = self.client.shown.get(HELP_KEY).is_none_or(|(_, open)| open.size(0.0) == (CLOSED_WIDTH, CLOSED_HEIGHT));
        if closed {
            self.client.selected = None;
            return;
        }
        if let Some(index) = help::at(&self.client.helps, self.mouse()) {
            self.client.selected = Some(self.client.helps[index].clone());
        } else if let Some(selected) = self.client.selected.take()
            && let Some(fresh) = self.client.helps.iter().find(|help| help::same_target(help, &selected))
        {
            self.client.selected = Some(fresh.clone());
        }
    }

    fn finish(&mut self) {
        self.draw_popup();
        let Ui { draw, host, client, data: _ } = self;
        // A field the menu did not draw this frame is put out of sight, where nothing reaches it.
        for (id, widget) in client.state.field_ids.clone() {
            if !client.state.seen.contains(&id)
                && let Some(field) = client.state.fields.text_field_mut(widget)
            {
                field.active = false;
                field.rect = [-1000.0, -1000.0, 0.0, 0.0];
            }
        }
        client.state.seen.clear();
        let _ = client.state.fields.draw(&mut **draw, *host, host.cursor());
        let (origin, panel, screen) = (client.panel_origin(), client.panel(), client.screen);
        let ledgers = std::mem::take(&mut client.ledgers);
        client.shown.show(ledgers);
        client.shown.measure(&**draw, origin, panel, screen);
        client.shown.draw(&mut **draw, origin, panel, screen, 0.0);
    }
}

fn look_image_sheet(look: Look) -> &'static str {
    match look {
        Look::Image { sheet, .. } => sheet,
        Look::Sprite { sheet, .. } => sheet,
        _ => "",
    }
}

/// `screen_draw` of a menu of ours: the panel and the controls, under the host's slot items.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, origin: [f32; 2], data: &[i32], menu: &'static dyn Menu) {
    let session = crate::gui::menu::session(host);
    let known = take().filter(|client| std::ptr::eq(client.menu as *const dyn Menu as *const u8, menu as *const dyn Menu as *const u8) && client.session == session);
    let first = known.is_none();
    let mut client = known.unwrap_or_else(|| Client::new(menu, session));
    client.origin = origin;
    client.panel = menu.panel(data);
    client.shift = menu.shift(data);
    client.screen = draw.size();
    client.elements.clear();
    client.tips.clear();
    client.helps.clear();
    client.ledgers.clear();
    // A ledger is sized once, when the menu first lists it, and then keeps its size. BCCE's are
    // sized in the screen's constructor, where the menu's data slots are still 0: the packets
    // that fill them follow the one that opens the screen. So an engine's power ledger is sized
    // to "0 Minecraft Joules" and a longer value is cut, as the baseline shows. Whether
    // Horizon's first draw comes before or after the data is a matter of timing, so the first
    // frame of an opening is drawn without them, and lists its ledgers as for an empty machine.
    let empty: [i32; 0] = [];
    let mut ui = Ui { draw, host, client: &mut client, data: if first { &empty } else { data } };
    menu.background(&mut ui);
    menu.controls(&mut ui);
    ui.finish();
    give(client);
}

/// What the menu on screen covers outside `window`, its panel's rectangle: the ledgers as far open
/// as they are now, and controls beside the panel (a gate's statement lists). Recipe viewers such
/// as JEI ask the host for these areas and lay their own lists out round them.
pub fn outside(host: &dyn ClientHost, window: Rect) -> Vec<[f32; 4]> {
    if !shown(host) {
        return Vec::new();
    }
    let client = CLIENT.lock().unwrap();
    let Some(client) = client.as_ref() else { return Vec::new() };
    let origin = client.panel_origin();
    let ledgers = client.shown.rects(origin, client.panel(), client.screen, 0.0).into_iter().map(|(_, rect)| rect);
    let controls = client.elements.iter().map(|element| element.rect.on_screen(origin));
    ledgers.chain(controls).filter(|rect| !window.covers(Rect::from(*rect))).collect()
}

/// What is drawn over the host's slot items (`screen_render_foreground`): the help ledger's
/// outlines and the ghost slots the pointer is on.
pub fn overlay(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let Some(client) = take() else { return };
    let origin = client.panel_origin();
    let at = [host.cursor()[0] - origin[0], host.cursor()[1] - origin[1]];
    if client.shown.draws_open(HELP_KEY) {
        // Every control with help is outlined; the one explained more so (`help_split`'s quadrants).
        for help in &client.helps {
            let selected = client.selected.as_ref().is_some_and(|selected| help::same_target(help, selected));
            highlight(draw, selected, help.rect.contains(at), help.rect.on_screen(origin), help.colour);
        }
    }
    for element in &client.elements {
        if matches!(element.kind, Kind::Ghost { stack: Some(_) } | Kind::Preview { stack: Some(_) }) && element.rect.contains(at) {
            draw.fill(element.rect.on_screen(origin), 0x70_ff_ff_ff);
        }
        if matches!(element.kind, Kind::Clickable { stack: Some(_) }) && element.rect.contains(at) {
            draw.fill(element.rect.on_screen(origin), 0x70_ff_ff_ff);
        }
    }
    if let Some(drag) = &client.statement_drag {
        let [x, y] = host.cursor();
        let rect = Rect::new(x - 9.0, y - 9.0, 18.0, 18.0);
        let tint = if can_place(&client, drag, at) { None } else { Some(0xff_b3_b3_b3) };
        let row = match drag {
            Drag::Statement(Some(wrapper)) if wrapper.part < crate::statement::core::CENTER => (1.0 + f32::from(wrapper.part)) * 18.0,
            _ => 0.0,
        };
        super::art::sprite(draw, statement::SHEET, [0.0, row, 18.0, 18.0], [rect.x, rect.y, 18.0, 18.0], tint);
        match drag {
            Drag::Statement(Some(wrapper)) => {
                statement::draw_icon(draw, wrapper.statement.icon(), [rect.x + 1.0, rect.y + 1.0, 16.0, 16.0], tint);
            }
            Drag::Param(Some(param)) => {
                if let Some(stack) = param.item_stack().and_then(|stack| crate::statement::host::stack_of_shared(host, &stack)) {
                    let count = stack.count();
                    let text = (count > 1).then(|| count.to_string());
                    draw.gui_draw_item_with(&stack, [rect.x + 1.0, rect.y + 1.0], text.as_deref());
                } else if let Some(sprite) = param.sprite() {
                    draw.sprite(&sprite, [0.0, 0.0, 16.0, 16.0], [rect.x + 1.0, rect.y + 1.0, 16.0, 16.0], None);
                }
            }
            _ => {}
        }
    }
    give(client);
}

/// `GuiElementStatementDrag.checkCanSet`: the pointer is over a slot that takes this value.
fn can_place(client: &Client, drag: &Drag, at: [f32; 2]) -> bool {
    client.element_at(at).is_some_and(|element| match (&element.kind, drag) {
        (Kind::Statement { class, can_interact: true, .. }, Drag::Statement(Some(wrapper))) => wrapper.statement.class() == *class,
        (Kind::Statement { can_interact: true, .. }, Drag::Statement(None)) => true,
        (Kind::StatementParam { can_interact: true, index, statement, .. }, Drag::Param(_)) => {
            statement.is_none_or(|wrapper| *index < wrapper.statement.max_parameters())
        }
        _ => false,
    })
}

/// `SPRITE_HELP_SPLIT`: a quadrant of `help_split` (16 by 16) drawn nine-sliced, its border two
/// texels wide (`SpriteNineSliced(…, 2, 2, 6, 6, 8)`): the right half hovered, the lower one
/// selected.
fn highlight(draw: &mut dyn DrawContext, selected: bool, hovered: bool, [x, y, width, height]: [f32; 4], tint: u32) {
    let (far_x, far_y) = (if hovered { 8.0 } else { 0.0 }, if selected { 8.0 } else { 0.0 });
    let border = 2.0;
    let (middle, middle_height) = ((width - 2.0 * border).max(0.0), (height - 2.0 * border).max(0.0));
    let rows = [(y, border, 0.0), (y + border, middle_height, border), (y + border + middle_height, border, 6.0)];
    let columns = [(x, border, 0.0), (x + border, middle, border), (x + border + middle, border, 6.0)];
    for (row_y, row_height, src_y) in rows {
        for (column_x, column_width, src_x) in columns {
            if row_height > 0.0 && column_width > 0.0 {
                draw.sprite(
                    &format!("{ICONS}help_split"),
                    [far_x + src_x, far_y + src_y, border, border],
                    [column_x, row_y, column_width, row_height],
                    Some(crate::gui::ledger::twice(tint | 0xff_00_00_00)),
                );
            }
        }
    }
}

/// `screen_click`: the press at `at` (from the panel's top left) is on a ledger or a control of
/// ours. A ledger takes it and answers 0; a button answers its number, or 0 when the menu dealt
/// with it on the client ([`Menu::press_client`]); a ghost slot answers its number; a scrollbar
/// or a text field takes it and answers 0.
pub fn click(host: &dyn ClientHost, at: [f32; 2], right: bool, menu: &'static dyn Menu) -> Option<i32> {
    let mut client = take().filter(|client| std::ptr::eq(client.menu as *const dyn Menu as *const u8, menu as *const dyn Menu as *const u8))?;
    let session = crate::gui::menu::session(host);
    let hit = (client.session == session).then(|| {
        let panel_at = [at[0] - client.shift[0], at[1] - client.shift[1]];
        let origin = client.panel_origin();
        let screen_at = [at[0] + client.origin[0], at[1] + client.origin[1]];
        if let Some(key) = client.shown.click(screen_at, origin, client.panel(), client.screen) {
            remember(key, client.shown.get(key).is_some_and(|(_, open)| open.is_open()));
            return Some(0);
        }
        let found = client.element_at(panel_at)?.clone();
        let click = client.state.click.take().unwrap_or_else(|| Click::from_right(right));
        let carried = host
            .screen_menu()
            .and_then(|menu| menu.carried(host))
            .flatten()
            .or_else(|| {
                crate::silicon::gate::screen(menu.name())?;
                crate::transport::menu::gate_cursor(host)
            })
            .map(|stack| crate::statement::host::stack_param(host, &stack));
        match &found.kind {
            Kind::Button { button, .. } => {
                if button.enabled && client.menu.press_client(found.id) {
                    Some(0)
                } else {
                    button.enabled.then(|| widget::encode(found.id, click))
                }
            }
            Kind::Ghost { .. } => Some(widget::encode(found.id, click)),
            Kind::Scroll { scroll, .. } if scroll.scrollable() => {
                client.state.offsets.insert(found.id, scroll.at(panel_at[1] - found.rect.y));
                Some(0)
            }
            Kind::Preview { .. } => None,
            Kind::Clickable { .. } | Kind::Hotspot => {
                (!click.right && !click.middle).then(|| widget::encode(found.id, click))
            }
            Kind::Scroll { .. } => None,
            Kind::Field => Some(0),
            Kind::Statement { wrapper, options, can_interact, .. } => {
                if !*can_interact {
                    return None;
                }
                if click.shift && !click.right {
                    crate::statement::wire::send_statement(found.id.0, None);
                    return Some(0);
                }
                if click.right {
                    client.statement_drag = Some(Drag::Statement(*wrapper));
                    return Some(0);
                }
                let choices: Vec<Choice> = options.iter().copied().map(Choice::Statement).collect();
                open_popup(&mut client, found.id, found.rect, choices);
                Some(0)
            }
            Kind::StatementParam { param, index, statement, can_interact } => {
                if !*can_interact {
                    return None;
                }
                if click.right {
                    client.statement_drag = Some(Drag::Param(param.clone()));
                    return Some(0);
                }
                let Some(wrapper) = statement else { return Some(0) };
                if let Some(param) = param {
                    let statement_click = crate::statement::core::Click { button: u8::from(click.right), shift: click.shift };
                    if let Some(next) = crate::statement::host::click_parameter(host, wrapper.statement, *index, param, carried.as_ref(), statement_click) {
                        crate::statement::wire::send_param(found.id.0, *index, Some(next));
                        return Some(0);
                    }
                    let choices: Vec<Choice> = param.possible().into_iter().map(|param| Choice::Param(Some(param))).collect();
                    open_popup(&mut client, found.id, found.rect, choices);
                }
                Some(0)
            }
            Kind::StatementSource { value } => {
                client.statement_drag = Some(value.clone());
                Some(0)
            }
            // BCCE commits a variant on release (`GuiElementStatementVariant.onMouseReleased`).
            Kind::StatementChoice { .. } => Some(0),
        }
    });
    give(client);
    hit.flatten()
}

fn open_popup(client: &mut Client, target: Id, rect: Rect, choices: Vec<Choice>) {
    if choices.is_empty() {
        return;
    }
    let rects = statement::popup_rects(rect, choices.len());
    client.popup = Some(Popup { target, rect, choices: rects.into_iter().zip(choices).collect() });
}

/// `StatementWrapper.getTooltip`: the description, then the face for a sided statement.
fn wrapper_tooltip(host: &dyn ClientHost, wrapper: &crate::statement::core::Wrapper, lines: &mut Vec<String>) {
    let key = wrapper.statement.description_key();
    let mut description = host.translate(key).unwrap_or_else(|| key.to_owned());
    if let Some(dye) = wrapper.statement.description_arg() {
        let dye = host.translate(&format!("color.minecraft.{dye}")).unwrap_or_else(|| dye.to_owned());
        description = description.replace("%s", &dye);
    }
    lines.push(description);
    if wrapper.part < crate::statement::core::CENTER {
        let face = crate::util::SIDES[usize::from(wrapper.part)];
        let face = host.translate(&format!("direction.{face}")).unwrap_or_else(|| face.to_owned());
        let line = host.translate("gate.side").unwrap_or_else(|| "gate.side".to_owned());
        lines.push(line.replace("%s", &face));
    }
}

fn param_tooltip(host: &dyn ClientHost, param: &crate::statement::core::Parameter, lines: &mut Vec<String>) {
    if let Some(stack) = param.item_stack().and_then(|stack| crate::statement::host::stack_of_shared(host, &stack)) {
        lines.push(host.hover_name(&stack));
    } else if matches!(param, crate::statement::core::Parameter::GateSideOnly(true)) {
        lines.push(host.translate("gate.parameter.redstone.gateSideOnly").unwrap_or_else(|| "Gate Side Only".to_owned()));
    }
}

/// `screen_tooltip`: what is under the pointer names itself: a ledger still moving, a control's
/// tooltip, a ghost slot's stack.
pub fn tooltip(host: &dyn ClientHost, at: [f32; 2], lines: &mut Vec<String>, menu: &'static dyn Menu) {
    let Some(client) = take().filter(|client| std::ptr::eq(client.menu as *const dyn Menu as *const u8, menu as *const dyn Menu as *const u8)) else { return };
    if client.session == crate::gui::menu::session(host) {
        let panel_at = [at[0] - client.shift[0], at[1] - client.shift[1]];
        let origin = client.panel_origin();
        let screen_at = [at[0] + client.origin[0], at[1] + client.origin[1]];
        client.shown.tooltip(screen_at, origin, client.panel(), client.screen, lines);
        if let Some(stack) = client.element_at(panel_at).and_then(|element| match &element.kind {
            Kind::Ghost { stack } | Kind::Preview { stack } | Kind::Clickable { stack } => stack.as_ref(),
            _ => None,
        }) {
            lines.push(host.hover_name(stack));
        }
        if let Some(choice) = client.popup.as_ref().and_then(|popup| popup.choice_at(panel_at)) {
            // `GuiElementStatementVariant.addToolTips`: the candidates too, not just the slots.
            match choice {
                Choice::Statement(Some(wrapper)) => wrapper_tooltip(host, wrapper, lines),
                Choice::Param(Some(param)) => param_tooltip(host, param, lines),
                _ => {}
            }
        } else if let Some(element) = client.element_at(panel_at) {
            match &element.kind {
                Kind::Statement { wrapper: Some(wrapper), .. } => {
                    wrapper_tooltip(host, wrapper, lines);
                }
                Kind::StatementParam { param: Some(param), .. } => {
                    param_tooltip(host, param, lines);
                }
                _ => {}
            }
        }
        let tr = |key: &str| host.translate(key).unwrap_or_else(|| key.to_owned());
        if let Some((_, tip)) = client.tips.iter().rev().find(|(rect, _)| rect.contains(panel_at)) {
            lines.extend(tip.line(&tr).split('\n').map(str::to_owned));
        }
    }
    give(client);
}

/// The mouse and keyboard hooks, while a menu of ours is open. Each answers whether it took the
/// input, which the hook turns into its cancel.
pub mod input {
    use super::*;

    /// `screen_mouse_button_pressed_pre`: a scrollbar is dragged from now on; the game's text
    /// fields take the press; a button or a ghost slot leaves it to `screen_click`, which is told
    /// here which button it was and whether Shift was held.
    pub fn pressed(host: &dyn ClientHost, mouse: [f32; 2], button: i32, modifiers: u32) -> bool {
        let Some(mut client) = take() else { return false };
        client.state.click = Some(Click::from_press(button, modifiers));
        client.state.held = None;
        let origin = client.panel_origin();
        let at = [mouse[0] - origin[0], mouse[1] - origin[1]];
        if client.popup.is_some() && !client.elements.iter().any(|element| element.rect.contains(at) && matches!(element.kind, Kind::StatementChoice { .. })) {
            client.popup = None;
        }
        let mut taken = false;
        if let Some(element) = client.element_at(at) {
            let pressed = match &element.kind {
                Kind::Scroll { scroll, .. } if button == 0 && scroll.scrollable() => Press::Drag(element.id, element.rect, *scroll),
                Kind::Button { button: shown, .. } if button == 0 && shown.enabled => Press::Hold(element.id),
                Kind::StatementSource { value } if button == 0 => Press::Statement(value.clone()),
                _ => Press::None,
            };
            if matches!(&element.kind, Kind::StatementSource { .. }) && button == 0 {
                taken = true;
            }
            match pressed {
                Press::Drag(id, rect, scroll) => {
                    // A thumb that is a share of the track is held where the pointer took it.
                    let within = at[1] - rect.y;
                    let shown = client.state.offsets.get(&id).copied().unwrap_or(0).clamp(0, scroll.max_offset());
                    let top = scroll.thumb_top(shown);
                    let grab = if scroll.proportional && within >= top && within < top + scroll.thumb { within - top } else { scroll.thumb / 2.0 };
                    client.state.drag = Some((id, grab));
                    client.state.offsets.insert(id, scroll.at_offset(within, grab));
                    taken = true;
                }
                Press::Hold(id) => client.state.held = Some(id),
                Press::Statement(value) => client.statement_drag = Some(value),
                Press::None => {}
            }
        }
        if !taken {
            taken = client.state.fields.mouse_pressed(host, mouse, button, modifiers).handled();
        }
        give(client);
        taken
    }

    /// `screen_mouse_button_released_pre`: the drag and the pressed look end. Cancelled only
    /// when the press it ends was: a release the screen took ends what it began.
    pub fn released(_host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
        let Some(mut client) = take() else { return false };
        let origin = client.panel_origin();
        let at = [screen.mouse[0] - origin[0], screen.mouse[1] - origin[1]];
        if let Some(popup) = client.popup.take() {
            if let Some(choice) = popup.choice_at(at).cloned() {
                crate::statement::wire::pick(popup.target.0, &choice);
            }
            client.state.held = None;
            give(client);
            let _ = button;
            return true;
        }
        if let Some(drag) = client.statement_drag.take() {
            if let Some(element) = client.element_at(at) {
                match (&drag, &element.kind) {
                    (Drag::Statement(wrapper), Kind::Statement { .. }) => crate::statement::wire::send_statement(element.id.0, *wrapper),
                    (Drag::Param(param), Kind::StatementParam { index, .. }) => crate::statement::wire::send_param(element.id.0, *index, param.clone()),
                    (Drag::Statement(wrapper), Kind::StatementParam { index, .. }) => {
                        let _ = (wrapper, index);
                    }
                    _ => {}
                }
            }
            client.state.held = None;
            give(client);
            let _ = button;
            return true;
        }
        client.state.held = None;
        let dragged = client.state.drag.take().is_some();
        let _ = client.state.fields.mouse_released(button);
        give(client);
        dragged
    }

    /// `screen_mouse_dragged_pre`: a scrollbar's thumb follows the pointer.
    pub fn dragged(mouse: [f32; 2], button: i32) -> bool {
        let Some(mut client) = take() else { return false };
        let dragged = client.drag_to(mouse, button);
        give(client);
        dragged
    }

    /// `screen_mouse_scrolled_pre`: the wheel turns the scrollbar whose list the pointer is on.
    pub fn scrolled(mouse: [f32; 2], delta: [f64; 2]) -> bool {
        let Some(mut client) = take() else { return false };
        let origin = client.panel_origin();
        let at = [mouse[0] - origin[0], mouse[1] - origin[1]];
        let Some(element) = client.elements.iter().rev().find(|element| matches!(&element.kind, Kind::Scroll { wheel, scroll } if wheel.contains(at) && scroll.scrollable())) else {
            give(client);
            return false;
        };
        let (id, offset) = (element.id, client.offset_of(element));
        if let Kind::Scroll { scroll, .. } = &element.kind {
            client.state.offsets.insert(id, scroll.wheel(offset, delta[1]));
        }
        give(client);
        true
    }

    /// `screen_key_pressed_pre`: a text field's keys are its own while it has the focus; Enter
    /// sends its text ([`crate::gui::text`]). Escape still closes the screen.
    pub fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
        let Some(mut client) = take() else { return false };
        // The statement demo's diagnostic key: open the popup of the slot under the pointer
        // without a press, so a screenshot can compare the open popup with BCCE's texture.
        if key == "key.keyboard.f6" && client.menu.name() == crate::statement::menu::MENU {
            let origin = client.panel_origin();
            let at = [host.cursor()[0] - origin[0], host.cursor()[1] - origin[1]];
            if let Some(element) = client.element_at(at).cloned() {
                match &element.kind {
                    Kind::Statement { options, .. } => {
                        open_popup(&mut client, element.id, element.rect, options.iter().copied().map(Choice::Statement).collect());
                    }
                    Kind::StatementParam { param: Some(param), .. } => {
                        open_popup(
                            &mut client,
                            element.id,
                            element.rect,
                            param.possible().into_iter().map(|param| Choice::Param(Some(param))).collect(),
                        );
                    }
                    _ => {}
                }
                give(client);
                return true;
            }
        }
        let taken = client.state.fields.focused().is_some();
        if taken {
            if let Outcome::Submitted(widget) = client.state.fields.key_pressed(host, key, modifiers)
                && let Some((id, _)) = client.state.field_ids.iter().find(|(_, known)| **known == widget)
                && let Some(text) = client.state.fields.text_field(widget)
            {
                crate::gui::text::submit(*id, text.value().to_owned());
            }
        }
        give(client);
        taken && key != "key.keyboard.escape"
    }

    /// `screen_char_typed_pre`: the typed character is the focused text field's.
    pub fn character(host: &dyn ClientHost, c: char) -> bool {
        let Some(mut client) = take() else { return false };
        let taken = client.state.fields.char_typed(host, c).handled();
        give(client);
        taken
    }

    /// `screen_closing`: the menu is gone, and what it remembered.
    pub fn closing() {
        reset();
    }
}

/// What a press on a control does before `screen_click` sees it.
enum Press {
    None,
    /// The left button went down on a button: it shows its active look until it goes up.
    Hold(Id),
    /// The left button went down on a scrollbar: it is dragged from now on.
    Drag(Id, Rect, Scroll),
    /// A left press on a source slot: the statement is dragged from it.
    Statement(Drag),
}

impl Client {
    /// A scrollbar being dragged to `mouse`: whether one was.
    fn drag_to(&mut self, mouse: [f32; 2], button: i32) -> bool {
        let Some((id, grab)) = self.state.drag.filter(|_| button == 0) else { return false };
        let Some(element) = self.elements.iter().find(|element| element.id == id) else { return false };
        let Kind::Scroll { scroll, .. } = &element.kind else { return false };
        let offset = scroll.at_offset(mouse[1] - self.panel_origin()[1] - element.rect.y, grab);
        self.state.offsets.insert(id, offset);
        true
    }
}

/// The server's `menu_button` for a menu of ours: the control and the press it was.
pub fn press(host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>, menu: &'static dyn Menu) {
    if let Some((id, click)) = widget::decode(event.context.id) {
        menu.press(host, event, id, click);
    }
}

/// `Menu::press` for a record slot (`RecordSlot`, `BCMenuUtil.handleRecordSlotClick`): the menu's
/// container slot `slot` ([`Menu::slots`] gives `None` for it, so the press comes to us) takes
/// one of what the cursor holds, and nothing else changes: Shift or an empty cursor clears it,
/// and the cursor keeps what it held. Whether the slot changed.
pub fn record(event: &mut MenuButtonEvent<'_>, slot: usize, click: Click) -> bool {
    if click.middle {
        return false;
    }
    let next = event.carried.clone().map(|mut held| {
        let _ = held.set_count(1);
        held
    }).filter(|_| !click.shift);
    let Some(place) = event.entity.items.get_mut(slot) else {
        return false;
    };
    let changed = *place != next;
    *place = next;
    changed
}
