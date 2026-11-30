//! Vanilla `DriedGhastBlock`: a dried ghast that rehydrates in water and hatches a
//! ghastling.

use std::sync::Arc;

use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, EnumProperty, IntProperty,
};
use steel_registry::fluid::FluidState;
use steel_registry::{sound_events, vanilla_entities, vanilla_game_events};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, Direction};

use crate::behavior::block::BlockBehavior;
use crate::behavior::block::{place_simple_waterlogged_liquid, schedule_water_tick_if_waterlogged};
use crate::behavior::context::{BlockPlaceContext, PlacementSource};
use crate::entity::ai::path::PathComputationType;
use crate::entity::{add_spawned_entity, create_entity_instance};
use crate::world::game_event::GameEventContext;
use crate::world::{LevelAccessor, ScheduledTickAccess, World};

/// Vanilla `DriedGhastBlock.MAX_HYDRATION_LEVEL`: a ghastling hatches on its next tick.
const MAX_HYDRATION_LEVEL: u8 = 3;
/// Vanilla `HYDRATION_TICK_DELAY`: ticks between hydration changes.
const HYDRATION_TICK_DELAY: i32 = 5000;
const HYDRATION_LEVEL: &IntProperty = &BlockStateProperties::DRIED_GHAST_HYDRATION_LEVELS;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;
const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// Behavior for the dried ghast.
#[block_behavior]
pub struct DriedGhastBlock {
    block: BlockRef,
}

impl DriedGhastBlock {
    /// Creates the dried ghast behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// How rehydrated the dried ghast is, from 0 up to [`MAX_HYDRATION_LEVEL`].
    #[must_use]
    pub fn hydration_level(state: BlockStateId) -> u8 {
        state.get_value(HYDRATION_LEVEL)
    }

    fn is_ready_to_spawn(state: BlockStateId) -> bool {
        Self::hydration_level(state) == MAX_HYDRATION_LEVEL
    }

    fn set_hydration_level(world: &Arc<World>, pos: BlockPos, state: BlockStateId, level: u8) {
        world.set_block(
            pos,
            state.set_value(HYDRATION_LEVEL, level),
            UpdateFlags::UPDATE_CLIENTS,
        );
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(None, Some(state)),
        );
    }

    fn tick_waterlogged(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        if Self::is_ready_to_spawn(state) {
            Self::spawn_ghastling(world, pos, state);
            return;
        }

        world.play_sound(
            &sound_events::BLOCK_DRIED_GHAST_TRANSITION,
            SoundSource::Blocks,
            pos,
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
        Self::set_hydration_level(world, pos, state, Self::hydration_level(state) + 1);
    }

    /// Replaces the block with a ghastling facing the way the dried ghast did.
    fn spawn_ghastling(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        world.remove_block(pos, false);
        let spawn_at = pos.get_bottom_center();
        let ghastling =
            match create_entity_instance(world, &vanilla_entities::HAPPY_GHAST, spawn_at) {
                Ok(ghastling) => ghastling,
                Err(error) => {
                    log::warn!("Failed to hatch a ghastling at {pos:?}: {error:?}");
                    return;
                }
            };
        if let Some(mob) = ghastling.as_mob() {
            mob.set_baby(true);
        }
        let block_rotation = state.get_value(FACING).to_yaw();
        if let Some(living) = ghastling.as_living_entity() {
            living.set_y_head_rot(block_rotation);
        }
        ghastling.snap_to(spawn_at, block_rotation, 0.0);
        let position = ghastling.position();
        if let Err(error) = add_spawned_entity(world, ghastling) {
            log::warn!("Failed to add a ghastling hatched at {pos:?}: {error:?}");
            return;
        }
        world.play_sound_at(
            &sound_events::ENTITY_GHASTLING_SPAWN,
            SoundSource::Blocks,
            position,
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
    }
}

impl BlockBehavior for DriedGhastBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(WATERLOGGED, context.is_water_source())
                .set_value(FACING, context.horizontal_direction().opposite()),
        )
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

    /// Hydrates one level in water, hatching once fully hydrated; dries one level
    /// out of it.
    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if state.get_value(WATERLOGGED) {
            Self::tick_waterlogged(world, pos, state);
            return;
        }

        let hydration_level = Self::hydration_level(state);
        if hydration_level > 0 {
            Self::set_hydration_level(world, pos, state, hydration_level - 1);
        }
    }

    /// Schedules the next hydration change while in water or still damp.
    fn random_tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if (state.get_value(WATERLOGGED) || Self::hydration_level(state) > 0)
            && !world.has_scheduled_block_tick(pos, self.block)
        {
            world.schedule_block_tick_default(pos, self.block, HYDRATION_TICK_DELAY);
        }
    }

    fn place_liquid(
        &self,
        level: &dyn LevelAccessor,
        pos: BlockPos,
        state: BlockStateId,
        fluid_state: FluidState,
    ) -> bool {
        if !place_simple_waterlogged_liquid(level, pos, state, fluid_state) {
            return false;
        }
        level.play_block_sound(
            &sound_events::BLOCK_DRIED_GHAST_PLACE_IN_WATER,
            pos,
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
        true
    }

    fn set_placed_by(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _source: &PlacementSource<'_>,
    ) {
        let sound = if state.get_value(WATERLOGGED) {
            &sound_events::BLOCK_DRIED_GHAST_PLACE_IN_WATER
        } else {
            &sound_events::BLOCK_DRIED_GHAST_PLACE
        };
        world.play_sound(
            sound,
            SoundSource::Blocks,
            pos,
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
    }

    fn is_pathfindable(
        &self,
        _state: BlockStateId,
        _computation_type: PathComputationType,
    ) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
