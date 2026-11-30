//! Vanilla `CopperChestBlock` and `WeatheringCopperChestBlock`: chests that pair with
//! any copper chest and, unless waxed, oxidize over time.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, ChestType, EnumProperty};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_blocks;
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _};

use crate::behavior::block::BlockEntityCreation;
use crate::behavior::blocks::{ChestBlock, WeatherState, WeatheringCopper};
use crate::behavior::waxables::{get_normal_from_waxed_variant, get_waxed_from_normal_variant};
use crate::behavior::weathering::next_copper_stage;
use crate::behavior::{
    BLOCK_BEHAVIORS, BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult,
    InventoryAccess,
};
use crate::block_entity::entities::ChestBlockEntity;
use crate::entity::ai::path::PathComputationType;
use crate::player::Player;
use crate::world::{LevelReader, ScheduledTickAccess, World};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const TYPE: &EnumProperty<ChestType> = &BlockStateProperties::CHEST_TYPE;

/// A waxed copper chest (vanilla `CopperChestBlock`).
#[block_behavior]
pub struct CopperChestBlock {
    #[json_arg(r#enum = "WeatherState", json = "weather_state")]
    weather_state: WeatherState,
    #[json_arg(sound_events, json = "open_sound")]
    #[json_arg(sound_events, json = "close_sound")]
    chest: ChestBlock,
    waxed: bool,
}

impl CopperChestBlock {
    /// Creates waxed copper chest behavior with the extracted hinge sounds.
    #[must_use]
    pub const fn new(
        block: BlockRef,
        weather_state: WeatherState,
        open_sound: SoundEventRef,
        close_sound: SoundEventRef,
    ) -> Self {
        Self {
            weather_state,
            chest: ChestBlock::copper(block, open_sound, close_sound),
            waxed: true,
        }
    }

    /// The unwaxed variant a [`WeatheringCopperChestBlock`] is built on.
    const fn weathering(
        block: BlockRef,
        weather_state: WeatherState,
        open_sound: SoundEventRef,
        close_sound: SoundEventRef,
    ) -> Self {
        let mut chest = Self::new(block, weather_state, open_sound, close_sound);
        chest.waxed = false;
        chest
    }

    /// How oxidized this chest is (vanilla `getState`).
    #[must_use]
    pub const fn weather_state(&self) -> WeatherState {
        self.weather_state
    }

    /// Whether this chest is waxed and never oxidizes.
    #[must_use]
    pub const fn is_waxed(&self) -> bool {
        self.waxed
    }

    /// The copper chest a copper block becomes when a copper golem is built from it,
    /// paired with a neighboring single copper chest where one fits.
    #[must_use]
    pub fn get_from_copper_block(
        copper_block: BlockRef,
        facing: Direction,
        world: &dyn LevelReader,
        pos: BlockPos,
    ) -> BlockStateId {
        let block = Self::copper_chest_for(copper_block);
        let chest_type = BLOCK_BEHAVIORS
            .get_behavior(block)
            .as_chest_block()
            .map_or(ChestType::Single, |chest| {
                chest.get_chest_type(world, pos, facing)
            });
        let state = block
            .default_state()
            .set_value(FACING, facing)
            .set_value(TYPE, chest_type);
        Self::get_least_oxidized_chest_of_connected_blocks(state, world, pos)
    }

    /// Vanilla `COPPER_TO_COPPER_CHEST_MAPPING`: the copper block collection zipped with
    /// the copper chest collection, by weathering state and waxing.
    fn copper_chest_for(copper_block: BlockRef) -> BlockRef {
        let mut copper: Option<BlockRef> = Some(&vanilla_blocks::COPPER_BLOCK);
        let mut chest: Option<BlockRef> = Some(&vanilla_blocks::COPPER_CHEST);
        while let (Some(copper_stage), Some(chest_stage)) = (copper, chest) {
            if copper_stage == copper_block {
                return chest_stage;
            }
            if let (Some(waxed_copper), Some(waxed_chest)) = (
                get_waxed_from_normal_variant(copper_stage),
                get_waxed_from_normal_variant(chest_stage),
            ) && waxed_copper == copper_block
            {
                return waxed_chest;
            }
            copper = next_copper_stage(copper_stage);
            chest = next_copper_stage(chest_stage);
        }
        &vanilla_blocks::COPPER_CHEST
    }

    /// A chest half paired with another copper chest takes the less oxidized copper of
    /// the two, unwaxed when only one of them is waxed.
    fn get_least_oxidized_chest_of_connected_blocks(
        state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
    ) -> BlockStateId {
        let connected_state =
            world.get_block_state(pos.relative(ChestBlock::connected_direction(state)));
        if state.get_value(TYPE) == ChestType::Single {
            return state;
        }
        let behavior = BLOCK_BEHAVIORS.get_behavior(state.get_block());
        let connected_behavior = BLOCK_BEHAVIORS.get_behavior(connected_state.get_block());
        let (Some(copper), Some(connected_copper)) = (
            behavior.as_copper_chest_block(),
            connected_behavior.as_copper_chest_block(),
        ) else {
            return state;
        };

        let mut updated = state;
        let mut connected_predicted = connected_state;
        if copper.is_waxed() != connected_copper.is_waxed() {
            updated = copper.unwax_block(state).unwrap_or(updated);
            connected_predicted = connected_copper
                .unwax_block(connected_state)
                .unwrap_or(connected_predicted);
        }
        let least_oxidized = if copper.weather_state <= connected_copper.weather_state {
            updated.get_block()
        } else {
            connected_predicted.get_block()
        };
        least_oxidized.default_state().with_properties_of(updated)
    }

    fn unwax_block(&self, state: BlockStateId) -> Option<BlockStateId> {
        if !self.waxed {
            return Some(state);
        }
        get_normal_from_waxed_variant(state.get_block())
            .map(|block| block.default_state().with_properties_of(state))
    }
}

impl BlockBehavior for CopperChestBlock {
    fn as_chest_block(&self) -> Option<&ChestBlock> {
        Some(&self.chest)
    }

    fn as_copper_chest_block(&self) -> Option<&CopperChestBlock> {
        Some(self)
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        let state = self.chest.get_state_for_placement(context)?;
        Some(Self::get_least_oxidized_chest_of_connected_blocks(
            state,
            context.world.as_ref(),
            context.place_pos(),
        ))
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
        let state =
            self.chest
                .update_shape(state, world, pos, direction, neighbor_pos, neighbor_state);
        if self.chest.chest_can_connect_to(neighbor_state)
            && state.get_value(TYPE) != ChestType::Single
            && ChestBlock::connected_direction(state) == direction
        {
            return neighbor_state
                .get_block()
                .default_state()
                .with_properties_of(state);
        }
        state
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

    fn should_keep_block_entity(&self, old_state: BlockStateId, _new_state: BlockStateId) -> bool {
        old_state.get_block().has_tag(&BlockTag::COPPER_CHESTS)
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
}

/// An unwaxed copper chest that oxidizes over time (vanilla `WeatheringCopperChestBlock`).
#[block_behavior]
pub struct WeatheringCopperChestBlock {
    #[json_arg(r#enum = "WeatherState", json = "weather_state")]
    weathering: WeatheringCopper,
    #[json_arg(sound_events, json = "open_sound")]
    #[json_arg(sound_events, json = "close_sound")]
    copper: CopperChestBlock,
}

impl WeatheringCopperChestBlock {
    /// Creates weathering copper chest behavior with the extracted hinge sounds.
    #[must_use]
    pub const fn new(
        block: BlockRef,
        weather_state: WeatherState,
        open_sound: SoundEventRef,
        close_sound: SoundEventRef,
    ) -> Self {
        Self {
            weathering: WeatheringCopper::new(weather_state),
            copper: CopperChestBlock::weathering(block, weather_state, open_sound, close_sound),
        }
    }
}

impl BlockBehavior for WeatheringCopperChestBlock {
    fn as_chest_block(&self) -> Option<&ChestBlock> {
        self.copper.as_chest_block()
    }

    fn as_copper_chest_block(&self) -> Option<&CopperChestBlock> {
        Some(&self.copper)
    }

    /// Only the left or single half oxidizes, and only while nobody has it open; the
    /// right half follows through its shape update.
    fn random_tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if state.get_value(TYPE) == ChestType::Right {
            return;
        }
        let Some(entity) = world.get_block_entity(pos) else {
            return;
        };
        let Some(chest) = entity.downcast_ref::<ChestBlockEntity>() else {
            return;
        };
        if chest.get_entities_with_container_open().is_empty() {
            self.weathering.change_over_time(state, world, pos);
        }
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        self.copper.get_state_for_placement(context)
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
        self.copper
            .update_shape(state, world, pos, direction, neighbor_pos, neighbor_state)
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
        self.copper
            .use_without_item(state, world, pos, player, hit, inv)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        self.copper.new_block_entity(level, pos, state)
    }

    fn should_keep_block_entity(&self, old_state: BlockStateId, new_state: BlockStateId) -> bool {
        self.copper.should_keep_block_entity(old_state, new_state)
    }

    fn has_analog_output_signal(&self, state: BlockStateId) -> bool {
        self.copper.has_analog_output_signal(state)
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
        direction: Direction,
    ) -> i32 {
        self.copper
            .get_analog_output_signal(state, world, pos, direction)
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        moved: bool,
    ) {
        self.copper
            .affect_neighbors_after_removal(state, world, pos, moved);
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        self.copper.tick(state, world, pos);
    }

    fn trigger_event(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        a: i32,
        b: i32,
    ) -> bool {
        self.copper.trigger_event(state, world, pos, a, b)
    }

    fn is_pathfindable(&self, state: BlockStateId, kind: PathComputationType) -> bool {
        self.copper.is_pathfindable(state, kind)
    }
}

#[cfg(test)]
mod tests;
