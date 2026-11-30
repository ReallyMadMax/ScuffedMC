//! Vanilla `SculkShriekerBlock`.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, BoolProperty};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_entity_types;
use steel_utils::types::UpdateFlags;
use steel_utils::value_providers::IntProvider;
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _};

use crate::behavior::block::schedule_water_tick_if_waterlogged;
use crate::behavior::{BlockBehavior, BlockEntityCreation, BlockPlaceContext, try_drop_experience};
use crate::block_entity::entities::SculkShriekerBlockEntity;
use crate::block_entity::{BLOCK_ENTITIES, BlockEntityTicker};
use crate::entity::Entity;
use crate::world::{ScheduledTickAccess, World};

const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;
/// Vanilla `ConstantInt.of(5)` mining experience.
const EXPERIENCE: IntProvider = IntProvider::Constant(5);

/// Vanilla `SculkShriekerBlock`: shrieks at players who set off nearby sculk sensors.
#[block_behavior]
pub struct SculkShriekerBlock {
    block: BlockRef,
}

impl SculkShriekerBlock {
    /// Whether the shrieker is shrieking.
    pub const SHRIEKING: &'static BoolProperty = &BlockStateProperties::SHRIEKING;
    /// Whether the shrieker's warnings can summon a warden; only worldgen shriekers can.
    pub const CAN_SUMMON: &'static BoolProperty = &BlockStateProperties::CAN_SUMMON;

    /// Creates the sculk shrieker behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    fn with_shrieker<R>(
        world: &World,
        pos: BlockPos,
        f: impl FnOnce(&SculkShriekerBlockEntity) -> R,
    ) -> Option<R> {
        let block_entity = world.get_block_entity(pos)?;
        block_entity
            .downcast_ref::<SculkShriekerBlockEntity>()
            .map(f)
    }
}

impl BlockBehavior for SculkShriekerBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(WATERLOGGED, context.is_water_source()),
        )
    }

    fn step_on(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos, entity: &dyn Entity) {
        SculkShriekerBlockEntity::try_get_player(Some(entity), |player| {
            Self::with_shrieker(world, pos, |shrieker| {
                shrieker.try_shriek(world, Some(player));
            });
        });

        self.default_step_on(state, world, pos, entity);
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if state.get_value(Self::SHRIEKING) {
            world.set_block(
                pos,
                state.set_value(Self::SHRIEKING, false),
                UpdateFlags::UPDATE_ALL,
            );
            Self::with_shrieker(world, pos, |shrieker| shrieker.try_respond(world));
        }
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

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::SCULK_SHRIEKER,
            level,
            pos,
            state,
        ))
    }

    fn get_block_entity_ticker(
        &self,
        _world: &Arc<World>,
        _state: BlockStateId,
        block_entity_type: BlockEntityTypeRef,
    ) -> Option<BlockEntityTicker> {
        BlockEntityTicker::for_matching_entity_tick(
            block_entity_type,
            &vanilla_block_entity_types::SCULK_SHRIEKER,
        )
    }

    fn spawn_after_break(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        tool: &ItemStack,
        drop_experience: bool,
    ) {
        if drop_experience {
            try_drop_experience(world, pos, tool, &EXPERIENCE);
        }
    }
}
