//! BCCE's WorkbenchCrafting (lib/tile/craft) apart from the game: the grid a blueprint is matched
//! as, the exact stacks a craft needs, the four steps of a craft, the recipe a blueprint selects,
//! and the recipe blacklist. No Horizon type is named here; craft_host answers Recipes from the
//! engine's own matcher.
//!
//! The workbench is the logic of the automatic workbench and the advanced crafting table; the
//! machine that holds it (its block, its menu, its tick) is package 16's. It is given three
//! inventories that it does not own: the blueprint (a ghost grid), the materials and the result.
//! Its own grid is transient: what a craft put there and could not hand back.

use std::collections::{BTreeMap, BTreeSet};

use crate::inventory::filter::ArrayStack;
use crate::inventory::stack::{Key, Stack};
use crate::inventory::transactor::Transactor;

/// A grid as the recipe matcher sees it (CraftingInput): the empty rows and columns cut away.
/// origin is where the trimmed region starts in the physical grid, so a trimmed slot can be found
/// again.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid<S> {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Option<S>>,
    pub origin: (usize, usize),
}

impl<S: Clone> Grid<S> {
    /// CraftingInput.of: cut the empty rows and columns off a width by height grid in row-major
    /// order. A grid with nothing in it comes out empty (0 by 0).
    pub fn trim(width: usize, height: usize, cells: &[Option<S>]) -> Self {
        let mut bounds: Option<(usize, usize, usize, usize)> = None;
        for y in 0..height {
            for x in 0..width {
                if cells.get(y * width + x).is_some_and(Option::is_some) {
                    bounds = Some(match bounds {
                        None => (x, y, x, y),
                        Some((min_x, min_y, max_x, max_y)) => {
                            (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
                        }
                    });
                }
            }
        }
        let Some((min_x, min_y, max_x, max_y)) = bounds else {
            return Self { width: 0, height: 0, cells: Vec::new(), origin: (0, 0) };
        };
        let (trimmed_width, trimmed_height) = (max_x - min_x + 1, max_y - min_y + 1);
        let cells = (0..trimmed_height)
            .flat_map(|y| (0..trimmed_width).map(move |x| (x, y)))
            .map(|(x, y)| cells[(min_y + y) * width + min_x + x].clone())
            .collect();
        Self { width: trimmed_width, height: trimmed_height, cells, origin: (min_x, min_y) }
    }

    /// Whether the grid holds nothing.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// The physical slot of trimmed slot index in a grid width wide.
    pub fn slot_of(&self, width: usize, index: usize) -> usize {
        (self.origin.1 + index / self.width) * width + self.origin.0 + index % self.width
    }
}


/// RecipeBlacklist: the recipes a machine may not make, and the generation that tells a workbench
/// to look again. A ban is never lifted by a failed reload (merge_fail_closed); only a publish
/// replaces the whole table.
#[derive(Clone, Debug, Default)]
pub struct Blacklist {
    generation: u64,
    denied: BTreeMap<String, BTreeSet<String>>,
}

impl Blacklist {
    /// The generation of the table in force; it goes up with every publish and merge.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// isDenied(machine, recipe).
    pub fn is_denied(&self, machine: &str, recipe: &str) -> bool {
        self.denied.get(machine).is_some_and(|ids| ids.contains(recipe))
    }

    /// publish: the table a successful reload published, which replaces the one in force.
    pub fn publish(&mut self, denied: BTreeMap<String, BTreeSet<String>>) {
        self.generation += 1;
        self.denied = denied;
    }

    /// mergeFailClosed: on an otherwise failed reload, keep every ban in force and add the newly
    /// discovered ones.
    pub fn merge_fail_closed(&mut self, additional: BTreeMap<String, BTreeSet<String>>) {
        for (machine, ids) in additional {
            self.denied.entry(machine).or_default().extend(ids);
        }
        self.generation += 1;
    }
}

/// What a recipe makes of a grid: its id, its result, and what is left of the inputs in
/// trimmed-grid order (getRemainingItems).
#[derive(Clone, Debug, PartialEq)]
pub struct Assembled<S> {
    pub recipe: String,
    pub result: S,
    pub remainders: Vec<Option<S>>,
}

/// The recipes in force, as the workbench asks for them.
pub trait Recipes<S: Stack> {
    /// The ids of the crafting recipes that match grid, in the game's order.
    fn matching(&self, grid: &Grid<S>) -> Vec<String>;

    /// What recipe id makes of grid; none when it does not match it.
    fn assemble(&self, id: &str, grid: &Grid<S>) -> Option<Assembled<S>>;

    /// getResultItem: what recipe id makes, as a machine shows it before it crafts. The engine
    /// can only say what the grid assembles, so the grid is asked for.
    fn assumed(&self, id: &str, grid: &Grid<S>) -> Option<S> {
        self.assemble(id, grid).map(|assembled| assembled.result)
    }

    /// Whether the recipe's ingredient list is empty (EnumRecipeType.EXACT_STACKS).
    fn is_exact(&self, _id: &str) -> bool {
        false
    }
}

/// EnumRecipeType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeType {
    Ingredients,
    ExactStacks,
}

/// hasExactStacks' first half: what the blueprint asks for, each kind as one item with its
/// components (ItemStackKey with the count set to one) and how many of it.
pub fn required_stacks<S: Stack>(width: usize, height: usize, blueprint: &[Option<S>]) -> Vec<(Key<S>, u32)> {
    let mut required: Vec<(Key<S>, u32)> = Vec::new();
    for slot in 0..width * height {
        let Some(wanted) = blueprint.get(slot).and_then(Option::as_ref) else { continue };
        let key = Key::single(wanted.clone());
        match required.iter_mut().find(|(held, _)| *held == key) {
            Some((_, count)) => *count += wanted.count(),
            None => required.push((key, wanted.count())),
        }
    }
    required
}

/// hasExactStacks: whether the materials hold every kind the blueprint asks for, and all of each.
/// It asks by simulating, so it writes nothing.
pub fn has_exact_stacks<S: Stack>(
    width: usize,
    height: usize,
    blueprint: &[Option<S>],
    materials: &mut dyn Transactor<S>,
) -> bool {
    let required = required_stacks(width, height, blueprint);
    for (key, count) in &required {
        let filter = ArrayStack::new(vec![Some(key.stack().clone())]);
        match materials.extract(&filter, *count, *count, true) {
            Some(found) if found.count() == *count => {}
            _ => return false,
        }
    }
    !required.is_empty()
}

fn take_one<S: Stack>(slot: &mut Option<S>) {
    *slot = slot.as_ref().and_then(|stack| stack.with_count(stack.count().saturating_sub(1)));
}

/// WorkbenchCrafting: what a blueprint selects, whether it can be made, and the craft itself.
/// The blueprint, the materials and the result are the machine's own inventories, given to every
/// call; the workbench keeps only the recipe it has selected and the transient grid.
pub struct Workbench<S: Stack> {
    width: usize,
    height: usize,
    machine: &'static str,
    grid: Vec<Option<S>>,
    blueprint_dirty: bool,
    last_blacklist_generation: Option<u64>,
    materials_dirty: bool,
    cached_has_requirements: bool,
    matching: Vec<String>,
    selected: Option<String>,
    selected_index: Option<usize>,
    assumed_result: Option<S>,
    recipe_type: Option<RecipeType>,
}

impl<S: Stack> Workbench<S> {
    /// A workbench of a width by height grid for the machine named as the blacklist names it
    /// ("auto_workbench" or "advanced_crafting_table").
    pub fn new(width: usize, height: usize, machine: &'static str) -> Self {
        Self {
            width,
            height,
            machine,
            grid: vec![None; width * height],
            blueprint_dirty: true,
            last_blacklist_generation: None,
            materials_dirty: true,
            cached_has_requirements: false,
            matching: Vec::new(),
            selected: None,
            selected_index: None,
            assumed_result: None,
            recipe_type: None,
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn machine(&self) -> &'static str {
        self.machine
    }

    /// The transient grid: what a craft left there because the materials could not take it back.
    pub fn grid(&self) -> &[Option<S>] {
        &self.grid
    }

    /// The transient grid, for a machine that puts back or drops what is in it.
    pub fn grid_mut(&mut self) -> &mut [Option<S>] {
        &mut self.grid
    }

    /// The ids of the recipes the blueprint matches, in the game's order.
    pub fn matching(&self) -> &[String] {
        &self.matching
    }

    pub fn matching_count(&self) -> usize {
        self.matching.len()
    }

    /// The selected recipe's id (selectedRecipeId).
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// getSelectedRecipeIndex; none when no recipe is selected.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    /// getAssumedResult.
    pub fn assumed_result(&self) -> Option<&S> {
        self.assumed_result.as_ref()
    }

    pub fn recipe_type(&self) -> Option<RecipeType> {
        self.recipe_type
    }

    /// Whether the blueprint has changed and the recipes have not been looked up again.
    pub fn blueprint_dirty(&self) -> bool {
        self.blueprint_dirty
    }

    /// onInventoryChange(invBlueprint).
    pub fn blueprint_changed(&mut self) {
        self.blueprint_dirty = true;
    }

    /// onInventoryChange(invMaterials).
    pub fn materials_changed(&mut self) {
        self.materials_dirty = true;
    }

    /// writeSelection: the selected recipe's id, for the machine to save.
    pub fn write_selection(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// readSelection: the recipe the machine saved; the recipes are looked up again.
    pub fn read_selection(&mut self, id: Option<&str>) {
        self.selected = id.map(str::to_owned);
        self.selected_index = None;
        self.blueprint_dirty = true;
    }

    /// tick: looks the recipes up again when the blueprint or the blacklist changed. True when
    /// anything changed.
    pub fn tick<R: Recipes<S> + ?Sized>(&mut self, recipes: &R, blueprint: &[Option<S>], blacklist: &Blacklist) -> bool {
        if self.last_blacklist_generation != Some(blacklist.generation()) {
            self.last_blacklist_generation = Some(blacklist.generation());
            self.blueprint_dirty = true;
        }
        if self.blueprint_dirty {
            self.rebuild(recipes, blueprint, blacklist);
            self.blueprint_dirty = false;
            return true;
        }
        false
    }

    fn rebuild<R: Recipes<S> + ?Sized>(&mut self, recipes: &R, blueprint: &[Option<S>], blacklist: &Blacklist) {
        let grid = Grid::trim(self.width, self.height, blueprint);
        self.matching =
            recipes.matching(&grid).into_iter().filter(|id| !blacklist.is_denied(self.machine, id)).collect();
        if self.matching.is_empty() {
            self.selected = None;
            self.selected_index = None;
            self.assumed_result = None;
            self.recipe_type = None;
            self.cached_has_requirements = false;
            return;
        }
        let persisted = self.selected.as_ref().and_then(|id| self.matching.iter().position(|held| held == id));
        self.apply(recipes, persisted.unwrap_or(0), &grid);
    }

    fn apply<R: Recipes<S> + ?Sized>(&mut self, recipes: &R, index: usize, grid: &Grid<S>) {
        let id = self.matching[index].clone();
        self.selected_index = Some(index);
        self.assumed_result = recipes.assumed(&id, grid);
        self.recipe_type = Some(if recipes.is_exact(&id) { RecipeType::ExactStacks } else { RecipeType::Ingredients });
        self.selected = Some(id);
        self.materials_dirty = true;
    }

    /// selectRecipe(delta): the next (or, for a negative delta, the previous) recipe the blueprint
    /// matches, wrapping around. False when there is nothing to choose from.
    pub fn select_recipe<R: Recipes<S> + ?Sized>(
        &mut self,
        delta: i64,
        recipes: &R,
        blueprint: &[Option<S>],
    ) -> bool {
        if self.matching.len() <= 1 || delta == 0 {
            return false;
        }
        let base = self.selected_index.unwrap_or(0) as i64;
        let next = (base + delta).rem_euclid(self.matching.len() as i64) as usize;
        if next as i64 == base {
            return false;
        }
        let grid = Grid::trim(self.width, self.height, blueprint);
        self.apply(recipes, next, &grid);
        true
    }

    /// canCraft: whether craft might make the selected recipe. It asks the result by simulating,
    /// and the materials through has_exact_stacks, which it remembers until they change.
    pub fn can_craft(
        &mut self,
        blueprint: &[Option<S>],
        materials: &mut dyn Transactor<S>,
        result: &mut dyn Transactor<S>,
    ) -> bool {
        if self.selected.is_none() || self.blueprint_dirty {
            return false;
        }
        if let Some(assumed) = &self.assumed_result {
            if !result.can_fully_accept(assumed) {
                return false;
            }
        }
        if self.materials_dirty {
            self.materials_dirty = false;
            self.cached_has_requirements = has_exact_stacks(self.width, self.height, blueprint, materials);
        }
        self.cached_has_requirements
    }

    /// craft: makes one of the selected recipe from the materials into the result. It takes one
    /// item of every blueprint slot, lets the recipe assemble the grid, puts what is left of the
    /// inputs back into the materials, and hands what neither the result nor the materials can
    /// take to spill. False, with nothing taken, when it could not.
    pub fn craft<R: Recipes<S> + ?Sized>(
        &mut self,
        recipes: &R,
        blueprint: &[Option<S>],
        materials: &mut dyn Transactor<S>,
        result: &mut dyn Transactor<S>,
        spill: &mut dyn FnMut(S),
    ) -> bool {
        if self.blueprint_dirty {
            return false;
        }
        let Some(id) = self.selected.clone() else { return false };
        let slots = self.width * self.height;

        // Step 1: whatever an interrupted craft left in the grid goes back to the materials first.
        if !self.clear_inventory(materials, spill) {
            return false;
        }

        // Step 2: one exact item of every blueprint slot, into the grid.
        for slot in 0..slots {
            let Some(wanted) = blueprint.get(slot).and_then(Option::as_ref) else { continue };
            let filter = ArrayStack::new(vec![Some(wanted.clone())]);
            match materials.extract(&filter, 1, 1, false) {
                Some(stack) => self.grid[slot] = Some(stack),
                None => {
                    self.clear_inventory(materials, spill);
                    return false;
                }
            }
        }

        // Step 3: the recipe's own match and assembly of what is in the grid.
        let trimmed = Grid::trim(self.width, self.height, &self.grid);
        let Some(assembled) = recipes.assemble(&id, &trimmed) else {
            self.clear_inventory(materials, spill);
            return false;
        };
        if let Some(leftover) = result.insert(assembled.result, false, false) {
            spill(leftover);
        }
        for (index, remaining) in assembled.remainders.iter().enumerate() {
            if index >= trimmed.cells.len() {
                break;
            }
            let slot = trimmed.slot_of(self.width, index);
            if self.grid[slot].is_some() {
                take_one(&mut self.grid[slot]);
            }
            if let Some(remaining) = remaining {
                if let Some(leftover) = materials.insert(remaining.clone(), false, false) {
                    spill(leftover);
                }
            }
        }

        // Step 4: what is still in the grid goes back to the materials.
        for slot in 0..slots {
            if let Some(stack) = self.grid[slot].take() {
                if let Some(leftover) = materials.insert(stack, false, false) {
                    spill(leftover);
                }
            }
        }
        true
    }

    /// clearInventory: the grid's stacks go back to the materials. False when one could not go
    /// back; what did not go is left in the grid.
    fn clear_inventory(&mut self, materials: &mut dyn Transactor<S>, spill: &mut dyn FnMut(S)) -> bool {
        for slot in 0..self.grid.len() {
            let Some(stack) = self.grid[slot].clone() else { continue };
            let leftover = materials.insert(stack.clone(), false, false);
            let left = leftover.as_ref().map_or(0, Stack::count);
            self.grid[slot] = stack.with_count(left);
            if let Some(leftover) = leftover {
                spill(leftover);
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::handler::Simple;
    use crate::inventory::stack::fixture::TestStack;
    use crate::inventory::transactor::Inv;

    const LOG: u16 = 1;
    const PLANKS: u16 = 2;
    const STICK: u16 = 3;
    const COAL: u16 = 4;
    const TORCH: u16 = 5;
    const WATER: u16 = 6;
    const BUCKET: u16 = 7;
    const SOUP: u16 = 8;

    fn max(stack: &TestStack) -> u32 {
        stack.max
    }

    enum Shape {
        Shaped { width: usize, height: usize, cells: Vec<Option<u16>> },
        Shapeless(Vec<u16>),
        Anything,
    }

    struct Recipe {
        id: &'static str,
        shape: Shape,
        result: TestStack,
        exact: bool,
    }

    /// The recipes in force, as the host tests have them: shaped recipes (a transposed grid
    /// matches too, as NeoForge's do), shapeless ones, and one that takes anything.
    struct Table(Vec<Recipe>);

    fn takes(ingredient: Option<u16>, cell: Option<&TestStack>) -> bool {
        match (ingredient, cell) {
            (None, None) => true,
            (Some(id), Some(stack)) => stack.item == id,
            _ => false,
        }
    }

    impl Table {
        fn find(&self, id: &str) -> Option<&Recipe> {
            self.0.iter().find(|recipe| recipe.id == id)
        }

        fn fits(recipe: &Recipe, grid: &Grid<TestStack>) -> bool {
            match &recipe.shape {
                Shape::Anything => !grid.is_empty(),
                Shape::Shapeless(list) => {
                    let mut held: Vec<u16> = grid.cells.iter().flatten().map(|stack| stack.item).collect();
                    list.len() == held.len()
                        && list.iter().all(|id| {
                            held.iter().position(|item| item == id).is_some_and(|at| {
                                held.swap_remove(at);
                                true
                            })
                        })
                }
                Shape::Shaped { width, height, cells } => {
                    let direct = grid.width == *width
                        && grid.height == *height
                        && cells.iter().zip(&grid.cells).all(|(ingredient, cell)| takes(*ingredient, cell.as_ref()));
                    let mirrored = width != height
                        && grid.width == *height
                        && grid.height == *width
                        && (0..*width).all(|x| {
                            (0..*height).all(|y| takes(cells[y * width + x], grid.cells[x * height + y].as_ref()))
                        });
                    direct || mirrored
                }
            }
        }
    }

    /// A water bucket leaves an empty bucket, as the game leaves it.
    fn remainder_of(stack: &TestStack) -> Option<TestStack> {
        (stack.item == WATER).then(|| TestStack::new(BUCKET, 1))
    }

    impl Recipes<TestStack> for Table {
        fn matching(&self, grid: &Grid<TestStack>) -> Vec<String> {
            self.0.iter().filter(|recipe| Table::fits(recipe, grid)).map(|recipe| recipe.id.to_owned()).collect()
        }

        fn assemble(&self, id: &str, grid: &Grid<TestStack>) -> Option<Assembled<TestStack>> {
            let recipe = self.find(id)?;
            Table::fits(recipe, grid).then(|| Assembled {
                recipe: recipe.id.to_owned(),
                result: recipe.result.clone(),
                remainders: grid.cells.iter().map(|cell| cell.as_ref().and_then(remainder_of)).collect(),
            })
        }

        fn is_exact(&self, id: &str) -> bool {
            self.find(id).is_some_and(|recipe| recipe.exact)
        }
    }

    fn table() -> Table {
        Table(vec![
            Recipe { id: "planks", shape: Shape::Shapeless(vec![LOG]), result: TestStack::new(PLANKS, 4), exact: false },
            Recipe {
                id: "planks_cheap",
                shape: Shape::Shapeless(vec![LOG]),
                result: TestStack::new(PLANKS, 2),
                exact: false,
            },
            Recipe {
                id: "stick",
                shape: Shape::Shaped { width: 1, height: 2, cells: vec![Some(PLANKS), Some(PLANKS)] },
                result: TestStack::new(STICK, 4),
                exact: false,
            },
            Recipe {
                id: "torch",
                shape: Shape::Shaped { width: 1, height: 2, cells: vec![Some(COAL), Some(STICK)] },
                result: TestStack::new(TORCH, 4),
                exact: false,
            },
            Recipe {
                id: "soup",
                shape: Shape::Shapeless(vec![WATER, PLANKS]),
                result: TestStack::new(SOUP, 1),
                exact: false,
            },
        ])
    }

    fn blueprint(cells: &[(usize, TestStack)]) -> Vec<Option<TestStack>> {
        let mut cells = cells.iter().map(|(slot, stack)| (*slot, stack.clone())).collect::<Vec<_>>();
        cells.sort_by_key(|(slot, _)| *slot);
        let mut grid = vec![None; 9];
        for (slot, stack) in cells {
            grid[slot] = Some(stack);
        }
        grid
    }

    fn handler(stacks: &[Option<TestStack>]) -> Simple<TestStack> {
        let mut handler = Simple::new(stacks.len(), max);
        handler.stacks = stacks.to_vec();
        handler
    }

    fn workbench() -> Workbench<TestStack> {
        Workbench::new(3, 3, "auto_workbench")
    }

    fn total(handler: &Simple<TestStack>, item: u16) -> u32 {
        handler.stacks.iter().flatten().filter(|stack| stack.item == item).map(|stack| stack.count).sum()
    }

    fn named(handler: &Simple<TestStack>, item: u16) -> u32 {
        handler.stacks.iter().flatten().filter(|stack| stack.item == item && stack.data.is_some()).map(|stack| stack.count).sum()
    }

    fn can_craft(
        bench: &mut Workbench<TestStack>,
        plan: &[Option<TestStack>],
        materials: &mut Simple<TestStack>,
        result: &mut Simple<TestStack>,
    ) -> bool {
        bench.can_craft(plan, &mut Inv { handler: materials, backing: 1 }, &mut Inv { handler: result, backing: 2 })
    }

    fn craft(
        bench: &mut Workbench<TestStack>,
        recipes: &Table,
        plan: &[Option<TestStack>],
        materials: &mut Simple<TestStack>,
        result: &mut Simple<TestStack>,
        spilled: &mut Vec<TestStack>,
    ) -> bool {
        bench.craft(
            recipes,
            plan,
            &mut Inv { handler: materials, backing: 1 },
            &mut Inv { handler: result, backing: 2 },
            &mut |stack| spilled.push(stack),
        )
    }

    #[test]
    fn trimming_cuts_the_empty_rows_and_columns_and_finds_the_slots_again() {
        let mut cells = vec![None; 9];
        cells[5] = Some(TestStack::new(LOG, 1));
        let grid = Grid::trim(3, 3, &cells);
        assert_eq!((grid.width, grid.height, grid.origin), (1, 1, (2, 1)));
        assert_eq!(grid.cells.len(), 1);
        assert_eq!(grid.slot_of(3, 0), 5);

        let cells = blueprint(&[(0, TestStack::new(LOG, 1)), (8, TestStack::new(LOG, 1))]);
        let grid = Grid::trim(3, 3, &cells);
        assert_eq!((grid.width, grid.height, grid.origin), (3, 3, (0, 0)));
        assert_eq!(grid.slot_of(3, 4), 4);
        assert_eq!(grid.slot_of(3, 8), 8);

        let cells = blueprint(&[(4, TestStack::new(LOG, 1)), (7, TestStack::new(LOG, 1))]);
        let grid = Grid::trim(3, 3, &cells);
        assert_eq!((grid.width, grid.height, grid.origin), (1, 2, (1, 1)));
        assert_eq!(grid.cells, vec![Some(TestStack::new(LOG, 1)), Some(TestStack::new(LOG, 1))]);
        assert_eq!((grid.slot_of(3, 0), grid.slot_of(3, 1)), (4, 7));

        assert!(Grid::trim(3, 3, &[None::<TestStack>, None, None]).is_empty());
    }

    #[test]
    fn an_empty_blueprint_matches_nothing() {
        let recipes = table();
        let blacklist = Blacklist::default();
        let mut bench = workbench();
        let mut materials = handler(&[None]);
        let mut result = handler(&[None]);
        assert!(bench.tick(&recipes, &[None, None, None], &blacklist));
        assert_eq!(bench.matching_count(), 0);
        assert_eq!(bench.selected(), None);
        assert!(!bench.tick(&recipes, &[None, None, None], &blacklist));
        assert!(!can_craft(&mut bench, &[None, None, None], &mut materials, &mut result));
        assert!(!craft(&mut bench, &recipes, &[None, None, None], &mut materials, &mut result, &mut Vec::new()));
    }

    #[test]
    fn a_blueprint_selects_the_first_recipe_it_matches() {
        let plan = blueprint(&[(0, TestStack::new(LOG, 1))]);
        let mut bench = workbench();
        assert!(bench.tick(&table(), &plan, &Blacklist::default()));
        assert_eq!(bench.matching().join(","), "planks,planks_cheap");
        assert_eq!(bench.selected(), Some("planks"));
        assert_eq!(bench.selected_index(), Some(0));
        assert_eq!(bench.assumed_result(), Some(&TestStack::new(PLANKS, 4)));
        assert_eq!(bench.recipe_type(), Some(RecipeType::Ingredients));
    }

    #[test]
    fn selecting_goes_round_the_matches_and_refuses_what_cannot_change() {
        let recipes = table();
        let blacklist = Blacklist::default();
        let plan = blueprint(&[(0, TestStack::new(LOG, 1))]);
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &blacklist);
        assert!(bench.select_recipe(1, &recipes, &plan));
        assert_eq!((bench.selected(), bench.selected_index()), (Some("planks_cheap"), Some(1)));
        assert_eq!(bench.assumed_result(), Some(&TestStack::new(PLANKS, 2)));
        assert!(bench.select_recipe(1, &recipes, &plan));
        assert_eq!(bench.selected(), Some("planks"));
        assert!(bench.select_recipe(-1, &recipes, &plan));
        assert_eq!(bench.selected(), Some("planks_cheap"));
        assert!(!bench.select_recipe(0, &recipes, &plan));
        assert!(!bench.select_recipe(2, &recipes, &plan));
        assert_eq!(bench.selected(), Some("planks_cheap"));

        let only = blueprint(&[(0, TestStack::new(PLANKS, 1)), (3, TestStack::new(PLANKS, 1))]);
        bench.blueprint_changed();
        assert!(bench.tick(&recipes, &only, &blacklist));
        assert_eq!(bench.matching_count(), 1);
        assert!(!bench.select_recipe(1, &recipes, &only));
    }

    #[test]
    fn the_recipe_a_machine_saved_is_selected_again_when_it_still_matches() {
        let recipes = table();
        let blacklist = Blacklist::default();
        let plan = blueprint(&[(0, TestStack::new(LOG, 1))]);
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &blacklist);
        bench.select_recipe(1, &recipes, &plan);
        let saved = bench.write_selection().map(str::to_owned);
        assert_eq!(saved.as_deref(), Some("planks_cheap"));

        let mut again = workbench();
        again.read_selection(saved.as_deref());
        assert!(again.tick(&recipes, &plan, &blacklist));
        assert_eq!((again.selected(), again.selected_index()), (Some("planks_cheap"), Some(1)));

        again.read_selection(Some("torch"));
        assert!(again.tick(&recipes, &plan, &blacklist));
        assert_eq!((again.selected(), again.selected_index()), (Some("planks"), Some(0)));
    }

    #[test]
    fn a_denied_recipe_is_not_matched_and_a_new_generation_looks_again() {
        let recipes = table();
        let mut blacklist = Blacklist::default();
        let plan = blueprint(&[(0, TestStack::new(LOG, 1))]);
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &blacklist);
        assert!(!bench.tick(&recipes, &plan, &blacklist));

        let mut denied = BTreeMap::new();
        denied.insert("auto_workbench".to_owned(), BTreeSet::from(["planks".to_owned()]));
        blacklist.publish(denied);
        assert!(bench.tick(&recipes, &plan, &blacklist));
        assert_eq!(bench.matching().join(","), "planks_cheap");
        assert_eq!(bench.selected(), Some("planks_cheap"));
        assert!(!bench.tick(&recipes, &plan, &blacklist));

        let mut other = BTreeMap::new();
        other.insert("advanced_crafting_table".to_owned(), BTreeSet::from(["planks_cheap".to_owned()]));
        blacklist.publish(other);
        assert!(bench.tick(&recipes, &plan, &blacklist));
        assert_eq!(bench.matching().join(","), "planks,planks_cheap");

        let mut more = BTreeMap::new();
        more.insert("auto_workbench".to_owned(), BTreeSet::from(["planks_cheap".to_owned()]));
        blacklist.merge_fail_closed(more);
        assert!(bench.tick(&recipes, &plan, &blacklist));
        assert_eq!(bench.matching().join(","), "planks");
        let mut first = BTreeMap::new();
        first.insert("auto_workbench".to_owned(), BTreeSet::from(["planks".to_owned()]));
        blacklist.merge_fail_closed(first);
        assert!(bench.tick(&recipes, &plan, &blacklist));
        assert_eq!(bench.matching_count(), 0);
        assert_eq!(bench.selected(), None);
        assert_eq!(bench.assumed_result(), None);
        assert_eq!(blacklist.generation(), 4);
    }

    #[test]
    fn every_exact_stack_of_the_blueprint_must_be_there() {
        let plan = blueprint(&[(0, TestStack::new(PLANKS, 3)), (1, TestStack::new(PLANKS, 1))]);
        let mut materials = handler(&[Some(TestStack::new(PLANKS, 3))]);
        assert!(!has_exact_stacks(3, 3, &plan, &mut Inv { handler: &mut materials, backing: 1 }));
        assert_eq!(total(&materials, PLANKS), 3);
        materials.stacks[0] = Some(TestStack::new(PLANKS, 4));
        assert!(has_exact_stacks(3, 3, &plan, &mut Inv { handler: &mut materials, backing: 1 }));
        materials.stacks[0] = Some(TestStack::new(PLANKS, 5));
        assert!(has_exact_stacks(3, 3, &plan, &mut Inv { handler: &mut materials, backing: 1 }));
        materials.stacks[0] = Some(TestStack::with_data(PLANKS, 8, 7));
        assert!(!has_exact_stacks(3, 3, &plan, &mut Inv { handler: &mut materials, backing: 1 }));
        assert!(!has_exact_stacks(3, 3, &[None, None, None], &mut Inv { handler: &mut materials, backing: 1 }));
    }

    #[test]
    fn a_craft_takes_one_of_each_input_and_returns_what_is_left_of_them() {
        let recipes = table();
        let blacklist = Blacklist::default();
        let plan = blueprint(&[(2, TestStack::new(WATER, 1)), (5, TestStack::new(PLANKS, 1))]);
        let mut materials = handler(&[Some(TestStack::new(WATER, 1)), Some(TestStack::new(PLANKS, 5))]);
        let mut result = handler(&[None]);
        let mut spilled = Vec::new();
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &blacklist);
        assert_eq!(bench.selected(), Some("soup"));
        assert!(can_craft(&mut bench, &plan, &mut materials, &mut result));
        assert!(craft(&mut bench, &recipes, &plan, &mut materials, &mut result, &mut spilled));
        assert_eq!(total(&result, SOUP), 1);
        assert_eq!(total(&materials, BUCKET), 1);
        assert_eq!(total(&materials, PLANKS), 4);
        assert_eq!(total(&materials, WATER), 0);
        assert!(bench.grid().iter().all(Option::is_none));
        assert!(spilled.is_empty());

        bench.materials_changed();
        assert!(!can_craft(&mut bench, &plan, &mut materials, &mut result));
    }

    #[test]
    fn a_craft_takes_the_item_with_the_components_the_blueprint_shows() {
        let recipes = table();
        let plan = blueprint(&[(4, TestStack::with_data(PLANKS, 1, 7)), (7, TestStack::with_data(PLANKS, 1, 7))]);
        let mut materials = handler(&[Some(TestStack::new(PLANKS, 9)), Some(TestStack::with_data(PLANKS, 2, 7))]);
        let mut result = handler(&[None]);
        let mut spilled = Vec::new();
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &Blacklist::default());
        assert_eq!(bench.selected(), Some("stick"));
        assert!(craft(&mut bench, &recipes, &plan, &mut materials, &mut result, &mut spilled));
        assert_eq!(total(&result, STICK), 4);
        assert_eq!(total(&materials, PLANKS), 9);
        assert_eq!(named(&materials, PLANKS), 0);
        assert!(spilled.is_empty());
    }

    #[test]
    fn a_craft_that_runs_out_of_materials_takes_nothing() {
        let recipes = table();
        let plan = blueprint(&[(0, TestStack::new(COAL, 1)), (1, TestStack::new(STICK, 1))]);
        let mut materials = handler(&[Some(TestStack::new(COAL, 3))]);
        let mut result = handler(&[None]);
        let mut spilled = Vec::new();
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &Blacklist::default());
        assert_eq!(bench.selected(), Some("torch"));
        assert!(!can_craft(&mut bench, &plan, &mut materials, &mut result));
        assert!(!craft(&mut bench, &recipes, &plan, &mut materials, &mut result, &mut spilled));
        assert_eq!(total(&materials, COAL), 3);
        assert!(bench.grid().iter().all(Option::is_none));
        assert!(spilled.is_empty());
    }

    #[test]
    fn what_the_result_cannot_take_is_spilled() {
        let recipes = table();
        let plan = blueprint(&[(0, TestStack::new(LOG, 1))]);
        let mut materials = handler(&[Some(TestStack::new(LOG, 2))]);
        let mut result = handler(&[Some(TestStack::new(PLANKS, 64))]);
        let mut spilled = Vec::new();
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &Blacklist::default());
        assert!(!can_craft(&mut bench, &plan, &mut materials, &mut result));
        assert!(craft(&mut bench, &recipes, &plan, &mut materials, &mut result, &mut spilled));
        assert_eq!(spilled, vec![TestStack::new(PLANKS, 4)]);
        assert_eq!(total(&result, PLANKS), 64);
        assert_eq!(total(&materials, LOG), 1);
    }

    #[test]
    fn what_the_materials_cannot_take_back_is_spilled() {
        let recipes = table();
        let plan = blueprint(&[(0, TestStack::new(WATER, 1)), (1, TestStack::new(PLANKS, 1))]);
        let mut materials = handler(&[Some(TestStack::new(WATER, 1)), Some(TestStack::new(PLANKS, 5))]);
        materials.set_checker(|_, stack| stack.item != BUCKET);
        let mut result = handler(&[None]);
        let mut spilled = Vec::new();
        let mut bench = workbench();
        bench.tick(&recipes, &plan, &Blacklist::default());
        assert!(can_craft(&mut bench, &plan, &mut materials, &mut result));
        assert!(craft(&mut bench, &recipes, &plan, &mut materials, &mut result, &mut spilled));
        assert_eq!(total(&result, SOUP), 1);
        assert_eq!(spilled, vec![TestStack::new(BUCKET, 1)]);
        assert_eq!(total(&materials, PLANKS), 4);
        assert_eq!(total(&materials, WATER), 0);
    }

    #[test]
    fn what_an_interrupted_craft_left_in_the_grid_goes_back_first() {
        let recipes = table();
        let plan = blueprint(&[(0, TestStack::new(LOG, 1))]);
        let mut result = handler(&[None]);
        let mut spilled = Vec::new();
        let mut bench = workbench();
        bench.grid_mut()[0] = Some(TestStack::new(LOG, 2));
        bench.tick(&recipes, &plan, &Blacklist::default());
        let mut full = handler(&[Some(TestStack::new(PLANKS, 64))]);
        assert!(!craft(&mut bench, &recipes, &plan, &mut full, &mut result, &mut spilled));
        assert_eq!(total(&full, PLANKS), 64);
        assert_eq!(bench.grid()[0], Some(TestStack::new(LOG, 2)));
        assert_eq!(spilled, vec![TestStack::new(LOG, 2)]);
        assert!(result.stacks.iter().all(Option::is_none));

        let mut materials = handler(&[None]);
        spilled.clear();
        assert!(craft(&mut bench, &recipes, &plan, &mut materials, &mut result, &mut spilled));
        assert_eq!(total(&materials, LOG), 1);
        assert_eq!(total(&result, PLANKS), 4);
        assert!(bench.grid().iter().all(Option::is_none));
        assert!(spilled.is_empty());
    }

    #[test]
    fn a_recipe_without_ingredients_is_an_exact_stack_recipe() {
        let recipes =
            Table(vec![Recipe { id: "special", shape: Shape::Anything, result: TestStack::new(SOUP, 1), exact: true }]);
        let mut bench = workbench();
        bench.tick(&recipes, &blueprint(&[(4, TestStack::new(LOG, 1))]), &Blacklist::default());
        assert_eq!(bench.selected(), Some("special"));
        assert_eq!(bench.recipe_type(), Some(RecipeType::ExactStacks));
    }

    #[test]
    fn assembling_answers_only_for_the_recipe_that_matches_the_grid() {
        let recipes = table();
        let grid = Grid::trim(3, 3, &blueprint(&[(0, TestStack::new(PLANKS, 1)), (1, TestStack::new(PLANKS, 1))]));
        assert_eq!(recipes.matching(&grid).join(","), "stick");
        assert!(recipes.assemble("torch", &grid).is_none());
        assert!(recipes.assemble("planks", &grid).is_none());
        let assembled = recipes.assemble("stick", &grid).expect("the stick recipe matches");
        assert_eq!(assembled.recipe, "stick");
        assert_eq!(assembled.result, TestStack::new(STICK, 4));
        assert_eq!(assembled.remainders, vec![None, None]);

        let grid = Grid::trim(3, 3, &blueprint(&[(8, TestStack::new(WATER, 1))]));
        assert_eq!(recipes.assemble("soup", &grid), None);
    }
}
