//! Vanilla non-flush `ChunkMap.saveAllChunks`: autosave of chunks that stay loaded.
//!
//! Snapshots are taken at the tick safe point, like vanilla's main-thread
//! `SerializableChunkData.copyOf`; encoding and region writes run afterwards.

use futures::{StreamExt as _, stream};
use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};

use super::{Arc, ChunkHolder, ChunkMap, ChunkSaveDependency, ChunkStatus, ChunkStorage, io, mem};
use crate::chunk_saver::PreparedChunkSave;
use crate::world::World;

/// How many chunk writes one save round keeps in flight. Encoding runs on the chunk encoding
/// pool, so this only bounds how many encoded chunks wait for the region lock at once.
const CONCURRENT_CHUNK_WRITES: usize = 16;

/// A loaded chunk's save snapshot. It holds the chunk against unload (which needs the
/// holder's only strong reference) and against another save round (which needs no save
/// dependency) until its write has landed, so a newer save always lands after it.
pub(crate) struct LoadedChunkSave {
    holder: Arc<ChunkHolder>,
    _save_dependency: ChunkSaveDependency,
    prepared: PreparedChunkSave,
}

impl ChunkMap {
    /// Snapshots every loaded chunk that needs saving: vanilla `saveChunkIfNeeded` over the
    /// visible holders. Call at the tick safe point, while no world tick or packet runs.
    ///
    /// Skips holders that are not Full (vanilla saves only level chunks here), whose save is
    /// still in flight, or that a queued light update still touches; they stay dirty for
    /// the next round or their unload.
    pub(crate) fn prepare_loaded_chunk_saves(self: &Arc<Self>) -> Vec<LoadedChunkSave> {
        let Some(world) = self.world_gen_context.world() else {
            return Vec::new();
        };
        let mut holders = Vec::new();
        self.chunks.iter_sync(|_, holder| {
            if holder.is_ready_for_saving() {
                holders.push(Arc::clone(holder));
            }
            true
        });
        {
            let light_updates = self.light_updates.lock();
            holders.retain(|holder| !light_updates.touches_chunk(holder.get_pos()));
        }
        self.chunk_encoding_pool.install(|| {
            holders
                .into_par_iter()
                .filter_map(|holder| Self::prepare_loaded_chunk_save(&world, holder))
                .collect()
        })
    }

    fn prepare_loaded_chunk_save(
        world: &World,
        holder: Arc<ChunkHolder>,
    ) -> Option<LoadedChunkSave> {
        let chunk = holder.try_chunk(ChunkStatus::Full)?;
        let pos = holder.get_pos();
        let entities = world.entity_manager();
        let save_pending = entities.has_save_pending_for_chunk(pos);
        if !chunk.is_dirty() && !save_pending {
            return None;
        }
        let runtime_entities = entities.get_saveable_entities_for_chunk(pos);
        let save_dependency = holder.add_save_dependency();
        let dirty = chunk.take_dirty();
        let Some(prepared) =
            ChunkStorage::prepare_chunk_save(chunk, ChunkStatus::Full, &runtime_entities, true)
        else {
            if dirty {
                chunk.mark_dirty();
            }
            return None;
        };
        Some(LoadedChunkSave {
            holder,
            _save_dependency: save_dependency,
            prepared,
        })
    }

    /// Writes `saves`, then flushes region headers without closing the region files.
    /// Returns how many chunks were written; a chunk whose write failed is dirty again.
    ///
    /// # Errors
    ///
    /// Returns the error from flushing the region headers.
    pub(crate) async fn write_loaded_chunk_saves(
        self: &Arc<Self>,
        saves: Vec<LoadedChunkSave>,
    ) -> io::Result<usize> {
        let world = self.world_gen_context.world();
        let written = stream::iter(saves)
            .map(|save| self.write_loaded_chunk_save(world.as_deref(), save))
            .buffer_unordered(CONCURRENT_CHUNK_WRITES)
            .filter(|&written| async move { written })
            .count()
            .await;
        self.storage.flush_all().await?;
        Ok(written)
    }

    async fn write_loaded_chunk_save(
        self: &Arc<Self>,
        world: Option<&World>,
        save: LoadedChunkSave,
    ) -> bool {
        let LoadedChunkSave {
            holder,
            _save_dependency,
            mut prepared,
        } = save;
        let pos = holder.get_pos();
        let handled_runtime_entity_ids = mem::take(&mut prepared.handled_runtime_entity_ids);
        match self
            .storage
            .save_chunk_data(prepared, self.chunk_encoding_pool.as_ref())
            .await
        {
            Ok(true) => {
                if let Some(world) = world {
                    world
                        .entity_manager()
                        .on_chunk_saved(pos, &handled_runtime_entity_ids);
                }
                true
            }
            Ok(false) => {
                Self::mark_chunk_dirty_for_save_retry(&holder);
                false
            }
            Err(error) => {
                tracing::error!(chunk = ?pos, "Failed to autosave chunk: {error}");
                Self::mark_chunk_dirty_for_save_retry(&holder);
                false
            }
        }
    }
}
