//! Vanilla `StructureManager` lookups against the live world's chunks.

use std::ops::ControlFlow;
use std::sync::Arc;

use steel_registry::{REGISTRY, RegistryExt as _, TaggedRegistryExt as _};
use steel_utils::{BlockPos, ChunkPos, Identifier};
use steel_worldgen::structure::StructureStart;

use super::World;
use crate::chunk::status::ChunkStatus;

impl World {
    /// Vanilla `getAllStructuresAt` followed by `fillStartsForStructure`: visits the valid
    /// start of every structure the chunk holding `pos` references, in vanilla's reference
    /// set order, until `visit` breaks.
    ///
    /// Vanilla loads a referenced start chunk to `STRUCTURE_STARTS` on demand. A tick cannot
    /// wait for chunk loading, so, as for `/locate`, a start whose chunk is not loaded that
    /// far is skipped.
    pub(crate) fn visit_structure_starts_at<R>(
        &self,
        pos: BlockPos,
        mut visit: impl FnMut(&Identifier, &StructureStart) -> ControlFlow<R>,
    ) -> Option<R> {
        let chunk_pos = ChunkPos::from_block_pos(pos);
        let holder = self
            .chunk_map
            .chunks
            .read_sync(&chunk_pos, |_, holder| Arc::clone(holder))?;
        let chunk = holder.try_chunk(ChunkStatus::StructureReferences)?;
        let references = chunk.structure_references();
        for (structure, start_chunks) in references.iter() {
            for &start_chunk in start_chunks {
                let Some(start_holder) = self
                    .chunk_map
                    .chunks
                    .read_sync(&start_chunk, |_, holder| Arc::clone(holder))
                else {
                    continue;
                };
                let Some(start_chunk) = start_holder.try_chunk(ChunkStatus::StructureStarts) else {
                    continue;
                };
                let starts = start_chunk.structure_starts();
                let Some(start) = starts
                    .get(structure)
                    .filter(|start| !start.pieces.is_empty())
                else {
                    continue;
                };
                if let ControlFlow::Break(result) = visit(structure, start) {
                    return Some(result);
                }
            }
        }
        None
    }

    /// Vanilla `getStructureWithPieceAt(pos, tag).isValid()`: `pos` lies inside a piece of
    /// a structure in the structure tag `tag`.
    pub(crate) fn has_structure_with_piece_at(&self, pos: BlockPos, tag: &Identifier) -> bool {
        self.visit_structure_starts_at(pos, |structure, start| {
            let in_tag = REGISTRY
                .structures
                .by_key(structure)
                .is_some_and(|structure| REGISTRY.structures.is_in_tag(structure, tag));
            if in_tag
                && start
                    .pieces
                    .iter()
                    .any(|piece| piece.bounding_box.contains_blockpos(pos))
            {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .is_some()
    }
}
