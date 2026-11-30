//! Smithing table result slot.
use std::sync::Arc;

use steel_registry::{item_stack::ItemStack, level_events};
use steel_utils::{BlockPos, locks::Shared};

use crate::{
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
    },
    world::World,
};

/// Result slot handler for a smithing table (vanilla `SmithingMenu.onTake`).
#[derive(Clone)]
pub struct SmithingResultHandler {
    input_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    block_pos: BlockPos,
    world: Arc<World>,
}

impl SmithingResultHandler {
    /// Creates a new handler.
    pub const fn new(
        input_container: Shared<SimpleContainer>,
        result_container: Shared<ResultContainer>,
        block_pos: BlockPos,
        world: Arc<World>,
    ) -> Self {
        Self {
            input_container,
            result_container,
            block_pos,
            world,
        }
    }
}

impl ResultHandler for SmithingResultHandler {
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
        _player: &Player,
    ) -> Option<ItemStack> {
        // TODO: Award the used recipe once recipe unlocking exists (vanilla `awardUsedRecipes`).
        let Some(input) = guard.get_mut(ContainerId::from_arc(&self.input_container)) else {
            log::warn!("input container not locked while taking the smithing result");
            return None;
        };
        for slot in 0..input.get_container_size() {
            let mut stack = input.get_item(slot).clone();
            if !stack.is_empty() {
                stack.shrink(1);
                input.set_item(slot, stack);
            }
        }
        self.world.level_event(
            level_events::SOUND_SMITHING_TABLE_USED,
            self.block_pos,
            0,
            None,
        );
        None
    }

    fn is_result_valid(&self, _guard: &ContainerLockGuard, _player: &Player) -> bool {
        true
    }
}
