//! Region-level tests for the last-modified sidecar.

use std::path::Path;
use std::sync::Weak;

use steel_utils::ChunkPos;
use tokio::fs;

use super::last_modified_table::modified_millis;
use super::test_util::{
    TEST_HEIGHT, TEST_MIN_Y, chunk_index, prepared_test_chunk, region_path, remove_directory,
    save_and_close, sidecar_path, test_directory, test_thread_pool,
};
use super::{LastModifiedTable, RegionManager};
use crate::chunk::status::ChunkStatus;

const FIRST_SAVE_MS: u64 = 1_234;
const SECOND_SAVE_MS: u64 = 5_678;
const GARBAGE_SIDECAR: &[u8] = b"not a table";

async fn load_last_modified(directory: &Path, pos: ChunkPos) -> Option<u64> {
    let manager = RegionManager::new(directory);
    assert!(
        manager
            .acquire_chunk(pos)
            .await
            .unwrap_or_else(|error| panic!("region should open: {error}"))
    );
    let loaded = manager
        .load_chunk(
            pos,
            TEST_MIN_Y,
            TEST_HEIGHT,
            Weak::new(),
            &test_thread_pool(),
        )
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

#[tokio::test]
async fn save_writes_sidecar_entry() {
    let directory = test_directory("sidecar-entry");
    let pos = ChunkPos::new(3, -2);
    save_and_close(
        &directory,
        prepared_test_chunk(pos, ChunkStatus::Empty, FIRST_SAVE_MS, None),
    )
    .await;

    assert_eq!(
        load_last_modified(&directory, pos).await,
        Some(FIRST_SAVE_MS)
    );
    remove_directory(directory).await;
}

#[tokio::test]
async fn missing_sidecar_falls_back_to_region_mtime() {
    let directory = test_directory("sidecar-missing");
    let pos = ChunkPos::new(0, 0);
    save_and_close(
        &directory,
        prepared_test_chunk(pos, ChunkStatus::Empty, FIRST_SAVE_MS, None),
    )
    .await;
    fs::remove_file(sidecar_path(&directory, pos))
        .await
        .unwrap_or_else(|error| panic!("sidecar should be removable: {error}"));
    let mtime = region_mtime_ms(&directory, pos).await;

    assert_eq!(load_last_modified(&directory, pos).await, Some(mtime));
    remove_directory(directory).await;
}

#[tokio::test]
async fn corrupt_sidecar_falls_back_and_save_still_succeeds() {
    let directory = test_directory("sidecar-corrupt");
    let pos = ChunkPos::new(1, 1);
    save_and_close(
        &directory,
        prepared_test_chunk(pos, ChunkStatus::Empty, FIRST_SAVE_MS, None),
    )
    .await;
    fs::write(sidecar_path(&directory, pos), GARBAGE_SIDECAR)
        .await
        .unwrap_or_else(|error| panic!("sidecar should be writable: {error}"));
    let mtime = region_mtime_ms(&directory, pos).await;

    assert_eq!(load_last_modified(&directory, pos).await, Some(mtime));

    save_and_close(
        &directory,
        prepared_test_chunk(pos, ChunkStatus::Empty, SECOND_SAVE_MS, None),
    )
    .await;
    let bytes = fs::read(sidecar_path(&directory, pos))
        .await
        .unwrap_or_else(|error| panic!("sidecar should be readable: {error}"));
    let Some(table) = LastModifiedTable::from_bytes(&bytes) else {
        panic!("a save should leave a valid sidecar");
    };
    assert_eq!(table.get(chunk_index(pos)), Some(SECOND_SAVE_MS));
    remove_directory(directory).await;
}
