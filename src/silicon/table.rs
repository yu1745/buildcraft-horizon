//! Pure assembly-table recipe state machine: discovery, ordering, saving/activation transitions,
//! round-robin and paging.

use super::recipe::{RecipeDef, StackView, consume, possible_in_slots};

/// `EnumAssemblyRecipeState`, in BCCE's ordinal order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecipeState {
    Possible = 0,
    Saved = 1,
    SavedEnough = 2,
    SavedEnoughActive = 3,
}

impl RecipeState {
    pub fn from_ordinal(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Possible),
            1 => Some(Self::Saved),
            2 => Some(Self::SavedEnough),
            3 => Some(Self::SavedEnoughActive),
            _ => None,
        }
    }
}

/// One discovered recipe instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub recipe: RecipeDef,
    pub state: RecipeState,
}

/// `AssemblyInstruction.compareTo`: recipe id, output item id, count, then component text.
pub fn instruction_key(recipe: &RecipeDef) -> (&str, &str, u32, &str) {
    (
        &recipe.id,
        &recipe.result.item,
        recipe.result.count,
        recipe.result.nbt.as_deref().unwrap_or(""),
    )
}

fn sort_entries(entries: &mut [Instruction]) {
    entries.sort_by(|a, b| instruction_key(&a.recipe).cmp(&instruction_key(&b.recipe)));
}

/// The assembly table's ordered recipe states.
#[derive(Clone, Debug, Default)]
pub struct TableState {
    pub entries: Vec<Instruction>,
}

impl TableState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reload(&mut self, recipes: &[RecipeDef], dynamic_id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain_mut(|entry| {
            if entry.recipe.id == dynamic_id {
                return true;
            }
            let Some(current) = recipes.iter().find(|recipe| {
                recipe.id == entry.recipe.id && recipe.result == entry.recipe.result
            }) else {
                return false;
            };
            entry.recipe = current.clone();
            true
        });
        self.entries.len() != before
    }

    /// The first recipe state with the same recipe id and output as an instruction.
    pub fn position(&self, recipe: &RecipeDef) -> Option<usize> {
        self.entries.iter().position(|entry| {
            entry.recipe.id == recipe.id && entry.recipe.result == recipe.result
        })
    }

    /// `TileAssemblyTable.updateRecipes`, discovery part. Returns whether the set changed.
    pub fn discover(&mut self, recipes: &[RecipeDef], slots: &[Option<StackView>]) -> bool {
        let before = self.entries.len();
        for recipe in recipes {
            if self.position(recipe).is_some() || !possible_in_slots(recipe, slots) {
                continue;
            }
            self.entries.push(Instruction { recipe: recipe.clone(), state: RecipeState::Possible });
        }
        let changed = self.entries.len() != before;
        if changed {
            sort_entries(&mut self.entries);
        }
        changed
    }

    /// The state-check part. `force` is BCCE's `checkAll`; when false, non-possible entries keep
    /// their state unless they are already downgraded.
    pub fn refresh(&mut self, slots: &[Option<StackView>], force: bool) -> bool {
        let mut changed = false;
        let mut find_active = false;
        let mut kept = Vec::with_capacity(self.entries.len());
        for mut entry in self.entries.drain(..) {
            let previous = entry.state;
            let enough = if force || entry.state == RecipeState::Possible {
                consume(&entry.recipe, &mut slots.to_vec(), true, false)
            } else {
                entry.state != RecipeState::Saved
            };
            match entry.state {
                RecipeState::Possible => {
                    if !enough {
                        changed = true;
                        continue;
                    }
                }
                RecipeState::Saved => {
                    if enough {
                        entry.state = RecipeState::SavedEnough;
                    }
                }
                RecipeState::SavedEnough | RecipeState::SavedEnoughActive => {
                    if !enough {
                        entry.state = RecipeState::Saved;
                    }
                }
            }
            if entry.state == RecipeState::SavedEnoughActive {
                find_active = true;
            }
            if entry.state != previous {
                changed = true;
            }
            kept.push(entry);
        }
        self.entries = kept;
        if !find_active {
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.state == RecipeState::SavedEnough) {
                entry.state = RecipeState::SavedEnoughActive;
                changed = true;
            }
        }
        if changed {
            sort_entries(&mut self.entries);
        }
        changed
    }

    pub fn active(&self) -> Option<&Instruction> {
        self.entries.iter().find(|entry| entry.state == RecipeState::SavedEnoughActive)
    }

    pub fn target(&self) -> i64 {
        self.active().map_or(0, |entry| {
            let base = entry.recipe.energy;
            let multiplier = crate::config::get().assembly_cost;
            if base <= 0 || multiplier == 1.0 { base } else { ((base as f64 * multiplier).round() as i64).max(1) }
        })
    }

    /// `activateNextRecipe`: after a craft, rotate from the active entry to the next available.
    pub fn activate_next(&mut self) -> bool {
        let available: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry.state, RecipeState::SavedEnough | RecipeState::SavedEnoughActive))
            .map(|(index, _)| index)
            .collect();
        if available.len() <= 1 {
            return false;
        }
        let active_slot = available.iter().position(|index| self.entries[*index].state == RecipeState::SavedEnoughActive);
        if let Some(active_slot) = active_slot {
            let current = available[active_slot];
            self.entries[current].state = RecipeState::SavedEnough;
            let next = available[(active_slot + 1) % available.len()];
            self.entries[next].state = RecipeState::SavedEnoughActive;
            true
        } else {
            false
        }
    }

    /// `TileAssemblyTable` lets the user toggle a discovered recipe's save state.
    pub fn toggle_saved(&mut self, recipe_id: &str) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.recipe.id == recipe_id) else {
            return false;
        };
        entry.state = if entry.state == RecipeState::Possible {
            RecipeState::Saved
        } else {
            RecipeState::Possible
        };
        true
    }
}
