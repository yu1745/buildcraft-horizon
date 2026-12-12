//! The host side of the crafting workbench: the engine's own recipe matcher behind the pure
//! module's Recipes, so a machine asks the game what a grid makes and what is left of it.

use std::cell::{Cell, RefCell};

use mod_api::*;

use crate::inventory::craft::{Assembled, Grid, Recipes};

/// Why the engine would not look a grid up (RecipeLookupError).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupError {
    InvalidInput,
    InvalidItem,
    InvalidRecipe,
    UnavailableLevel,
    NotMatchable,
}

impl From<RecipeLookupError> for LookupError {
    fn from(error: RecipeLookupError) -> Self {
        match error {
            RecipeLookupError::InvalidInput => Self::InvalidInput,
            RecipeLookupError::InvalidItem => Self::InvalidItem,
            RecipeLookupError::InvalidRecipe => Self::InvalidRecipe,
            RecipeLookupError::UnavailableLevel => Self::UnavailableLevel,
            RecipeLookupError::NotMatchable => Self::NotMatchable,
            // A refusal this build does not know: it is not a grid that matched nothing.
            _ => Self::InvalidInput,
        }
    }
}

/// LevelRef::recipe_for for a crafting grid of width by height cells in row-major order: the
/// recipe that matches it, what it makes and what is left of the inputs, in trimmed-grid order.
/// Nothing is consumed. A grid with nothing in it makes nothing.
pub fn for_grid(
    host: &dyn Host,
    level: LevelRef,
    width: u32,
    height: u32,
    cells: Vec<Option<ItemStack>>,
) -> Result<Option<Assembled<ItemStack>>, LookupError> {
    if cells.iter().all(Option::is_none) {
        return Ok(None);
    }
    let kind = Identifier::from_parts("minecraft", "crafting").map_err(|_| LookupError::InvalidInput)?;
    let input = RecipeInput::Crafting { width, height, slots: cells };
    let found = level.recipe_for(host, &kind, &input).map_err(LookupError::from)?;
    Ok(found.map(|found| Assembled {
        recipe: found.recipe.to_string(),
        result: found.output,
        remainders: found.remainders,
    }))
}

/// The engine as the workbench's recipes.
///
/// LevelRef::recipe_for matches a grid against every crafting recipe in force and names the
/// first one that fits, so a blueprint that several recipes match has only that one here: the
/// workbench counts one match and selecting another is refused. Whether the recipe's ingredient
/// list is empty is not said by the lookup; both kinds are asked for exact stacks, so it answers
/// false (Ingredients).
pub struct EngineRecipes<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    memo: RefCell<Option<(Grid<ItemStack>, Option<Assembled<ItemStack>>)>>,
    lookups: Cell<u32>,
}

impl<'a> EngineRecipes<'a> {
    pub fn new(host: &'a dyn Host, level: LevelRef) -> Self {
        Self { host, level, memo: RefCell::new(None), lookups: Cell::new(0) }
    }

    /// How many times the engine was asked; a rebuild asks it once for the blueprint.
    pub fn lookups(&self) -> u32 {
        self.lookups.get()
    }

    /// The engine's answer for a trimmed grid, kept for as long as the grid stays the same.
    fn lookup(&self, grid: &Grid<ItemStack>) -> Option<Assembled<ItemStack>> {
        if grid.is_empty() {
            return None;
        }
        {
            let memo = self.memo.borrow();
            if let Some((held, answer)) = memo.as_ref() {
                if held == grid {
                    return answer.clone();
                }
            }
        }
        self.lookups.set(self.lookups.get() + 1);
        let answer = for_grid(self.host, self.level, grid.width as u32, grid.height as u32, grid.cells.clone())
            .ok()
            .flatten();
        *self.memo.borrow_mut() = Some((grid.clone(), answer.clone()));
        answer
    }
}

impl Recipes<ItemStack> for EngineRecipes<'_> {
    fn matching(&self, grid: &Grid<ItemStack>) -> Vec<String> {
        self.lookup(grid).map(|found| vec![found.recipe]).unwrap_or_default()
    }

    fn assemble(&self, id: &str, grid: &Grid<ItemStack>) -> Option<Assembled<ItemStack>> {
        self.lookup(grid).filter(|found| found.recipe == id)
    }
}
