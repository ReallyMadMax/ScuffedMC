//! Light block behavior.

use std::sync::Arc;

use steel_macros::block_behavior;
use steel_registry::REGISTRY;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction, IntProperty};
use steel_registry::data_components::components::BlockItemStateProperties;
use steel_registry::data_components::vanilla_components::BLOCK_STATE;
use steel_registry::item_stack::ItemStack;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId};

use crate::behavior::block::schedule_water_tick_if_waterlogged;
use crate::behavior::{
    BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
};
use crate::block_entity::SharedBlockEntity;
use crate::player::Player;
use crate::world::{ScheduledTickAccess, World};

const LEVEL: &IntProperty = &BlockStateProperties::LEVEL;

/// Vanilla `LightBlock`: an invisible, configurable light source for map makers.
///
/// Vanilla's outline shape depends on whether the viewer holds a light item; that only
/// affects client-side picking, so Steel keeps the extracted empty shape.
#[block_behavior]
pub struct LightBlock {
    block: BlockRef,
}

impl LightBlock {
    /// Creates light block behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `setLightOnStack`.
    #[must_use]
    pub fn set_light_on_stack(mut stack: ItemStack, light_level: u8) -> ItemStack {
        stack.set(
            BLOCK_STATE,
            BlockItemStateProperties::empty().with(LEVEL.name, light_level),
        );
        stack
    }
}

impl BlockBehavior for LightBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn use_without_item(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit_result: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        if !player.can_use_game_master_blocks() {
            return InteractionResult::Consume;
        }
        // Vanilla `state.cycle(LEVEL)`.
        let level = state.get_value(LEVEL);
        let next = if level >= LEVEL.max {
            LEVEL.min
        } else {
            level + 1
        };
        world.set_block(
            pos,
            state.set_value(LEVEL, next),
            UpdateFlags::UPDATE_CLIENTS,
        );
        InteractionResult::SuccessServer
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        _direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        schedule_water_tick_if_waterlogged(state, world, pos);
        state
    }

    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        state: BlockStateId,
        _block_entity: Option<SharedBlockEntity>,
        _include_data: bool,
    ) -> Option<ItemStack> {
        Some(Self::set_light_on_stack(
            ItemStack::new(REGISTRY.items.by_block(block)),
            state.get_value(LEVEL),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::data_components::components::BlockItemStateProperties;
    use steel_registry::data_components::vanilla_components::BLOCK_STATE;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{vanilla_blocks, vanilla_items};
    use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
    use steel_utils::{BlockPos, ChunkPos, Direction};

    use crate::behavior::items::BlockItem;
    use crate::behavior::{
        BLOCK_BEHAVIORS, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
        PlacementOrientation, PlacementSource,
    };
    use crate::bootstrap::init_globals;
    use crate::entity::next_entity_id;
    use crate::permission::{PermissionEntry, PermissionKey, PermissionMetadataSet, PermissionSet};
    use crate::player::Player;
    use crate::test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk};
    use crate::world::{LevelReader as _, World};

    const POS: BlockPos = BlockPos::new(8, 64, 8);
    const PLACED_LEVEL: u8 = 7;

    fn level_at(world: &World) -> u8 {
        world
            .get_block_state(POS)
            .get_value(&BlockStateProperties::LEVEL)
    }

    fn use_light(world: &Arc<World>, player: &Player) -> InteractionResult {
        let state = world.get_block_state(POS);
        let mut inv =
            InventoryAccess::new(Arc::clone(&player.inventory), InteractionHand::MainHand);
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .use_without_item(
                state,
                world,
                POS,
                player,
                &BlockHitResult {
                    location: POS.get_center(),
                    direction: Direction::Up,
                    block_pos: POS,
                    miss: false,
                    inside: false,
                    world_border_hit: false,
                },
                &mut inv,
            )
    }

    fn set_game_mode(player: &Player, game_mode: GameType) {
        player.restore_game_modes(game_mode, None);
        player.abilities.lock().update_for_game_mode(game_mode);
    }

    fn grant_game_master(player: &Player) {
        let Ok(key) = PermissionKey::parse("minecraft.gamemaster_blocks") else {
            panic!("game-master permission key should parse");
        };
        player.set_permission_state(
            Vec::new(),
            PermissionSet::new(),
            PermissionMetadataSet::new(),
            PermissionSet::from_entries([PermissionEntry::allow(key)]),
            PermissionMetadataSet::new(),
        );
    }

    #[test]
    fn placing_a_light_item_keeps_its_block_state_level() {
        init_globals();
        let fixture = fresh_test_world("light_block_placement");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
        assert!(world.set_block(
            POS.below(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
        let mut stack = ItemStack::new(&vanilla_items::LIGHT);
        stack.set(
            BLOCK_STATE,
            BlockItemStateProperties::new(BTreeMap::from([(
                String::from("level"),
                PLACED_LEVEL.to_string(),
            )])),
        );
        let source = PlacementSource::direct(
            None,
            InteractionHand::MainHand,
            &mut stack,
            PlacementOrientation::Directional {
                direction: Direction::North,
            },
            false,
        );
        let context = BlockPlaceContext::new(
            world,
            source,
            &BlockHitResult {
                location: DVec3::new(8.5, 64.0, 8.5),
                direction: Direction::Up,
                block_pos: POS.below(),
                miss: false,
                inside: false,
                world_border_hit: false,
            },
        );

        assert_eq!(
            BlockItem::new(&vanilla_blocks::LIGHT).place(context),
            InteractionResult::Success
        );
        assert_eq!(level_at(world), PLACED_LEVEL);
    }

    #[test]
    fn only_creative_game_masters_cycle_the_light_level() {
        init_globals();
        let fixture = fresh_test_world("light_block_cycle");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
        assert!(world.set_block(
            POS,
            vanilla_blocks::LIGHT.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
        let player = TestPlayerBuilder::new(Arc::clone(world), "Builder", next_entity_id()).build();
        let max_level = level_at(world);

        set_game_mode(&player, GameType::Creative);
        assert_eq!(use_light(world, &player), InteractionResult::Consume);
        assert_eq!(level_at(world), max_level, "creative alone is not enough");

        grant_game_master(&player);
        set_game_mode(&player, GameType::Survival);
        assert_eq!(use_light(world, &player), InteractionResult::Consume);
        assert_eq!(level_at(world), max_level, "the permission needs creative");

        set_game_mode(&player, GameType::Creative);
        assert_eq!(use_light(world, &player), InteractionResult::SuccessServer);
        assert_eq!(level_at(world), 0, "cycling wraps from the top level");
    }

    #[test]
    fn pick_block_keeps_the_light_level() {
        init_globals();
        let state = vanilla_blocks::LIGHT
            .default_state()
            .set_value(&BlockStateProperties::LEVEL, PLACED_LEVEL);
        let Some(stack) = BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::LIGHT)
            .get_clone_item_stack(&vanilla_blocks::LIGHT, state, None, false)
        else {
            panic!("light blocks can be picked");
        };
        let level = PLACED_LEVEL.to_string();
        assert_eq!(
            stack
                .get(BLOCK_STATE)
                .and_then(|properties| properties.get("level")),
            Some(level.as_str())
        );
    }
}
