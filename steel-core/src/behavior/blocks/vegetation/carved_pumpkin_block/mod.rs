//! Vanilla `CarvedPumpkinBlock`: carved pumpkins and jack o'lanterns, which bring
//! golems to life when placed on top of their bodies.

use std::sync::{Arc, LazyLock};

use glam::DVec3;
use steel_macros::block_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction, EnumProperty};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{level_events, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use crate::behavior::blocks::{CopperChestBlock, WeatherState};
use crate::behavior::waxables::get_normal_from_waxed_variant;
use crate::behavior::weathering::get_weather_state;
use crate::behavior::{BlockBehavior, BlockPlaceContext, BlockRef};
use crate::entity::entities::{CopperGolemEntity, IronGolemEntity};
use crate::entity::{SharedEntity, add_spawned_entity, create_entity_instance};
use crate::world::block_pattern::{
    BlockInWorld, BlockPattern, BlockPatternBuilder, BlockPatternMatch,
};
use crate::world::{LevelReader, World};

const HORIZONTAL_FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
/// How far above its spawn block a built golem appears.
const GOLEM_SPAWN_Y_OFFSET: f64 = 0.05;

/// A snow golem's body waiting for its head.
static SNOW_GOLEM_BASE: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&[" ", "#", "#"])
        .where_(
            '#',
            BlockInWorld::has_state(CarvedPumpkinBlock::is_snow_block),
        )
        .build()
});

/// The snow golem's head on its two snow blocks.
static SNOW_GOLEM_FULL: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&["^", "#", "#"])
        .where_('^', BlockInWorld::has_state(CarvedPumpkinBlock::is_pumpkin))
        .where_(
            '#',
            BlockInWorld::has_state(CarvedPumpkinBlock::is_snow_block),
        )
        .build()
});

/// An iron golem's T-shaped body waiting for its head, with nothing beside its head or leg.
static IRON_GOLEM_BASE: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&["~ ~", "###", "~#~"])
        .where_(
            '#',
            BlockInWorld::has_state(CarvedPumpkinBlock::is_iron_block),
        )
        .where_('~', BlockInWorld::has_state(|state| state.is_air()))
        .build()
});

/// The iron golem's head on its T-shaped body.
static IRON_GOLEM_FULL: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&["~^~", "###", "~#~"])
        .where_('^', BlockInWorld::has_state(CarvedPumpkinBlock::is_pumpkin))
        .where_(
            '#',
            BlockInWorld::has_state(CarvedPumpkinBlock::is_iron_block),
        )
        .where_('~', BlockInWorld::has_state(|state| state.is_air()))
        .build()
});

/// The copper golem's head on its copper body.
static COPPER_GOLEM_FULL: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&["^", "#"])
        .where_('^', BlockInWorld::has_state(CarvedPumpkinBlock::is_pumpkin))
        .where_('#', BlockInWorld::has_state(CarvedPumpkinBlock::is_copper))
        .build()
});

/// A copper golem's body waiting for its head.
static COPPER_GOLEM_BASE: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&[" ", "#"])
        .where_('#', BlockInWorld::has_state(CarvedPumpkinBlock::is_copper))
        .build()
});

/// Behavior for carved pumpkins and jack o'lanterns.
#[block_behavior]
pub struct CarvedPumpkinBlock {
    block: BlockRef,
}

impl CarvedPumpkinBlock {
    /// Creates a carved pumpkin block behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `PUMPKINS_PREDICATE`: a golem's head.
    fn is_pumpkin(state: BlockStateId) -> bool {
        let block = state.get_block();
        block == &vanilla_blocks::CARVED_PUMPKIN || block == &vanilla_blocks::JACK_O_LANTERN
    }

    fn is_copper(state: BlockStateId) -> bool {
        state.get_block().has_tag(&BlockTag::COPPER)
    }

    fn is_snow_block(state: BlockStateId) -> bool {
        state.get_block() == &vanilla_blocks::SNOW_BLOCK
    }

    fn is_iron_block(state: BlockStateId) -> bool {
        state.get_block() == &vanilla_blocks::IRON_BLOCK
    }

    /// Vanilla `canSpawnGolem`: a pumpkin at `top_pos` would complete a golem.
    #[must_use]
    pub fn can_spawn_golem(level: &dyn LevelReader, top_pos: BlockPos) -> bool {
        SNOW_GOLEM_BASE.find(level, top_pos).is_some()
            || IRON_GOLEM_BASE.find(level, top_pos).is_some()
            || COPPER_GOLEM_BASE.find(level, top_pos).is_some()
    }

    /// Vanilla `trySpawnGolem`: builds the first golem the pumpkin completes, trying the
    /// snow golem, then the iron golem, then the copper golem.
    fn try_spawn_golem(world: &Arc<World>, top_pos: BlockPos) {
        if let Some(snow_golem_match) = SNOW_GOLEM_FULL.find(world.as_ref(), top_pos)
            && let Some(snow_golem) =
                Self::create_golem(world, &vanilla_entities::SNOW_GOLEM, top_pos)
        {
            let spawn_pos = snow_golem_match.get_block(0, 2, 0).pos();
            Self::spawn_golem_in_world(world, &snow_golem_match, snow_golem, spawn_pos);
            return;
        }

        if let Some(iron_golem_match) = IRON_GOLEM_FULL.find(world.as_ref(), top_pos)
            && let Some(iron_golem) =
                Self::create_golem(world, &vanilla_entities::IRON_GOLEM, top_pos)
        {
            if let Some(iron_golem) = iron_golem.downcast_ref::<IronGolemEntity>() {
                iron_golem.set_player_created(true);
            }
            let spawn_pos = iron_golem_match.get_block(1, 2, 0).pos();
            Self::spawn_golem_in_world(world, &iron_golem_match, iron_golem, spawn_pos);
            return;
        }

        let Some(copper_golem_match) = COPPER_GOLEM_FULL.find(world.as_ref(), top_pos) else {
            return;
        };
        let Some(golem) = Self::create_golem(world, &vanilla_entities::COPPER_GOLEM, top_pos)
        else {
            return;
        };
        let spawn_pos = copper_golem_match.get_block(0, 0, 0).pos();
        Self::spawn_golem_in_world(world, &copper_golem_match, Arc::clone(&golem), spawn_pos);
        Self::replace_copper_block_with_chest(world, &copper_golem_match);
        if let Some(copper_golem) = golem.downcast_ref::<CopperGolemEntity>() {
            copper_golem.spawn(Self::get_weather_state_from_pattern(&copper_golem_match));
        }
    }

    /// Vanilla `EntityType.create(level, TRIGGERED)`; `None` where the world refuses one.
    fn create_golem(
        world: &Arc<World>,
        entity_type: EntityTypeRef,
        top_pos: BlockPos,
    ) -> Option<SharedEntity> {
        create_entity_instance(world, entity_type, top_pos.get_bottom_center())
            .inspect_err(|error| {
                log::debug!(
                    "no {} can be built at {top_pos:?}: {error:?}",
                    entity_type.key
                );
            })
            .ok()
    }

    /// The oxidation of the copper body, unwaxed; plain copper for anything else.
    fn get_weather_state_from_pattern(copper_golem_match: &BlockPatternMatch<'_>) -> WeatherState {
        let Some(state) = copper_golem_match.get_block(0, 1, 0).state() else {
            return WeatherState::Unaffected;
        };
        let block = state.get_block();
        get_weather_state(block)
            .or_else(|| get_normal_from_waxed_variant(block).and_then(get_weather_state))
            .unwrap_or(WeatherState::Unaffected)
    }

    fn spawn_golem_in_world(
        world: &Arc<World>,
        pattern_match: &BlockPatternMatch<'_>,
        golem: SharedEntity,
        spawn_pos: BlockPos,
    ) {
        Self::clear_pattern_blocks(world, pattern_match);
        golem.snap_to(
            spawn_pos.get_bottom_center() + DVec3::Y * GOLEM_SPAWN_Y_OFFSET,
            0.0,
            0.0,
        );
        if let Err(error) = add_spawned_entity(world, golem) {
            log::debug!("failed to add a golem built at {spawn_pos:?}: {error:?}");
        }
        // TODO: Trigger `CriteriaTriggers.SUMMONED_ENTITY` for players within five blocks
        // of the golem once advancement criteria dispatch exists.
        Self::update_pattern_blocks(world, pattern_match);
    }

    /// Removes the golem's blocks, with their break particles.
    pub fn clear_pattern_blocks(world: &Arc<World>, pattern_match: &BlockPatternMatch<'_>) {
        for x in 0..pattern_match.get_width() {
            for y in 0..pattern_match.get_height() {
                let block = pattern_match.get_block(x, y, 0);
                world.set_block(
                    block.pos(),
                    vanilla_blocks::AIR.default_state(),
                    UpdateFlags::UPDATE_CLIENTS,
                );
                let state = block
                    .state()
                    .unwrap_or_else(|| vanilla_blocks::AIR.default_state());
                world.level_event(
                    level_events::PARTICLES_DESTROY_BLOCK,
                    block.pos(),
                    level_events::encode_block_state_data(u32::from(state.0)),
                    None,
                );
            }
        }
    }

    /// Tells the neighbors of the golem's former blocks that they are gone.
    pub fn update_pattern_blocks(world: &Arc<World>, pattern_match: &BlockPatternMatch<'_>) {
        for x in 0..pattern_match.get_width() {
            for y in 0..pattern_match.get_height() {
                world.update_neighbors_at(
                    pattern_match.get_block(x, y, 0).pos(),
                    &vanilla_blocks::AIR,
                );
            }
        }
    }

    /// Leaves a copper chest where the copper golem's body was.
    fn replace_copper_block_with_chest(
        world: &Arc<World>,
        copper_golem_match: &BlockPatternMatch<'_>,
    ) {
        let copper_block = copper_golem_match.get_block(0, 1, 0);
        let pumpkin_block = copper_golem_match.get_block(0, 0, 0);
        let (Some(copper_state), Some(pumpkin_state)) =
            (copper_block.state(), pumpkin_block.state())
        else {
            return;
        };
        let facing = pumpkin_state.get_value(HORIZONTAL_FACING);
        let chest = CopperChestBlock::get_from_copper_block(
            copper_state.get_block(),
            facing,
            world.as_ref(),
            copper_block.pos(),
        );
        world.set_block(copper_block.pos(), chest, UpdateFlags::UPDATE_CLIENTS);
    }
}

impl BlockBehavior for CarvedPumpkinBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(HORIZONTAL_FACING, context.horizontal_direction().opposite()),
        )
    }

    fn on_place(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        old_state: BlockStateId,
        _moved_by_piston: bool,
    ) {
        if old_state.get_block() != state.get_block() {
            Self::try_spawn_golem(world, pos);
        }
    }
}

#[cfg(test)]
mod tests;
