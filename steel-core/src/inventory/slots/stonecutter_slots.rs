//! Stonecutter result slot.
use std::sync::{
    Arc,
    atomic::{AtomicI32, AtomicI64, Ordering},
};

use steel_protocol::packets::game::SoundSource;
use steel_registry::{
    REGISTRY,
    item_stack::ItemStack,
    recipe::{StonecutterRecipeRef, UntypedRecipeRef},
    sound_events,
};
use steel_utils::{BlockPos, locks::Shared};

use crate::{
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
    },
    world::World,
};

/// Stonecutter input slot index within the input container.
pub(crate) const STONECUTTER_INPUT_SLOT: usize = 0;
/// `selectedRecipeIndex` value when no recipe is selected.
pub(crate) const NO_SELECTED_RECIPE: i32 = -1;
/// Vanilla plays the take sound at full volume and pitch.
const TAKE_RESULT_VOLUME: f32 = 1.0;
const TAKE_RESULT_PITCH: f32 = 1.0;

/// Vanilla `SelectableRecipe.SingleInputSet.selectByInput` over the synchronized stonecutter
/// recipes. Client buttons index into this list.
#[must_use]
pub fn recipes_for_input(input: &ItemStack) -> Vec<StonecutterRecipeRef> {
    if input.is_empty() {
        return Vec::new();
    }
    REGISTRY
        .recipes
        .stonecutter_recipes()
        .iter()
        .filter(|recipe| recipe.data().ingredient.test(input))
        .copied()
        .collect()
}

/// Vanilla `StonecutterMenu.setupResultSlot`: the result of the selected recipe, if valid.
pub(crate) fn selected_result(input: &ItemStack, selected: i32) -> ItemStack {
    usize::try_from(selected)
        .ok()
        .and_then(|index| recipes_for_input(input).get(index).copied())
        // Vanilla `SingleItemRecipe.assemble` ignores its input.
        .map_or_else(ItemStack::empty, |recipe| recipe.data().result.create())
}

/// Result slot handler for a stonecutter (vanilla `StonecutterMenu` result slot `onTake`).
#[derive(Clone)]
pub struct StonecutterResultHandler {
    input_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    selected_recipe: Arc<AtomicI32>,
    last_sound_time: Arc<AtomicI64>,
    block_pos: BlockPos,
    world: Arc<World>,
}

impl StonecutterResultHandler {
    /// Creates a new handler sharing the menu's selected recipe index.
    pub const fn new(
        input_container: Shared<SimpleContainer>,
        result_container: Shared<ResultContainer>,
        selected_recipe: Arc<AtomicI32>,
        last_sound_time: Arc<AtomicI64>,
        block_pos: BlockPos,
        world: Arc<World>,
    ) -> Self {
        Self {
            input_container,
            result_container,
            selected_recipe,
            last_sound_time,
            block_pos,
            world,
        }
    }

    /// Vanilla `recipeUsed`: the selected recipe for the current input, with that input.
    fn used_recipe(&self, guard: &ContainerLockGuard) -> Option<(UntypedRecipeRef, ItemStack)> {
        let input = guard
            .get(ContainerId::from_arc(&self.input_container))?
            .get_item(STONECUTTER_INPUT_SLOT)
            .clone();
        let selected = usize::try_from(self.selected_recipe.load(Ordering::Relaxed)).ok()?;
        let recipe = recipes_for_input(&input).get(selected).copied()?;
        Some((REGISTRY.recipes.by_key(recipe.key())?, input))
    }

    fn play_take_sound_once_per_tick(&self) {
        let game_time = self.world.game_time();
        if self.last_sound_time.swap(game_time, Ordering::Relaxed) != game_time {
            self.world.play_sound(
                &sound_events::UI_STONECUTTER_TAKE_RESULT,
                SoundSource::Blocks,
                self.block_pos,
                TAKE_RESULT_VOLUME,
                TAKE_RESULT_PITCH,
                None,
            );
        }
    }
}

impl ResultHandler for StonecutterResultHandler {
    fn result_container(&self) -> ContainerRef {
        ContainerRef::from(Arc::clone(&self.result_container))
    }

    fn dependencies(&self) -> Vec<ContainerRef> {
        vec![ContainerRef::from(Arc::clone(&self.input_container))]
    }

    fn update_result(&self, _guard: &mut ContainerLockGuard, _player: &Player) {}

    fn on_result_taken(
        &self,
        guard: &mut ContainerLockGuard,
        player: &Player,
    ) -> Option<ItemStack> {
        // Vanilla awards the selected recipe with the input before it is consumed; awarding
        // fires triggers, so it runs unlocked.
        if let Some((recipe, input)) = self.used_recipe(guard) {
            guard.run_unlocked(|| player.award_used_recipes(recipe, &[input]));
        }
        let Some([input, result]) = guard.get_disjoint_mut([
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]) else {
            log::warn!(
                "input and/or result container not locked while taking the stonecutter result"
            );
            return None;
        };
        let removed = input.remove_item(STONECUTTER_INPUT_SLOT, 1);
        if !removed.is_empty() {
            let remaining = input.get_item(STONECUTTER_INPUT_SLOT).clone();
            let selected = if remaining.is_empty() {
                NO_SELECTED_RECIPE
            } else {
                self.selected_recipe.load(Ordering::Relaxed)
            };
            result.set_item(0, selected_result(&remaining, selected));
        }
        self.play_take_sound_once_per_tick();
        None
    }

    fn is_result_valid(&self, _guard: &ContainerLockGuard, _player: &Player) -> bool {
        true
    }
}
