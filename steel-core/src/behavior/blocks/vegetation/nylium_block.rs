//! Nylium behavior.

use std::sync::Arc;

use rand::{Rng, RngExt as _};
use steel_macros::block_behavior;
use steel_registry::{
    REGISTRY,
    blocks::{BlockRef, block_state_ext::BlockStateExt as _},
    vanilla_blocks, vanilla_configured_features,
};
use steel_utils::{
    BlockPos, BlockStateId, Direction, random::worldgen_random::WorldgenRandom, types::UpdateFlags,
};

use crate::{
    behavior::{
        BlockBehavior, BlockPlaceContext,
        blocks::vegetation::bonemealable::{BonemealAction, Bonemealable},
    },
    chunk::light::{MAX_LIGHT_LEVEL, get_light_block_into},
    world::{LevelReader, World},
    worldgen::feature::FeatureDecorationRunner,
};

/// Vanilla `NyliumBlock`: reverts to netherrack when its top face is covered, and grows
/// nether vegetation (`nylium_bonemeal`) above it on bonemeal.
#[block_behavior]
pub struct NyliumBlock {
    block: BlockRef,
}

impl NyliumBlock {
    /// Creates nylium behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `canBeNylium`.
    fn can_be_nylium(state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        let above_state = world.get_block_state(pos.above());
        let light_dampening_top_face = get_light_block_into(
            state,
            above_state,
            Direction::Up,
            above_state.get_light_dampening(),
        );
        light_dampening_top_face < MAX_LIGHT_LEVEL
    }
}

impl BlockBehavior for NyliumBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn random_tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if !Self::can_be_nylium(state, world.as_ref(), pos) {
            world.set_block(
                pos,
                vanilla_blocks::NETHERRACK.default_state(),
                UpdateFlags::UPDATE_ALL,
            );
        }
    }

    fn as_bonemealable(&self) -> Option<&dyn Bonemealable> {
        Some(self)
    }
}

impl Bonemealable for NyliumBlock {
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
        if world.is_outside_build_height(above.y()) {
            return;
        }
        let mut worldgen_random = WorldgenRandom::from_seed(rng.random());
        FeatureDecorationRunner::place_configured_feature_in_world(
            world,
            &REGISTRY,
            &mut worldgen_random,
            &vanilla_configured_features::NYLIUM_BONEMEAL,
            above,
        );
    }

    fn bonemeal_action_type(&self) -> BonemealAction {
        BonemealAction::NeighborSpreader
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{
        blocks::block_state_ext::BlockStateExt as _, init_vanilla_registry, vanilla_blocks,
    };
    use steel_utils::{BlockPos, ChunkPos, types::UpdateFlags};

    use crate::{
        behavior::{BLOCK_BEHAVIORS, init_behaviors, items::BoneMealItem},
        test_support::{fresh_test_world, insert_ready_full_chunk},
        world::LevelReader as _,
    };

    #[test]
    fn nylium_under_light_blocking_block_decays_to_netherrack() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("nylium_decay");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pos = BlockPos::new(5, 64, 5);
        let state = vanilla_blocks::CRIMSON_NYLIUM.default_state();
        assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));
        assert!(world.set_block(
            pos.above(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_NONE
        ));

        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::CRIMSON_NYLIUM)
            .random_tick(state, world, pos);

        assert_eq!(
            world.get_block_state(pos).get_block(),
            &vanilla_blocks::NETHERRACK
        );
    }

    const FLOOR_Y: i32 = 64;

    #[test]
    fn nylium_bonemeal_needs_air_above() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("nylium_bonemeal_target");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pos = BlockPos::new(5, FLOOR_Y, 5);
        let state = vanilla_blocks::CRIMSON_NYLIUM.default_state();
        assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));
        let Some(bonemealable) = BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::CRIMSON_NYLIUM)
            .as_bonemealable()
        else {
            panic!("nylium should accept bonemeal");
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
    fn bonemeal_on_nylium_grows_matching_vegetation() {
        init_vanilla_registry();
        init_behaviors();
        for (name, nylium, allowed) in [
            (
                "nylium_bonemeal_grow_crimson",
                &vanilla_blocks::CRIMSON_NYLIUM,
                &[
                    &vanilla_blocks::CRIMSON_ROOTS,
                    &vanilla_blocks::CRIMSON_FUNGUS,
                    &vanilla_blocks::WARPED_FUNGUS,
                ][..],
            ),
            (
                "nylium_bonemeal_grow_warped",
                &vanilla_blocks::WARPED_NYLIUM,
                &[
                    &vanilla_blocks::WARPED_ROOTS,
                    &vanilla_blocks::CRIMSON_ROOTS,
                    &vanilla_blocks::WARPED_FUNGUS,
                    &vanilla_blocks::CRIMSON_FUNGUS,
                    &vanilla_blocks::NETHER_SPROUTS,
                    &vanilla_blocks::TWISTING_VINES,
                    &vanilla_blocks::TWISTING_VINES_PLANT,
                ][..],
            ),
        ] {
            let fixture = fresh_test_world(name);
            let world = &fixture.world;
            insert_ready_full_chunk(world, ChunkPos::new(0, 0));
            for x in 0..16 {
                for z in 0..16 {
                    assert!(world.set_block(
                        BlockPos::new(x, FLOOR_Y, z),
                        nylium.default_state(),
                        UpdateFlags::UPDATE_NONE
                    ));
                }
            }

            assert!(BoneMealItem::grow(world, BlockPos::new(8, FLOOR_Y, 8)));

            let mut placed = Vec::new();
            for x in 0..16 {
                for z in 0..16 {
                    let state = world.get_block_state(BlockPos::new(x, FLOOR_Y + 1, z));
                    if !state.is_air() {
                        placed.push(state.get_block());
                    }
                }
            }
            assert!(!placed.is_empty(), "{name} grew nothing");
            for block in placed {
                assert!(allowed.contains(&block), "{name} grew {}", block.key);
            }
        }
    }

    #[test]
    fn nylium_under_air_or_glass_survives() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("nylium_survives");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::WARPED_NYLIUM);
        let state = vanilla_blocks::WARPED_NYLIUM.default_state();
        let under_air = BlockPos::new(5, 64, 5);
        let under_glass = BlockPos::new(7, 64, 5);
        assert!(world.set_block(
            under_glass.above(),
            vanilla_blocks::GLASS.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        for pos in [under_air, under_glass] {
            assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));

            behavior.random_tick(state, world, pos);

            assert_eq!(world.get_block_state(pos), state);
        }
    }
}
