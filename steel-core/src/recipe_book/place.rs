//! Vanilla `ServerPlaceRecipe` and `PlaceRecipeHelper`: clicking a recipe in the book moves
//! its ingredients from the inventory into the menu's grid.

use std::ptr;

use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::recipe::{
    CookingRecipe, CraftingRecipe, PlacementInfo, RecipeTypeEntryRef, UntypedRecipeRef,
};

use crate::inventory::container::Container as _;
use crate::inventory::lock::{ContainerId, ContainerLockGuard};
use crate::inventory::menu::MenuBehavior;
use crate::inventory::recipe_manager;
use crate::inventory::slots::CraftingHandler;
use crate::player::Player;
use crate::player::player_inventory::{PlayerInventory, Prediction};

use super::stacked_contents::{StackedItemContents, is_usable_for_crafting};

/// Vanilla `RecipeBookMenu.PostPlaceAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostPlaceAction {
    /// The ingredients were placed, or nothing could be.
    Nothing,
    /// The player lacks the ingredients: show the recipe as a ghost.
    PlaceGhostRecipe,
}

/// One `place_recipe` request (vanilla `ServerboundPlaceRecipePacket`).
#[derive(Debug, Clone, Copy)]
pub struct RecipePlacement {
    /// The recipe clicked in the book.
    pub recipe: UntypedRecipeRef,
    /// Whether to place as many crafts' worth as the inventory allows.
    pub use_max_items: bool,
    /// Vanilla `allowDroppingItemsToClear`: a full inventory may drop the grid's items.
    pub allow_dropping: bool,
}

/// How the counted craft slots enter the available items: vanilla crafting grids use
/// `accountSimpleStack`, furnaces `accountStack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CraftSlotCounting {
    Simple,
    Full,
}

/// A recipe-book menu's grid, by menu slot index.
#[derive(Debug, Clone)]
pub(crate) struct PlacementGrid {
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// The input grid, row by row.
    pub(crate) input_slots: Vec<usize>,
    /// Slots whose items go back to the inventory before placing.
    pub(crate) slots_to_clear: Vec<usize>,
    /// Slots emptied without returning their items (the computed crafting result).
    pub(crate) slots_to_empty: Vec<usize>,
    /// The menu's own slots counted as available (vanilla `fillCraftSlotsStackedContents`).
    pub(crate) counted_slots: Vec<usize>,
    pub(crate) counting: CraftSlotCounting,
}

/// Menu slot of a crafting menu's result; its grid follows from slot 1.
const CRAFTING_RESULT_SLOT: usize = 0;
/// A furnace menu's input, fuel and result slots.
const FURNACE_INPUT_SLOT: usize = 0;
const FURNACE_FUEL_SLOT: usize = 1;
const FURNACE_RESULT_SLOT: usize = 2;

/// Vanilla `AbstractCraftingMenu.handlePlacement` for the inventory and crafting table
/// grids. Recipes of another type place nothing.
pub(crate) fn place_crafting_recipe(
    behavior: &MenuBehavior,
    player: &Player,
    handler: &CraftingHandler,
    request: RecipePlacement,
) -> PostPlaceAction {
    let Some(recipe) = request.recipe.downcast_data::<CraftingRecipe>() else {
        return PostPlaceAction::Nothing;
    };
    let size = handler.grid_size();
    let matches_placed = {
        let crafting = handler.crafting_container();
        let crafting = crafting.lock();
        recipe_manager::grid_matches(recipe, &crafting, &player.get_world())
    };
    let input_slots: Vec<usize> =
        (CRAFTING_RESULT_SLOT + 1..=CRAFTING_RESULT_SLOT + size * size).collect();
    let grid = PlacementGrid {
        width: size,
        height: size,
        input_slots: input_slots.clone(),
        slots_to_clear: input_slots.clone(),
        slots_to_empty: vec![CRAFTING_RESULT_SLOT],
        counted_slots: input_slots,
        counting: CraftSlotCounting::Simple,
    };
    place_recipe(behavior, player, &grid, request, matches_placed)
}

/// Vanilla `AbstractFurnaceMenu.handlePlacement`: a 1x1 grid, clearing the input and the
/// result. Recipes of another type place nothing.
pub(crate) fn place_cooking_recipe(
    behavior: &MenuBehavior,
    player: &Player,
    recipe_type: RecipeTypeEntryRef,
    request: RecipePlacement,
) -> PostPlaceAction {
    let recipe = request.recipe;
    let Some(cooking) = recipe
        .downcast_data::<CookingRecipe>()
        .filter(|_| ptr::eq(recipe.recipe_type(), recipe_type))
    else {
        return PostPlaceAction::Nothing;
    };
    let matches_placed = behavior.lock_all_containers().is_ok_and(|guard| {
        cooking
            .ingredient
            .test(behavior.slots()[FURNACE_INPUT_SLOT].get_item(&guard))
    });
    let grid = PlacementGrid {
        width: 1,
        height: 1,
        input_slots: vec![FURNACE_INPUT_SLOT],
        slots_to_clear: vec![FURNACE_INPUT_SLOT, FURNACE_RESULT_SLOT],
        slots_to_empty: Vec::new(),
        counted_slots: vec![FURNACE_INPUT_SLOT, FURNACE_FUEL_SLOT, FURNACE_RESULT_SLOT],
        counting: CraftSlotCounting::Full,
    };
    place_recipe(behavior, player, &grid, request, matches_placed)
}

/// Vanilla `ServerPlaceRecipe.placeRecipe`. `recipe_matches_placed` is whether the grid
/// already holds this recipe, checked before anything moves.
pub(crate) fn place_recipe(
    behavior: &MenuBehavior,
    player: &Player,
    grid: &PlacementGrid,
    request: RecipePlacement,
    recipe_matches_placed: bool,
) -> PostPlaceAction {
    let Some(placement) = request.recipe.placement() else {
        return PostPlaceAction::Nothing;
    };
    let Ok(mut guard) = behavior.lock_all_containers() else {
        return PostPlaceAction::Nothing;
    };
    let mover = Placer {
        behavior,
        player,
        grid,
        inventory: ContainerId::from_arc(&player.inventory),
        use_max_items: request.use_max_items,
    };
    if !request.allow_dropping && !mover.test_clear_grid(&guard) {
        return PostPlaceAction::Nothing;
    }
    let mut available = mover.available_items(&guard);
    // Vanilla `tryPlaceRecipe`.
    if available.can_craft(placement, None) {
        mover.place(
            &mut guard,
            request.recipe,
            placement,
            &mut available,
            recipe_matches_placed,
        );
        PostPlaceAction::Nothing
    } else {
        mover.clear_grid(&mut guard);
        PostPlaceAction::PlaceGhostRecipe
    }
}

struct Placer<'a> {
    behavior: &'a MenuBehavior,
    player: &'a Player,
    grid: &'a PlacementGrid,
    inventory: ContainerId,
    use_max_items: bool,
}

impl Placer<'_> {
    fn slot_item(&self, guard: &ContainerLockGuard, slot: usize) -> ItemStack {
        self.behavior.slots()[slot].get_item(guard).clone()
    }

    fn set_slot(&self, guard: &mut ContainerLockGuard, slot: usize, stack: ItemStack) {
        self.behavior.slots()[slot].set_item(guard, stack);
    }

    fn inventory<'g>(&self, guard: &'g ContainerLockGuard) -> Option<&'g PlayerInventory> {
        guard.get_typed::<PlayerInventory>(self.inventory)
    }

    /// Vanilla `inventory.fillStackedContents` plus the menu's own craft slots.
    fn available_items(&self, guard: &ContainerLockGuard) -> StackedItemContents {
        let mut available = StackedItemContents::default();
        if let Some(inventory) = self.inventory(guard) {
            for stack in inventory.get_items() {
                available.account_simple_stack(stack);
            }
        }
        for &slot in &self.grid.counted_slots {
            let stack = self.slot_item(guard, slot);
            match self.grid.counting {
                CraftSlotCounting::Simple => available.account_simple_stack(&stack),
                CraftSlotCounting::Full => available.account_stack(&stack),
            }
        }
        available
    }

    /// Vanilla `placeRecipe` (the private one).
    fn place(
        &self,
        guard: &mut ContainerLockGuard,
        recipe: UntypedRecipeRef,
        placement: &PlacementInfo,
        available: &mut StackedItemContents,
        recipe_matches_placed: bool,
    ) {
        let biggest = available.get_biggest_craftable_stack(placement, i32::MAX, None);
        if recipe_matches_placed {
            for &slot in &self.grid.input_slots {
                let stack = self.slot_item(guard, slot);
                if !stack.is_empty() && biggest.min(stack.max_stack_size()) < stack.count() + 1 {
                    return;
                }
            }
        }
        let amount = self.amount_to_craft(guard, biggest, recipe_matches_placed);
        let mut items = Vec::new();
        if !available.can_craft_times(placement, amount, Some(&mut items)) {
            return;
        }
        let adjusted = clamp_to_max_stack_size(amount, &items);
        if adjusted != amount {
            items.clear();
            if !available.can_craft_times(placement, adjusted, Some(&mut items)) {
                return;
            }
        }
        self.clear_grid(guard);
        let (recipe_width, recipe_height) = recipe_size(recipe, self.grid);
        place_in_grid(
            (self.grid.width, self.grid.height),
            (recipe_width, recipe_height),
            &placement.slots_to_ingredient,
            |ingredient, grid_index| {
                let (Some(ingredient), Some(&target)) =
                    (ingredient, self.grid.input_slots.get(grid_index))
                else {
                    return;
                };
                let Some(&item) = items.get(ingredient) else {
                    return;
                };
                let mut remaining = adjusted;
                while remaining > 0 {
                    let Some(left) = self.move_item_to_grid(guard, target, item, remaining) else {
                        return;
                    };
                    remaining = left;
                }
            },
        );
    }

    /// Vanilla `calculateAmountToCraft`.
    fn amount_to_craft(
        &self,
        guard: &ContainerLockGuard,
        biggest: i32,
        matches_placed: bool,
    ) -> i32 {
        if self.use_max_items {
            return biggest;
        }
        if !matches_placed {
            return 1;
        }
        let smallest = self
            .grid
            .input_slots
            .iter()
            .map(|&slot| self.slot_item(guard, slot))
            .filter(|stack| !stack.is_empty())
            .map(|stack| stack.count())
            .min();
        smallest.map_or(i32::MAX, |count| count + 1)
    }

    /// Vanilla `moveItemToGrid`: moves up to `count` of `item` from one inventory stack into
    /// `target`. Returns how many are still missing, or `None` when the inventory has none.
    fn move_item_to_grid(
        &self,
        guard: &mut ContainerLockGuard,
        target: usize,
        item: ItemRef,
        count: i32,
    ) -> Option<i32> {
        let in_target = self.slot_item(guard, target);
        let inventory = guard.get_typed_mut::<PlayerInventory>(self.inventory)?;
        // Vanilla `Inventory.findSlotMatchingCraftingIngredient`.
        let source = (0..PlayerInventory::INVENTORY_SIZE).find(|&slot| {
            let stack = inventory.get_item(slot);
            !stack.is_empty()
                && stack.is(item)
                && is_usable_for_crafting(stack)
                && (in_target.is_empty()
                    || ItemStack::is_same_item_same_components(&in_target, stack))
        })?;
        let taken = if count < inventory.get_item(source).count() {
            inventory.remove_item(source, count)
        } else {
            inventory.remove_item_no_update(source)
        };
        let taken_count = taken.count();
        if in_target.is_empty() {
            self.set_slot(guard, target, taken);
        } else {
            let mut grown = in_target;
            grown.grow(taken_count);
            self.set_slot(guard, target, grown);
        }
        Some(count - taken_count)
    }

    /// Vanilla `clearGrid` and the menu's `clearCraftingContent`.
    fn clear_grid(&self, guard: &mut ContainerLockGuard) {
        for &slot in &self.grid.slots_to_clear {
            let stack = self.slot_item(guard, slot);
            self.set_slot(guard, slot, ItemStack::empty());
            self.player
                .add_item_or_drop_with_guard(guard, stack, Prediction::ServerOnly);
        }
        for &slot in &self.grid.slots_to_empty {
            self.set_slot(guard, slot, ItemStack::empty());
        }
    }

    /// Vanilla `testClearGrid`: whether every grid stack fits back in the inventory.
    fn test_clear_grid(&self, guard: &ContainerLockGuard) -> bool {
        let Some(inventory) = self.inventory(guard) else {
            return false;
        };
        let free_slots = inventory
            .get_items()
            .iter()
            .filter(|stack| stack.is_empty())
            .count();
        let mut pending: Vec<ItemStack> = Vec::new();
        for &slot in &self.grid.input_slots {
            let mut stack = self.slot_item(guard, slot);
            if stack.is_empty() {
                continue;
            }
            if slot_with_remaining_space(inventory, &stack).is_some() {
                continue;
            }
            if pending.len() > free_slots {
                return false;
            }
            for queued in &mut pending {
                if ItemStack::is_same_item(queued, &stack)
                    && queued.count() != queued.max_stack_size()
                    && queued.count() + stack.count() <= queued.max_stack_size()
                {
                    queued.grow(stack.count());
                    stack.set_count(0);
                    break;
                }
            }
            if !stack.is_empty() {
                if pending.len() >= free_slots {
                    return false;
                }
                pending.push(stack);
            }
        }
        true
    }
}

/// Vanilla `Inventory.getSlotWithRemainingSpace`: the selected slot, the offhand, then the
/// main inventory in order.
fn slot_with_remaining_space(inventory: &PlayerInventory, stack: &ItemStack) -> Option<usize> {
    let has_space = |slot: usize| {
        let existing = inventory.get_item(slot);
        !existing.is_empty()
            && ItemStack::is_same_item_same_components(existing, stack)
            && existing.is_stackable()
            && existing.count() < inventory.get_max_stack_size_for_item(existing)
    };
    let selected = usize::from(inventory.get_selected_slot());
    [selected, PlayerInventory::SLOT_OFFHAND]
        .into_iter()
        .chain(0..PlayerInventory::INVENTORY_SIZE)
        .find(|&slot| has_space(slot))
}

/// Vanilla `clampToMaxStackSize`: never more than any used item's default max stack size.
fn clamp_to_max_stack_size(value: i32, items: &[ItemRef]) -> i32 {
    items
        .iter()
        .map(|&item| ItemStack::new(item).max_stack_size())
        .fold(value, i32::min)
}

/// A shaped recipe places at its own size; everything else fills the grid.
fn recipe_size(recipe: UntypedRecipeRef, grid: &PlacementGrid) -> (usize, usize) {
    match recipe.downcast_data::<CraftingRecipe>() {
        Some(CraftingRecipe::Shaped(shaped)) => (shaped.width, shaped.height),
        _ => (grid.width, grid.height),
    }
}

/// Vanilla `PlaceRecipeHelper.placeRecipe`: walks the grid row by row, centering a recipe
/// smaller than half the grid, and hands each recipe slot its grid index.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "vanilla centers with float halves floored back to grid indices"
)]
fn place_in_grid(
    (grid_width, grid_height): (usize, usize),
    (recipe_width, recipe_height): (usize, usize),
    entries: &[Option<usize>],
    mut output: impl FnMut(Option<usize>, usize),
) {
    let half = |size: usize| size as f32 / 2.0;
    let start = |grid: usize, recipe: usize| (half(grid) - half(recipe)).floor().max(0.0) as usize;
    let mut entries = entries.iter().copied().peekable();
    let mut grid_index = 0;
    let mut y = 0;
    while y < grid_height {
        if (recipe_height as f32) < half(grid_height) && start(grid_height, recipe_height) > y {
            grid_index += grid_width;
            y += 1;
        }
        for x in 0..grid_width {
            if entries.peek().is_none() {
                return;
            }
            let center = (recipe_width as f32) < half(grid_width);
            let start_x = start(grid_width, recipe_width);
            let (total_width, add) = if center {
                (
                    start_x + recipe_width,
                    start_x <= x && x < start_x + recipe_width,
                )
            } else {
                (recipe_width, x < recipe_width)
            };
            if add {
                if let Some(entry) = entries.next() {
                    output(entry, grid_index);
                }
            } else if total_width == x {
                grid_index += grid_width - x;
                break;
            }
            grid_index += 1;
        }
        y += 1;
    }
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
