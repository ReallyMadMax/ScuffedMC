//! Region-level tests for the last-modified sidecar.

use std::{
    env, process,
    sync::{
        Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use std::path::{Path, PathBuf};

use steel_registry::init_vanilla_registry;
use steel_utils::ChunkPos;
use tokio::fs;

use super::last_modified_table::modified_millis;
use super::{ChunkStorage, LastModifiedTable, PreparedChunkSave, RegionHeader, RegionManager, RegionPos};
use crate::chunk::Chunk;
use crate::chunk::section::{ChunkSection, Sections};
use crate::chunk::status::ChunkStatus;

const TEST_MIN_Y: i32 = 0;
const TEST_HEIGHT: i32 = 16;
const FIRST_SAVE_MS: u64 = 1_234;
const SECOND_SAVE_MS: u64 = 5_678;
const GARBAGE_SIDECAR: &[u8] = b"not a table";

static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(0);

fn test_directory(name: &str) -> PathBuf {
    let sequence = NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!(
        "steel-region-sidecar-{name}-{}-{sequence}",
        process::id()
    ))
}

fn test_thread_pool() -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap_or_else(|error| panic!("test thread pool should build: {error}"))
}

fn prepared_test_chunk(pos: ChunkPos, last_modified_ms: u64) -> PreparedChunkSave {
    init_vanilla_registry();
    let chunk = Chunk::new(
        Sections::from_owned(vec![ChunkSection::new_empty()].into_boxed_slice()),
        pos,
        TEST_MIN_Y,
        TEST_HEIGHT,
        Weak::new(),
    );
    chunk.set_last_modified_ms(last_modified_ms);
    ChunkStorage::prepare_chunk_save(&chunk, ChunkStatus::Empty, &[], true)
        .unwrap_or_else(|| panic!("forced test chunk save should be prepared"))
}

fn sidecar_path(directory: &Path, pos: ChunkPos) -> PathBuf {
    directory.join(RegionPos::from_chunk(pos.0.x, pos.0.y).last_modified_filename())
}

fn region_path(directory: &Path, pos: ChunkPos) -> PathBuf {
    directory.join(RegionPos::from_chunk(pos.0.x, pos.0.y).filename())
}

fn chunk_index(pos: ChunkPos) -> usize {
    let (local_x, local_z) = RegionPos::local_chunk_pos(pos.0.x, pos.0.y);
    RegionHeader::chunk_index(local_x, local_z)
}

async fn save_and_close(directory: &Path, pos: ChunkPos, last_modified_ms: u64) {
    let manager = RegionManager::new(directory);
    manager
        .save_chunk_data(prepared_test_chunk(pos, last_modified_ms), &test_thread_pool())
        .await
        .unwrap_or_else(|error| panic!("test chunk should save: {error}"));
    manager
        .close_all()
        .await
        .unwrap_or_else(|error| panic!("regions should close: {error}"));
}

async fn load_last_modified(directory: &Path, pos: ChunkPos) -> Option<u64> {
    let manager = RegionManager::new(directory);
    assert!(
        manager
            .acquire_chunk(pos)
            .await
            .unwrap_or_else(|error| panic!("region should open: {error}"))
    );
    let loaded = manager
        .load_chunk(pos, TEST_MIN_Y, TEST_HEIGHT, Weak::new(), &test_thread_pool())
        .await
        .unwrap_or_else(|error| panic!("saved chunk should load: {error}"))
        .unwrap_or_else(|| panic!("saved chunk should exist"));
    manager
        .release_chunk(pos)
        .await
        .unwrap_or_else(|error| panic!("region should release: {error}"));
    loaded.chunk.last_modified_ms()
}

async fn region_mtime_ms(directory: &Path, pos: ChunkPos) -> u64 {
    let metadata = fs::metadata(region_path(directory, pos))
        .await
        .unwrap_or_else(|error| panic!("region file should exist: {error}"));
    modified_millis(&metadata)
}

async fn remove_directory(directory: PathBuf) {
    fs::remove_dir_all(directory)
        .await
        .unwrap_or_else(|error| panic!("test directory should be removable: {error}"));
}

#[tokio::test]
async fn save_writes_sidecar_entry() {
    let directory = test_directory("entry");
    let pos = ChunkPos::new(3, -2);
    save_and_close(&directory, pos, FIRST_SAVE_MS).await;

    assert_eq!(load_last_modified(&directory, pos).await, Some(FIRST_SAVE_MS));
    remove_directory(directory).await;
}

#[tokio::test]
async fn missing_sidecar_falls_back_to_region_mtime() {
    let directory = test_directory("missing");
    let pos = ChunkPos::new(0, 0);
    save_and_close(&directory, pos, FIRST_SAVE_MS).await;
    fs::remove_file(sidecar_path(&directory, pos))
        .await
        .unwrap_or_else(|error| panic!("sidecar should be removable: {error}"));
    let mtime = region_mtime_ms(&directory, pos).await;

    assert_eq!(load_last_modified(&directory, pos).await, Some(mtime));
    remove_directory(directory).await;
}

#[tokio::test]
async fn corrupt_sidecar_falls_back_and_save_still_succeeds() {
    let directory = test_directory("corrupt");
    let pos = ChunkPos::new(1, 1);
    save_and_close(&directory, pos, FIRST_SAVE_MS).await;
    fs::write(sidecar_path(&directory, pos), GARBAGE_SIDECAR)
        .await
        .unwrap_or_else(|error| panic!("sidecar should be writable: {error}"));
    let mtime = region_mtime_ms(&directory, pos).await;

    assert_eq!(load_last_modified(&directory, pos).await, Some(mtime));

    save_and_close(&directory, pos, SECOND_SAVE_MS).await;
    let bytes = fs::read(sidecar_path(&directory, pos))
        .await
        .unwrap_or_else(|error| panic!("sidecar should be readable: {error}"));
    let Some(table) = LastModifiedTable::from_bytes(&bytes) else {
        panic!("a save should leave a valid sidecar");
    };
    assert_eq!(table.get(chunk_index(pos)), Some(SECOND_SAVE_MS));
    remove_directory(directory).await;
}
