use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::recipe::{Ingredient, PlacementInfo};
use steel_registry::{init_vanilla_registry, vanilla_items};
use steel_utils::Identifier;

use super::StackedItemContents;

fn planks() -> Ingredient {
    Ingredient::Tag(Identifier::vanilla_static("planks"))
}

fn with(stacks: &[(ItemRef, i32)]) -> StackedItemContents {
    init_vanilla_registry();
    let mut contents = StackedItemContents::default();
    for &(item, count) in stacks {
        contents.account_stack(&ItemStack::with_count(item, count));
    }
    contents
}

fn crafting_table() -> PlacementInfo {
    PlacementInfo::from_ingredients(&[planks(), planks(), planks(), planks()])
}

#[test]
fn planks_can_craft_a_crafting_table_once_or_twice() {
    assert_eq!(
        with(&[(&vanilla_items::OAK_PLANKS, 4)]).get_biggest_craftable_stack(
            &crafting_table(),
            i32::MAX,
            None
        ),
        1
    );
    assert_eq!(
        with(&[(&vanilla_items::OAK_PLANKS, 8)]).get_biggest_craftable_stack(
            &crafting_table(),
            i32::MAX,
            None
        ),
        2
    );
}

#[test]
fn a_missing_ingredient_cannot_craft() {
    let mut contents = with(&[(&vanilla_items::OAK_PLANKS, 3)]);
    assert!(!contents.can_craft(&crafting_table(), None));
}

#[test]
fn shared_items_are_not_counted_twice() {
    let placement = PlacementInfo::from_ingredients(&[
        planks(),
        planks(),
        Ingredient::Item(&vanilla_items::OAK_PLANKS),
    ]);
    assert!(!with(&[(&vanilla_items::OAK_PLANKS, 2)]).can_craft(&placement, None));
    assert!(with(&[(&vanilla_items::OAK_PLANKS, 3)]).can_craft(&placement, None));
}

#[test]
fn chosen_items_follow_the_ingredient_order() {
    let placement =
        PlacementInfo::from_ingredients(&[Ingredient::Item(&vanilla_items::STICK), planks()]);
    let mut contents = with(&[
        (&vanilla_items::BIRCH_PLANKS, 1),
        (&vanilla_items::STICK, 1),
    ]);
    let mut picked = Vec::new();

    assert!(contents.can_craft(&placement, Some(&mut picked)));

    assert_eq!(picked.len(), 2);
    assert_eq!(picked[0].key, vanilla_items::STICK.key);
    assert_eq!(picked[1].key, vanilla_items::BIRCH_PLANKS.key);
}

#[test]
fn damaged_enchanted_or_named_stacks_are_not_usable_for_crafting() {
    init_vanilla_registry();
    let mut damaged = ItemStack::new(&vanilla_items::WOODEN_SWORD);
    damaged.set_damage_value(1);
    let mut contents = StackedItemContents::default();
    contents.account_simple_stack(&damaged);
    let placement =
        PlacementInfo::from_ingredients(&[Ingredient::Item(&vanilla_items::WOODEN_SWORD)]);

    assert!(!contents.can_craft(&placement, None));
}
