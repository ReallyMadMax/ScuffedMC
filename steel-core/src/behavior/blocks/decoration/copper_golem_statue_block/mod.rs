//! Vanilla `CopperGolemStatueBlock` and `WeatheringCopperGolemStatueBlock`: what a fully
//! oxidized copper golem turns into.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, BoolProperty, EnumProperty, Pose};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, sound_events, vanilla_block_entity_types, vanilla_game_events, vanilla_items,
};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _};

use crate::behavior::block::{BlockEntityCreation, schedule_water_tick_if_waterlogged};
use crate::behavior::blocks::{WeatherState, WeatheringCopper};
use crate::behavior::{
    BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
};
use crate::block_entity::entities::CopperGolemStatueBlockEntity;
use crate::block_entity::{BLOCK_ENTITIES, SharedBlockEntity};
use crate::entity::add_spawned_entity;
use crate::entity::ai::path::PathComputationType;
use crate::fluid::is_water_fluid;
use crate::player::Player;
use crate::world::game_event::GameEventContext;
use crate::world::{ScheduledTickAccess, World};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const POSE: &EnumProperty<Pose> = &BlockStateProperties::COPPER_GOLEM_POSE;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;
const POSE_SOUND_VOLUME: f32 = 1.0;
const POSE_SOUND_PITCH: f32 = 1.0;
/// Durability an axe loses reviving a statue.
const REVIVE_AXE_DAMAGE: i32 = 1;

/// A waxed copper golem statue (vanilla `CopperGolemStatueBlock`).
#[block_behavior]
pub struct CopperGolemStatueBlock {
    block: BlockRef,
    #[json_arg(r#enum = "WeatherState", json = "weathering_state")]
    weathering_state: WeatherState,
}

impl CopperGolemStatueBlock {
    /// Creates statue behavior for one oxidation stage.
    #[must_use]
    pub const fn new(block: BlockRef, weathering_state: WeatherState) -> Self {
        Self {
            block,
            weathering_state,
        }
    }

    /// How oxidized this statue is.
    #[must_use]
    pub const fn weathering_state(&self) -> WeatherState {
        self.weathering_state
    }

    /// The pose after `pose`, wrapping from the last back to the first.
    fn next_pose(pose: Pose) -> Pose {
        let poses = POSE.possible_values;
        let index = poses.iter().position(|value| *value == pose).unwrap_or(0);
        poses.get(index + 1).copied().unwrap_or(poses[0])
    }

    /// The comparator signal for `pose`: its position in the pose list, from one.
    fn pose_signal(pose: Pose) -> i32 {
        let poses = POSE.possible_values;
        poses
            .iter()
            .position(|value| *value == pose)
            .map_or(0, |index| index as i32 + 1)
    }

    /// Strikes the statue's next pose (vanilla `updatePose`).
    fn update_pose(world: &Arc<World>, state: BlockStateId, pos: BlockPos, player: &Player) {
        world.play_sound(
            &sound_events::ENTITY_COPPER_GOLEM_BECOME_STATUE,
            SoundSource::Blocks,
            pos,
            POSE_SOUND_VOLUME,
            POSE_SOUND_PITCH,
            None,
        );
        world.set_block(
            pos,
            state.set_value(POSE, Self::next_pose(state.get_value(POSE))),
            UpdateFlags::UPDATE_ALL,
        );
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(Some(player), None),
        );
    }

    fn is_axe(inv: &InventoryAccess) -> bool {
        inv.with_item(|item| item.item().has_tag(&ItemTag::AXES))
    }
}

impl BlockBehavior for CopperGolemStatueBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(FACING, context.horizontal_direction().opposite())
                .set_value(WATERLOGGED, context.is_water_source()),
        )
    }

    fn use_item_on(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hand: InteractionHand,
        _hit_result: &BlockHitResult,
        inv: &mut InventoryAccess,
    ) -> InteractionResult {
        if Self::is_axe(inv) {
            return InteractionResult::Pass;
        }
        Self::update_pose(world, state, pos, player);
        InteractionResult::Success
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

    fn is_pathfindable(&self, state: BlockStateId, computation_type: PathComputationType) -> bool {
        computation_type == PathComputationType::Water
            && is_water_fluid(state.get_fluid_state().fluid_id)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::COPPER_GOLEM_STATUE,
            level,
            pos,
            state,
        ))
    }

    fn should_keep_block_entity(&self, old_state: BlockStateId, _new_state: BlockStateId) -> bool {
        old_state
            .get_block()
            .has_tag(&BlockTag::COPPER_GOLEM_STATUES)
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        _world: &World,
        _pos: BlockPos,
        _direction: Direction,
    ) -> i32 {
        Self::pose_signal(state.get_value(POSE))
    }

    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        state: BlockStateId,
        block_entity: Option<SharedBlockEntity>,
        _include_data: bool,
    ) -> Option<ItemStack> {
        let item = ItemStack::new(REGISTRY.items.by_block(block));
        let Some(statue_entity) = block_entity
            .as_ref()
            .and_then(|entity| entity.downcast_ref::<CopperGolemStatueBlockEntity>())
        else {
            return Some(item);
        };
        Some(statue_entity.get_item(item, state.get_value(POSE)))
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved_by_piston: bool,
    ) {
        world.update_neighbor_for_output_signal(pos, state.get_block());
    }
}

/// An unwaxed copper golem statue that oxidizes over time and that an axe brings back
/// to life once fully scraped (vanilla `WeatheringCopperGolemStatueBlock`).
#[block_behavior]
pub struct WeatheringCopperGolemStatueBlock {
    #[json_arg(r#enum = "WeatherState", json = "weathering_state")]
    statue: CopperGolemStatueBlock,
    weathering: WeatheringCopper,
}

impl WeatheringCopperGolemStatueBlock {
    /// Creates statue behavior for one oxidation stage.
    #[must_use]
    pub const fn new(block: BlockRef, weathering_state: WeatherState) -> Self {
        Self {
            statue: CopperGolemStatueBlock::new(block, weathering_state),
            weathering: WeatheringCopper::new(weathering_state),
        }
    }

    /// Turns the statue at `pos` back into a copper golem, damaging the axe.
    fn revive(
        statue_entity: &CopperGolemStatueBlockEntity,
        world: &Arc<World>,
        state: BlockStateId,
        pos: BlockPos,
        player: &Player,
        inv: &mut InventoryAccess,
    ) -> bool {
        let copper_golem = statue_entity.remove_statue(world, state);
        let has_infinite_materials = player.has_infinite_materials();
        inv.with_item(|item| player.ancestry_wear(item, REVIVE_AXE_DAMAGE, has_infinite_materials));
        let Some(copper_golem) = copper_golem else {
            return false;
        };
        if let Err(error) = add_spawned_entity(world, copper_golem) {
            log::debug!("failed to add the copper golem revived at {pos:?}: {error:?}");
        }
        world.remove_block(pos, false);
        true
    }
}

impl BlockBehavior for WeatheringCopperGolemStatueBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        self.statue.get_state_for_placement(context)
    }

    fn random_tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        self.weathering.change_over_time(state, world, pos);
    }

    fn use_item_on(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hand: InteractionHand,
        _hit_result: &BlockHitResult,
        inv: &mut InventoryAccess,
    ) -> InteractionResult {
        let Some(block_entity) = world.get_block_entity(pos) else {
            return InteractionResult::Pass;
        };
        let Some(statue_entity) = block_entity.downcast_ref::<CopperGolemStatueBlockEntity>()
        else {
            return InteractionResult::Pass;
        };
        if !CopperGolemStatueBlock::is_axe(inv) {
            if inv.with_item(|item| item.is(&vanilla_items::HONEYCOMB)) {
                return InteractionResult::Pass;
            }
            CopperGolemStatueBlock::update_pose(world, state, pos, player);
            return InteractionResult::Success;
        }
        if self.statue.weathering_state() == WeatherState::Unaffected
            && Self::revive(statue_entity, world, state, pos, player, inv)
        {
            return InteractionResult::Success;
        }
        InteractionResult::Pass
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        neighbor_pos: BlockPos,
        neighbor_state: BlockStateId,
    ) -> BlockStateId {
        self.statue
            .update_shape(state, world, pos, direction, neighbor_pos, neighbor_state)
    }

    fn is_pathfindable(&self, state: BlockStateId, computation_type: PathComputationType) -> bool {
        self.statue.is_pathfindable(state, computation_type)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        self.statue.new_block_entity(level, pos, state)
    }

    fn should_keep_block_entity(&self, old_state: BlockStateId, new_state: BlockStateId) -> bool {
        self.statue.should_keep_block_entity(old_state, new_state)
    }

    fn has_analog_output_signal(&self, state: BlockStateId) -> bool {
        self.statue.has_analog_output_signal(state)
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
        direction: Direction,
    ) -> i32 {
        self.statue
            .get_analog_output_signal(state, world, pos, direction)
    }

    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        state: BlockStateId,
        block_entity: Option<SharedBlockEntity>,
        include_data: bool,
    ) -> Option<ItemStack> {
        self.statue
            .get_clone_item_stack(block, state, block_entity, include_data)
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        moved_by_piston: bool,
    ) {
        self.statue
            .affect_neighbors_after_removal(state, world, pos, moved_by_piston);
    }
}
