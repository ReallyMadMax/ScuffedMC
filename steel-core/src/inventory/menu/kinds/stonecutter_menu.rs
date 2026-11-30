//! Stonecutter menu.
use smallvec::{SmallVec, smallvec};
use std::sync::{
    Arc,
    atomic::{AtomicI32, AtomicI64, Ordering},
};

use steel_registry::{item_stack::ItemStack, items::ItemRef, vanilla_blocks, vanilla_menu_types};
use steel_utils::{
    BlockPos,
    locks::{IntoShared, Shared},
};

use crate::{
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
        slots::{
            NO_SELECTED_RECIPE, STONECUTTER_INPUT_SLOT, StonecutterResultHandler, selected_result,
        },
    },
    player::player_inventory::{PlayerInventory, Prediction},
    world::World,
};

pub use crate::inventory::slots::recipes_for_input;

/// Vanilla `SingleInputSet.acceptsInput`.
fn accepts_input(stack: &ItemStack) -> bool {
    !recipes_for_input(stack).is_empty()
}

/// Builds the stonecutter menu.
#[must_use]
pub fn stonecutter(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    pos: BlockPos,
    world: &Arc<World>,
) -> Menu {
    let input_container = SimpleContainer::new(1).into_shared();
    let result_container = ResultContainer::new().into_shared();
    let selected = Arc::new(AtomicI32::new(0));

    let mut builder = MenuBuilder::new(&vanilla_menu_types::STONECUTTER, container_id);

    let input = builder.section_all(&input_container);
    let result = builder.crafting_result_slot(StonecutterResultHandler::new(
        Arc::clone(&input_container),
        Arc::clone(&result_container),
        Arc::clone(&selected),
        Arc::new(AtomicI64::new(0)),
        pos,
        Arc::clone(world),
    ));

    let player = builder.player_inventory(&inventory);

    // Vanilla's standalone data slot starts at zero until the first input arrives.
    let selected_recipe = builder.data_slot(0);

    builder.route(result, player.all(), FillDirection::Backward);
    builder.route(input, player.all(), FillDirection::Forward);
    builder.drain(input);

    builder.build(StonecutterKind {
        input_container,
        result_container,
        block_pos: pos,
        world: Arc::clone(world),
        input,
        result,
        player,
        selected_recipe,
        selected,
        last_input_item: None,
    })
}

/// Per-menu stonecutter state: the input, virtual result, and selected recipe.
pub struct StonecutterKind {
    /// Input container (one slot).
    input_container: Shared<SimpleContainer>,
    /// Result container (single virtual slot).
    result_container: Shared<ResultContainer>,
    block_pos: BlockPos,
    world: Arc<World>,
    input: Section,
    result: Section,
    player: PlayerInventorySections,
    /// Client-facing `selectedRecipeIndex`.
    selected_recipe: DataSlot,
    /// `selectedRecipeIndex` shared with [`StonecutterResultHandler`].
    selected: Arc<AtomicI32>,
    /// Vanilla `input`: the item type the recipe list was last built for.
    last_input_item: Option<ItemRef>,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for StonecutterKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/stonecutter");
}

impl StonecutterKind {
    fn set_selected(&self, behavior: &mut MenuBehavior, index: i32) {
        let Ok(client_index) = i16::try_from(index) else {
            log::warn!("stonecutter recipe index {index} does not fit its data slot");
            return;
        };
        self.selected_recipe.set(behavior, client_index);
        self.selected.store(index, Ordering::Relaxed);
    }

    fn input_ids(&self) -> [ContainerId; 2] {
        [
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]
    }
}

impl MenuKind for StonecutterKind {
    /// Prevents taking from the result slot during pickup-all.
    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, slot_index: usize) -> bool {
        !self.result.contains(slot_index)
    }

    /// Returns true while the original stonecutter remains in range.
    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        still_valid_block(
            &self.world,
            self.block_pos,
            &vanilla_blocks::STONECUTTER,
            player,
        )
    }

    /// Vanilla `clickMenuButton`: selects a recipe from the current input's list.
    fn click_menu_button(
        &mut self,
        behavior: &mut MenuBehavior,
        button_id: i32,
        _player: &Player,
    ) -> bool {
        if i32::from(self.selected_recipe.get(behavior)) == button_id {
            return false;
        }
        let mut guard = ContainerLockGuard::lock_storage(&[
            ContainerRef::from(Arc::clone(&self.input_container)),
            ContainerRef::from(Arc::clone(&self.result_container)),
        ]);
        let Some([input, result]) = guard.get_disjoint_mut(self.input_ids()) else {
            log::warn!("failed to lock stonecutter input and result for a button click");
            return true;
        };
        let input_stack = input.get_item(STONECUTTER_INPUT_SLOT).clone();
        let recipe_count = recipes_for_input(&input_stack).len();
        if usize::try_from(button_id).is_ok_and(|index| index < recipe_count) {
            result.set_item(0, selected_result(&input_stack, button_id));
            drop(guard);
            self.set_selected(behavior, button_id);
        }
        true
    }

    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![ContainerId::from_arc(&self.input_container)]
    }

    /// Vanilla `slotsChanged`: rebuilds the recipe list when the input item type changes.
    fn slots_changed(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _container: ContainerId,
        _player: &Player,
    ) {
        let Some([input, result]) = guard.get_disjoint_mut(self.input_ids()) else {
            log::warn!("failed to lock stonecutter input and result after a slot change");
            return;
        };
        let input_stack = input.get_item(STONECUTTER_INPUT_SLOT);
        let input_item = (!input_stack.is_empty()).then_some(input_stack.item());
        if input_item == self.last_input_item {
            return;
        }
        self.last_input_item = input_item;
        result.set_item(0, ItemStack::empty());
        self.set_selected(behavior, NO_SELECTED_RECIPE);
    }

    /// Clears the virtual result on close. The input is drained by [`Menu::removed`].
    fn removed(&mut self, _behavior: &mut MenuBehavior, _player: &Player) {
        self.result_container.lock().set_item(0, ItemStack::empty());
    }

    fn quick_move(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> Option<ItemStack> {
        if !self.player.all().contains(slot_index) {
            return None;
        }

        let clicked = behavior.slots()[slot_index].get_item(guard).clone();
        if clicked.is_empty() {
            return Some(ItemStack::empty());
        }

        let destination = if accepts_input(&clicked) {
            self.input
        } else if self.player.main().contains(slot_index) {
            self.player.hotbar()
        } else {
            self.player.main()
        };

        let mut remaining = clicked.clone();
        let moved = behavior.move_item_stack_to(
            guard,
            slot_index,
            &mut remaining,
            destination.start(),
            destination.end(),
            FillDirection::Forward,
        );
        if !moved {
            return Some(ItemStack::empty());
        }

        behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
        if remaining.count() == clicked.count() {
            return Some(ItemStack::empty());
        }
        if let Some(remainder) = behavior.slots()[slot_index].on_take(guard, &mut remaining, player)
        {
            player.add_item_or_drop_with_guard(guard, remainder, Prediction::Predicted);
        }
        Some(clicked)
    }
}

#[cfg(test)]
mod tests;
