#![expect(
    missing_docs,
    reason = "task functions are named after their vanilla counterparts"
)]

use std::sync::Arc;

use crate::chunk::{
    chunk_generation_task::StaticCache2D, chunk_holder::ChunkHolder, chunk_pyramid::ChunkStep,
};
use crate::worldgen::{context::WorldGenContext, stages};

pub struct ChunkStatusTasks;

/// All these functions are blocking. Each returns `None` if it gave up without doing its
/// work, as the tasks that need the world do once it is gone.
#[expect(
    clippy::unnecessary_wraps,
    reason = "every chunk status task reports whether it did its work, even those that always do"
)]
impl ChunkStatusTasks {
    pub fn empty(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::empty::generate(context, step, cache, holder);
        Some(())
    }

    pub fn generate_structure_starts(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::structures::generate_starts(context, step, cache, holder);
        Some(())
    }

    pub fn generate_structure_references(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::structures::generate_references(context, step, cache, holder);
        Some(())
    }

    pub fn load_structure_starts(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::structures::load_starts(context, step, cache, holder);
        Some(())
    }

    pub fn generate_biomes(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::biomes::generate(context, step, cache, holder);
        Some(())
    }

    pub fn build_terrain(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::terrain::generate(context, step, cache, holder);
        Some(())
    }

    pub fn generate_features(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::features::generate(context, step, cache, holder)
    }

    pub fn initialize_light(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::light::initialize(context, step, cache, holder);
        Some(())
    }

    pub fn light(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::light::generate(context, step, cache, holder)
    }

    pub fn load_light(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::light::load(context, step, cache, holder)
    }

    pub fn generate_spawn(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::spawn::generate(context, step, cache, holder)
    }

    pub fn full(
        context: Arc<WorldGenContext>,
        step: &ChunkStep,
        cache: &Arc<StaticCache2D<Arc<ChunkHolder>>>,
        holder: Arc<ChunkHolder>,
    ) -> Option<()> {
        stages::full::generate(context, step, cache, holder);
        Some(())
    }
}
