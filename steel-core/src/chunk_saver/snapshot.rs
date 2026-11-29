//! Read-only access to stored chunks.
//!
//! These reads never create, rename, truncate or write region or sidecar files and never take
//! chunk ownership, so mods can inspect saved chunks without affecting the live chunk map.

use std::collections::hash_map::Entry;
use std::io;
use std::sync::Weak;

use rustc_hash::FxHashMap;
use steel_utils::ChunkPos;
use tokio::fs::{self, File};
use tokio::io::AsyncReadExt;
use tokio::sync::oneshot;

use super::format::{
    CHUNK_TABLE_SIZE, ChunkEntry, FILE_HEADER_SIZE, FORMAT_VERSION, REGION_MAGIC, RegionHeader,
    RegionPos, SECTOR_SIZE,
};
use super::last_modified_table::{LastModifiedTable, effective_last_modified, modified_millis};
use super::region_manager::{RegionHandle, RegionManager};
use super::{ChunkStorage, PersistentChunk};
use crate::chunk::Chunk;
use crate::chunk::last_modified::{UNKNOWN_LAST_MODIFIED_MS, unix_millis_now};
use crate::chunk::status::ChunkStatus;

/// Stored status and effective last-modified time of one chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkMetadata {
    /// Highest persisted status.
    pub status: ChunkStatus,
    /// Unix milliseconds of the last known change; unknown times read as "now", so callers
    /// treat them as changed.
    pub last_modified_ms: u64,
}

/// A stored Full chunk decoded for reading, bound to no world.
pub struct ChunkSnapshot {
    chunk: Chunk,
    last_modified_ms: u64,
}

impl ChunkSnapshot {
    /// Wraps a detached decoded chunk and records its last-modified time on it.
    pub(super) fn new(chunk: Chunk, last_modified_ms: u64) -> Self {
        chunk.set_last_modified_ms(last_modified_ms);
        Self {
            chunk,
            last_modified_ms,
        }
    }

    /// The decoded chunk. It is detached: its world handle is empty.
    #[must_use]
    pub const fn chunk(&self) -> &Chunk {
        &self.chunk
    }

    /// Unix milliseconds of the chunk's last known change.
    #[must_use]
    pub const fn last_modified_ms(&self) -> u64 {
        self.last_modified_ms
    }
}

/// Decodes a stored Full chunk's blocks, biomes, heightmaps and light only.
///
/// Entities, block entities, scheduled ticks and POIs are dropped before materializing, so a
/// snapshot never reserves entity ids, builds block entities or logs per-entity warnings.
fn decode_snapshot_chunk(
    compressed: &[u8],
    pos: ChunkPos,
    min_y: i32,
    height: i32,
) -> io::Result<Chunk> {
    let invalid = |error: String| io::Error::new(io::ErrorKind::InvalidData, error);
    let data = zstd::decode_all(compressed)
        .map_err(|error| invalid(format!("zstd decode failed: {error}")))?;
    let mut persistent: PersistentChunk<'_> = wincode::deserialize(&data)
        .map_err(|error| invalid(format!("chunk decode failed: {error}")))?;
    persistent.entities.clear();
    persistent.block_entities.clear();
    persistent.block_ticks.clear();
    persistent.fluid_ticks.clear();
    persistent.pois.clear();
    ChunkStorage::try_persistent_to_chunk(
        &persistent,
        pos,
        ChunkStatus::Full,
        min_y,
        height,
        Weak::new(),
    )
    .map(|loaded| loaded.chunk)
    .map_err(|error| invalid(format!("chunk materialization failed: {error}")))
}

/// Replaces an unknown time with now, so an unknown change is never reported as unchanged.
fn known_or_now(modified_ms: u64) -> u64 {
    if modified_ms == UNKNOWN_LAST_MODIFIED_MS {
        unix_millis_now()
    } else {
        modified_ms
    }
}

/// One region's chunk table, sidecar and file size, read once per batch.
struct RegionView {
    header: RegionHeader,
    table: Option<LastModifiedTable>,
    region_mtime_ms: u64,
    file_sectors: u32,
}

impl RegionView {
    /// A stored slot's entry and effective last-modified time.
    fn slot(&self, index: usize) -> Option<(ChunkEntry, u64)> {
        let entry = self.header.entries[index];
        entry.exists().then(|| {
            let modified =
                effective_last_modified(self.table.as_ref(), index, self.region_mtime_ms);
            (entry, known_or_now(modified))
        })
    }
}

/// The region and table index of a chunk.
const fn region_index(pos: ChunkPos) -> (RegionPos, usize) {
    let (local_x, local_z) = RegionPos::local_chunk_pos(pos.0.x, pos.0.y);
    (
        RegionPos::from_chunk(pos.0.x, pos.0.y),
        RegionHeader::chunk_index(local_x, local_z),
    )
}

impl RegionManager {
    /// Reads a chunk's stored status and last-modified time from the region header and sidecar.
    ///
    /// # Errors
    /// Returns an error when the region file cannot be read or its header is damaged.
    pub async fn read_chunk_metadata(&self, pos: ChunkPos) -> io::Result<Option<ChunkMetadata>> {
        let mut metadata = self.read_chunk_metadata_many(&[pos]).await?;
        Ok(metadata.pop().flatten())
    }

    /// Reads several chunks' metadata, taking the region lock once and reading each region's
    /// header and sidecar once (a DH section's 16 chunks always share one region).
    ///
    /// # Errors
    /// Returns an error when a region file cannot be read or its header is damaged.
    pub async fn read_chunk_metadata_many(
        &self,
        positions: &[ChunkPos],
    ) -> io::Result<Vec<Option<ChunkMetadata>>> {
        let regions = self.regions.read().await;
        let views = self.region_views(&regions, positions).await?;
        Ok(positions
            .iter()
            .map(|&pos| {
                let (region_pos, index) = region_index(pos);
                views
                    .get(&region_pos)
                    .and_then(Option::as_ref)
                    .and_then(|view| view.slot(index))
                    .map(|(entry, last_modified_ms)| ChunkMetadata {
                        status: entry.status,
                        last_modified_ms,
                    })
            })
            .collect())
    }

    /// Decodes a stored chunk when it is persisted at `Full`.
    ///
    /// # Errors
    /// Returns `InvalidData` for a corrupt payload (the slot is left untouched) and other I/O
    /// errors when the region cannot be read.
    pub async fn read_chunk_snapshot(
        &self,
        pos: ChunkPos,
        min_y: i32,
        height: i32,
        thread_pool: &rayon::ThreadPool,
    ) -> io::Result<Option<ChunkSnapshot>> {
        let mut snapshots = self
            .read_chunk_snapshots_many(&[pos], min_y, height, thread_pool)
            .await?;
        Ok(snapshots.pop().flatten())
    }

    /// Decodes several stored Full chunks. Payloads are read under one hold of the region lock,
    /// opening each region file once; decoding happens after the lock is released.
    ///
    /// # Errors
    /// Returns `InvalidData` for a corrupt payload (the slot is left untouched) and other I/O
    /// errors when a region cannot be read.
    pub async fn read_chunk_snapshots_many(
        &self,
        positions: &[ChunkPos],
        min_y: i32,
        height: i32,
        thread_pool: &rayon::ThreadPool,
    ) -> io::Result<Vec<Option<ChunkSnapshot>>> {
        let payloads = {
            // Saves hold the write lock, so no save to these regions interleaves with the read.
            let regions = self.regions.read().await;
            let views = self.region_views(&regions, positions).await?;
            let mut files: FxHashMap<RegionPos, File> = FxHashMap::default();
            let mut payloads = Vec::with_capacity(positions.len());
            for &pos in positions {
                let (region_pos, index) = region_index(pos);
                let slot = views
                    .get(&region_pos)
                    .and_then(Option::as_ref)
                    .and_then(|view| Some((view, view.slot(index)?)))
                    .filter(|(_, (entry, _))| entry.status == ChunkStatus::Full);
                let Some((view, (entry, last_modified_ms))) = slot else {
                    payloads.push(None);
                    continue;
                };
                Self::validate_chunk_entry(entry, view.file_sectors)?;
                let file = match files.entry(region_pos) {
                    Entry::Occupied(file) => file.into_mut(),
                    Entry::Vacant(vacant) => {
                        vacant.insert(File::open(self.region_path(region_pos)).await?)
                    }
                };
                let compressed =
                    Self::read_chunk_data(file, entry.sector_offset, entry.size_bytes).await?;
                payloads.push(Some((pos, compressed, last_modified_ms)));
            }
            payloads
        };

        let mut snapshots = Vec::with_capacity(payloads.len());
        for payload in payloads {
            let Some((pos, compressed, last_modified_ms)) = payload else {
                snapshots.push(None);
                continue;
            };
            let (sender, receiver) = oneshot::channel();
            thread_pool.spawn(move || {
                let result = decode_snapshot_chunk(&compressed, pos, min_y, height);
                if sender.send(result).is_err() {
                    tracing::trace!(chunk = ?pos, "Discarding decoded snapshot after its read was canceled");
                }
            });
            let chunk = receiver.await.map_err(|_| {
                io::Error::other("snapshot decode task ended without returning a result")
            })??;
            snapshots.push(Some(ChunkSnapshot::new(chunk, last_modified_ms)));
        }
        Ok(snapshots)
    }

    /// Reads each distinct region of `positions` once.
    async fn region_views(
        &self,
        regions: &FxHashMap<RegionPos, RegionHandle>,
        positions: &[ChunkPos],
    ) -> io::Result<FxHashMap<RegionPos, Option<RegionView>>> {
        let mut views = FxHashMap::default();
        for &pos in positions {
            let (region_pos, _) = region_index(pos);
            if views.contains_key(&region_pos) {
                continue;
            }
            let view = self.region_view(regions, region_pos).await?;
            views.insert(region_pos, view);
        }
        Ok(views)
    }

    /// A region's table through its open handle's in-memory header, or from the file on disk;
    /// `None` when the region does not exist or has another format version.
    async fn region_view(
        &self,
        regions: &FxHashMap<RegionPos, RegionHandle>,
        region_pos: RegionPos,
    ) -> io::Result<Option<RegionView>> {
        if let Some(handle) = regions.get(&region_pos) {
            return Ok(Some(RegionView {
                header: RegionHeader {
                    entries: handle.header.entries.clone(),
                },
                table: Some(handle.last_modified.clone()),
                region_mtime_ms: handle.region_mtime_ms,
                file_sectors: handle.file_sectors,
            }));
        }

        let mut file = match File::open(self.region_path(region_pos)).await {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut file_header = [0u8; FILE_HEADER_SIZE];
        file.read_exact(&mut file_header).await?;
        if file_header[0..4] != REGION_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid region file magic",
            ));
        }
        if u16::from_le_bytes([file_header[4], file_header[5]]) != FORMAT_VERSION {
            // The live path backs this file up and recreates it; until then nothing is stored.
            return Ok(None);
        }
        let mut table_bytes = vec![0u8; CHUNK_TABLE_SIZE];
        file.read_exact(&mut table_bytes).await?;
        let header = RegionHeader::from_bytes(&table_bytes).map_err(|index| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("region chunk table entry {index} has an invalid status byte"),
            )
        })?;
        let metadata = file.metadata().await?;
        let table = match fs::read(self.last_modified_path(region_pos)).await {
            Ok(bytes) => LastModifiedTable::from_bytes(&bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(Some(RegionView {
            header,
            table,
            region_mtime_ms: modified_millis(&metadata),
            file_sectors: metadata.len().div_ceil(SECTOR_SIZE as u64) as u32,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;

    use steel_registry::{init_vanilla_registry, vanilla_blocks};
    use steel_utils::{BlockStateId, ChunkPos};
    use tokio::fs;

    use super::super::test_util::{
        TEST_HEIGHT, TEST_MIN_Y, prepared_test_chunk, region_path, remove_directory, save,
        save_and_close, sidecar_path, test_directory, test_thread_pool,
    };
    use super::super::{
        ChunkMetadata, FILE_HEADER_SIZE, FIRST_DATA_SECTOR, FORMAT_VERSION, PersistentBlockEntity,
        RegionManager, SECTOR_SIZE,
    };
    use crate::chunk::status::ChunkStatus;

    const SAVED_MS: u64 = 4_242;
    const NEWER_MS: u64 = 9_999;
    const RACE_ITERATIONS: usize = 50;
    const CORRUPT_PAYLOAD: &[u8] = b"definitely not zstd";

    fn stone() -> BlockStateId {
        init_vanilla_registry();
        vanilla_blocks::STONE.default_state()
    }

    fn dirt() -> BlockStateId {
        init_vanilla_registry();
        vanilla_blocks::DIRT.default_state()
    }

    async fn probe_block(manager: &RegionManager, pos: ChunkPos) -> Option<BlockStateId> {
        let snapshot = manager
            .read_chunk_snapshot(pos, TEST_MIN_Y, TEST_HEIGHT, &test_thread_pool())
            .await
            .unwrap_or_else(|error| panic!("snapshot read should succeed: {error}"))?;
        snapshot.chunk().sections().get_relative_block(0, 0, 0)
    }

    #[tokio::test]
    async fn metadata_reads_status_and_time_without_opening_region() {
        let directory = test_directory("snapshot-metadata");
        let pos = ChunkPos::new(2, 5);
        save_and_close(
            &directory,
            prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(stone())),
        )
        .await;

        let manager = RegionManager::new(&directory);
        let metadata = manager
            .read_chunk_metadata(pos)
            .await
            .unwrap_or_else(|error| panic!("metadata read should succeed: {error}"));

        assert_eq!(
            metadata,
            Some(ChunkMetadata {
                status: ChunkStatus::Full,
                last_modified_ms: SAVED_MS,
            })
        );
        assert!(manager.regions.read().await.is_empty());
        remove_directory(directory).await;
    }

    #[tokio::test]
    async fn metadata_for_missing_region_does_not_create_file() {
        let directory = test_directory("snapshot-missing");
        let pos = ChunkPos::new(0, 0);
        let manager = RegionManager::new(&directory);

        let metadata = manager
            .read_chunk_metadata(pos)
            .await
            .unwrap_or_else(|error| panic!("metadata read should succeed: {error}"));
        let snapshot = manager
            .read_chunk_snapshot(pos, TEST_MIN_Y, TEST_HEIGHT, &test_thread_pool())
            .await
            .unwrap_or_else(|error| panic!("snapshot read should succeed: {error}"));

        assert_eq!(metadata, None);
        assert!(snapshot.is_none());
        assert!(!region_path(&directory, pos).exists());
        assert!(!sidecar_path(&directory, pos).exists());
        assert!(!directory.exists());
    }

    #[tokio::test]
    async fn snapshot_of_version_mismatched_region_is_none_and_file_untouched() {
        let directory = test_directory("snapshot-version");
        let pos = ChunkPos::new(0, 0);
        save_and_close(
            &directory,
            prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(stone())),
        )
        .await;
        let path = region_path(&directory, pos);
        let mut bytes = fs::read(&path)
            .await
            .unwrap_or_else(|error| panic!("region should be readable: {error}"));
        bytes[4..6].copy_from_slice(&(FORMAT_VERSION - 1).to_le_bytes());
        fs::write(&path, &bytes)
            .await
            .unwrap_or_else(|error| panic!("region should be writable: {error}"));

        let manager = RegionManager::new(&directory);
        let snapshot = manager
            .read_chunk_snapshot(pos, TEST_MIN_Y, TEST_HEIGHT, &test_thread_pool())
            .await
            .unwrap_or_else(|error| panic!("snapshot read should succeed: {error}"));

        assert!(snapshot.is_none());
        let after = fs::read(&path)
            .await
            .unwrap_or_else(|error| panic!("region should still be readable: {error}"));
        assert_eq!(after, bytes);
        let mut entries = fs::read_dir(&directory)
            .await
            .unwrap_or_else(|error| panic!("directory should list: {error}"));
        while let Some(entry) = entries
            .next_entry()
            .await
            .unwrap_or_else(|error| panic!("directory entry should read: {error}"))
        {
            assert!(
                !entry.file_name().to_string_lossy().ends_with(".bak"),
                "a read-only snapshot must not back up the region"
            );
        }
        remove_directory(directory).await;
    }

    #[tokio::test]
    async fn snapshot_of_corrupt_payload_errors_and_keeps_slot() {
        let directory = test_directory("snapshot-corrupt");
        let pos = ChunkPos::new(0, 0);
        save_and_close(
            &directory,
            prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(stone())),
        )
        .await;
        let path = region_path(&directory, pos);
        let mut bytes = fs::read(&path)
            .await
            .unwrap_or_else(|error| panic!("region should be readable: {error}"));
        let data_start = FIRST_DATA_SECTOR as usize * SECTOR_SIZE;
        bytes[data_start..data_start + CORRUPT_PAYLOAD.len()].copy_from_slice(CORRUPT_PAYLOAD);
        fs::write(&path, &bytes)
            .await
            .unwrap_or_else(|error| panic!("region should be writable: {error}"));

        let manager = RegionManager::new(&directory);
        let result = manager
            .read_chunk_snapshot(pos, TEST_MIN_Y, TEST_HEIGHT, &test_thread_pool())
            .await;

        let Err(error) = result else {
            panic!("a corrupt payload should be an error");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let after = fs::read(&path)
            .await
            .unwrap_or_else(|error| panic!("region should still be readable: {error}"));
        assert_eq!(after, bytes, "the read path must not clear the slot");
        assert!(after.len() > FILE_HEADER_SIZE);
        remove_directory(directory).await;
    }

    #[tokio::test]
    async fn snapshot_of_non_full_chunk_is_none() {
        let directory = test_directory("snapshot-proto");
        let pos = ChunkPos::new(0, 0);
        save_and_close(
            &directory,
            prepared_test_chunk(pos, ChunkStatus::Empty, SAVED_MS, None),
        )
        .await;

        let manager = RegionManager::new(&directory);

        assert!(probe_block(&manager, pos).await.is_none());
        let metadata = manager
            .read_chunk_metadata(pos)
            .await
            .unwrap_or_else(|error| panic!("metadata read should succeed: {error}"));
        assert_eq!(
            metadata.map(|metadata| metadata.status),
            Some(ChunkStatus::Empty)
        );
        remove_directory(directory).await;
    }

    #[tokio::test]
    async fn snapshot_of_open_region_uses_unflushed_header() {
        let directory = test_directory("snapshot-open");
        let pos = ChunkPos::new(0, 0);
        save_and_close(
            &directory,
            prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(stone())),
        )
        .await;
        let manager = RegionManager::new(&directory);
        assert!(
            manager
                .acquire_chunk(pos)
                .await
                .unwrap_or_else(|error| panic!("region should open: {error}"))
        );
        save(
            &manager,
            prepared_test_chunk(pos, ChunkStatus::Full, NEWER_MS, Some(dirt())),
        )
        .await;

        assert_eq!(probe_block(&manager, pos).await, Some(dirt()));
        let metadata = manager
            .read_chunk_metadata(pos)
            .await
            .unwrap_or_else(|error| panic!("metadata read should succeed: {error}"));
        assert_eq!(
            metadata.map(|metadata| metadata.last_modified_ms),
            Some(NEWER_MS)
        );
        manager
            .release_chunk(pos)
            .await
            .unwrap_or_else(|error| panic!("region should release: {error}"));
        remove_directory(directory).await;
    }

    #[tokio::test]
    async fn section_reads_match_single_reads() {
        let directory = test_directory("snapshot-section");
        let full_a = ChunkPos::new(0, 0);
        let full_b = ChunkPos::new(1, 0);
        let proto = ChunkPos::new(2, 0);
        let missing = ChunkPos::new(3, 0);
        let manager = RegionManager::new(&directory);
        save(
            &manager,
            prepared_test_chunk(full_a, ChunkStatus::Full, SAVED_MS, Some(stone())),
        )
        .await;
        save(
            &manager,
            prepared_test_chunk(full_b, ChunkStatus::Full, NEWER_MS, Some(dirt())),
        )
        .await;
        save(
            &manager,
            prepared_test_chunk(proto, ChunkStatus::Empty, SAVED_MS, None),
        )
        .await;
        let positions = [full_a, full_b, proto, missing];

        let metadata = manager
            .read_chunk_metadata_many(&positions)
            .await
            .unwrap_or_else(|error| panic!("section metadata read should succeed: {error}"));
        let snapshots = manager
            .read_chunk_snapshots_many(&positions, TEST_MIN_Y, TEST_HEIGHT, &test_thread_pool())
            .await
            .unwrap_or_else(|error| panic!("section snapshot read should succeed: {error}"));

        assert_eq!(
            metadata,
            vec![
                Some(ChunkMetadata {
                    status: ChunkStatus::Full,
                    last_modified_ms: SAVED_MS
                }),
                Some(ChunkMetadata {
                    status: ChunkStatus::Full,
                    last_modified_ms: NEWER_MS
                }),
                Some(ChunkMetadata {
                    status: ChunkStatus::Empty,
                    last_modified_ms: SAVED_MS
                }),
                None,
            ]
        );
        let blocks: Vec<_> = snapshots
            .iter()
            .map(|snapshot| {
                snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.chunk().sections().get_relative_block(0, 0, 0))
            })
            .collect();
        assert_eq!(blocks, vec![Some(stone()), Some(dirt()), None, None]);
        remove_directory(directory).await;
    }

    #[tokio::test]
    async fn snapshot_skips_block_entities_and_entities() {
        let directory = test_directory("snapshot-light");
        let pos = ChunkPos::new(0, 0);
        let mut prepared = prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(stone()));
        prepared
            .persistent
            .block_entities
            .push(PersistentBlockEntity {
                x: 0,
                y: 0,
                z: 0,
                entity_type: None,
                nbt_data: Vec::new(),
            });
        save_and_close(&directory, prepared).await;

        let manager = RegionManager::new(&directory);
        let snapshot = manager
            .read_chunk_snapshot(pos, TEST_MIN_Y, TEST_HEIGHT, &test_thread_pool())
            .await
            .unwrap_or_else(|error| panic!("snapshot read should succeed: {error}"))
            .unwrap_or_else(|| panic!("the stored chunk should be found"));

        assert!(snapshot.chunk().pending_block_entity_positions().is_empty());
        assert!(snapshot.chunk().get_block_entities().is_empty());
        assert_eq!(
            snapshot.chunk().sections().get_relative_block(0, 0, 0),
            Some(stone()),
            "blocks are still decoded"
        );
        remove_directory(directory).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn snapshot_concurrent_with_save_sees_old_or_new() {
        let directory = test_directory("snapshot-race");
        let pos = ChunkPos::new(0, 0);
        save_and_close(
            &directory,
            prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(stone())),
        )
        .await;
        let manager = Arc::new(RegionManager::new(&directory));

        for iteration in 0..RACE_ITERATIONS {
            let block = if iteration % 2 == 0 { dirt() } else { stone() };
            let writer = Arc::clone(&manager);
            let save_task = tokio::spawn(async move {
                save(
                    &writer,
                    prepared_test_chunk(pos, ChunkStatus::Full, SAVED_MS, Some(block)),
                )
                .await;
            });
            let seen = probe_block(&manager, pos).await;
            save_task
                .await
                .unwrap_or_else(|error| panic!("save task should finish: {error}"));

            assert!(
                seen == Some(stone()) || seen == Some(dirt()),
                "snapshot {iteration} saw {seen:?}"
            );
        }
        remove_directory(directory).await;
    }
}
