use std::sync::Arc;

use rand::{Rng, RngExt as _};
use steel_macros::block_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::shapes::is_offset_shape_full_block;
use steel_registry::{REGISTRY, vanilla_blocks, vanilla_placed_features};
use steel_utils::random::worldgen_random::WorldgenRandom;
use steel_utils::{BlockPos, BlockStateId, Direction};

use super::bonemealable::{BonemealAction, Bonemealable};
use super::snowy_block::{snowy_placement_state, update_snowy_shape};
use super::spreading_grass_block::SpreadingGrassBlock;
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::block::BlockBehavior;
use crate::behavior::context::BlockPlaceContext;
use crate::world::{LevelReader, ScheduledTickAccess, World};
use crate::worldgen::feature::FeatureDecorationRunner;

/// Vanilla `GrassBlock.performBonemeal` placement attempts.
const BONEMEAL_ATTEMPTS: i32 = 128;
/// Attempts per extra random step the target takes away from the grass block.
const ATTEMPTS_PER_SPREAD_STEP: i32 = 16;
/// Chance that short grass hit by an attempt is bonemealed into tall grass.
const SHORT_GRASS_GROWTH_CHANCE: f32 = 0.1;
/// Chance that an attempt on air grows one of the biome's flowers instead of grass.
const BIOME_FEATURE_CHANCE: f32 = 0.125;

/// Behavior for grass blocks.
#[block_behavior]
pub struct GrassBlock {
    block: BlockRef,
}

impl GrassBlock {
    /// Creates a new grass block behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `stopBonemealSpread`.
    fn stop_bonemeal_spread(&self, world: &World, test_pos: BlockPos) -> bool {
        world.get_block_state(test_pos.below()).get_block() != self.block
            || is_offset_shape_full_block(
                world
                    .get_block_state(test_pos)
                    .get_collision_shape_at(test_pos),
            )
    }

    /// Vanilla `placeBonemealEffect`.
    fn place_bonemeal_effect(world: &Arc<World>, rng: &mut dyn Rng, test_pos: BlockPos) {
        let test_state = world.get_block_state(test_pos);
        if test_state.get_block() == &vanilla_blocks::SHORT_GRASS
            && rng.random::<f32>() < SHORT_GRASS_GROWTH_CHANCE
            && let Some(short_grass) = BLOCK_BEHAVIORS
                .get_behavior(&vanilla_blocks::SHORT_GRASS)
                .as_bonemealable()
            && short_grass.is_valid_bonemeal_target(test_state, world.as_ref(), test_pos)
        {
            short_grass.perform_bonemeal(test_state, world, rng, test_pos);
        }

        if !test_state.is_air() || world.is_outside_build_height(test_pos.y()) {
            return;
        }
        let mut feature_random = WorldgenRandom::from_seed(rng.random());
        if rng.random::<f32>() < BIOME_FEATURE_CHANCE {
            let features = world
                .biome_at(test_pos)
                .map_or(&[][..], FeatureDecorationRunner::bone_meal_features);
            if features.is_empty() {
                return;
            }
            let Some(feature) = features.get(rng.random_range(0..features.len())) else {
                return;
            };
            FeatureDecorationRunner::place_configured_feature_in_world(
                world,
                &REGISTRY,
                &mut feature_random,
                feature,
                test_pos,
            );
        } else {
            FeatureDecorationRunner::place_placed_feature_in_world(
                world,
                &REGISTRY,
                &mut feature_random,
                &vanilla_placed_features::GRASS_BONEMEAL,
                test_pos,
            );
        }
    }
}

impl BlockBehavior for GrassBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(snowy_placement_state(self.block, context))
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        _world: &dyn ScheduledTickAccess,
        _pos: BlockPos,
        direction: Direction,
        _neighbor_pos: BlockPos,
        neighbor_state: BlockStateId,
    ) -> BlockStateId {
        update_snowy_shape(state, direction, neighbor_state)
    }

    fn random_tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        SpreadingGrassBlock::random_tick(
            &vanilla_blocks::GRASS_BLOCK,
            &vanilla_blocks::DIRT,
            state,
            world,
            pos,
        );
    }

    fn as_bonemealable(&self) -> Option<&dyn Bonemealable> {
        Some(self)
    }
}

impl Bonemealable for GrassBlock {
    fn is_valid_bonemeal_target(
        &self,
        _state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
    ) -> bool {
        let above = pos.above();
        world.get_block_state(above).is_air() && !world.is_outside_build_height(above.y())
    }

    fn perform_bonemeal(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        rng: &mut dyn Rng,
        pos: BlockPos,
    ) {
        let above = pos.above();
        'attempts: for attempt in 0..BONEMEAL_ATTEMPTS {
            let mut test_pos = above;
            for _ in 0..attempt / ATTEMPTS_PER_SPREAD_STEP {
                let dx = rng.random_range(-1..=1);
                let dy = rng.random_range(-1..=1) * rng.random_range(0..3) / 2;
                let dz = rng.random_range(-1..=1);
                test_pos = test_pos.offset(dx, dy, dz);
                if self.stop_bonemeal_spread(world, test_pos) {
                    continue 'attempts;
                }
            }
            Self::place_bonemeal_effect(world, rng, test_pos);
        }
    }

    fn bonemeal_action_type(&self) -> BonemealAction {
        BonemealAction::NeighborSpreader
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::blocks::block_state_ext::BlockStateExt;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::{init_vanilla_registry, vanilla_blocks};
    use steel_utils::{BlockPos, Direction};

    use steel_utils::{ChunkPos, types::UpdateFlags};

    use super::*;
    use crate::behavior::{BLOCK_BEHAVIORS, init_behaviors, items::BoneMealItem};
    use crate::test_support::{TestLevel, fresh_test_world, insert_ready_full_chunk};

    const FLOOR_Y: i32 = 64;
    const CENTER: i32 = 8;

    #[test]
    fn grass_bonemeal_needs_air_above() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("grass_bonemeal_target");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pos = BlockPos::new(CENTER, FLOOR_Y, CENTER);
        let state = vanilla_blocks::GRASS_BLOCK.default_state();
        assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));
        let Some(bonemealable) = BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::GRASS_BLOCK)
            .as_bonemealable()
        else {
            panic!("grass blocks should accept bonemeal");
        };

        assert!(bonemealable.is_valid_bonemeal_target(state, world.as_ref(), pos));
        assert!(world.set_block(
            pos.above(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        assert!(!bonemealable.is_valid_bonemeal_target(state, world.as_ref(), pos));
    }

    #[test]
    fn bonemeal_on_grass_grows_short_grass_around_it() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("grass_bonemeal_grow");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        for x in 0..16 {
            for z in 0..16 {
                assert!(world.set_block(
                    BlockPos::new(x, FLOOR_Y, z),
                    vanilla_blocks::GRASS_BLOCK.default_state(),
                    UpdateFlags::UPDATE_NONE
                ));
            }
        }

        assert!(BoneMealItem::grow(
            world,
            BlockPos::new(CENTER, FLOOR_Y, CENTER)
        ));

        let mut short_grass = 0;
        for x in 0..16 {
            for z in 0..16 {
                if world
                    .get_block_state(BlockPos::new(x, FLOOR_Y + 1, z))
                    .get_block()
                    == &vanilla_blocks::SHORT_GRASS
                {
                    short_grass += 1;
                }
            }
        }
        assert!(short_grass > 1, "bonemeal grew {short_grass} short grass");
    }

    #[test]
    fn grass_block_updates_snowy_state() {
        init_vanilla_registry();
        init_behaviors();

        let level = TestLevel::default();
        let pos = BlockPos::new(0, 64, 0);
        let behavior = GrassBlock::new(&vanilla_blocks::GRASS_BLOCK);

        let non_snowy = vanilla_blocks::GRASS_BLOCK.default_state();
        let snowy = behavior.update_shape(
            non_snowy,
            &level,
            pos,
            Direction::Up,
            pos.above(),
            vanilla_blocks::SNOW.default_state(),
        );
        assert!(snowy.get_value(&BlockStateProperties::SNOWY));

        let cleared = behavior.update_shape(
            snowy,
            &level,
            pos,
            Direction::Up,
            pos.above(),
            vanilla_blocks::AIR.default_state(),
        );
        assert!(!cleared.get_value(&BlockStateProperties::SNOWY));
    }
}
