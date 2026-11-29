//! Fixtures shared by chunk storage tests.

use std::path::{Path, PathBuf};
use std::sync::{
    Weak,
    atomic::{AtomicU64, Ordering},
};
use std::{env, process};

use steel_registry::init_vanilla_registry;
use steel_utils::{BlockStateId, ChunkPos};
use tokio::fs;

use super::{ChunkStorage, PreparedChunkSave, RegionHeader, RegionManager, RegionPos};
use crate::chunk::Chunk;
use crate::chunk::section::{ChunkSection, Sections};
use crate::chunk::status::ChunkStatus;

/// Minimum Y of the one-section test chunks.
pub(super) const TEST_MIN_Y: i32 = 0;
/// Height of the one-section test chunks.
pub(super) const TEST_HEIGHT: i32 = 16;

static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(0);

pub(super) fn test_directory(name: &str) -> PathBuf {
    let sequence = NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!(
        "steel-chunk-saver-{name}-{}-{sequence}",
        process::id()
    ))
}

pub(super) fn test_thread_pool() -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap_or_else(|error| panic!("test thread pool should build: {error}"))
}

/// A one-section chunk saved at `status`, with `block` at local (0, 0, 0) when given.
pub(super) fn prepared_test_chunk(
    pos: ChunkPos,
    status: ChunkStatus,
    last_modified_ms: u64,
    block: Option<BlockStateId>,
) -> PreparedChunkSave {
    init_vanilla_registry();
    let chunk = Chunk::new(
        Sections::from_owned(vec![ChunkSection::new_empty()].into_boxed_slice()),
        pos,
        TEST_MIN_Y,
        TEST_HEIGHT,
        Weak::new(),
    );
    if let Some(block) = block {
        chunk.sections().set_relative_block(0, 0, 0, block);
    }
    if status == ChunkStatus::Full {
        let _ = chunk.promote_to_full();
    }
    chunk.set_last_modified_ms(last_modified_ms);
    ChunkStorage::prepare_chunk_save(&chunk, status, &[], true)
        .unwrap_or_else(|| panic!("forced test chunk save should be prepared"))
}

pub(super) fn sidecar_path(directory: &Path, pos: ChunkPos) -> PathBuf {
    directory.join(RegionPos::from_chunk(pos.0.x, pos.0.y).last_modified_filename())
}

pub(super) fn region_path(directory: &Path, pos: ChunkPos) -> PathBuf {
    directory.join(RegionPos::from_chunk(pos.0.x, pos.0.y).filename())
}

pub(super) fn chunk_index(pos: ChunkPos) -> usize {
    let (local_x, local_z) = RegionPos::local_chunk_pos(pos.0.x, pos.0.y);
    RegionHeader::chunk_index(local_x, local_z)
}

pub(super) async fn save(manager: &RegionManager, prepared: PreparedChunkSave) {
    manager
        .save_chunk_data(prepared, &test_thread_pool())
        .await
        .unwrap_or_else(|error| panic!("test chunk should save: {error}"));
}

pub(super) async fn save_and_close(directory: &Path, prepared: PreparedChunkSave) {
    let manager = RegionManager::new(directory);
    save(&manager, prepared).await;
    manager
        .close_all()
        .await
        .unwrap_or_else(|error| panic!("regions should close: {error}"));
}

pub(super) async fn remove_directory(directory: PathBuf) {
    fs::remove_dir_all(directory)
        .await
        .unwrap_or_else(|error| panic!("test directory should be removable: {error}"));
}
