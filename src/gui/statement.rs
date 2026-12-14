//! The statement controls of `lib/gui/statement`: a statement slot, a parameter slot, the source
//! lists either side of a gate, the value popup and the drag. The framework's controls are
//! immediate: these draw through [`crate::gui::frame::Ui`], register what the press and release
//! hooks need, and hand a chosen value to `crate::statement::wire`.
//!
//! BCCE's `misc_slots.png`: an 18×18 frame at (0,0), the blocked frame at (18,0), the "not set"
//! question mark at (36,0), and a 36×36 nine-sliced hover box at (18,18) sliced 8/8 by 28/28/36.

use crate::gui::frame::Ui;
use crate::gui::pos::Rect;
use crate::gui::widget::Id;
use crate::statement::core::{self, DrawType, Parameter, Wrapper};

pub const SHEET: &str = "buildcraftlib:gui/misc_slots";
pub const SLOT: Id = Id(0);

/// What a statement slot or a parameter slot currently is.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Statement(Option<Wrapper>),
    Param(Option<Parameter>),
}

/// One choice of a popup.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Statement(Option<Wrapper>),
    Param(Option<Parameter>),
}

/// A popup open on a slot: its target control, the slot's rectangle, and the choices laid out
/// around it.
#[derive(Clone, Debug)]
pub struct Popup {
    pub target: Id,
    pub rect: Rect,
    pub choices: Vec<(Rect, Choice)>,
}

/// What is being dragged: BCCE's `GuiElementStatementDrag`.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    Statement(Option<Wrapper>),
    Param(Option<Parameter>),
}

/// `GuiElementStatement.SLOT_COLOUR`: the slot frame, an opaque black padding and the light grey
/// fill BCCE's `GuiIcon` draws.
pub fn slot(ui: &mut Ui<'_>, rect: Rect, blocked: bool, hovered: bool) {
    let row = if blocked { 18.0 } else { 0.0 };
    ui.sprite(rect, SHEET, [0.0, row, 18.0, 18.0]);
    if hovered && !blocked {
        ui.sprite(rect, SHEET, [18.0, 18.0, 18.0, 18.0]);
    }
}

/// `GuiElementStatementSource.drawGuiSlot`: the slot and the statement's icon.
pub fn draw_statement(ui: &mut Ui<'_>, rect: Rect, statement: Option<Wrapper>, hovered: bool) {
    slot(ui, rect, false, hovered);
    if let Some(wrapper) = statement {
        ui.icon(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), wrapper.statement.icon());
    }
}

/// `ParameterRenderer`: the slot, then what the parameter's draw type asks (sprite, item stack,
/// a question mark for an empty exact stack).
pub fn draw_param(ui: &mut Ui<'_>, rect: Rect, param: Option<&Parameter>, hovered: bool) {
    slot(ui, rect, false, hovered);
    let Some(param) = param else { return };
    let draw = param.draw_type();
    let mut sprite_first = true;
    let mut question = false;
    match draw {
        DrawType::SpriteOnly => question = false,
        DrawType::StackOnly => sprite_first = false,
        DrawType::StackOnlyOrQuestionMark => {
            sprite_first = false;
            question = true;
        }
        DrawType::SpriteStack => {}
        DrawType::SpriteStackOrQuestionMark => question = true,
        DrawType::StackSprite | DrawType::StackOrQuestionMarkThenSprite => sprite_first = false,
    }
    let stack = param.item_stack().and_then(|stack| stack_of(ui, &stack));
    let sprite = param.sprite();
    let draw_sprite = |ui: &mut Ui<'_>| {
        if let Some(sprite) = &sprite {
            ui.icon(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), sprite);
        }
    };
    if sprite_first {
        draw_sprite(ui);
    }
    if let Some(stack) = stack {
        ui.item(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), &stack);
    } else if question {
        ui.sprite(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), SHEET, [36.0, 0.0, 16.0, 16.0]);
    }
    if !sprite_first {
        draw_sprite(ui);
    }
}

fn stack_of(ui: &Ui<'_>, stack: &core::StackParam) -> Option<mod_api::ItemStack> {
    let tag = crate::statement::host::to_tag(&stack.0);
    let mod_api::Tag::Compound(map) = tag else { return None };
    mod_api::ItemStack::from_nbt(ui.host(), &map)
}

/// The popup's choice rectangles: BCCE's `OFFSET_HOVER`, 18-pixel cells around the target.
pub fn popup_rects(rect: Rect, count: usize) -> Vec<Rect> {
    const OFFSETS: [[f32; 2]; 25] = [
        [0.0, 0.0],
        [-1.0, -1.0], [0.0, -1.0], [1.0, -1.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [-1.0, 1.0], [-1.0, 0.0],
        [-2.0, -2.0], [-1.0, -2.0], [0.0, -2.0], [1.0, -2.0], [2.0, -2.0], [2.0, -1.0], [2.0, 0.0], [2.0, 1.0],
        [2.0, 2.0], [1.0, 2.0], [0.0, 2.0], [-1.0, 2.0], [-2.0, 2.0], [-2.0, 1.0], [-2.0, 0.0], [-2.0, -1.0],
    ];
    OFFSETS[..count.min(OFFSETS.len())]
        .iter()
        // `GuiElementStatementVariant.create`: the cells start one slot down and right of the
        // target, then take `OFFSET_HOVER`'s steps.
        .map(|[x, y]| Rect::new(rect.x + 18.0 + x * 18.0, rect.y + 18.0 + y * 18.0, 18.0, 18.0))
        .collect()
}

/// `GuiElementStatementVariant.create`: the hover box around the popup's cells.
pub fn popup_box(rect: Rect, count: usize) -> Rect {
    let sub = if count > 9 { 36.0 } else { 18.0 };
    let add = if count > 9 { 54.0 } else { 18.0 };
    Rect::new(rect.x - sub - 4.0, rect.y - sub - 4.0, add + 8.0 + 36.0, add + 8.0 + 36.0)
}

/// Draws the popup of `target` if it is open, and registers its choices for the press hook.
pub fn draw_popup(ui: &mut Ui<'_>, popup: &Popup) {
    let box_rect = popup_box(popup.rect, popup.choices.len());
    ui.fill(box_rect, 0xdd_20_20_20);
    ui.sprite(box_rect, SHEET, [18.0, 18.0, 36.0, 36.0]);
    for (rect, choice) in &popup.choices {
        match choice {
            Choice::Statement(statement) => draw_statement(ui, *rect, *statement, rect.contains(ui.mouse())),
            Choice::Param(param) => draw_param(ui, *rect, param.as_ref(), rect.contains(ui.mouse())),
        }
        ui.register_choice(popup.target, *rect, choice.clone());
    }
}

/// A source list's cell ids start here in the menu's numbering; the menu gives a base with room
/// for the list it draws.
pub fn source_ids(base: Id, count: usize) -> Vec<Id> {
    (0..count).map(|index| Id(base.0 + index as u16)).collect()
}
