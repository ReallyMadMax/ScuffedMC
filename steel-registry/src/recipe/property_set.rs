//! Vanilla `RecipePropertySet`s and the stonecutter selection list.
//!
//! Both are derived from the frozen recipe registry the way vanilla's
//! `RecipeManager.finalizeRecipeLoading` derives them, and both are synchronized
//! to clients by `ClientboundUpdateRecipesPacket`.

use rustc_hash::FxHashSet;
use steel_utils::Identifier;

use crate::RegistryEntry;
use crate::item_stack::ItemStack;
use crate::recipe::display::RecipeDisplays;

use super::{
    BrewingRecipe, CookingRecipe, Ingredient, RecipeInput, RecipeMatches, RecipeRegistry,
    RecipeType, SingleItemRecipeInput, SmithingRecipe, StonecuttingRecipe, TypedRecipeRef,
    vanilla_recipe_types,
};

/// Vanilla `RecipePropertySet` registry keys.
pub mod vanilla_recipe_property_sets {
    use steel_utils::Identifier;

    pub static SMITHING_BASE: Identifier = Identifier::vanilla_static("smithing_base");
    pub static SMITHING_TEMPLATE: Identifier = Identifier::vanilla_static("smithing_template");
    pub static SMITHING_ADDITION: Identifier = Identifier::vanilla_static("smithing_addition");
    pub static FURNACE_INPUT: Identifier = Identifier::vanilla_static("furnace_input");
    pub static BLAST_FURNACE_INPUT: Identifier = Identifier::vanilla_static("blast_furnace_input");
    pub static SMOKER_INPUT: Identifier = Identifier::vanilla_static("smoker_input");
    pub static CAMPFIRE_INPUT: Identifier = Identifier::vanilla_static("campfire_input");
    pub static BREWING_INPUTS: Identifier = Identifier::vanilla_static("brewing_input");
    pub static BREWING_REAGENTS: Identifier = Identifier::vanilla_static("brewing_reagent");
}

/// Vanilla `RecipePropertySet`: every item accepted by one recipe input role.
#[derive(Debug, Default)]
pub struct RecipePropertySet {
    /// Registry ids of the accepted items.
    items: FxHashSet<usize>,
}

impl RecipePropertySet {
    /// Vanilla `RecipePropertySet.EMPTY`.
    pub(crate) fn empty() -> &'static Self {
        static EMPTY: std::sync::LazyLock<RecipePropertySet> =
            std::sync::LazyLock::new(RecipePropertySet::default);
        &EMPTY
    }

    /// Vanilla `RecipePropertySet.create`: the union of the ingredients' items.
    fn create<'a>(ingredients: impl IntoIterator<Item = &'a Ingredient>) -> Self {
        let items = ingredients
            .into_iter()
            .flat_map(Ingredient::get_items)
            .map(RegistryEntry::id)
            .collect();
        Self { items }
    }

    /// Vanilla `RecipePropertySet.test`.
    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        self.items.contains(&stack.item.id())
    }

    /// Registry ids of the accepted items, ascending so synchronization is deterministic.
    #[must_use]
    pub fn item_ids(&self) -> Vec<usize> {
        let mut ids: Vec<_> = self.items.iter().copied().collect();
        ids.sort_unstable();
        ids
    }
}

/// A stonecutter recipe as vanilla `SelectableRecipe.SingleInputEntry` lists it.
pub type StonecutterRecipeRef = TypedRecipeRef<StonecuttingRecipe, SingleItemRecipeInput>;

/// Recipe data vanilla derives once recipe loading finishes.
pub(super) struct DerivedRecipeData {
    property_sets: Vec<(&'static Identifier, RecipePropertySet)>,
    stonecutter_recipes: Vec<StonecutterRecipeRef>,
    displays: RecipeDisplays,
}

impl DerivedRecipeData {
    pub(super) fn derive(registry: &RecipeRegistry) -> Self {
        use vanilla_recipe_property_sets as keys;

        let smithing: Vec<&SmithingRecipe> = typed_data(registry, &vanilla_recipe_types::SMITHING);
        let brewing: Vec<&BrewingRecipe> = typed_data(registry, &vanilla_recipe_types::BREWING);
        let cooking_inputs = |recipe_type| {
            RecipePropertySet::create(
                typed_data(registry, recipe_type)
                    .into_iter()
                    .map(|recipe: &CookingRecipe| &recipe.ingredient),
            )
        };
        let property_sets = vec![
            (
                &keys::SMITHING_ADDITION,
                RecipePropertySet::create(
                    smithing
                        .iter()
                        .filter_map(|recipe| recipe.addition_ingredient()),
                ),
            ),
            (
                &keys::SMITHING_BASE,
                RecipePropertySet::create(smithing.iter().map(|recipe| recipe.base_ingredient())),
            ),
            (
                &keys::SMITHING_TEMPLATE,
                RecipePropertySet::create(
                    smithing
                        .iter()
                        .filter_map(|recipe| recipe.template_ingredient()),
                ),
            ),
            (
                &keys::FURNACE_INPUT,
                cooking_inputs(&vanilla_recipe_types::SMELTING),
            ),
            (
                &keys::BLAST_FURNACE_INPUT,
                cooking_inputs(&vanilla_recipe_types::BLASTING),
            ),
            (
                &keys::SMOKER_INPUT,
                cooking_inputs(&vanilla_recipe_types::SMOKING),
            ),
            (
                &keys::CAMPFIRE_INPUT,
                cooking_inputs(&vanilla_recipe_types::CAMPFIRE_COOKING),
            ),
            (
                &keys::BREWING_INPUTS,
                RecipePropertySet::create(brewing.iter().map(|recipe| &recipe.input.ingredient)),
            ),
            (
                &keys::BREWING_REAGENTS,
                RecipePropertySet::create(brewing.iter().map(|recipe| &recipe.reagent.ingredient)),
            ),
        ];
        let stonecutter_recipes = registry
            .by_type(&vanilla_recipe_types::STONECUTTING)
            .iter()
            .collect();
        Self {
            property_sets,
            stonecutter_recipes,
            displays: RecipeDisplays::build(registry.iter()),
        }
    }

    pub(super) const fn displays(&self) -> &RecipeDisplays {
        &self.displays
    }

    pub(super) fn property_set(&self, key: &Identifier) -> &RecipePropertySet {
        self.property_sets
            .iter()
            .find_map(|(set_key, set)| (*set_key == key).then_some(set))
            .unwrap_or_else(|| RecipePropertySet::empty())
    }

    pub(super) fn property_sets(&self) -> &[(&'static Identifier, RecipePropertySet)] {
        &self.property_sets
    }

    pub(super) fn stonecutter_recipes(&self) -> &[StonecutterRecipeRef] {
        &self.stonecutter_recipes
    }
}

fn typed_data<D: RecipeMatches<I> + steel_utils::DowncastType, I: RecipeInput>(
    registry: &RecipeRegistry,
    recipe_type: &'static RecipeType<D, I>,
) -> Vec<&'static D> {
    registry
        .by_type(recipe_type)
        .iter()
        .map(TypedRecipeRef::data)
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::item_stack::ItemStack;
    use crate::{REGISTRY, init_vanilla_registry, vanilla_items};

    use super::vanilla_recipe_property_sets as keys;

    #[test]
    fn smithing_property_sets_collect_each_input_role() {
        init_vanilla_registry();
        let recipes = &REGISTRY.recipes;
        let base = recipes.property_set(&keys::SMITHING_BASE);
        let template = recipes.property_set(&keys::SMITHING_TEMPLATE);
        let addition = recipes.property_set(&keys::SMITHING_ADDITION);

        assert!(base.test(&ItemStack::new(&vanilla_items::DIAMOND_SWORD)));
        assert!(base.test(&ItemStack::new(&vanilla_items::IRON_CHESTPLATE)));
        assert!(template.test(&ItemStack::new(
            &vanilla_items::NETHERITE_UPGRADE_SMITHING_TEMPLATE
        )));
        assert!(addition.test(&ItemStack::new(&vanilla_items::GOLD_INGOT)));
        assert!(!base.test(&ItemStack::new(&vanilla_items::STONE)));
        assert!(!template.test(&ItemStack::empty()));
    }

    #[test]
    fn cooking_property_sets_follow_their_recipe_type() {
        init_vanilla_registry();
        let recipes = &REGISTRY.recipes;
        let raw_iron = ItemStack::new(&vanilla_items::RAW_IRON);
        let raw_beef = ItemStack::new(&vanilla_items::BEEF);

        assert!(recipes.property_set(&keys::FURNACE_INPUT).test(&raw_iron));
        assert!(
            recipes
                .property_set(&keys::BLAST_FURNACE_INPUT)
                .test(&raw_iron)
        );
        assert!(!recipes.property_set(&keys::SMOKER_INPUT).test(&raw_iron));
        assert!(recipes.property_set(&keys::SMOKER_INPUT).test(&raw_beef));
        assert!(recipes.property_set(&keys::CAMPFIRE_INPUT).test(&raw_beef));
    }

    #[test]
    fn unknown_property_set_is_empty() {
        init_vanilla_registry();
        let set = REGISTRY
            .recipes
            .property_set(&steel_utils::Identifier::vanilla_static(
                "not_a_property_set",
            ));

        assert!(!set.test(&ItemStack::new(&vanilla_items::NETHER_WART)));
        assert!(set.item_ids().is_empty());
    }

    #[test]
    fn stonecutter_recipes_are_every_stonecutting_recipe_in_key_order() {
        init_vanilla_registry();
        let recipes = REGISTRY.recipes.stonecutter_recipes();

        assert_eq!(
            recipes.len(),
            REGISTRY
                .recipes
                .by_type(&crate::recipe::vanilla_recipe_types::STONECUTTING)
                .len()
        );
        assert!(recipes.windows(2).all(|pair| pair[0].key() < pair[1].key()));
        let stone = ItemStack::new(&vanilla_items::STONE);
        assert!(
            recipes
                .iter()
                .any(|recipe| recipe.data().ingredient.test(&stone)
                    && ItemStack::new(recipe.data().result.item()).is(&vanilla_items::STONE_SLAB))
        );
    }
}
