//! Stonecutter block behavior.

use std::sync::Arc;

use steel_macros::block_behavior;
use steel_registry::{
    blocks::{
        BlockRef,
        block_state_ext::BlockStateExt as _,
        properties::{BlockStateProperties, EnumProperty},
    },
    vanilla_custom_stats,
};
use steel_utils::{BlockPos, BlockStateId, Direction, translations};
use text_components::TextComponent;

use crate::{
    behavior::{
        BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
    },
    entity::ai::path::PathComputationType,
    inventory::menu::kinds::stonecutter,
    player::Player,
    world::World,
};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;

/// Vanilla `StonecutterBlock`: a facing workstation that opens the stonecutter menu.
#[block_behavior]
pub struct StonecutterBlock {
    block: BlockRef,
}

impl StonecutterBlock {
    /// Creates stonecutter behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }
}

impl BlockBehavior for StonecutterBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(FACING, context.horizontal_direction().opposite()),
        )
    }

    fn use_without_item(
        &self,
        _state: BlockStateId,
        _world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit_result: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        let inventory = Arc::clone(&player.inventory);
        player.open_menu(
            TextComponent::translated(translations::CONTAINER_STONECUTTER.msg()),
            move |context| stonecutter(inventory, context.container_id, pos, context.world),
        );
        player.award_custom_stat(&vanilla_custom_stats::INTERACT_WITH_STONECUTTER);
        InteractionResult::Success
    }

    fn is_pathfindable(&self, _state: BlockStateId, _kind: PathComputationType) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::{
        blocks::{block_state_ext::BlockStateExt as _, properties::BlockStateProperties},
        init_vanilla_registry,
        item_stack::ItemStack,
        stat::vanilla_stat_types,
        vanilla_blocks, vanilla_custom_stats, vanilla_items,
    };
    use steel_utils::{BlockPos, ChunkPos, Direction, types::UpdateFlags};

    use crate::{
        behavior::{BLOCK_BEHAVIORS, BlockPlaceContext, init_behaviors},
        entity::ai::path::PathComputationType,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk, use_block},
    };

    #[test]
    fn stonecutter_faces_the_placer_and_blocks_pathfinding() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("stonecutter_placement");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
        let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::STONECUTTER);
        let mut item = ItemStack::new(&vanilla_items::STONECUTTER);
        let context =
            BlockPlaceContext::directional(world, pos, Direction::East, &mut item, Direction::Up);

        let state = behavior
            .get_state_for_placement(&context)
            .expect("stonecutter placement");

        assert_eq!(
            state.get_value(&BlockStateProperties::HORIZONTAL_FACING),
            Direction::West
        );
        assert!(!behavior.is_pathfindable(state, PathComputationType::Land));
    }

    #[test]
    fn using_a_stonecutter_opens_its_menu_and_awards_the_interaction_stat() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("stonecutter_use");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
        assert!(world.set_block(
            pos,
            vanilla_blocks::STONECUTTER.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        let player = TestPlayerBuilder::new(Arc::clone(world), "Cutter", 1).build();
        player.set_client_loaded(true);

        use_block(world, pos, &player);

        assert!(player.has_container_open());
        let interacted =
            vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::INTERACT_WITH_STONECUTTER);
        assert!(
            player
                .stats()
                .into_iter()
                .any(|(stat, count)| stat == interacted && count == 1)
        );
    }
}
