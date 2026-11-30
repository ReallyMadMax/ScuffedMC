//! Feature placement into the live world, for runtime callers such as bonemeal.

use std::sync::{Arc, LazyLock};

use steel_registry::feature::{
    ConfiguredFeature, ConfiguredFeatureEntryRef, ConfiguredFeatureRef, PlacedFeature,
};
use steel_registry::vanilla_feature_tags::FeatureTag;
use steel_worldgen::biomes::obfuscate_biome_seed;

use super::prelude::*;
use super::runner::FeatureDecorationRunner;
use crate::world::World;

/// Vanilla's memoized `getBoneMealFeatures`, indexed by biome id.
static BONE_MEAL_FEATURES: LazyLock<Vec<Vec<ConfiguredFeatureEntryRef>>> = LazyLock::new(|| {
    REGISTRY
        .biomes
        .iter()
        .map(|(_, biome)| collect_bone_meal_features(&REGISTRY, biome))
        .collect()
});

/// Vanilla `BiomeGenerationSettings.getBoneMealFeatures`: every feature reachable from the
/// biome's placed features that is tagged `minecraft:can_spawn_from_bone_meal`, in order
/// and with repeats, as vanilla keeps them.
fn collect_bone_meal_features(
    registry: &Registry,
    biome: BiomeRef,
) -> Vec<ConfiguredFeatureEntryRef> {
    let mut features = Vec::new();
    for key in biome.features.iter().flatten() {
        let Some(placed) = registry.placed_features.by_key(key) else {
            continue;
        };
        placed.data.for_each_feature(&mut |feature| {
            // Inline features are direct holders, which vanilla never matches against a tag.
            if let ConfiguredFeatureRef::Reference(entry) = feature
                && registry
                    .configured_features
                    .is_in_tag(entry, &FeatureTag::CAN_SPAWN_FROM_BONE_MEAL)
            {
                features.push(*entry);
            }
        });
    }
    features
}

impl FeatureDecorationRunner {
    /// The features bonemeal on grass may grow in `biome`, as vanilla
    /// `BiomeGenerationSettings.getBoneMealFeatures`.
    pub(crate) fn bone_meal_features(biome: BiomeRef) -> &'static [ConfiguredFeatureEntryRef] {
        BONE_MEAL_FEATURES
            .get(biome.id())
            .map_or(&[], Vec::as_slice)
    }

    /// Places a configured feature into the live world, as vanilla
    /// `Feature.place(level, generator, random, pos)` on a `ServerLevel`.
    ///
    /// Returns whether the feature placed anything. Placers that are still
    /// region-only place nothing here, see [`WorldGenLevel::with_region`].
    pub(crate) fn place_configured_feature_in_world(
        world: &Arc<World>,
        registry: &Registry,
        random: &mut WorldgenRandom,
        feature: &ConfiguredFeature,
        origin: BlockPos,
    ) -> bool {
        let mut level = Arc::clone(world);
        Self::place_configured_feature_kind(
            &mut level,
            registry,
            random,
            &feature.kind,
            origin,
            obfuscate_biome_seed(world.seed()),
        )
    }

    /// Places a placed feature into the live world, as vanilla
    /// `PlacedFeature.place(level, generator, random, pos)`.
    ///
    /// Like vanilla, this runs without a top-level feature, so a `minecraft:biome`
    /// placement modifier panics.
    pub(crate) fn place_placed_feature_in_world(
        world: &Arc<World>,
        registry: &Registry,
        random: &mut WorldgenRandom,
        feature: &PlacedFeature,
        origin: BlockPos,
    ) -> bool {
        let mut level = Arc::clone(world);
        Self::place_placed_feature_data(
            &mut level,
            registry,
            random,
            origin,
            &feature.data,
            None,
            obfuscate_biome_seed(world.seed()),
        )
    }
}

impl FeatureDecorationRunner {
    /// Places `config`'s End spikes into the live world, as vanilla's dragon respawn
    /// rebuilds a pillar with `new EndSpikeFeature(...).place(level, ...)`.
    pub(crate) fn place_end_spikes_in_world(
        world: &Arc<World>,
        random: &mut WorldgenRandom,
        config: &EndSpikeConfiguration,
        origin: BlockPos,
    ) -> bool {
        Self::place_end_spike_feature(world, random, config, origin)
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{
        TaggedRegistryExt as _, init_vanilla_registry, vanilla_configured_features,
        vanilla_feature_tags::FeatureTag, vanilla_placed_features,
    };
    use steel_utils::ChunkPos;

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const FLOOR_Y: i32 = 63;
    const CHUNK_CENTER: i32 = 8;
    const FEATURE_SEED: u64 = 1;

    fn origin() -> BlockPos {
        BlockPos::new(CHUNK_CENTER, FLOOR_Y + 1, CHUNK_CENTER)
    }

    /// Fills the chunk at the origin with a one-block floor directly below it.
    fn floored_world(name: &'static str, floor: BlockStateId) -> TestWorld {
        let fixture = fresh_test_world(name);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(origin()));
        for x in 0..16 {
            for z in 0..16 {
                assert!(world.set_block(
                    BlockPos::new(x, FLOOR_Y, z),
                    floor,
                    UpdateFlags::UPDATE_NONE
                ));
            }
        }
        fixture
    }

    fn blocks_in_layer(world: &Arc<World>, y: i32) -> Vec<BlockRef> {
        let mut blocks = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                let state = world.get_block_state(BlockPos::new(x, y, z));
                if !state.is_air() {
                    blocks.push(state.get_block());
                }
            }
        }
        blocks
    }

    #[test]
    fn nylium_bonemeal_places_matching_forest_vegetation() {
        init_vanilla_registry();
        init_behaviors();

        for (name, nylium, allowed) in [
            (
                "nylium_bonemeal_crimson",
                &vanilla_blocks::CRIMSON_NYLIUM,
                &[
                    &vanilla_blocks::CRIMSON_ROOTS,
                    &vanilla_blocks::CRIMSON_FUNGUS,
                    &vanilla_blocks::WARPED_FUNGUS,
                ][..],
            ),
            (
                "nylium_bonemeal_warped",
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
            let fixture = floored_world(name, nylium.default_state());
            let world = &fixture.world;

            assert!(FeatureDecorationRunner::place_configured_feature_in_world(
                world,
                &REGISTRY,
                &mut WorldgenRandom::from_seed(FEATURE_SEED),
                &vanilla_configured_features::NYLIUM_BONEMEAL,
                origin(),
            ));

            let placed = blocks_in_layer(world, FLOOR_Y + 1);
            assert!(!placed.is_empty(), "{name} placed no vegetation");
            for block in placed {
                assert!(
                    allowed.contains(&block),
                    "{name} placed unexpected block {}",
                    block.key
                );
            }
        }
    }

    #[test]
    fn moss_patch_bonemeal_converts_floor_and_plants_vegetation() {
        init_vanilla_registry();
        init_behaviors();

        for (name, feature, ground) in [
            (
                "moss_patch_bonemeal",
                &vanilla_configured_features::MOSS_PATCH_BONEMEAL,
                &vanilla_blocks::MOSS_BLOCK,
            ),
            (
                "pale_moss_patch_bonemeal",
                &vanilla_configured_features::PALE_MOSS_PATCH_BONEMEAL,
                &vanilla_blocks::PALE_MOSS_BLOCK,
            ),
        ] {
            let fixture = floored_world(name, vanilla_blocks::STONE.default_state());
            let world = &fixture.world;
            assert!(world.set_block(
                origin().below(),
                ground.default_state(),
                UpdateFlags::UPDATE_NONE
            ));

            assert!(FeatureDecorationRunner::place_configured_feature_in_world(
                world,
                &REGISTRY,
                &mut WorldgenRandom::from_seed(FEATURE_SEED),
                feature,
                origin(),
            ));

            let converted = blocks_in_layer(world, FLOOR_Y)
                .into_iter()
                .filter(|&block| block == ground)
                .count();
            assert!(converted > 1, "{name} did not spread {}", ground.key);
            assert!(
                !blocks_in_layer(world, FLOOR_Y + 1).is_empty(),
                "{name} placed no vegetation"
            );
        }
    }

    #[test]
    fn moss_patch_bonemeal_is_rejected_when_it_reaches_an_unloaded_chunk() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = floored_world(
            "moss_patch_bonemeal_unloaded_neighbor",
            vanilla_blocks::STONE.default_state(),
        );
        let world = &fixture.world;
        // Even the smallest moss patch radius reaches into the unloaded chunk to the west.
        let origin = BlockPos::new(0, FLOOR_Y + 1, CHUNK_CENTER);

        assert!(!FeatureDecorationRunner::place_configured_feature_in_world(
            world,
            &REGISTRY,
            &mut WorldgenRandom::from_seed(FEATURE_SEED),
            &vanilla_configured_features::MOSS_PATCH_BONEMEAL,
            origin,
        ));
        assert!(
            blocks_in_layer(world, FLOOR_Y)
                .into_iter()
                .all(|block| block == &vanilla_blocks::STONE)
        );
        assert!(blocks_in_layer(world, FLOOR_Y + 1).is_empty());
    }

    #[test]
    fn bone_meal_features_are_the_biomes_tagged_flowers() {
        init_vanilla_registry();
        let Some(plains) = REGISTRY
            .biomes
            .by_key(&Identifier::vanilla_static("plains"))
        else {
            panic!("plains is a vanilla biome");
        };

        let features = FeatureDecorationRunner::bone_meal_features(plains);

        assert!(
            features
                .iter()
                .any(|feature| feature.key == Identifier::vanilla_static("flower_plain"))
        );
        assert!(features.iter().all(|feature| {
            REGISTRY
                .configured_features
                .is_in_tag(feature, &FeatureTag::CAN_SPAWN_FROM_BONE_MEAL)
        }));
    }

    #[test]
    fn grass_bonemeal_places_short_grass_into_air() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = floored_world(
            "grass_bonemeal",
            vanilla_blocks::GRASS_BLOCK.default_state(),
        );
        let world = &fixture.world;

        assert!(FeatureDecorationRunner::place_placed_feature_in_world(
            world,
            &REGISTRY,
            &mut WorldgenRandom::from_seed(FEATURE_SEED),
            &vanilla_placed_features::GRASS_BONEMEAL,
            origin(),
        ));
        assert_eq!(
            world.get_block_state(origin()).get_block(),
            &vanilla_blocks::SHORT_GRASS
        );
    }
}
