//! Loom result slot.
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use steel_protocol::packets::game::SoundSource;
use steel_registry::{item_stack::ItemStack, sound_events};
use steel_utils::{BlockPos, locks::Shared};

use crate::{
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
    },
    world::World,
};

/// Loom input slots within the input container.
pub(crate) const LOOM_BANNER_SLOT: usize = 0;
pub(crate) const LOOM_DYE_SLOT: usize = 1;
pub(crate) const LOOM_PATTERN_SLOT: usize = 2;
const TAKE_RESULT_VOLUME: f32 = 1.0;
const TAKE_RESULT_PITCH: f32 = 1.0;

/// Result slot handler for a loom (vanilla `LoomMenu` result slot `onTake`).
#[derive(Clone)]
pub struct LoomResultHandler {
    input_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    last_sound_time: Arc<AtomicI64>,
    block_pos: BlockPos,
    world: Arc<World>,
}

impl LoomResultHandler {
    /// Creates a new handler.
    pub const fn new(
        input_container: Shared<SimpleContainer>,
        result_container: Shared<ResultContainer>,
        last_sound_time: Arc<AtomicI64>,
        block_pos: BlockPos,
        world: Arc<World>,
    ) -> Self {
        Self {
            input_container,
            result_container,
            last_sound_time,
            block_pos,
            world,
        }
    }
}

impl ResultHandler for LoomResultHandler {
    fn result_container(&self) -> ContainerRef {
        ContainerRef::from(Arc::clone(&self.result_container))
    }

    fn dependencies(&self) -> Vec<ContainerRef> {
        vec![ContainerRef::from(Arc::clone(&self.input_container))]
    }

    fn update_result(&self, _guard: &mut ContainerLockGuard, _player: &Player) {}

    /// Consumes one banner and one dye. The pattern selection resets in the menu's
    /// `slots_changed` once either runs out, as vanilla's `slotsChanged` does.
    fn on_result_taken(
        &self,
        guard: &mut ContainerLockGuard,
        _player: &Player,
    ) -> Option<ItemStack> {
        let id = ContainerId::from_arc(&self.input_container);
        guard.remove_item(id, LOOM_BANNER_SLOT, 1);
        guard.remove_item(id, LOOM_DYE_SLOT, 1);
        let game_time = self.world.game_time();
        if self.last_sound_time.swap(game_time, Ordering::Relaxed) != game_time {
            self.world.play_sound(
                &sound_events::UI_LOOM_TAKE_RESULT,
                SoundSource::Blocks,
                self.block_pos,
                TAKE_RESULT_VOLUME,
                TAKE_RESULT_PITCH,
                None,
            );
        }
        None
    }

    fn is_result_valid(&self, _guard: &ContainerLockGuard, _player: &Player) -> bool {
        true
    }
}
