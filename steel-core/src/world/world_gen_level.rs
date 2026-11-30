//! Level surface that configured and placed features place into.

use std::sync::Arc;

use steel_utils::random::{RandomSource, legacy_random::LegacyRandom};

use crate::worldgen::region::WorldGenRegion;

use super::{ServerLevelAccessor, World};

/// Level access needed by configured and placed feature placement.
///
/// Implemented by [`WorldGenRegion`] for chunk generation and by the live world
/// (`Arc<World>`) for runtime placement such as bonemeal, as vanilla's `ServerLevel`
/// implements `WorldGenLevel`. The generation-context queries stand in for the
/// `ChunkGenerator` argument vanilla threads through feature placement.
///
/// Feature code takes the level as a sized generic rather than `dyn`, which keeps
/// worldgen statically dispatched and lets placers hand it on to `&dyn LevelReader`
/// block-behavior and state-provider hooks.
///
/// Placers that still depend on `WorldGenRegion` internals (or are not yet generic)
/// reach the region through [`Self::with_region`]. Levels without a region return
/// `None`, so those placers place nothing there; each carries a `// TODO:` naming
/// what it is missing.
pub trait WorldGenLevel: ServerLevelAccessor {
    /// Gets the biome id at quart coordinates, as vanilla `getNoiseBiome`.
    fn noise_biome_id(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> u16;

    /// Returns the minimum Y used by vanilla `WorldGenerationContext`.
    fn generation_min_y(&self) -> i32;

    /// Returns the vertical generation depth used by vanilla `WorldGenerationContext`.
    fn generation_height(&self) -> i32;

    /// Runs `f` with the level's own random (vanilla `getRandom()`), which is
    /// distinct from the random driving the feature.
    fn with_level_random<R>(&mut self, f: impl FnOnce(&mut RandomSource) -> R) -> R;

    /// Runs `f` against the backing worldgen region, or returns `None` when this
    /// level is not a region.
    ///
    /// A closure is used because `WorldGenRegion` is invariant over its lifetime, so a
    /// plain `&mut WorldGenRegion<'_>` accessor cannot be expressed on the trait.
    fn with_region<R>(&mut self, f: impl FnOnce(&mut WorldGenRegion<'_>) -> R) -> Option<R>;
}

impl WorldGenLevel for Arc<World> {
    fn noise_biome_id(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> u16 {
        let Some(biome_id) = self.as_ref().noise_biome_id(quart_x, quart_y, quart_z) else {
            panic!(
                "world generator resolved an unregistered biome at quart ({quart_x}, {quart_y}, {quart_z})"
            );
        };
        biome_id
    }

    fn generation_min_y(&self) -> i32 {
        self.chunk_map.world_gen_context.generation_min_y()
    }

    fn generation_height(&self) -> i32 {
        self.chunk_map.world_gen_context.generation_height()
    }

    /// Vanilla's live level random is unseeded, so Steel's unseeded runtime RNG keeps
    /// the same distribution.
    fn with_level_random<R>(&mut self, f: impl FnOnce(&mut RandomSource) -> R) -> R {
        f(&mut RandomSource::Legacy(LegacyRandom::from_seed(
            rand::random(),
        )))
    }

    fn with_region<R>(&mut self, _f: impl FnOnce(&mut WorldGenRegion<'_>) -> R) -> Option<R> {
        None
    }
}
