//! The statement controls of `lib/gui/statement`: a statement slot, a parameter slot, the source
//! lists either side of a gate, the value popup and the drag. The framework's controls are
//! immediate: these draw through [`crate::gui::frame::Ui`], register what the press and release
//! hooks need, and hand a chosen value to `crate::statement::wire`.
//!
//! BCCE's `misc_slots.png`: an 18×18 frame at (0,0), the blocked overlay at (18,0), the "not set"
//! question mark at (36,0), the six side-coloured frames from (0,18) down, and a 36×36
//! nine-sliced selection box at (18,18) sliced 8/8 by 28/28/36.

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

pub fn draw_icon(draw: &mut dyn mod_api::DrawContext, name: &str, rect: [f32; 4], tint: Option<u32>) {
    if name == crate::statement::core::REDSTONE_OUTPUT_ICON {
        draw.sprite("block/redstone_torch", [0.0, 0.0, 16.0, 16.0], rect, tint);
        let [x, y, _, _] = rect;
        let color = tint.unwrap_or(u32::MAX) & 0xff_ff_d1_68;
        draw.fill([x + 9.0, y + 9.0, 5.0, 1.0], color);
        draw.fill([x + 12.0, y + 8.0, 1.0, 3.0], color);
    } else {
        draw.sprite(name, [0.0, 0.0, 16.0, 16.0], rect, tint);
    }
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

impl Popup {
    /// The choice at `at`, skipping the empty cell BCCE puts at `OFFSET_HOVER[0]`.
    pub fn choice_at(&self, at: [f32; 2]) -> Option<&Choice> {
        self.choices.iter().find(|(rect, choice)| rect.contains(at) && !choice.is_placeholder()).map(|(_, choice)| choice)
    }
}

impl Choice {
    /// The leading empty cell of a non-ordered statement popup: it holds a place in
    /// `OFFSET_HOVER` but is neither drawn nor selectable.
    pub fn is_placeholder(&self) -> bool {
        matches!(self, Self::Statement(None))
    }
}

/// What is being dragged: BCCE's `GuiElementStatementDrag`.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    Statement(Option<Wrapper>),
    Param(Option<Parameter>),
}

/// `GuiElementStatement.SLOT_COLOUR`, with `ICON_SLOT_BLOCKED` drawn over it for a blocked slot.
pub fn slot(ui: &mut Ui<'_>, rect: Rect, blocked: bool) {
    ui.sprite(rect, SHEET, [0.0, 0.0, 18.0, 18.0]);
    if blocked {
        ui.sprite(rect, SHEET, [18.0, 0.0, 18.0, 18.0]);
    }
}

/// `GuiElementStatementSource.drawGuiSlot`: the slot and the statement's icon.
pub fn draw_statement(ui: &mut Ui<'_>, rect: Rect, statement: Option<Wrapper>) {
    let row = match statement {
        Some(wrapper) if wrapper.part < core::CENTER => (1.0 + f32::from(wrapper.part)) * 18.0,
        _ => 0.0,
    };
    ui.sprite(rect, SHEET, [0.0, row, 18.0, 18.0]);
    if let Some(wrapper) = statement {
        ui.statement_icon(Rect::new(rect.x + 1.0, rect.y + 1.0, 16.0, 16.0), wrapper.statement.icon());
    }
}

/// `ParameterRenderer`: the slot, then what the parameter's draw type asks (sprite, item stack,
/// a question mark for an empty exact stack).
pub fn draw_param(ui: &mut Ui<'_>, rect: Rect, param: Option<&Parameter>) {
    slot(ui, rect, false);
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
    draw_box(ui, box_rect);
    for (rect, choice) in &popup.choices {
        if choice.is_placeholder() {
            continue;
        }
        match choice {
            Choice::Statement(statement) => draw_statement(ui, *rect, *statement),
            Choice::Param(param) => draw_param(ui, *rect, param.as_ref()),
        }
        ui.register_choice(popup.target, *rect, choice.clone());
    }
}

/// BCCE's `SELECTION_HOVER`: a 36×36 sprite sliced 8/8 by 28/28 over destination `rect`.
pub fn draw_box(ui: &mut Ui<'_>, rect: Rect) {
    let x = [rect.x, rect.x + 8.0, rect.right() - 8.0, rect.right()];
    let y = [rect.y, rect.y + 8.0, rect.bottom() - 8.0, rect.bottom()];
    let u = [18.0, 26.0, 46.0, 54.0];
    let v = [18.0, 26.0, 46.0, 54.0];
    for row in 0..3 {
        for column in 0..3 {
            ui.sprite(
                Rect::new(x[column], y[row], x[column + 1] - x[column], y[row + 1] - y[row]),
                SHEET,
                [u[column], v[row], u[column + 1] - u[column], v[row + 1] - v[row]],
            );
        }
    }
}

/// A source list's cell ids start here in the menu's numbering; the menu gives a base with room
/// for the list it draws.
pub fn source_ids(base: Id, count: usize) -> Vec<Id> {
    (0..count).map(|index| Id(base.0 + index as u16)).collect()
}
