use steel_registry::REGISTRY;
use steel_utils::Identifier;

use crate::test_support::command::{CommandFixture, with_command_fixture};

fn knows(fixture: &CommandFixture, path: &'static str) -> bool {
    fixture
        .operator
        .recipe_book
        .lock()
        .contains(&Identifier::vanilla_static(path))
}

#[test]
fn recipe_give_one_recipe_to_self() {
    with_command_fixture("recipe_give_one", |fixture| {
        let outcome = fixture.run("recipe give @s minecraft:oak_planks");

        assert!(outcome.success);
        assert_eq!(outcome.result, 1);
        assert_eq!(outcome.messages, ["Unlocked 1 recipe(s) for Operator"]);
        assert!(knows(fixture, "oak_planks"));
    });
}

#[test]
fn recipe_give_all_counts_every_learnable_recipe() {
    with_command_fixture("recipe_give_all", |fixture| {
        let learnable_entries: usize = REGISTRY
            .recipes
            .iter()
            .filter(|recipe| !recipe.is_special())
            .map(|recipe| REGISTRY.recipes.displays_for(recipe.key()).len())
            .sum();

        let outcome = fixture.run("recipe give @s *");

        assert!(outcome.success);
        assert_eq!(outcome.result as usize, learnable_entries);
        assert!(knows(fixture, "crafting_table"));
        assert!(!knows(fixture, "repair_item"));
    });
}

#[test]
fn recipe_give_known_recipe_fails() {
    with_command_fixture("recipe_give_known", |fixture| {
        assert!(fixture.run("recipe give @s minecraft:oak_planks").success);

        let outcome = fixture.run("recipe give @s minecraft:oak_planks");

        assert!(!outcome.success);
        assert_eq!(outcome.messages, ["No new recipes were learned"]);
    });
}

#[test]
fn recipe_take_removes_and_reports() {
    with_command_fixture("recipe_take", |fixture| {
        assert!(fixture.run("recipe give @s minecraft:oak_planks").success);

        let outcome = fixture.run("recipe take @s minecraft:oak_planks");

        assert!(outcome.success);
        assert_eq!(outcome.messages, ["Took 1 recipe(s) from Operator"]);
        assert!(!knows(fixture, "oak_planks"));
    });
}

#[test]
fn recipe_give_rejects_special_recipes() {
    with_command_fixture("recipe_give_special", |fixture| {
        let outcome = fixture.run("recipe give @s minecraft:repair_item");

        assert!(!outcome.success);
        assert_eq!(outcome.messages, ["Unknown recipe: minecraft:repair_item"]);
    });
}
