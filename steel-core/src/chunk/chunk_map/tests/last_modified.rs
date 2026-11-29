use super::*;
use crate::chunk::last_modified::unix_millis_now;

fn full_chunk(holder: &ChunkHolder) -> FullChunkRef<'_> {
    holder
        .try_full_chunk()
        .unwrap_or_else(|| panic!("test holder should be Full"))
}

fn generated_full_holder(world: &Arc<World>, pos: ChunkPos) -> Arc<ChunkHolder> {
    let min_y = world.chunk_map.world_gen_context.min_y();
    let height = world.chunk_map.world_gen_context.height();
    let sections = (0..height / 16)
        .map(|_| ChunkSection::new_empty())
        .collect::<Vec<_>>()
        .into_boxed_slice();
    let chunk = Chunk::new(
        Sections::from_owned(sections),
        pos,
        min_y,
        height,
        Arc::downgrade(world),
    );
    let _ = chunk.promote_to_full();
    let holder = Arc::new(ChunkHolder::new_with_full_publications(
        pos,
        ChunkTicketLevel::FULL_CHUNK,
        None,
        min_y,
        height,
        Arc::downgrade(&world.chunk_map.full_publications),
    ));
    holder.insert_chunk(chunk, ChunkStatus::Full);
    let _ = world.chunk_map.chunks.insert_sync(pos, Arc::clone(&holder));
    holder
}

#[test]
fn live_block_change_updates_last_modified() {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world("last_modified_live_block_change");
    let world = &world_fixture.world;
    let holder = insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let before = unix_millis_now();

    assert!(world.set_block(
        BlockPos::new(1, 2, 3),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));

    let Some(modified) = full_chunk(&holder).chunk().last_modified_ms() else {
        panic!("a live block change should record a last-modified time");
    };
    assert!(modified >= before);
}

#[test]
fn unchanged_block_write_keeps_last_modified() {
    const SENTINEL_MS: u64 = 1;
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world("last_modified_unchanged_write");
    let world = &world_fixture.world;
    let holder = insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let pos = BlockPos::new(1, 2, 3);
    let stone = vanilla_blocks::STONE.default_state();
    assert!(world.set_block(pos, stone, UpdateFlags::UPDATE_ALL));
    full_chunk(&holder)
        .chunk()
        .set_last_modified_ms(SENTINEL_MS);

    world.set_block(pos, stone, UpdateFlags::UPDATE_ALL);

    assert_eq!(
        full_chunk(&holder).chunk().last_modified_ms(),
        Some(SENTINEL_MS)
    );
}

#[test]
fn generated_full_chunk_has_last_modified() {
    let world_fixture = fresh_test_world("last_modified_generated_full");
    let world = &world_fixture.world;
    let holder = generated_full_holder(world, ChunkPos::new(4, 4));
    let before = unix_millis_now();

    world
        .chunk_map
        .reconcile_ticking_readiness(&[])
        .expect("the generated Full publication should reconcile");

    let Some(modified) = full_chunk(&holder).chunk().last_modified_ms() else {
        panic!("a generated Full chunk should record a last-modified time");
    };
    assert!(modified >= before);
    assert!(!full_chunk(&holder).chunk().loaded_full_from_storage());
}

#[test]
fn chunk_loaded_full_from_storage_is_flagged() {
    let world_fixture = fresh_test_world("last_modified_loaded_full");
    let world = &world_fixture.world;
    let holder = insert_active_full_holder(
        world,
        ChunkPos::new(8, 8),
        ChunkTicketLevel::FULL_CHUNK,
        Vec::new(),
    );

    world
        .chunk_map
        .reconcile_ticking_readiness(&[])
        .expect("the loaded Full publication should reconcile");

    let chunk = full_chunk(&holder).chunk();
    assert!(chunk.loaded_full_from_storage());
    assert_eq!(
        chunk.last_modified_ms(),
        None,
        "publishing a chunk loaded from storage must not stamp it as modified"
    );
}
