//! Trapped chest behavior.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_registry::{
    blocks::BlockRef, sound_events, vanilla_block_entity_types, vanilla_custom_stats,
};
use steel_utils::{BlockPos, BlockStateId, Direction};

use crate::{
    behavior::{
        BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
        block::BlockEntityCreation,
        blocks::{ChestBlock, MAX_REDSTONE_SIGNAL, MIN_REDSTONE_SIGNAL},
    },
    block_entity::entities::ChestBlockEntity,
    entity::ai::path::PathComputationType,
    player::Player,
    world::{LevelReader, ScheduledTickAccess, SignalQueryContext, World},
};

/// Vanilla `TrappedChestBlock`: a chest that emits redstone power while open.
#[block_behavior]
pub struct TrappedChestBlock {
    chest: ChestBlock,
}

impl TrappedChestBlock {
    /// Creates trapped chest behavior. Vanilla hardcodes the normal chest sounds.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self {
            chest: ChestBlock::with_block_entity_type(
                block,
                &sound_events::BLOCK_CHEST_OPEN,
                &sound_events::BLOCK_CHEST_CLOSE,
                &vanilla_block_entity_types::TRAPPED_CHEST,
                &vanilla_custom_stats::TRIGGER_TRAPPED_CHEST,
            ),
        }
    }
}

impl BlockBehavior for TrappedChestBlock {
    fn as_chest_block(&self) -> Option<&ChestBlock> {
        Some(&self.chest)
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        self.chest.get_state_for_placement(context)
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        neighbor_pos: BlockPos,
        neighbor: BlockStateId,
    ) -> BlockStateId {
        self.chest
            .update_shape(state, world, pos, direction, neighbor_pos, neighbor)
    }

    fn use_without_item(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        hit: &BlockHitResult,
        inv: &mut InventoryAccess,
    ) -> InteractionResult {
        self.chest
            .use_without_item(state, world, pos, player, hit, inv)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        self.chest.new_block_entity(level, pos, state)
    }

    fn has_analog_output_signal(&self, state: BlockStateId) -> bool {
        self.chest.has_analog_output_signal(state)
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
        direction: Direction,
    ) -> i32 {
        self.chest
            .get_analog_output_signal(state, world, pos, direction)
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        moved: bool,
    ) {
        self.chest
            .affect_neighbors_after_removal(state, world, pos, moved);
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        self.chest.tick(state, world, pos);
    }

    fn trigger_event(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        a: i32,
        b: i32,
    ) -> bool {
        self.chest.trigger_event(state, world, pos, a, b)
    }

    fn is_pathfindable(&self, state: BlockStateId, kind: PathComputationType) -> bool {
        self.chest.is_pathfindable(state, kind)
    }

    fn is_signal_source(&self, _state: BlockStateId, _context: SignalQueryContext) -> bool {
        true
    }

    fn get_own_signal(
        &self,
        _state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
        _context: SignalQueryContext,
    ) -> i32 {
        ChestBlockEntity::get_open_count(world, pos).clamp(MIN_REDSTONE_SIGNAL, MAX_REDSTONE_SIGNAL)
    }

    fn get_direct_signal(
        &self,
        state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
        direction: Direction,
        context: SignalQueryContext,
    ) -> i32 {
        if direction == Direction::Up {
            self.get_signal(state, world, pos, direction, context)
        } else {
            MIN_REDSTONE_SIGNAL
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::{
        blocks::{
            block_state_ext::BlockStateExt as _,
            properties::{BlockStateProperties, ChestType},
        },
        init_vanilla_registry, vanilla_block_entity_types, vanilla_blocks,
    };
    use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction, types::UpdateFlags};

    use crate::{
        behavior::{BLOCK_BEHAVIORS, blocks::ChestBlock, init_behaviors},
        block_entity::init_block_entities,
        test_support::{
            TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk, use_block,
        },
        world::{SignalQueryContext, World},
    };

    fn fixture(name: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        fixture
    }

    fn trapped(facing: Direction, kind: ChestType) -> BlockStateId {
        vanilla_blocks::TRAPPED_CHEST
            .default_state()
            .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing)
            .set_value(&BlockStateProperties::CHEST_TYPE, kind)
    }

    fn place(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));
    }

    fn lamp_lit(world: &World, pos: BlockPos) -> bool {
        world
            .get_block_state(pos)
            .get_value(&BlockStateProperties::LIT)
    }

    #[test]
    fn placed_trapped_chest_creates_trapped_chest_block_entity() {
        let fixture = fixture("trapped_chest_block_entity");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        place(world, pos, trapped(Direction::North, ChestType::Single));

        let entity = world.get_block_entity(pos).expect("trapped chest entity");

        assert_eq!(
            entity.get_type(),
            &vanilla_block_entity_types::TRAPPED_CHEST
        );
    }

    #[test]
    fn trapped_chest_halves_combine_into_one_double_container() {
        let fixture = fixture("trapped_chest_double");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        place(world, pos, trapped(Direction::North, ChestType::Left));
        place(
            world,
            pos.east(),
            trapped(Direction::North, ChestType::Right),
        );

        let chest =
            ChestBlock::get_container(world.get_block_state(pos), world.as_ref(), pos, false)
                .expect("double trapped chest");

        assert_eq!(chest.containers.len(), 2);
    }

    #[test]
    fn open_trapped_chest_signals_open_count_and_strong_powers_only_below() {
        let fixture = fixture("trapped_chest_signal");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        place(world, pos, trapped(Direction::North, ChestType::Single));
        let player = TestPlayerBuilder::new(Arc::clone(world), "TrapOpener", 1).build();
        player.set_client_loaded(true);

        use_block(world, pos, &player);

        assert!(player.has_container_open());
        let state = world.get_block_state(pos);
        let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::TRAPPED_CHEST);
        let context = SignalQueryContext::DEFAULT;
        assert!(behavior.is_signal_source(state, context));
        for direction in Direction::ALL {
            assert_eq!(
                behavior.get_signal(state, world.as_ref(), pos, direction, context),
                1
            );
            let expected_direct = i32::from(direction == Direction::Up);
            assert_eq!(
                behavior.get_direct_signal(state, world.as_ref(), pos, direction, context),
                expected_direct
            );
        }
        player.do_close_container();
    }

    #[test]
    fn opening_trapped_chest_updates_neighbors_and_blocks_around_the_one_below() {
        let fixture = fixture("trapped_chest_neighbors");
        let world = &fixture.world;
        let pos = BlockPos::new(5, 64, 5);
        let below = pos.below();
        let side_lamp = pos.east();
        let below_lamp = below.west();
        place(world, below, vanilla_blocks::STONE.default_state());
        place(world, pos, trapped(Direction::North, ChestType::Single));
        place(
            world,
            side_lamp,
            vanilla_blocks::REDSTONE_LAMP.default_state(),
        );
        place(
            world,
            below_lamp,
            vanilla_blocks::REDSTONE_LAMP.default_state(),
        );
        let player = TestPlayerBuilder::new(Arc::clone(world), "TrapNeighbor", 1).build();
        player.set_client_loaded(true);

        use_block(world, pos, &player);

        assert!(lamp_lit(world, side_lamp), "weak power reaches side lamp");
        assert!(
            lamp_lit(world, below_lamp),
            "strong power through the block below reaches its neighbors"
        );
        player.do_close_container();
    }
}
