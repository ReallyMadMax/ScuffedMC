//! Smithing table menu.
use std::sync::Arc;

use smallvec::{SmallVec, smallvec};

use steel_registry::{
    REGISTRY,
    item_stack::ItemStack,
    recipe::{SmithingRecipeInput, vanilla_recipe_property_sets, vanilla_recipe_types},
    vanilla_blocks, vanilla_menu_types,
};
use steel_utils::{
    BlockPos,
    locks::{IntoShared, Shared},
};

use crate::{
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
        slots::SmithingResultHandler,
    },
    player::player_inventory::{PlayerInventory, Prediction},
    world::World,
};

const TEMPLATE_SLOT: usize = 0;
const BASE_SLOT: usize = 1;
const ADDITION_SLOT: usize = 2;
const INPUT_SLOT_COUNT: usize = 3;

fn is_template_input(stack: &ItemStack) -> bool {
    REGISTRY
        .recipes
        .property_set(&vanilla_recipe_property_sets::SMITHING_TEMPLATE)
        .test(stack)
}

fn is_base_input(stack: &ItemStack) -> bool {
    REGISTRY
        .recipes
        .property_set(&vanilla_recipe_property_sets::SMITHING_BASE)
        .test(stack)
}

fn is_addition_input(stack: &ItemStack) -> bool {
    REGISTRY
        .recipes
        .property_set(&vanilla_recipe_property_sets::SMITHING_ADDITION)
        .test(stack)
}

/// Builds the smithing table menu.
#[must_use]
pub fn smithing(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    pos: BlockPos,
    world: &Arc<World>,
) -> Menu {
    let input_container = SimpleContainer::new(INPUT_SLOT_COUNT).into_shared();
    let result_container = ResultContainer::new().into_shared();

    let mut builder = MenuBuilder::new(&vanilla_menu_types::SMITHING, container_id);

    let input = builder.section_all_with(
        &input_container,
        SectionKind::restricted(|index, stack| match index {
            TEMPLATE_SLOT => is_template_input(stack),
            BASE_SLOT => is_base_input(stack),
            _ => is_addition_input(stack),
        }),
    );
    let result = builder.crafting_result_slot(SmithingResultHandler::new(
        Arc::clone(&input_container),
        Arc::clone(&result_container),
        pos,
        Arc::clone(world),
    ));

    let player = builder.player_inventory(&inventory);

    let has_recipe_error = builder.data_slot(0);

    builder.route_with_remainder_policy(
        result,
        player.all(),
        FillDirection::Backward,
        FakeResultRemainderPolicy::Discard,
    );
    builder.route(input, player.all(), FillDirection::Forward);
    builder.drain(input);

    builder.build(SmithingKind {
        input_container,
        result_container,
        block_pos: pos,
        world: Arc::clone(world),
        input,
        result,
        player,
        has_recipe_error,
    })
}

/// Per-menu smithing state: template/base/addition inputs and the virtual result.
pub struct SmithingKind {
    /// Input container (template, base, addition).
    input_container: Shared<SimpleContainer>,
    /// Result container (single virtual slot).
    result_container: Shared<ResultContainer>,
    block_pos: BlockPos,
    world: Arc<World>,
    input: Section,
    result: Section,
    player: PlayerInventorySections,
    /// Client-facing flag: all inputs are filled but no recipe matches.
    has_recipe_error: DataSlot,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for SmithingKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/smithing");
}

impl SmithingKind {
    /// Puts the matching recipe's result, or nothing, in the result slot.
    fn create_result(&self, guard: &mut ContainerLockGuard) {
        let Some([input_container, result_container]) = guard.get_disjoint_mut([
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]) else {
            log::warn!("failed to lock input and/or result containers to create smithing result");
            return;
        };
        let [template, base, addition] = input_container.items() else {
            log::warn!("input_container in smithing menu does not fit expected shape");
            return;
        };

        let recipe_input =
            SmithingRecipeInput::new(template.clone(), base.clone(), addition.clone());
        // TODO: Record the used recipe once recipe unlocking exists (vanilla `setRecipeUsed`).
        let result = REGISTRY
            .recipes
            .find_match(&vanilla_recipe_types::SMITHING, &recipe_input)
            .map_or_else(ItemStack::empty, |recipe| {
                recipe.data().assemble(&recipe_input)
            });
        result_container.set_item(0, result);
    }

    /// Vanilla `hasRecipeError`: every input is filled but there is no result.
    fn update_recipe_error(&self, behavior: &mut MenuBehavior, guard: &ContainerLockGuard) {
        let inputs_filled = guard
            .get(ContainerId::from_arc(&self.input_container))
            .is_some_and(|inputs| inputs.items().iter().all(|stack| !stack.is_empty()));
        let has_result = guard
            .get(ContainerId::from_arc(&self.result_container))
            .is_some_and(|result| !result.get_item(0).is_empty());
        self.has_recipe_error
            .set(behavior, i16::from(inputs_filled && !has_result));
    }

    /// Vanilla `SmithingMenu.canMoveIntoInputSlots`.
    fn can_move_into_input_slots(&self, guard: &ContainerLockGuard, stack: &ItemStack) -> bool {
        let Some(inputs) = guard.get(ContainerId::from_arc(&self.input_container)) else {
            log::warn!("input container not locked while quick-moving in the smithing menu");
            return false;
        };
        let free = |slot| inputs.get_item(slot).is_empty();
        (is_template_input(stack) && free(TEMPLATE_SLOT))
            || (is_base_input(stack) && free(BASE_SLOT))
            || (is_addition_input(stack) && free(ADDITION_SLOT))
    }
}

impl MenuKind for SmithingKind {
    /// Prevents taking from the result slot during pickup-all.
    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, slot_index: usize) -> bool {
        !self.result.contains(slot_index)
    }

    /// Returns true while the original smithing table remains in range.
    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        still_valid_block(
            &self.world,
            self.block_pos,
            &vanilla_blocks::SMITHING_TABLE,
            player,
        )
    }

    /// Vanilla `ItemCombinerMenu` builds both containers to report changes.
    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]
    }

    /// Vanilla creates the result for input changes and checks the recipe error for
    /// every change.
    fn slots_changed(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        container: ContainerId,
        _player: &Player,
    ) {
        if container == ContainerId::from_arc(&self.input_container) {
            self.create_result(guard);
        }
        self.update_recipe_error(behavior, guard);
    }

    /// Clears the virtual result on close. Inputs are drained by [`Menu::removed`].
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

        let destination = if self.can_move_into_input_slots(guard, &clicked) {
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
