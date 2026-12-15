//! Vanilla criterion triggers Steel fires (`InventoryChangeTrigger`, `RecipeUnlockedTrigger`,
//! `RecipeCraftedTrigger`), each a `SimpleCriterionTrigger.trigger` over the player's
//! listeners.

use steel_registry::advancement::criterion::{CriterionInstance, TriggerKind};
use steel_registry::item_stack::ItemStack;
use steel_registry::recipe::UntypedRecipeRef;
use steel_utils::Identifier;

use crate::inventory::container::Container as _;
use crate::player::Player;

/// Vanilla `InventoryChangeTrigger.trigger`: counts the inventory's full, empty and occupied
/// slots, then tests every listener against the inventory and the changed stack.
pub(crate) fn inventory_changed(player: &Player, changed: &ItemStack) {
    let inventory: Vec<ItemStack> = {
        let inventory = player.inventory.lock();
        (0..inventory.get_container_size())
            .map(|slot| inventory.get_item(slot).clone())
            .collect()
    };
    let (mut full, mut empty, mut occupied) = (0, 0, 0);
    for stack in &inventory {
        if stack.is_empty() {
            empty += 1;
        } else {
            occupied += 1;
            if stack.count() >= stack.max_stack_size() {
                full += 1;
            }
        }
    }
    fire(player, TriggerKind::InventoryChanged, |instance| {
        matches!(instance, CriterionInstance::InventoryChanged(instance)
            if instance.matches(&inventory, changed, full, empty, occupied))
    });
}

/// Vanilla `RecipeUnlockedTrigger.trigger`.
pub(crate) fn recipe_unlocked(player: &Player, recipe: UntypedRecipeRef) {
    fire(
        player,
        TriggerKind::RecipeUnlocked,
        |instance| matches!(instance, CriterionInstance::RecipeUnlocked(instance) if instance.matches(recipe)),
    );
}

/// Vanilla `RecipeCraftedTrigger.trigger`, with the stacks the craft used.
pub(crate) fn recipe_crafted(player: &Player, recipe: UntypedRecipeRef, used: &[ItemStack]) {
    fire(player, TriggerKind::RecipeCrafted, |instance| {
        matches!(instance, CriterionInstance::RecipeCrafted(instance)
            if instance.matches(recipe, used))
    });
}

/// Vanilla `SimpleCriterionTrigger.trigger`: collects every matching listener first, then
/// awards each, with the advancements lock released between awards.
fn fire(player: &Player, kind: TriggerKind, accepts: impl Fn(&CriterionInstance) -> bool) {
    let matched: Vec<(Identifier, String)> = {
        let advancements = player.advancements.lock();
        let registry = advancements.registry();
        advancements
            .listeners(kind)
            .filter_map(|(idx, criterion)| {
                let advancement = registry.value_by_idx(idx);
                let instance = advancement.get_criterion(criterion)?;
                accepts(instance).then(|| (advancement.key().clone(), criterion.to_owned()))
            })
            .collect()
    };
    for (key, criterion) in matched {
        player.award_advancement_criterion(&key, &criterion);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::item_stack::ItemStack;
    use steel_registry::recipe::UntypedRecipeRef;
    use steel_registry::vanilla_advancements::{
        ADVENTURE_CRAFT_DECORATED_POT_USING_ONLY_SHERDS, RECIPES_BUILDING_BLOCKS_OAK_PLANKS,
    };
    use steel_registry::{REGISTRY, vanilla_game_rules, vanilla_items};
    use steel_utils::Identifier;

    use super::{inventory_changed, recipe_crafted, recipe_unlocked};
    use crate::inventory::container::Container as _;
    use crate::player::Player;
    use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};

    fn player(name: &'static str) -> (TestWorld, Arc<Player>) {
        let fixture = fresh_test_world(name);
        let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Trigger", 1).build();
        (fixture, player)
    }

    fn done(player: &Player, key: &Identifier, criterion: &str) -> bool {
        let advancements = player.advancements.lock();
        let Some(idx) = advancements.registry().get_idx_by_key(key) else {
            return false;
        };
        advancements
            .progress
            .get_progress(idx)
            .is_some_and(|progress| progress.is_criterion_done(criterion))
    }

    fn recipe(path: &'static str) -> UntypedRecipeRef {
        let Some(recipe) = REGISTRY.recipes.by_key(&Identifier::vanilla_static(path)) else {
            panic!("vanilla recipe {path} is registered");
        };
        recipe
    }

    #[test]
    fn inventory_changed_awards_the_item_criterion() {
        let (_world, player) = player("trigger_inventory");
        let logs = ItemStack::new(&vanilla_items::OAK_LOG);
        player.inventory.lock().set_item(0, logs.clone());

        inventory_changed(&player, &logs);

        assert!(done(
            &player,
            RECIPES_BUILDING_BLOCKS_OAK_PLANKS.key(),
            "has_logs"
        ));
    }

    #[test]
    fn inventory_changed_ignores_other_items() {
        let (_world, player) = player("trigger_inventory_other");
        let dirt = ItemStack::new(&vanilla_items::DIRT);
        player.inventory.lock().set_item(0, dirt.clone());

        inventory_changed(&player, &dirt);

        assert!(!done(
            &player,
            RECIPES_BUILDING_BLOCKS_OAK_PLANKS.key(),
            "has_logs"
        ));
    }

    #[test]
    fn recipe_unlocked_awards_has_the_recipe() {
        let (_world, player) = player("trigger_recipe_unlocked");

        recipe_unlocked(&player, recipe("oak_planks"));

        assert!(done(
            &player,
            RECIPES_BUILDING_BLOCKS_OAK_PLANKS.key(),
            "has_the_recipe"
        ));
    }

    #[test]
    fn recipe_crafted_matches_recipe_and_ingredients() {
        let (world, player) = player("trigger_recipe_crafted");
        // The test player has no server to announce the advancement to.
        assert!(
            world
                .world
                .set_game_rule(&vanilla_game_rules::SHOW_ADVANCEMENT_MESSAGES, false)
        );
        let key = ADVENTURE_CRAFT_DECORATED_POT_USING_ONLY_SHERDS.key();
        let bricks = vec![ItemStack::new(&vanilla_items::BRICK); 4];
        let sherds = [
            ItemStack::new(&vanilla_items::ANGLER_POTTERY_SHERD),
            ItemStack::new(&vanilla_items::ARCHER_POTTERY_SHERD),
            ItemStack::new(&vanilla_items::ARMS_UP_POTTERY_SHERD),
            ItemStack::new(&vanilla_items::BLADE_POTTERY_SHERD),
        ];

        recipe_crafted(&player, recipe("decorated_pot"), &bricks);
        assert!(!done(&player, key, "pot_crafted_using_only_sherds"));

        recipe_crafted(&player, recipe("decorated_pot"), &sherds);
        assert!(done(&player, key, "pot_crafted_using_only_sherds"));
    }
}
