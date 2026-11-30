use std::sync::Arc;

use crate::chunk::{
    chunk_generation_task::StaticCache2D, chunk_holder::ChunkHolder, chunk_pyramid::ChunkStep,
};
use crate::worldgen::generator::ChunkGenerator;
use crate::worldgen::generator::context::WorldGenContext;
use crate::worldgen::region::WorldGenRegion;

/// Vanilla `ChunkStatusTasks.generateSpawn`.
///
/// Vanilla skips chunks being upgraded from an older format; Steel has no chunk upgrading.
/// Gives up with `None` if the world is gone.
pub(crate) fn generate(
    context: Arc<WorldGenContext>,
    step: &ChunkStep,
    cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
    holder: Arc<ChunkHolder>,
) -> Option<()> {
    let world = context.world()?;
    let center = holder.get_pos();
    let world_seed = world.seed();
    let region_random = context
        .generator
        .create_worldgen_region_random(world_seed, center);
    let mut level_random = context
        .generator
        .create_worldgen_region_random(world_seed, center);
    let region = WorldGenRegion::new(&world, context.as_ref(), step, cache, center, region_random);
    context
        .generator
        .spawn_original_mobs(&region, &mut level_random);
    Some(())
}
