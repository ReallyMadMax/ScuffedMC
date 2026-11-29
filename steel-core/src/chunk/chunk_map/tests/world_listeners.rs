use std::sync::atomic::AtomicUsize;

use super::*;
use crate::test_support::TestWorld;
use crate::world::{WorldListener, WorldListenerRegistry};

#[derive(Default)]
struct CountingListener {
    block_changes: AtomicUsize,
    generated: SyncMutex<Vec<ChunkPos>>,
}

impl WorldListener for CountingListener {
    fn block_changed(&self, _world: &Arc<World>, _pos: BlockPos) {
        self.block_changes.fetch_add(1, Ordering::Relaxed);
    }

    fn chunk_generated(&self, _world: &Arc<World>, pos: ChunkPos) {
        self.generated.lock().push(pos);
    }
}

impl CountingListener {
    fn block_changes(&self) -> usize {
        self.block_changes.load(Ordering::Relaxed)
    }
}

fn install(world: &Arc<World>, listeners: &[&Arc<CountingListener>]) {
    let mut registry = WorldListenerRegistry::default();
    for listener in listeners {
        registry.register(Arc::clone(listener) as Arc<dyn WorldListener>);
    }
    assert!(world.install_listeners(registry.freeze()));
}

fn test_world_with_listener(key: &'static str) -> (TestWorld, Arc<CountingListener>) {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world(key);
    let listener = Arc::new(CountingListener::default());
    install(&fixture.world, &[&listener]);
    (fixture, listener)
}

#[test]
fn block_changed_fires_once_per_real_change() {
    let (fixture, listener) = test_world_with_listener("listener_real_change");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let pos = BlockPos::new(1, 2, 3);
    let stone = vanilla_blocks::STONE.default_state();

    assert!(world.set_block(pos, stone, UpdateFlags::UPDATE_ALL));
    world.set_block(pos, stone, UpdateFlags::UPDATE_ALL);

    assert_eq!(listener.block_changes(), 1);
}

#[test]
fn block_changed_ignores_update_flags() {
    let (fixture, listener) = test_world_with_listener("listener_no_flags");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));

    assert!(world.set_block(
        BlockPos::new(1, 2, 3),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::empty(),
    ));

    assert_eq!(listener.block_changes(), 1);
}

#[test]
fn every_registered_listener_receives_block_changes() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world("listener_fan_out");
    let world = &fixture.world;
    let first = Arc::new(CountingListener::default());
    let second = Arc::new(CountingListener::default());
    install(world, &[&first, &second]);
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));

    assert!(world.set_block(
        BlockPos::new(1, 2, 3),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));

    assert_eq!(first.block_changes(), 1);
    assert_eq!(second.block_changes(), 1);
}

#[test]
fn worldgen_writes_do_not_fire_block_changed() {
    let (fixture, listener) = test_world_with_listener("listener_worldgen_write");
    let world = &fixture.world;
    generated_full_holder(
        world,
        ChunkPos::new(2, 2),
        Some(vanilla_blocks::STONE.default_state()),
    );

    world
        .chunk_map
        .reconcile_ticking_readiness(&[])
        .expect("the generated Full publication should reconcile");

    assert_eq!(listener.block_changes(), 0);
}

#[test]
fn chunk_generated_fires_for_generated_not_loaded() {
    let (fixture, listener) = test_world_with_listener("listener_generated");
    let world = &fixture.world;
    let generated = ChunkPos::new(2, 2);
    generated_full_holder(world, generated, None);
    insert_active_full_holder(
        world,
        ChunkPos::new(8, 8),
        ChunkTicketLevel::FULL_CHUNK,
        Vec::new(),
    );

    world
        .chunk_map
        .reconcile_ticking_readiness(&[])
        .expect("the Full publications should reconcile");

    assert_eq!(*listener.generated.lock(), vec![generated]);
}

#[test]
fn chunk_generated_fires_once_across_full_reentry() {
    const SENTINEL_MS: u64 = 7;
    let (fixture, listener) = test_world_with_listener("listener_full_reentry");
    let world = &fixture.world;
    let pos = ChunkPos::new(3, 3);
    let holder = generated_full_holder(world, pos, None);
    world
        .chunk_map
        .reconcile_ticking_readiness(&[])
        .expect("the first Full publication should reconcile");
    let Some(chunk) = holder.try_chunk(ChunkStatus::Full) else {
        panic!("test holder should be Full");
    };
    chunk.set_last_modified_ms(SENTINEL_MS);

    world.chunk_map.full_publications.publish(&holder);
    world
        .chunk_map
        .reconcile_ticking_readiness(&[])
        .expect("the repeated Full publication should reconcile");

    assert_eq!(*listener.generated.lock(), vec![pos]);
    assert_eq!(
        chunk.last_modified_ms(),
        Some(SENTINEL_MS),
        "re-entering Full is not a modification"
    );
}
