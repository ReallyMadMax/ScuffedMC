//! Autosave of loaded chunks: snapshots taken at the tick safe point, written later.

use super::*;

fn dirty_full_chunk(world: &Arc<World>, pos: ChunkPos) -> Arc<ChunkHolder> {
    let holder = insert_ready_full_chunk(world, pos);
    let Some(chunk) = holder.try_chunk(ChunkStatus::Full) else {
        panic!("the inserted test chunk is Full");
    };
    chunk.mark_dirty();
    holder
}

fn is_dirty(holder: &ChunkHolder) -> bool {
    holder
        .try_chunk(ChunkStatus::Full)
        .is_some_and(Chunk::is_dirty)
}

fn saved_to_storage(world: &Arc<World>, pos: ChunkPos) -> bool {
    world
        .chunk_map
        .chunk_runtime
        .block_on(world.chunk_map.storage.chunk_exists(pos))
        .unwrap_or(false)
}

fn write(world: &Arc<World>, saves: Vec<LoadedChunkSave>) -> usize {
    let map = &world.chunk_map;
    let Ok(written) = map
        .chunk_runtime
        .block_on(map.write_loaded_chunk_saves(saves))
    else {
        panic!("RAM storage writes cannot fail");
    };
    written
}

#[test]
fn a_dirty_loaded_chunk_is_saved_and_stays_loaded() {
    let fixture = fresh_test_world("autosave_dirty_chunk");
    let world = &fixture.world;
    let pos = ChunkPos::new(0, 0);
    let holder = dirty_full_chunk(world, pos);

    let saves = world.chunk_map.prepare_loaded_chunk_saves();
    assert_eq!(write(world, saves), 1);

    assert!(saved_to_storage(world, pos));
    assert!(!is_dirty(&holder));
    assert!(world.chunk_map.chunks.contains_sync(&pos));
    stop_chunk_tasks(world);
}

#[test]
fn a_clean_loaded_chunk_is_not_saved() {
    let fixture = fresh_test_world("autosave_clean_chunk");
    let world = &fixture.world;
    let pos = ChunkPos::new(0, 0);
    let holder = dirty_full_chunk(world, pos);
    let _ = holder.try_chunk(ChunkStatus::Full).map(Chunk::take_dirty);

    assert!(world.chunk_map.prepare_loaded_chunk_saves().is_empty());
    stop_chunk_tasks(world);
}

#[test]
fn a_chunk_whose_save_is_in_flight_is_left_for_the_next_round() {
    let fixture = fresh_test_world("autosave_in_flight_chunk");
    let world = &fixture.world;
    let pos = ChunkPos::new(0, 0);
    let holder = dirty_full_chunk(world, pos);
    let first_round = world.chunk_map.prepare_loaded_chunk_saves();
    assert_eq!(first_round.len(), 1);

    let Some(chunk) = holder.try_chunk(ChunkStatus::Full) else {
        panic!("the inserted test chunk is Full");
    };
    chunk.mark_dirty();

    assert!(world.chunk_map.prepare_loaded_chunk_saves().is_empty());
    assert!(is_dirty(&holder));
    drop(first_round);
    stop_chunk_tasks(world);
}

#[test]
fn a_chunk_touched_by_a_pending_light_update_is_left_for_the_next_round() {
    let fixture = fresh_test_world("autosave_light_pending_chunk");
    let world = &fixture.world;
    let pos = ChunkPos::new(0, 0);
    let holder = dirty_full_chunk(world, pos);

    world
        .chunk_map
        .queue_light_change(BlockPos::new(1, 64, 1), true, None);

    assert!(world.chunk_map.prepare_loaded_chunk_saves().is_empty());
    assert!(is_dirty(&holder));
    stop_chunk_tasks(world);
}

#[test]
fn an_unload_waits_for_the_autosave_write_of_its_chunk() {
    let fixture = fresh_test_world("autosave_unload_race");
    let world = &fixture.world;
    let pos = ChunkPos::new(0, 0);
    let holder = dirty_full_chunk(world, pos);
    let saves = world.chunk_map.prepare_loaded_chunk_saves();
    assert_eq!(saves.len(), 1);

    world.chunk_map.update_chunk_level(pos, None);
    world.chunk_map.rebuild_ticking_chunk_snapshot();
    drop(holder);
    {
        let _runtime_guard = world.chunk_map.chunk_runtime.enter();
        world.chunk_map.process_unloads();
    }
    assert!(
        world.chunk_map.unloading_chunks.contains_sync(&pos),
        "the unload must not finalize while the autosave still holds the chunk"
    );

    assert_eq!(write(world, saves), 1);
    {
        let _runtime_guard = world.chunk_map.chunk_runtime.enter();
        world.chunk_map.process_unloads();
    }
    assert!(!world.chunk_map.unloading_chunks.contains_sync(&pos));
    stop_chunk_tasks(world);
}
