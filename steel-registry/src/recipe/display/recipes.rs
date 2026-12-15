//! Vanilla `Recipe.display()` and `Recipe.recipeBookCategory()` for each recipe type.

use crate::data_components::DataComponentPatch;
use crate::data_components::vanilla_components::DYE;
use crate::item_stack_template::ItemStackTemplate;
use crate::recipe::{
    CookingBookCategory, CookingRecipe, CraftingBookCategory, CraftingRecipe, DyeRecipe,
    ImbueRecipe, Ingredient, RecipeBookCategoryKind, RecipeBookCategoryRef, RecipeTypeEntryRef,
    ShapedRecipe, ShapelessRecipe, SmithingRecipe, StonecuttingRecipe, TransmuteRecipe,
    UntypedRecipeRef, vanilla_recipe_book_categories as categories, vanilla_recipe_types,
};
use crate::{REGISTRY, vanilla_items};

use super::{RecipeDisplay, SlotDisplay};

/// Vanilla `ImbueRecipe`'s 3x3 grid side.
const IMBUE_GRID_SIZE: i32 = 3;
/// Index of the potion source in vanilla `ImbueRecipe.display`'s 3x3 grid.
const IMBUE_SOURCE_SLOT: usize = 4;

fn crafting_table() -> SlotDisplay {
    SlotDisplay::Item(&vanilla_items::CRAFTING_TABLE)
}

fn stack(template: &ItemStackTemplate) -> SlotDisplay {
    SlotDisplay::ItemStack(template.clone())
}

fn optional(ingredient: Option<&Ingredient>) -> SlotDisplay {
    ingredient.map_or(SlotDisplay::Empty, Ingredient::display)
}

fn is_type(recipe_type: RecipeTypeEntryRef, expected: RecipeTypeEntryRef) -> bool {
    std::ptr::eq(recipe_type, expected)
}

/// Vanilla `display()` of the crafting recipe kinds that have one; special recipes have none.
pub(crate) fn crafting(recipe: &CraftingRecipe) -> Vec<RecipeDisplay> {
    match recipe {
        CraftingRecipe::Shaped(recipe) => vec![shaped(recipe)],
        CraftingRecipe::Shapeless(recipe) => vec![shapeless(recipe)],
        CraftingRecipe::Transmute(recipe) => transmute(recipe),
        CraftingRecipe::Dye(recipe) => dye(recipe).into_iter().collect(),
        CraftingRecipe::Imbue(recipe) => vec![imbue(recipe)],
        _ => Vec::new(),
    }
}

fn shaped(recipe: &ShapedRecipe) -> RecipeDisplay {
    RecipeDisplay::Shaped {
        width: i32::try_from(recipe.width).unwrap_or(i32::MAX),
        height: i32::try_from(recipe.height).unwrap_or(i32::MAX),
        ingredients: recipe.pattern.iter().map(Ingredient::display).collect(),
        result: stack(&recipe.result),
        station: crafting_table(),
    }
}

fn shapeless(recipe: &ShapelessRecipe) -> RecipeDisplay {
    RecipeDisplay::Shapeless {
        ingredients: recipe.ingredients.iter().map(Ingredient::display).collect(),
        result: stack(&recipe.result),
        station: crafting_table(),
    }
}

/// Vanilla `TransmuteRecipe.display`: one shapeless display per allowed material count.
fn transmute(recipe: &TransmuteRecipe) -> Vec<RecipeDisplay> {
    let base_count = recipe.result.as_ref().map_or(1, ItemStackTemplate::count);
    let mut slots = vec![recipe.input.display()];
    let mut displays = Vec::new();
    for material_count in recipe.min_material_count..=recipe.max_material_count {
        slots.push(recipe.material.display());
        let added = if recipe.add_material_count_to_result {
            i32::try_from(material_count).unwrap_or(i32::MAX)
        } else {
            0
        };
        displays.push(RecipeDisplay::Shapeless {
            ingredients: slots.clone(),
            result: transmute_result(recipe, base_count.saturating_add(added)),
            station: crafting_table(),
        });
    }
    displays
}

/// Vanilla `TransmuteRecipe.resultDisplay`: the result item, or every input item when the
/// result keeps the input's item.
fn transmute_result(recipe: &TransmuteRecipe, count: i32) -> SlotDisplay {
    let resolve = |item, components| {
        ItemStackTemplate::try_with_count_and_patch(item, count, components)
            .map_or(SlotDisplay::Empty, SlotDisplay::ItemStack)
    };
    match &recipe.result {
        Some(result) => resolve(result.item(), result.components().clone()),
        None => SlotDisplay::Composite(
            recipe
                .input
                .get_items()
                .into_iter()
                .map(|item| resolve(item, DataComponentPatch::default()))
                .collect(),
        ),
    }
}

/// Vanilla `DyeRecipe.display`.
fn dye(recipe: &DyeRecipe) -> Option<RecipeDisplay> {
    let component_id = REGISTRY.data_components.get_id(DYE)?;
    let dyes = SlotDisplay::OnlyWithComponent {
        display: Box::new(recipe.dye.display()),
        component_id,
    };
    let target = recipe.target.display();
    Some(RecipeDisplay::Shapeless {
        ingredients: vec![target.clone(), dyes.clone()],
        result: SlotDisplay::Dyed {
            dye: Box::new(dyes),
            target: Box::new(target),
        },
        station: crafting_table(),
    })
}

/// Vanilla `ImbueRecipe.display`.
fn imbue(recipe: &ImbueRecipe) -> RecipeDisplay {
    let material = recipe.material.display();
    let grid_slots = usize::try_from(IMBUE_GRID_SIZE * IMBUE_GRID_SIZE).unwrap_or_default();
    let mut ingredients = vec![material; grid_slots];
    ingredients[IMBUE_SOURCE_SLOT] = SlotDisplay::WithAnyPotion(Box::new(recipe.source.display()));
    RecipeDisplay::Shaped {
        width: IMBUE_GRID_SIZE,
        height: IMBUE_GRID_SIZE,
        ingredients,
        result: SlotDisplay::WithAnyPotion(Box::new(stack(&recipe.result))),
        station: crafting_table(),
    }
}

/// Vanilla `AbstractCookingRecipe.display`, with the station of the recipe's type.
pub(crate) fn cooking(
    recipe: &CookingRecipe,
    recipe_type: RecipeTypeEntryRef,
) -> Vec<RecipeDisplay> {
    let station = if is_type(recipe_type, vanilla_recipe_types::BLASTING.entry()) {
        &vanilla_items::BLAST_FURNACE
    } else if is_type(recipe_type, vanilla_recipe_types::SMOKING.entry()) {
        &vanilla_items::SMOKER
    } else if is_type(recipe_type, vanilla_recipe_types::CAMPFIRE_COOKING.entry()) {
        &vanilla_items::CAMPFIRE
    } else {
        &vanilla_items::FURNACE
    };
    vec![RecipeDisplay::Furnace {
        ingredient: recipe.ingredient.display(),
        fuel: SlotDisplay::AnyFuel,
        result: stack(&recipe.result),
        station: SlotDisplay::Item(station),
        duration: recipe.cooking_time,
        experience: recipe.experience,
    }]
}

/// Vanilla `StonecutterRecipe.display`.
pub(crate) fn stonecutting(recipe: &StonecuttingRecipe) -> Vec<RecipeDisplay> {
    vec![RecipeDisplay::Stonecutter {
        input: recipe.ingredient.display(),
        result: stack(&recipe.result),
        station: SlotDisplay::Item(&vanilla_items::STONECUTTER),
    }]
}

/// Vanilla `SmithingTransformRecipe.display` and `SmithingTrimRecipe.display`.
pub(crate) fn smithing(recipe: &SmithingRecipe) -> Vec<RecipeDisplay> {
    let station = SlotDisplay::Item(&vanilla_items::SMITHING_TABLE);
    match recipe {
        SmithingRecipe::Transform(recipe) => vec![RecipeDisplay::Smithing {
            template: optional(recipe.template.as_ref()),
            base: recipe.base.display(),
            addition: optional(recipe.addition.as_ref()),
            result: stack(&recipe.result),
            station,
        }],
        SmithingRecipe::Trim(recipe) => {
            let base = recipe.base.display();
            let material = recipe.addition.display();
            vec![RecipeDisplay::Smithing {
                template: recipe.template.display(),
                base: base.clone(),
                addition: material.clone(),
                result: SlotDisplay::SmithingTrim {
                    base: Box::new(base),
                    material: Box::new(material),
                    pattern: recipe.pattern,
                },
                station,
            }]
        }
    }
}

/// Vanilla `Recipe.recipeBookCategory`, by the recipe's operational type and book category.
#[must_use]
pub fn recipe_book_category(recipe: UntypedRecipeRef) -> RecipeBookCategoryRef {
    let kind = recipe
        .data()
        .properties()
        .and_then(|properties| properties.recipe_book.as_ref())
        .map(|book| book.category);
    let recipe_type = recipe.recipe_type();
    if is_type(recipe_type, vanilla_recipe_types::CRAFTING.entry()) {
        return match kind {
            Some(RecipeBookCategoryKind::Crafting(CraftingBookCategory::Building)) => {
                &categories::CRAFTING_BUILDING_BLOCKS
            }
            Some(RecipeBookCategoryKind::Crafting(CraftingBookCategory::Redstone)) => {
                &categories::CRAFTING_REDSTONE
            }
            Some(RecipeBookCategoryKind::Crafting(CraftingBookCategory::Equipment)) => {
                &categories::CRAFTING_EQUIPMENT
            }
            _ => &categories::CRAFTING_MISC,
        };
    }
    let cooking = match kind {
        Some(RecipeBookCategoryKind::Cooking(category)) => category,
        _ => CookingBookCategory::Misc,
    };
    if is_type(recipe_type, vanilla_recipe_types::SMELTING.entry()) {
        match cooking {
            CookingBookCategory::Food => &categories::FURNACE_FOOD,
            CookingBookCategory::Blocks => &categories::FURNACE_BLOCKS,
            CookingBookCategory::Misc => &categories::FURNACE_MISC,
        }
    } else if is_type(recipe_type, vanilla_recipe_types::BLASTING.entry()) {
        match cooking {
            CookingBookCategory::Blocks => &categories::BLAST_FURNACE_BLOCKS,
            CookingBookCategory::Food | CookingBookCategory::Misc => {
                &categories::BLAST_FURNACE_MISC
            }
        }
    } else if is_type(recipe_type, vanilla_recipe_types::SMOKING.entry()) {
        &categories::SMOKER_FOOD
    } else if is_type(recipe_type, vanilla_recipe_types::CAMPFIRE_COOKING.entry()) {
        &categories::CAMPFIRE
    } else if is_type(recipe_type, vanilla_recipe_types::STONECUTTING.entry()) {
        &categories::STONECUTTER
    } else if is_type(recipe_type, vanilla_recipe_types::SMITHING.entry()) {
        &categories::SMITHING
    } else {
        // Vanilla `BrewingRecipe.recipeBookCategory`.
        &categories::CRAFTING_MISC
    }
}
