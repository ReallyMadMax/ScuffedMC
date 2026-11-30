//! Vanilla brewing recipes (`minecraft:brewing`), data-driven since 26.x.

use steel_utils::{DowncastType, DowncastTypeKey};

use crate::REGISTRY;
use crate::RegistryReference;
use crate::data_components::components::PotionContents;
use crate::data_components::vanilla_components::POTION_CONTENTS;
use crate::item_stack::ItemStack;
use crate::item_stack_template::ItemStackTemplate;
use crate::potion::Potion;
use crate::vanilla_item_tags::ItemTag;

use super::{
    Ingredient, RecipeData, RecipeInput, RecipeMatches, RecipeProperties,
    vanilla_recipe_property_sets,
};

/// Vanilla `PotionIngredient`: an item ingredient with an optional `PotionsPredicate`.
#[derive(Debug)]
pub struct PotionIngredient {
    pub ingredient: Ingredient,
    /// Vanilla `PotionsPredicate.potions`; `None` accepts any (or no) potion contents.
    pub potions: Option<&'static [RegistryReference<Potion>]>,
}

impl PotionIngredient {
    /// Vanilla `PotionIngredient.isPotionInput`: a bottle-slot item.
    #[must_use]
    pub fn is_potion_input(stack: &ItemStack) -> bool {
        REGISTRY
            .recipes
            .property_set(&vanilla_recipe_property_sets::BREWING_INPUTS)
            .test(stack)
            || stack.item().has_tag(&ItemTag::BREWING_POTION_INPUTS)
    }

    /// Vanilla `PotionIngredient.test`.
    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        if !self.ingredient.test(stack) {
            return false;
        }
        let Some(potions) = self.potions else {
            return true;
        };
        // Vanilla `SingleComponentItemPredicate.matches`: the component must be present, and
        // `PotionsPredicate.matches` needs a potion within the set.
        stack
            .get(POTION_CONTENTS)
            .and_then(PotionContents::potion)
            .is_some_and(|potion| potions.contains(&potion))
    }
}

/// Vanilla `BrewingRecipe`.
#[derive(Debug)]
pub struct BrewingRecipe {
    pub properties: RecipeProperties,
    pub input: PotionIngredient,
    pub reagent: PotionIngredient,
    pub output: ItemStackTemplate,
}

impl BrewingRecipe {
    /// Vanilla `BrewingRecipe.assemble`, which ignores its input.
    #[must_use]
    pub fn assemble(&self, _input: &BrewingInput) -> ItemStack {
        self.output.create()
    }
}

// SAFETY: This Steel-owned key uniquely identifies vanilla brewing recipe data.
unsafe impl DowncastType for BrewingRecipe {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:recipe_data/brewing");
}

impl RecipeData for BrewingRecipe {
    fn properties(&self) -> Option<&RecipeProperties> {
        Some(&self.properties)
    }
}

/// Vanilla `BrewingInput`: one bottle slot paired with the reagent.
#[derive(Debug, Clone)]
pub struct BrewingInput {
    pub input: ItemStack,
    pub reagent: ItemStack,
}

impl BrewingInput {
    #[must_use]
    pub const fn new(input: ItemStack, reagent: ItemStack) -> Self {
        Self { input, reagent }
    }
}

// SAFETY: This Steel-owned key uniquely identifies a brewing matching snapshot.
unsafe impl DowncastType for BrewingInput {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:recipe_input/brewing");
}

impl RecipeInput for BrewingInput {
    /// Vanilla `BrewingInput.isEmpty`.
    fn is_empty(&self) -> bool {
        self.input.is_empty() && self.reagent.is_empty()
    }
}

impl RecipeMatches<BrewingInput> for BrewingRecipe {
    fn matches(&self, input: &BrewingInput) -> bool {
        self.input.test(&input.input) && self.reagent.test(&input.reagent)
    }
}

#[cfg(test)]
mod tests {
    use crate::data_components::components::PotionContents;
    use crate::data_components::vanilla_components::POTION_CONTENTS;
    use crate::item_stack::ItemStack;
    use crate::recipe::vanilla_recipe_types;
    use crate::{
        REGISTRY, RegistryReference, init_vanilla_registry, vanilla_items, vanilla_potions,
    };

    use super::BrewingInput;

    fn potion(item: crate::items::ItemRef, potion: &'static crate::potion::Potion) -> ItemStack {
        let mut stack = ItemStack::new(item);
        stack.set(
            POTION_CONTENTS,
            PotionContents::new(Some(RegistryReference::new(potion)), None, Vec::new(), None),
        );
        stack
    }

    fn brew(input: ItemStack, reagent: crate::items::ItemRef) -> Option<ItemStack> {
        let input = BrewingInput::new(input, ItemStack::new(reagent));
        REGISTRY
            .recipes
            .find_match(&vanilla_recipe_types::BREWING, &input)
            .map(|recipe| recipe.data().assemble(&input))
    }

    #[test]
    fn awkward_potion_and_magma_cream_brew_fire_resistance() {
        init_vanilla_registry();

        let result = brew(
            potion(&vanilla_items::POTION, &vanilla_potions::AWKWARD),
            &vanilla_items::MAGMA_CREAM,
        )
        .expect("fire resistance recipe");

        assert!(result.is(&vanilla_items::POTION));
        assert_eq!(
            result.get(POTION_CONTENTS).and_then(PotionContents::potion),
            Some(RegistryReference::new(&vanilla_potions::FIRE_RESISTANCE))
        );
    }

    #[test]
    fn wrong_potion_or_missing_contents_do_not_brew() {
        init_vanilla_registry();

        // Golden carrots only brew from awkward potions.
        assert!(
            brew(
                potion(&vanilla_items::POTION, &vanilla_potions::WATER),
                &vanilla_items::GOLDEN_CARROT
            )
            .is_none()
        );
        assert!(
            brew(
                ItemStack::new(&vanilla_items::POTION),
                &vanilla_items::GOLDEN_CARROT
            )
            .is_none()
        );
    }

    #[test]
    fn potion_inputs_include_brewing_inputs_and_the_potion_input_tag() {
        use super::PotionIngredient;
        init_vanilla_registry();

        assert!(PotionIngredient::is_potion_input(&ItemStack::new(
            &vanilla_items::POTION
        )));
        assert!(PotionIngredient::is_potion_input(&ItemStack::new(
            &vanilla_items::GLASS_BOTTLE
        )));
        assert!(!PotionIngredient::is_potion_input(&ItemStack::new(
            &vanilla_items::STONE
        )));
    }

    #[test]
    fn brewing_property_sets_collect_inputs_and_reagents() {
        use crate::recipe::vanilla_recipe_property_sets as keys;
        init_vanilla_registry();

        let inputs = REGISTRY.recipes.property_set(&keys::BREWING_INPUTS);
        let reagents = REGISTRY.recipes.property_set(&keys::BREWING_REAGENTS);

        assert!(inputs.test(&ItemStack::new(&vanilla_items::SPLASH_POTION)));
        assert!(reagents.test(&ItemStack::new(&vanilla_items::NETHER_WART)));
        assert!(reagents.test(&ItemStack::new(&vanilla_items::STONE)));
        assert!(!reagents.test(&ItemStack::new(&vanilla_items::DIRT)));
    }
}
