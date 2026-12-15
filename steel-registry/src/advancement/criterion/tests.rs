use steel_utils::Identifier;

use super::{
    CriterionInstance, InventoryChangeInstance, InventorySlotsPredicate, RecipeCraftedInstance,
};
use crate::data_component_predicate::DataComponentMatchers;
use crate::item_predicate::{IntBounds, ItemPredicate};
use crate::item_stack::ItemStack;
use crate::items::ItemRef;
use crate::registry::holder_set::RegistryHolderSet;
use crate::vanilla_advancements::{ADVENTURE_KILL_A_MOB, RECIPES_BUILDING_BLOCKS_OAK_PLANKS};
use crate::{REGISTRY, init_vanilla_registry, vanilla_items};

fn item(item: ItemRef) -> ItemPredicate {
    ItemPredicate::new(
        Some(RegistryHolderSet::Direct(vec![item])),
        IntBounds::ANY,
        DataComponentMatchers::ANY,
    )
}

fn tag(path: &'static str) -> ItemPredicate {
    ItemPredicate::new(
        Some(RegistryHolderSet::Tag(Identifier::vanilla_static(path))),
        IntBounds::ANY,
        DataComponentMatchers::ANY,
    )
}

fn stacks(items: &[ItemRef]) -> Vec<ItemStack> {
    items.iter().map(|item| ItemStack::new(item)).collect()
}

fn inventory_change(items: Vec<ItemPredicate>) -> InventoryChangeInstance {
    InventoryChangeInstance {
        slots: InventorySlotsPredicate::ANY,
        items,
    }
}

#[test]
fn one_item_predicate_tests_only_the_changed_item() {
    init_vanilla_registry();
    let instance = inventory_change(vec![item(&vanilla_items::IRON_INGOT)]);
    let inventory = stacks(&[&vanilla_items::IRON_INGOT]);

    assert!(instance.matches(&inventory, &inventory[0], 0, 0, 1));
    assert!(!instance.matches(&inventory, &ItemStack::empty(), 0, 0, 1));
}

#[test]
fn several_item_predicates_each_need_an_inventory_stack() {
    init_vanilla_registry();
    let instance = inventory_change(vec![
        item(&vanilla_items::IRON_INGOT),
        item(&vanilla_items::STICK),
    ]);
    let both = stacks(&[&vanilla_items::IRON_INGOT, &vanilla_items::STICK]);
    let iron_only = stacks(&[&vanilla_items::IRON_INGOT]);

    assert!(instance.matches(&both, &both[0], 0, 0, 2));
    assert!(!instance.matches(&iron_only, &iron_only[0], 0, 0, 1));
}

#[test]
fn slot_bounds_gate_the_match() {
    init_vanilla_registry();
    let Some(at_least_ten) = IntBounds::new(Some(10), None) else {
        panic!("min 10 is a valid bound");
    };
    let instance = InventoryChangeInstance {
        slots: InventorySlotsPredicate {
            occupied: at_least_ten,
            ..InventorySlotsPredicate::ANY
        },
        items: Vec::new(),
    };
    let changed = ItemStack::new(&vanilla_items::STICK);

    assert!(!instance.matches(&[], &changed, 0, 0, 9));
    assert!(instance.matches(&[], &changed, 0, 0, 10));
}

#[test]
fn recipe_crafted_ingredients_consume_distinct_stacks() {
    init_vanilla_registry();
    let Some(recipe) = REGISTRY
        .recipes
        .by_key(&Identifier::vanilla_static("decorated_pot"))
    else {
        panic!("the decorated pot recipe is registered");
    };
    let instance = RecipeCraftedInstance {
        recipes: vec![recipe],
        ingredients: vec![tag("decorated_pot_sherds"), tag("decorated_pot_sherds")],
    };

    assert!(!instance.matches(recipe, &stacks(&[&vanilla_items::ANGLER_POTTERY_SHERD])));
    assert!(instance.matches(
        recipe,
        &stacks(&[
            &vanilla_items::ANGLER_POTTERY_SHERD,
            &vanilla_items::ARCHER_POTTERY_SHERD
        ])
    ));
}

#[test]
fn oak_planks_recipe_advancement_is_generated_typed() {
    init_vanilla_registry();
    let advancement = &*RECIPES_BUILDING_BLOCKS_OAK_PLANKS;
    let Some(CriterionInstance::InventoryChanged(has_logs)) = advancement.get_criterion("has_logs")
    else {
        panic!("has_logs is an inventory_changed criterion");
    };
    assert_eq!(has_logs.items.len(), 1);
    assert!(has_logs.matches(&[], &ItemStack::new(&vanilla_items::OAK_LOG), 0, 0, 1));
    assert!(!has_logs.matches(&[], &ItemStack::new(&vanilla_items::BIRCH_LOG), 0, 0, 1));

    let Some(CriterionInstance::RecipeUnlocked(has_the_recipe)) =
        advancement.get_criterion("has_the_recipe")
    else {
        panic!("has_the_recipe is a recipe_unlocked criterion");
    };
    let Some(oak_planks) = REGISTRY
        .recipes
        .by_key(&Identifier::vanilla_static("oak_planks"))
    else {
        panic!("the oak planks recipe is registered");
    };
    assert!(has_the_recipe.matches(oak_planks));
}

#[test]
fn unported_trigger_criteria_are_unsupported() {
    init_vanilla_registry();
    let advancement = &*ADVENTURE_KILL_A_MOB;
    let Some(criterion) = advancement.get_criterion("minecraft:zombie") else {
        panic!("kill_a_mob has a zombie criterion");
    };
    assert!(matches!(criterion, CriterionInstance::Unsupported(_)));
    assert_eq!(criterion.trigger_kind(), None);
}
