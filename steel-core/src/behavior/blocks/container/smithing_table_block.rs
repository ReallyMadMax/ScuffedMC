//! Smithing table block behavior.

use std::sync::Arc;

use steel_macros::block_behavior;
use steel_registry::{blocks::BlockRef, vanilla_custom_stats};
use steel_utils::{BlockPos, BlockStateId, translations};
use text_components::TextComponent;

use crate::{
    behavior::{
        BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
    },
    inventory::menu::kinds::smithing,
    player::Player,
    world::World,
};

/// Vanilla `SmithingTableBlock`: opens the smithing menu.
#[block_behavior]
pub struct SmithingTableBlock {
    block: BlockRef,
}

impl SmithingTableBlock {
    /// Creates smithing table behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }
}

impl BlockBehavior for SmithingTableBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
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
            TextComponent::translated(translations::CONTAINER_UPGRADE.msg()),
            move |context| smithing(inventory, context.container_id, pos, context.world),
        );
        player.award_custom_stat(&vanilla_custom_stats::INTERACT_WITH_SMITHING_TABLE);
        InteractionResult::Success
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::{
        init_vanilla_registry, stat::vanilla_stat_types, vanilla_blocks, vanilla_custom_stats,
    };
    use steel_utils::{BlockPos, ChunkPos, types::UpdateFlags};

    use crate::{
        behavior::init_behaviors,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk, use_block},
    };

    #[test]
    fn using_a_smithing_table_opens_its_menu_and_awards_the_interaction_stat() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("smithing_table_use");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
        assert!(world.set_block(
            pos,
            vanilla_blocks::SMITHING_TABLE.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        let player = TestPlayerBuilder::new(Arc::clone(world), "SmithingUser", 1).build();
        player.set_client_loaded(true);

        use_block(world, pos, &player);

        assert!(player.has_container_open());
        let interacted =
            vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::INTERACT_WITH_SMITHING_TABLE);
        assert!(
            player
                .stats()
                .into_iter()
                .any(|(stat, count)| stat == interacted && count == 1)
        );
    }
}
