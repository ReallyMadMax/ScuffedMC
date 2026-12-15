//! Vanilla `StackedContents` and `StackedItemContents`: which items in an inventory can fill
//! a recipe's ingredients, and how many times. A 1:1 port of vanilla's `RecipePicker`
//! bipartite matching between ingredients and available items.

use rustc_hash::FxHashMap;
use steel_registry::RegistryEntry as _;
use steel_registry::data_components::vanilla_components::CUSTOM_NAME;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::recipe::{Ingredient, PlacementInfo};

/// Vanilla `StackedItemContents`: item counts available to fill recipes.
#[derive(Debug, Default)]
pub(crate) struct StackedItemContents {
    /// Counts by item id, with the items in the order they were first counted.
    amounts: FxHashMap<usize, i32>,
    items: Vec<ItemRef>,
}

impl StackedItemContents {
    /// Vanilla `accountSimpleStack`: only stacks `Inventory.isUsableForCrafting` allows.
    pub(crate) fn account_simple_stack(&mut self, stack: &ItemStack) {
        if is_usable_for_crafting(stack) {
            self.account_stack(stack);
        }
    }

    /// Vanilla `accountStack(itemStack)`: up to the stack's max size.
    pub(crate) fn account_stack(&mut self, stack: &ItemStack) {
        self.account_stack_max(stack, stack.max_stack_size());
    }

    /// Vanilla `accountStack(itemStack, maxCount)`.
    pub(crate) fn account_stack_max(&mut self, stack: &ItemStack, max: i32) {
        if !stack.is_empty() {
            self.put(stack.item(), max.min(stack.count()));
        }
    }

    /// Vanilla `canCraft(recipe, output)`: whether the placement can be filled once.
    pub(crate) fn can_craft(
        &mut self,
        placement: &PlacementInfo,
        output: Option<&mut Vec<ItemRef>>,
    ) -> bool {
        !placement.is_impossible_to_place()
            && RecipePicker::new(self, &placement.ingredients).try_pick(1, output)
    }

    /// Vanilla `canCraft(recipe, amount, output)`: whether the placement can be filled
    /// `amount` times over.
    pub(crate) fn can_craft_times(
        &mut self,
        placement: &PlacementInfo,
        amount: i32,
        output: Option<&mut Vec<ItemRef>>,
    ) -> bool {
        !placement.is_impossible_to_place()
            && RecipePicker::new(self, &placement.ingredients).try_pick(amount, output)
    }

    /// Vanilla `getBiggestCraftableStack`: how many times, up to `max`, the placement can be
    /// filled; `output` receives the items for that many.
    pub(crate) fn get_biggest_craftable_stack(
        &mut self,
        placement: &PlacementInfo,
        max: i32,
        output: Option<&mut Vec<ItemRef>>,
    ) -> i32 {
        RecipePicker::new(self, &placement.ingredients).try_pick_all(max, output)
    }

    fn amount(&self, item: ItemRef) -> i32 {
        self.amounts.get(&item.id()).copied().unwrap_or(0)
    }

    fn put(&mut self, item: ItemRef, count: i32) {
        let amount = self.amounts.entry(item.id()).or_insert_with(|| {
            self.items.push(item);
            0
        });
        *amount += count;
    }

    fn take(&mut self, item: ItemRef, count: i32) {
        let amount = self.amounts.entry(item.id()).or_insert(0);
        debug_assert!(
            *amount >= count,
            "took {count} items, but only had {amount}"
        );
        *amount -= count;
    }

    /// Vanilla `getResultUpperBound`: the most times every ingredient could be filled by
    /// its best single item.
    fn result_upper_bound(&self, ingredients: &[Ingredient]) -> i32 {
        let mut min = i32::MAX;
        for ingredient in ingredients {
            let mut max = 0;
            for &item in &self.items {
                let count = self.amount(item);
                if count > max && ingredient.accepts_item(item) {
                    max = count;
                }
                if max >= min {
                    break;
                }
            }
            min = min.min(max);
            if min == 0 {
                break;
            }
        }
        min
    }
}

/// Vanilla `Inventory.isUsableForCrafting`.
pub(crate) fn is_usable_for_crafting(stack: &ItemStack) -> bool {
    !stack.is_damaged() && !stack.is_enchanted() && stack.get(CUSTOM_NAME).is_none()
}

/// Vanilla `StackedContents.RecipePicker`: augmenting paths between ingredients and the
/// available items that any ingredient accepts.
struct RecipePicker<'a> {
    contents: &'a mut StackedItemContents,
    ingredients: &'a [Ingredient],
    items: Vec<ItemRef>,
    visited_ingredients: Vec<bool>,
    visited_items: Vec<bool>,
    satisfied: Vec<bool>,
    /// `[item * ingredient_count + ingredient]`: the ingredient accepts the item.
    connections: Vec<bool>,
    /// `[item * ingredient_count + ingredient]`: the item is assigned to the ingredient.
    assigned: Vec<bool>,
    path: Vec<usize>,
}

impl<'a> RecipePicker<'a> {
    fn new(contents: &'a mut StackedItemContents, ingredients: &'a [Ingredient]) -> Self {
        // Vanilla `getUniqueAvailableIngredientItems`.
        let items: Vec<ItemRef> = contents
            .items
            .iter()
            .copied()
            .filter(|&item| {
                contents.amount(item) > 0
                    && ingredients
                        .iter()
                        .any(|ingredient| ingredient.accepts_item(item))
            })
            .collect();
        let pairs = items.len() * ingredients.len();
        let mut connections = vec![false; pairs];
        for (item_index, &item) in items.iter().enumerate() {
            for (ingredient_index, ingredient) in ingredients.iter().enumerate() {
                if ingredient.accepts_item(item) {
                    connections[item_index * ingredients.len() + ingredient_index] = true;
                }
            }
        }
        Self {
            contents,
            ingredients,
            visited_ingredients: vec![false; ingredients.len()],
            visited_items: vec![false; items.len()],
            satisfied: vec![false; ingredients.len()],
            connections,
            assigned: vec![false; pairs],
            items,
            path: Vec::new(),
        }
    }

    const fn pair(&self, item: usize, ingredient: usize) -> usize {
        item * self.ingredients.len() + ingredient
    }

    /// Vanilla `tryPick`: assigns one item per ingredient `capacity` times over, then puts
    /// every taken item back; `output` receives each ingredient's item on success.
    fn try_pick(&mut self, capacity: i32, output: Option<&mut Vec<ItemRef>>) -> bool {
        if capacity <= 0 {
            return true;
        }
        let mut satisfied_count = 0;
        while let Some(path) = self.try_assigning_new_item(capacity) {
            let assigned_item = path[0];
            self.contents.take(self.items[assigned_item], capacity);
            let satisfied_ingredient = path[path.len() - 1];
            self.satisfied[satisfied_ingredient] = true;
            satisfied_count += 1;
            for step in 0..path.len() - 1 {
                if is_path_index_item(step) {
                    let pair = self.pair(path[step], path[step + 1]);
                    self.assigned[pair] = true;
                } else {
                    let pair = self.pair(path[step + 1], path[step]);
                    self.assigned[pair] = false;
                }
            }
        }
        let valid = satisfied_count == self.ingredients.len();
        let mut output = output.filter(|_| valid);
        self.clear_all_visited();
        self.satisfied.fill(false);
        for ingredient in 0..self.ingredients.len() {
            for item in 0..self.items.len() {
                let pair = self.pair(item, ingredient);
                if self.assigned[pair] {
                    self.assigned[pair] = false;
                    self.contents.put(self.items[item], capacity);
                    if let Some(output) = output.as_deref_mut() {
                        output.push(self.items[item]);
                    }
                    break;
                }
            }
        }
        valid
    }

    fn try_assigning_new_item(&mut self, capacity: i32) -> Option<Vec<usize>> {
        self.clear_all_visited();
        for item in 0..self.items.len() {
            if self.contents.amount(self.items[item]) >= capacity
                && let Some(path) = self.find_new_item_assignment_path(item)
            {
                return Some(path);
            }
        }
        None
    }

    /// Vanilla `findNewItemAssignmentPath`: a depth-first search alternating items (even
    /// path indices) and ingredients (odd), ending at an unsatisfied ingredient.
    fn find_new_item_assignment_path(&mut self, starting_item: usize) -> Option<Vec<usize>> {
        self.path.clear();
        self.visited_items[starting_item] = true;
        self.path.push(starting_item);
        while let Some(&last) = self.path.last() {
            let length = self.path.len();
            if is_path_index_item(length - 1) {
                let next = (0..self.ingredients.len()).find(|&ingredient| {
                    let pair = self.pair(last, ingredient);
                    !self.visited_ingredients[ingredient]
                        && self.connections[pair]
                        && !self.assigned[pair]
                });
                if let Some(ingredient) = next {
                    self.visited_ingredients[ingredient] = true;
                    self.path.push(ingredient);
                }
            } else {
                if !self.satisfied[last] {
                    return Some(self.path.clone());
                }
                let next = (0..self.items.len()).find(|&item| {
                    !self.visited_items[item] && self.assigned[self.pair(item, last)]
                });
                if let Some(item) = next {
                    self.visited_items[item] = true;
                    self.path.push(item);
                }
            }
            if self.path.len() == length {
                self.path.pop();
            }
        }
        None
    }

    fn clear_all_visited(&mut self) {
        self.visited_ingredients.fill(false);
        self.visited_items.fill(false);
    }

    /// Vanilla `tryPickAll`: a binary search for the largest pickable capacity.
    fn try_pick_all(&mut self, max_size: i32, output: Option<&mut Vec<ItemRef>>) -> i32 {
        let mut min = 0;
        let mut max = max_size
            .min(self.contents.result_upper_bound(self.ingredients))
            .saturating_add(1);
        loop {
            let mid = i32::midpoint(min, max);
            if self.try_pick(mid, None) {
                if max - min <= 1 {
                    if mid > 0 {
                        self.try_pick(mid, output);
                    }
                    return mid;
                }
                min = mid;
            } else {
                max = mid;
            }
        }
    }
}

const fn is_path_index_item(index: usize) -> bool {
    index & 1 == 0
}

#[cfg(test)]
#[path = "stacked_contents_tests.rs"]
mod tests;
