//! Bonemealable feature placer behavior (moss and pale moss blocks).

use std::sync::{Arc, LazyLock};

use rand::{Rng, RngExt as _};
use steel_macros::block_behavior;
use steel_registry::{
    REGISTRY,
    blocks::{BlockRef, block_state_ext::BlockStateExt as _},
    feature::ConfiguredFeature,
};
use steel_utils::{BlockPos, BlockStateId, random::worldgen_random::WorldgenRandom};

use crate::{
    behavior::{
        BlockBehavior, BlockPlaceContext,
        blocks::vegetation::bonemealable::{BonemealAction, Bonemealable},
    },
    world::{LevelReader, World},
    worldgen::feature::FeatureDecorationRunner,
};

/// Vanilla `BonemealableFeaturePlacerBlock`: bonemeal places `feature` on top of the block.
#[block_behavior]
pub struct BonemealableFeaturePlacerBlock {
    block: BlockRef,
    #[json_arg(vanilla_configured_features, json = "feature")]
    feature: &'static LazyLock<ConfiguredFeature>,
}

impl BonemealableFeaturePlacerBlock {
    /// Creates a feature placer behavior.
    #[must_use]
    pub const fn new(block: BlockRef, feature: &'static LazyLock<ConfiguredFeature>) -> Self {
        Self { block, feature }
    }
}

impl BlockBehavior for BonemealableFeaturePlacerBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn as_bonemealable(&self) -> Option<&dyn Bonemealable> {
        Some(self)
    }
}

impl Bonemealable for BonemealableFeaturePlacerBlock {
    fn is_valid_bonemeal_target(
        &self,
        _state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
    ) -> bool {
        world.get_block_state(pos.above()).is_air()
    }

    fn perform_bonemeal(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        rng: &mut dyn Rng,
        pos: BlockPos,
    ) {
        let mut worldgen_random = WorldgenRandom::from_seed(rng.random());
        FeatureDecorationRunner::place_configured_feature_in_world(
            world,
            &REGISTRY,
            &mut worldgen_random,
            self.feature,
            pos.above(),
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

    const FLOOR_Y: i32 = 64;
    const CENTER: i32 = 8;

    #[test]
    fn bonemeal_on_moss_spreads_patch_and_vegetation() {
        init_vanilla_registry();
        init_behaviors();
        for (name, moss) in [
            ("moss_block_bonemeal", &vanilla_blocks::MOSS_BLOCK),
            ("pale_moss_block_bonemeal", &vanilla_blocks::PALE_MOSS_BLOCK),
        ] {
            let fixture = fresh_test_world(name);
            let world = &fixture.world;
            insert_ready_full_chunk(world, ChunkPos::new(0, 0));
            for x in 0..16 {
                for z in 0..16 {
                    assert!(world.set_block(
                        BlockPos::new(x, FLOOR_Y, z),
                        vanilla_blocks::STONE.default_state(),
                        UpdateFlags::UPDATE_NONE
                    ));
                }
            }
            let pos = BlockPos::new(CENTER, FLOOR_Y, CENTER);
            assert!(world.set_block(pos, moss.default_state(), UpdateFlags::UPDATE_NONE));

            assert!(BoneMealItem::grow(world, pos));

            let mut converted = 0;
            let mut vegetation = 0;
            for x in 0..16 {
                for z in 0..16 {
                    if world
                        .get_block_state(BlockPos::new(x, FLOOR_Y, z))
                        .get_block()
                        == moss
                    {
                        converted += 1;
                    }
                    if !world
                        .get_block_state(BlockPos::new(x, FLOOR_Y + 1, z))
                        .is_air()
                    {
                        vegetation += 1;
                    }
                }
            }
            assert!(converted > 1, "{name} did not spread");
            assert!(vegetation > 0, "{name} grew no vegetation");
        }
    }

    #[test]
    fn moss_rejects_bonemeal_when_covered() {
        init_vanilla_registry();
        init_behaviors();
        assert!(
            BLOCK_BEHAVIORS
                .get_behavior(&vanilla_blocks::MOSS_BLOCK)
                .as_bonemealable()
                .is_some()
        );
        let fixture = fresh_test_world("moss_block_bonemeal_covered");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pos = BlockPos::new(CENTER, FLOOR_Y, CENTER);
        assert!(world.set_block(
            pos,
            vanilla_blocks::MOSS_BLOCK.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        assert!(world.set_block(
            pos.above(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_NONE
        ));

        assert!(!BoneMealItem::grow(world, pos));
    }
}
