//! Passive smithing recipe data and input snapshots.

use steel_utils::{DowncastType, DowncastTypeKey};

use crate::RegistryHolder;
use crate::data_components::components::ArmorTrim;
use crate::data_components::vanilla_components::{PROVIDES_TRIM_MATERIAL, TRIM};
use crate::item_stack::ItemStack;
use crate::item_stack_template::ItemStackTemplate;
use crate::trim_pattern::TrimPatternRef;

use super::display::RecipeDisplay;
use super::{
    Ingredient, RecipeData, RecipeInput, RecipeMatches, RecipeProperties, RecipeTypeEntryRef,
};

#[derive(Debug)]
pub struct SmithingTransformRecipe {
    pub properties: RecipeProperties,
    pub template: Option<Ingredient>,
    pub base: Ingredient,
    pub addition: Option<Ingredient>,
    pub result: ItemStackTemplate,
}

#[derive(Debug)]
pub struct SmithingTrimRecipe {
    pub properties: RecipeProperties,
    pub template: Ingredient,
    pub base: Ingredient,
    pub addition: Ingredient,
    pub pattern: TrimPatternRef,
}

/// Every vanilla serializer whose operational type is `minecraft:smithing`.
#[derive(Debug)]
pub enum SmithingRecipe {
    Transform(SmithingTransformRecipe),
    Trim(SmithingTrimRecipe),
}

impl SmithingRecipe {
    #[must_use]
    pub const fn properties(&self) -> &RecipeProperties {
        match self {
            Self::Transform(recipe) => &recipe.properties,
            Self::Trim(recipe) => &recipe.properties,
        }
    }

    /// Vanilla `SmithingRecipe.assemble`.
    #[must_use]
    pub fn assemble(&self, input: &SmithingRecipeInput) -> ItemStack {
        match self {
            // Vanilla `TransmuteRecipe.createWithOriginalComponents`.
            Self::Transform(recipe) => recipe
                .result
                .apply(recipe.result.count(), input.base.components_patch()),
            Self::Trim(recipe) => apply_trim(&input.base, &input.addition, recipe.pattern),
        }
    }

    /// The optional template ingredient (vanilla `templateIngredient`).
    #[must_use]
    pub const fn template_ingredient(&self) -> Option<&Ingredient> {
        match self {
            Self::Transform(recipe) => recipe.template.as_ref(),
            Self::Trim(recipe) => Some(&recipe.template),
        }
    }

    /// The base ingredient (vanilla `baseIngredient`).
    #[must_use]
    pub const fn base_ingredient(&self) -> &Ingredient {
        match self {
            Self::Transform(recipe) => &recipe.base,
            Self::Trim(recipe) => &recipe.base,
        }
    }

    /// The optional addition ingredient (vanilla `additionIngredient`).
    #[must_use]
    pub const fn addition_ingredient(&self) -> Option<&Ingredient> {
        match self {
            Self::Transform(recipe) => recipe.addition.as_ref(),
            Self::Trim(recipe) => Some(&recipe.addition),
        }
    }
}

/// Vanilla `SmithingTrimRecipe.applyTrim`.
fn apply_trim(base: &ItemStack, material_item: &ItemStack, pattern: TrimPatternRef) -> ItemStack {
    let Some(material) = material_item.get(PROVIDES_TRIM_MATERIAL) else {
        return ItemStack::empty();
    };
    let new_trim = ArmorTrim::new(
        material.material().clone(),
        RegistryHolder::Reference(pattern),
    );
    if base.get(TRIM) == Some(&new_trim) {
        return ItemStack::empty();
    }
    let mut trimmed = base.copy_with_count(1);
    trimmed.set(TRIM, new_trim);
    trimmed
}

// SAFETY: This Steel-owned key uniquely identifies the unified vanilla smithing data enum.
unsafe impl DowncastType for SmithingRecipe {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:recipe_data/smithing");
}

impl RecipeData for SmithingRecipe {
    fn properties(&self) -> Option<&RecipeProperties> {
        Some(self.properties())
    }

    fn display(&self, _recipe_type: RecipeTypeEntryRef) -> Vec<RecipeDisplay> {
        super::display::recipes::smithing(self)
    }
}

#[derive(Debug, Clone)]
pub struct SmithingRecipeInput {
    pub template: ItemStack,
    pub base: ItemStack,
    pub addition: ItemStack,
}

impl SmithingRecipeInput {
    #[must_use]
    pub const fn new(template: ItemStack, base: ItemStack, addition: ItemStack) -> Self {
        Self {
            template,
            base,
            addition,
        }
    }
}

// SAFETY: This Steel-owned key uniquely identifies a smithing matching snapshot.
unsafe impl DowncastType for SmithingRecipeInput {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:recipe_input/smithing");
}

impl RecipeInput for SmithingRecipeInput {
    fn is_empty(&self) -> bool {
        self.template.is_empty() && self.base.is_empty() && self.addition.is_empty()
    }
}

impl RecipeMatches<SmithingRecipeInput> for SmithingRecipe {
    fn matches(&self, input: &SmithingRecipeInput) -> bool {
        optional_ingredient_matches(self.template_ingredient(), &input.template)
            && self.base_ingredient().test(&input.base)
            && optional_ingredient_matches(self.addition_ingredient(), &input.addition)
    }
}

fn optional_ingredient_matches(ingredient: Option<&Ingredient>, stack: &ItemStack) -> bool {
    match ingredient {
        Some(ingredient) => ingredient.test(stack),
        None => stack.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use crate::RegistryHolder;
    use crate::data_components::vanilla_components::{DAMAGE, PROVIDES_TRIM_MATERIAL, TRIM};
    use crate::item_stack::ItemStack;
    use crate::{init_vanilla_registry, vanilla_items, vanilla_recipes};

    use super::{SmithingRecipe, SmithingRecipeInput};

    fn coast_trim() -> &'static SmithingRecipe {
        vanilla_recipes::COAST_ARMOR_TRIM_SMITHING_TEMPLATE_SMITHING_TRIM.data()
    }

    fn trim_input(base: ItemStack, addition: ItemStack) -> SmithingRecipeInput {
        SmithingRecipeInput::new(
            ItemStack::new(&vanilla_items::COAST_ARMOR_TRIM_SMITHING_TEMPLATE),
            base,
            addition,
        )
    }

    #[test]
    fn transform_moves_base_components_onto_the_result_item() {
        init_vanilla_registry();
        let mut base = ItemStack::new(&vanilla_items::DIAMOND_SWORD);
        base.set(DAMAGE, 7);
        let input = SmithingRecipeInput::new(
            ItemStack::new(&vanilla_items::NETHERITE_UPGRADE_SMITHING_TEMPLATE),
            base,
            ItemStack::new(&vanilla_items::NETHERITE_INGOT),
        );

        let result = vanilla_recipes::NETHERITE_SWORD_SMITHING
            .data()
            .assemble(&input);

        assert!(result.is(&vanilla_items::NETHERITE_SWORD));
        assert_eq!(result.count(), 1);
        assert_eq!(result.get(DAMAGE), Some(&7));
    }

    #[test]
    fn trim_applies_the_addition_material_and_recipe_pattern_to_one_base_item() {
        init_vanilla_registry();
        let SmithingRecipe::Trim(recipe) = coast_trim() else {
            panic!("coast trim must remain a trim recipe");
        };
        let addition = ItemStack::new(&vanilla_items::GOLD_INGOT);
        let material = addition
            .get(PROVIDES_TRIM_MATERIAL)
            .expect("gold provides a trim material")
            .material()
            .clone();
        let base = ItemStack::with_count(&vanilla_items::IRON_CHESTPLATE, 1);

        let result = coast_trim().assemble(&trim_input(base, addition));

        assert!(result.is(&vanilla_items::IRON_CHESTPLATE));
        assert_eq!(result.count(), 1);
        let trim = result.get(TRIM).expect("trim applied");
        assert_eq!(trim.material(), &material);
        assert_eq!(trim.pattern(), &RegistryHolder::Reference(recipe.pattern));
    }

    #[test]
    fn trim_is_empty_when_the_base_already_has_the_same_trim() {
        init_vanilla_registry();
        let gold = || ItemStack::new(&vanilla_items::GOLD_INGOT);
        let trimmed = coast_trim().assemble(&trim_input(
            ItemStack::new(&vanilla_items::IRON_CHESTPLATE),
            gold(),
        ));

        let again = coast_trim().assemble(&trim_input(trimmed, gold()));

        assert!(again.is_empty());
    }

    #[test]
    fn trim_is_empty_when_the_addition_provides_no_material() {
        init_vanilla_registry();

        let result = coast_trim().assemble(&trim_input(
            ItemStack::new(&vanilla_items::IRON_CHESTPLATE),
            ItemStack::new(&vanilla_items::STONE),
        ));

        assert!(result.is_empty());
    }
}
