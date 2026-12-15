//! Recipe matching and crafting-grid interpretation.

use steel_registry::data_components::vanilla_components::{BANNER_PATTERNS, WRITTEN_BOOK_CONTENT};
use steel_registry::recipe::{
    CraftingInput, CraftingRecipe, MapRecipeData, PositionedCraftingInput, RecipeMatches as _,
    TypedRecipeRef, vanilla_recipe_types,
};
use steel_registry::{REGISTRY, item_stack::ItemStack};

use crate::behavior::items::MapItem;
use crate::inventory::container::CraftingContainer;
use crate::world::World;

use super::container::Container;

/// Typed reference to one registered crafting recipe.
pub type CraftingRecipeRef = TypedRecipeRef<CraftingRecipe, CraftingInput>;

/// Updates a result container from the first matching crafting recipe in `world`.
pub fn slot_changed_crafting_grid<R: Container>(
    crafting: &CraftingContainer,
    world: &World,
    result: &mut R,
) {
    result.set_item(
        0,
        assemble_for_container(crafting, world).unwrap_or_else(ItemStack::empty),
    );
}

/// Attaches the saved map data vanilla's crafting matchers read from the level
/// (`MapExtendingRecipe.matches`) to every input slot showing a map of `world`.
#[must_use]
pub fn with_saved_map_data(input: CraftingInput, world: &World) -> CraftingInput {
    let maps: Vec<_> = input
        .items
        .iter()
        .enumerate()
        .filter_map(|(slot, stack)| {
            let data = MapItem::get_saved_data(stack, world)?;
            let scale = data.lock().scale();
            Some((slot, MapRecipeData { scale }))
        })
        .collect();
    maps.into_iter()
        .fold(input, |input, (slot, data)| input.with_map_data(slot, data))
}

/// The crafting grid's positioned input, matched in `world`.
fn positioned_input(crafting: &CraftingContainer, world: &World) -> PositionedCraftingInput {
    let mut positioned = crafting.as_positioned_input();
    positioned.input = with_saved_map_data(positioned.input, world);
    positioned
}

fn find_match(input: &CraftingInput) -> Option<CraftingRecipeRef> {
    REGISTRY
        .recipes
        .find_match(&vanilla_recipe_types::CRAFTING, input)
}

/// Vanilla `recipe.matches(craftSlots.asCraftInput(), level)`: whether this crafting
/// recipe matches the grid as it is.
#[must_use]
pub fn grid_matches(recipe: &CraftingRecipe, crafting: &CraftingContainer, world: &World) -> bool {
    recipe.matches(&positioned_input(crafting, world).input)
}

/// Finds the first crafting recipe in deterministic registry order.
#[must_use]
pub fn find_recipe(crafting: &CraftingContainer, world: &World) -> Option<CraftingRecipeRef> {
    find_match(&positioned_input(crafting, world).input)
}

/// Finds and interprets the output for the current crafting container.
#[must_use]
pub fn assemble_for_container(crafting: &CraftingContainer, world: &World) -> Option<ItemStack> {
    let positioned = positioned_input(crafting, world);
    let recipe = find_match(&positioned.input)?;
    Some(recipe.data().assemble(&positioned.input))
}

/// Returns crafting remainders and the positioned input used to map them back
/// to the original grid.
#[must_use]
pub fn get_remaining_items(
    crafting: &CraftingContainer,
    world: &World,
) -> Option<(Vec<ItemStack>, PositionedCraftingInput)> {
    let positioned = positioned_input(crafting, world);
    let recipe = find_match(&positioned.input)?;
    Some((remaining_items_for(recipe, &positioned.input), positioned))
}

pub(crate) fn default_remainders(input: &CraftingInput) -> Vec<ItemStack> {
    input
        .items
        .iter()
        .map(|stack| {
            if stack.is_empty() {
                ItemStack::empty()
            } else {
                stack.item().get_crafting_remainder()
            }
        })
        .collect()
}

/// Vanilla `CraftingRecipe.getRemainingItems`: one remainder per slot of `input`.
#[must_use]
pub fn remaining_items_for(recipe: CraftingRecipeRef, input: &CraftingInput) -> Vec<ItemStack> {
    let mut remainders = default_remainders(input);

    match recipe.data() {
        CraftingRecipe::BannerDuplicate(_) => {
            for (slot, stack) in input.items.iter().enumerate() {
                if remainders[slot].is_empty()
                    && stack
                        .get(BANNER_PATTERNS)
                        .is_some_and(|patterns| !patterns.layers().is_empty())
                {
                    remainders[slot] = stack.copy_with_count(1);
                }
            }
        }
        CraftingRecipe::BookCloning(_) => {
            for (slot, stack) in input.items.iter().enumerate() {
                if remainders[slot].is_empty() && stack.has(WRITTEN_BOOK_CONTENT) {
                    remainders[slot] = stack.copy_with_count(1);
                    break;
                }
            }
        }
        _ => {}
    }

    remainders
}

#[cfg(test)]
mod tests {
    use steel_registry::data_components::vanilla_components::DYE;
    use steel_registry::recipe::{CraftingInput, vanilla_recipe_types};
    use steel_registry::{DyeColor, REGISTRY, init_vanilla_registry, vanilla_items};

    use steel_registry::item_stack::ItemStack;

    #[test]
    fn external_crafting_interpreter_assembles_a_generated_dye_recipe() {
        init_vanilla_registry();
        let input = CraftingInput::new(
            2,
            1,
            vec![
                ItemStack::new(&vanilla_items::RED_DYE),
                ItemStack::new(&vanilla_items::BLUE_DYE),
            ],
        );
        let Some(recipe) = REGISTRY
            .recipes
            .find_match(&vanilla_recipe_types::CRAFTING, &input)
        else {
            panic!("red and blue dye should match the purple dye recipe");
        };

        let result = recipe.data().assemble(&input);

        assert!(result.is(&vanilla_items::PURPLE_DYE));
        assert_eq!(result.get(DYE), Some(&DyeColor::Purple));
    }
}
