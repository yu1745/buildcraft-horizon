//! Host-independent assembly-recipe matching. The initial implementation handles simple item
//! ingredients and strict-NBT equality; tag expansion and JSON decoding live in the host half.

/// One ingredient of an assembly recipe, with its required count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ingredient {
    Item { item: String, count: u32 },
    Tag { tag: String, count: u32, members: Vec<String> },
    StrictNbt { item: String, count: u32, nbt: String, components: Option<String> },
    Any { members: Vec<Ingredient>, count: u32 },
}

impl Ingredient {
    pub fn count(&self) -> u32 {
        match self {
            Self::Item { count, .. } | Self::Tag { count, .. } | Self::StrictNbt { count, .. }
            | Self::Any { count, .. } => *count,
        }
    }
}

/// The result of an assembly recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultSpec {
    pub item: String,
    pub count: u32,
    pub nbt: Option<String>,
}

/// A parsed assembly recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeDef {
    pub id: String,
    pub energy: i64,
    pub ingredients: Vec<Ingredient>,
    pub result: ResultSpec,
}

/// A slot's contents as the pure matcher sees them. `nbt` is the canonical text of the stack's
/// component patch (including damage), empty for a stack with no patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackView {
    pub item: String,
    pub count: u32,
    pub nbt: Option<String>,
}

/// Whether `stack` satisfies one ingredient definition. The stack count is checked by the
/// caller, as BCCE's `IngredientStack` does.
pub fn matches_ingredient(ingredient: &Ingredient, stack: &StackView) -> bool {
    match ingredient {
        Ingredient::Item { item, .. } => *item == stack.item,
        Ingredient::Tag { members, .. } => members.iter().any(|member| member == &stack.item),
        Ingredient::StrictNbt { item, components, .. } => {
            *item == stack.item && stack.nbt.as_deref() == components.as_deref()
        }
        Ingredient::Any { members, .. } => members.iter().any(|member| matches_ingredient(member, stack)),
    }
}

/// `AssemblyRecipe.getOutputs`: every ingredient must fit in a *single* input slot.
pub fn possible_in_slots(recipe: &RecipeDef, slots: &[Option<StackView>]) -> bool {
    recipe.ingredients.iter().all(|ingredient| {
        slots.iter().flatten().any(|stack| {
            stack.count >= ingredient.count() && matches_ingredient(ingredient, stack)
        })
    })
}

/// `TileLaserTableBase.extract(inv, ingredients, simulate, precise)`: ingredients may consume
/// across slots and several definitions may consume one slot; `precise` requires no leftovers.
pub fn consume(recipe: &RecipeDef, slots: &mut [Option<StackView>], simulate: bool, precise: bool) -> bool {
    let mut working = slots.to_vec();
    for ingredient in &recipe.ingredients {
        let mut remaining = ingredient.count();
        for slot in working.iter_mut() {
            if remaining == 0 {
                break;
            }
            let Some(stack) = slot.as_mut() else { continue };
            if !matches_ingredient(ingredient, stack) {
                continue;
            }
            let spend = remaining.min(stack.count);
            remaining -= spend;
            stack.count -= spend;
            if stack.count == 0 {
                *slot = None;
            }
        }
        if remaining != 0 {
            return false;
        }
    }
    if precise && working.iter().flatten().next().is_some() {
        return false;
    }
    if !simulate {
        slots.clone_from_slice(&working);
    }
    true
}

