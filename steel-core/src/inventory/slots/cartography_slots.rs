//! Cartography table result slot.
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use steel_protocol::packets::game::SoundSource;
use steel_registry::data_components::components::MapPostProcessing;
use steel_registry::data_components::vanilla_components::MAP_POST_PROCESSING;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{item_stack::ItemStack, sound_events, vanilla_items};
use steel_utils::{BlockPos, locks::Shared};

use crate::{
    behavior::items::MapItem,
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
    },
    map::MAX_SCALE,
    world::World,
};

/// Cartography table input slots within the input container.
pub(crate) const CARTOGRAPHY_MAP_SLOT: usize = 0;
pub(crate) const CARTOGRAPHY_ADDITIONAL_SLOT: usize = 1;
/// An empty map clones the map into this many copies.
const CLONED_MAP_COUNT: i32 = 2;
const TAKE_RESULT_VOLUME: f32 = 1.0;
const TAKE_RESULT_PITCH: f32 = 1.0;

/// Vanilla's additional-slot `mayPlace`: paper zooms, an empty map clones and a
/// glass pane locks.
pub(crate) fn is_additional_item(stack: &ItemStack) -> bool {
    stack.is(&vanilla_items::PAPER)
        || stack.is(&vanilla_items::MAP)
        || stack.is(&vanilla_items::GLASS_PANE)
}

/// Result slot handler for a cartography table (vanilla `CartographyTableMenu`
/// `setupResultSlot` and result slot `onTake`).
pub struct CartographyResultHandler {
    input_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    last_sound_time: AtomicI64,
    block_pos: BlockPos,
    world: Arc<World>,
}

/// Vanilla `setupResultSlot`'s result for `map` and `additional`, or `None` when
/// the map has no saved data, in which case vanilla leaves the result as it was.
fn crafted_result(map: &ItemStack, additional: &ItemStack, world: &World) -> Option<ItemStack> {
    let data = MapItem::get_saved_data(map, world)?;
    let (locked, scale) = {
        let data = data.lock();
        (data.is_locked(), data.scale())
    };
    let post_processed = |post_processing| {
        let mut result = map.copy_with_count(1);
        result.set(MAP_POST_PROCESSING, post_processing);
        result
    };
    Some(
        if additional.is(&vanilla_items::PAPER)
            && map.item().has_tag(&ItemTag::EXTENDABLE_MAPS)
            && !locked
            && scale < MAX_SCALE
        {
            post_processed(MapPostProcessing::Scale)
        } else if additional.is(&vanilla_items::GLASS_PANE) && !locked {
            post_processed(MapPostProcessing::Lock)
        } else if additional.is(&vanilla_items::MAP) {
            map.copy_with_count(CLONED_MAP_COUNT)
        } else {
            ItemStack::empty()
        },
    )
}

impl CartographyResultHandler {
    /// Creates a handler for the table at `block_pos` in `world`.
    pub const fn new(
        input_container: Shared<SimpleContainer>,
        result_container: Shared<ResultContainer>,
        block_pos: BlockPos,
        world: Arc<World>,
    ) -> Self {
        Self {
            input_container,
            result_container,
            last_sound_time: AtomicI64::new(0),
            block_pos,
            world,
        }
    }
}

impl ResultHandler for CartographyResultHandler {
    fn result_container(&self) -> ContainerRef {
        ContainerRef::from(Arc::clone(&self.result_container))
    }

    fn dependencies(&self) -> Vec<ContainerRef> {
        vec![ContainerRef::from(Arc::clone(&self.input_container))]
    }

    /// Vanilla `slotsChanged`, run with the table's world.
    fn update_result(&self, guard: &mut ContainerLockGuard, _player: &Player) {
        let Some([input, result]) = guard.get_disjoint_mut([
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]) else {
            log::warn!("failed to lock cartography table input and result after a slot change");
            return;
        };
        let map = input.get_item(CARTOGRAPHY_MAP_SLOT);
        let additional = input.get_item(CARTOGRAPHY_ADDITIONAL_SLOT);
        if map.is_empty() || additional.is_empty() {
            result.set_item(0, ItemStack::empty());
            return;
        }
        let Some(crafted) = crafted_result(map, additional, &self.world) else {
            return;
        };
        if !ItemStack::matches(&crafted, result.get_item(0)) {
            result.set_item(0, crafted);
        }
    }

    /// Consumes one map and one additional item, whose change sets the next
    /// result up, and plays the take sound once per tick.
    fn on_result_taken(
        &self,
        guard: &mut ContainerLockGuard,
        _player: &Player,
    ) -> Option<ItemStack> {
        let input = ContainerId::from_arc(&self.input_container);
        guard.remove_item(input, CARTOGRAPHY_MAP_SLOT, 1);
        guard.remove_item(input, CARTOGRAPHY_ADDITIONAL_SLOT, 1);
        let game_time = self.world.game_time();
        if self.last_sound_time.swap(game_time, Ordering::Relaxed) != game_time {
            self.world.play_sound(
                &sound_events::UI_CARTOGRAPHY_TABLE_TAKE_RESULT,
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
