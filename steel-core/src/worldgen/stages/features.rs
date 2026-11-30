use std::sync::Arc;

use crate::chunk::{
    chunk_generation_task::StaticCache2D, chunk_holder::ChunkHolder, chunk_pyramid::ChunkStep,
    status::ChunkStatus,
};
use crate::worldgen::generator::ChunkGenerator;
use crate::worldgen::generator::context::WorldGenContext;
use crate::worldgen::region::WorldGenRegion;

/// Decorates the chunk, or gives up with `None` if its world is gone.
pub(crate) fn generate(
    context: Arc<WorldGenContext>,
    step: &ChunkStep,
    cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
    holder: Arc<ChunkHolder>,
) -> Option<()> {
    let world = context.world()?;
    let center = holder.get_pos();

    let Some(chunk) = holder.try_chunk(ChunkStatus::Terrain) else {
        panic!("Chunk not found at status Terrain");
    };
    chunk.prime_final_heightmaps();

    let world_seed = world.seed();
    let region_random = context
        .generator
        .create_worldgen_region_random(world_seed, center);
    let mut region =
        WorldGenRegion::new(&world, context.as_ref(), step, cache, center, region_random);
    context.generator.apply_biome_decorations(&mut region);
    Some(())
}
