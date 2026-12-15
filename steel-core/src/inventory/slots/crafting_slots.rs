use crate::player::player_inventory::Prediction;
use std::sync::Arc;

use steel_registry::REGISTRY;
use steel_registry::item_stack::ItemStack;
use steel_utils::locks::Shared;

use crate::inventory::container::{CraftingContainer, ResultContainer};
use crate::{
    inventory::{
        container::Container,
        lock::{ContainerId, ContainerLockGuard, ContainerRef},
        recipe_manager,
        slots::result_handler::ResultHandler,
    },
    player::Player,
};

/// A Recipe Handler for Crafting Recipes
#[derive(Clone)]
pub struct CraftingHandler {
    crafting_container: Shared<CraftingContainer>,
    result_container: Shared<ResultContainer>,
    grid_size: usize,
}

impl CraftingHandler {
    fn wand(crafting: &CraftingContainer, player: &Player) -> Option<ItemStack> {
        if crafting.width() != 3
            || !player
                .server
                .upgrade()
                .is_some_and(|s| s.heritage.is_some())
        {
            return None;
        }
        crate::heritage::powers::wand::craft(crafting.items())
    }

    /// Creates a new Crafting Recipe Handler
    pub const fn new(
        crafting_container: Shared<CraftingContainer>,
        result_container: Shared<ResultContainer>,
        grid_size: usize,
    ) -> Self {
        Self {
            crafting_container,
            result_container,
            grid_size,
        }
    }

    /// The `ContainerId` of the crafting container
    #[must_use]
    pub fn crafting_id(&self) -> ContainerId {
        ContainerId::from_arc(&self.crafting_container)
    }

    /// A shared handle to the crafting container.
    #[must_use]
    pub fn crafting_container(&self) -> Shared<CraftingContainer> {
        Arc::clone(&self.crafting_container)
    }

    /// The `ContainerId` of the result container
    #[must_use]
    pub fn result_id(&self) -> ContainerId {
        ContainerId::from_arc(&self.result_container)
    }

    /// The crafting grid's side length (2 for the inventory, 3 for the table).
    #[must_use]
    pub const fn grid_size(&self) -> usize {
        self.grid_size
    }
}

impl ResultHandler for CraftingHandler {
    fn result_container(&self) -> ContainerRef {
        ContainerRef::from(Arc::clone(&self.result_container))
    }

    fn dependencies(&self) -> Vec<ContainerRef> {
        vec![ContainerRef::from(Arc::clone(&self.crafting_container))]
    }

    fn update_result(&self, guard: &mut ContainerLockGuard, player: &Player) {
        let crafting = guard
            .get_typed::<CraftingContainer>(self.crafting_id())
            .expect("crafting container not locked");

        // Vanilla `slotChangedCraftingGrid`: a recipe `setRecipeUsed` refuses (an unknown
        // recipe under `doLimitedCrafting`) gives no result.
        let world = player.get_world();
        let result_stack = match recipe_manager::find_recipe(crafting, &world) {
            None => Self::wand(crafting, player),
            recipe => recipe
                .and_then(|recipe| REGISTRY.recipes.by_key(recipe.key()))
                .filter(|recipe| player.may_use_recipe(*recipe))
                .and_then(|_| recipe_manager::assemble_for_container(crafting, &world)),
        }
        .unwrap_or_else(ItemStack::empty);

        let result_container = guard
            .get_typed_mut::<ResultContainer>(self.result_id())
            .expect("result container not locked");
        result_container.set_item(0, result_stack);
        result_container.set_changed();
    }

    fn on_result_taken(
        &self,
        guard: &mut ContainerLockGuard,
        player: &Player,
    ) -> Option<ItemStack> {
        // Vanilla `ResultSlot.checkTakeAchievements` awards the used recipe with the grid's
        // items before the grid is consumed; awarding fires triggers, so it runs unlocked.
        let used = {
            let crafting = guard
                .get_typed::<CraftingContainer>(self.crafting_id())
                .expect("crafting container not locked");
            recipe_manager::find_recipe(crafting, &player.get_world())
                .and_then(|recipe| REGISTRY.recipes.by_key(recipe.key()))
                .map(|recipe| {
                    let items: Vec<ItemStack> = (0..crafting.get_container_size())
                        .map(|slot| crafting.get_item(slot).clone())
                        .collect();
                    (recipe, items)
                })
        };
        if let Some((recipe, items)) = used {
            guard.run_unlocked(|| player.award_used_recipes(recipe, &items));
        }

        let mut remainder_overflow: Vec<ItemStack> = Vec::new();

        let remainders_and_positioned = {
            let crafting = guard
                .get_typed::<CraftingContainer>(self.crafting_id())
                .expect("crafting container not locked");
            recipe_manager::get_remaining_items(crafting, &player.get_world()).or_else(|| {
                let output = Self::wand(crafting, player)?;
                let positioned = crafting.as_positioned_input();
                // Binding stores the entire input, including a Cleanse milk bucket.
                // Returning its empty bucket here would duplicate one on every edit.
                let remaining =
                    if output.has(steel_registry::data_components::vanilla_components::CONTAINER) {
                        Vec::new()
                    } else {
                        recipe_manager::default_remainders(&positioned.input)
                    };
                Some((remaining, positioned))
            })
        };

        let Some((remainders, positioned)) = remainders_and_positioned else {
            guard
                .get_typed_mut::<ResultContainer>(self.result_id())
                .expect("result container not locked")
                .set_item(0, ItemStack::empty());
            return None;
        };

        {
            // These grid changes set the next result up.
            let crafting = guard
                .get_typed_mut::<CraftingContainer>(self.crafting_id())
                .expect("crafting container not locked");

            let input = &positioned.input;

            for y in 0..input.height {
                for x in 0..input.width {
                    let grid_slot = positioned.to_grid_slot(x, y, self.grid_size);
                    let remainder_idx = x + y * input.width;
                    let mut replacement = if remainder_idx < remainders.len() {
                        remainders[remainder_idx].clone()
                    } else {
                        ItemStack::empty()
                    };

                    if !crafting.get_item(grid_slot).is_empty() {
                        crafting.remove_item(grid_slot, 1);
                    }

                    if !replacement.is_empty() {
                        let current_item = crafting.get_item(grid_slot);

                        if current_item.is_empty() {
                            crafting.set_item(grid_slot, replacement);
                        } else if ItemStack::is_same_item_same_components(
                            current_item,
                            &replacement,
                        ) {
                            replacement.grow(current_item.count());
                            crafting.set_item(grid_slot, replacement);
                        } else {
                            remainder_overflow.push(replacement);
                        }
                    }
                }
            }
        }

        for remainder in remainder_overflow {
            player.add_item_or_drop_with_guard(guard, remainder, Prediction::Predicted);
        }

        None
    }

    /// Vanilla `ResultSlot.mayPickup` always allows it, even for a result crafted in
    /// place that no longer matches the grid.
    fn is_result_valid(&self, _guard: &ContainerLockGuard, _player: &Player) -> bool {
        true
    }
}
