use std::{io, sync::Weak};

use rustc_hash::FxHashMap;
use steel_utils::{ChunkPos, locks::AsyncRwLock};

use crate::chunk::last_modified::unix_millis_now;
use crate::chunk::status::ChunkStatus;
use crate::world::World;

use super::snapshot::{ChunkMetadata, ChunkSnapshot};
use super::{ChunkStorage, LoadedChunk, PreparedChunkSave};

/// In-memory chunk storage.
///
/// This storage implementation doesn't
/// persist any data to disk. It's designed for test worlds and minigame worlds:
/// - It has chunk generation which can be disabled with `EmptyChunkGen`
/// - It will save all the data so perfectly for minigames
///
/// TODO:
/// Will later have the option to load a world from storage and clone it for easy world handling
pub struct RamOnlyStorage {
    /// This saves every chunk, and it saves the changes in the world to make it possible to run the server fully in memory
    saved_chunks: AsyncRwLock<FxHashMap<ChunkPos, SimpleRAMChunk>>,
}

/// Represents a simple in-memory prepared chunk save.
///
/// This structure is used to manage the in-memory representation of a chunk in a system,
/// including its saved data and current processing or usage status.
pub struct SimpleRAMChunk {
    /// A `PreparedChunkSave` instance that holds the saved state of the chunk.
    pub prepared: PreparedChunkSave,
}

impl RamOnlyStorage {
    /// Creates a new RAM-only storage which can be used for minigames, etc.
    ///
    /// This should be used for a RAM storage solution of a map and every world generation should be supported
    #[must_use]
    pub fn empty_world() -> Self {
        Self {
            saved_chunks: AsyncRwLock::new(FxHashMap::default()),
        }
    }

    /// Loads a chunk from storage.
    pub async fn load_chunk(
        &self,
        pos: ChunkPos,
        min_y: i32,
        height: i32,
        level: Weak<World>,
    ) -> io::Result<Option<LoadedChunk>> {
        if let Ok(true) = self.chunk_exists(pos).await {
            if let Some(storage) = self.saved_chunks.read().await.get(&pos) {
                let loaded = ChunkStorage::try_persistent_to_chunk(
                    &storage.prepared.persistent,
                    pos,
                    storage.prepared.status,
                    min_y,
                    height,
                    level,
                )?;
                if let Some(last_modified_ms) = storage.prepared.last_modified_ms {
                    loaded.chunk.set_last_modified_ms(last_modified_ms);
                }
                Ok(Some(loaded))
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        }
    }

    /// Saves prepared chunk data to storage.
    pub async fn save_chunk_data(&self, prepared: PreparedChunkSave) -> io::Result<bool> {
        // Just track that this chunk has been saved
        // The actual data is in the live World/Chunk, not persisted
        self.saved_chunks
            .write()
            .await
            .insert(prepared.pos, SimpleRAMChunk { prepared });
        Ok(true)
    }

    /// Checks if a chunk exists in storage.
    pub async fn chunk_exists(&self, pos: ChunkPos) -> io::Result<bool> {
        Ok(self.saved_chunks.read().await.contains_key(&pos))
    }

    /// Returns a stored chunk's status and last-modified time (unknown times read as now).
    pub async fn read_chunk_metadata(&self, pos: ChunkPos) -> Option<ChunkMetadata> {
        let saved_chunks = self.saved_chunks.read().await;
        let saved = saved_chunks.get(&pos)?;
        Some(ChunkMetadata {
            status: saved.prepared.status,
            last_modified_ms: saved
                .prepared
                .last_modified_ms
                .unwrap_or_else(unix_millis_now),
        })
    }

    /// Decodes a stored chunk persisted at `Full`, detached from any world.
    ///
    /// # Errors
    /// Returns an error when the stored data cannot be materialized.
    pub async fn read_chunk_snapshot(
        &self,
        pos: ChunkPos,
        min_y: i32,
        height: i32,
    ) -> io::Result<Option<ChunkSnapshot>> {
        let saved_chunks = self.saved_chunks.read().await;
        let Some(saved) = saved_chunks.get(&pos) else {
            return Ok(None);
        };
        if saved.prepared.status != ChunkStatus::Full {
            return Ok(None);
        }
        let loaded = ChunkStorage::try_persistent_to_chunk(
            &saved.prepared.persistent,
            pos,
            ChunkStatus::Full,
            min_y,
            height,
            Weak::new(),
        )?;
        let last_modified_ms = saved
            .prepared
            .last_modified_ms
            .unwrap_or_else(unix_millis_now);
        Ok(Some(ChunkSnapshot::new(loaded.chunk, last_modified_ms)))
    }
}
