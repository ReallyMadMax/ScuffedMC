//! Background chunk work that outlives its world.
//!
//! Generation, light and save jobs run on pools and runtimes that can still be working
//! through a world's queued jobs after the world is gone. Those jobs must give up quietly:
//! a panic on the rayon pool aborts the whole process.

use super::*;
use crate::chunk::chunk_request::{ChunkRequestHandle, ChunkRequestState, ChunkTicketKind};
use crate::test_support::TestWorld;
use std::future::Future;
use std::pin::pin;
use std::sync::mpsc;
use std::task::{Context, Waker};
use std::thread;
use std::time::{Duration, Instant};
use tokio::time::timeout;

/// A bound on every wait here, only so a hang fails instead of stalling the suite.
const WAIT_TIMEOUT: Duration = Duration::from_mins(1);
/// Scheduling passes that let a chunk request start its generation task.
const SCHEDULING_PASSES: usize = 50;

/// Occupies `pool`'s workers until the returned senders are dropped, so jobs queued
/// meanwhile wait behind them.
fn block_pool(pool: &rayon::ThreadPool) -> Vec<mpsc::Sender<()>> {
    let (started, has_started) = mpsc::channel::<()>();
    let releases = (0..pool.current_num_threads())
        .map(|_| {
            let (release, released) = mpsc::channel::<()>();
            let started = started.clone();
            pool.spawn(move || {
                let _ = started.send(());
                let _ = released.recv_timeout(WAIT_TIMEOUT);
            });
            release
        })
        .collect::<Vec<_>>();
    for _ in &releases {
        assert!(
            has_started.recv_timeout(WAIT_TIMEOUT).is_ok(),
            "the pool should start the blocking jobs"
        );
    }
    releases
}

/// Waits until `pool` has run every job queued before this call.
fn drain_pool(pool: &rayon::ThreadPool) {
    let (done, is_done) = mpsc::channel::<()>();
    pool.spawn(move || {
        let _ = done.send(());
    });
    assert!(
        is_done.recv_timeout(WAIT_TIMEOUT).is_ok(),
        "the pool should finish its queued jobs"
    );
}

/// Runs chunk scheduling until `request` is ready.
fn drive_until_ready(chunk_map: &Arc<ChunkMap>, request: &ChunkRequestHandle) {
    let _runtime = chunk_map.chunk_runtime.enter();
    let deadline = Instant::now() + WAIT_TIMEOUT;
    while request.poll() != ChunkRequestState::Ready {
        assert!(
            Instant::now() < deadline,
            "the chunk request never got ready"
        );
        chunk_map.advance_scheduling();
        thread::sleep(Duration::from_millis(1));
    }
}

/// Drops `fixture`, checking nothing else kept its world alive.
fn drop_world(fixture: TestWorld) {
    let world = Arc::downgrade(&fixture.world);
    drop(fixture);
    assert!(world.upgrade().is_none(), "the world should be gone");
}

/// Stops `chunk_map`'s background tasks and waits for the running ones to finish.
fn finish_chunk_tasks(chunk_map: &Arc<ChunkMap>) {
    chunk_map.stop_generation_refill_loop();
    chunk_map.task_tracker.close();
    let finished = chunk_map
        .chunk_runtime
        .block_on(async { timeout(WAIT_TIMEOUT, chunk_map.task_tracker.wait()).await });
    assert!(finished.is_ok(), "the chunk tasks should finish or give up");
}

#[test]
fn a_save_queued_before_its_world_is_dropped_saves_nothing() {
    let fixture = fresh_test_world("dropped_world_save");
    let world = &fixture.world;
    let chunk_map = Arc::clone(&world.chunk_map);
    let pos = ChunkPos::new(0, 0);
    let holder = insert_ready_full_chunk(world, pos);
    let Some(chunk) = holder.try_chunk(ChunkStatus::StructureStarts) else {
        panic!("the ready chunk should be loaded");
    };
    chunk.mark_dirty();
    world.chunk_map.update_chunk_level(pos, None);
    let release = block_pool(&chunk_map.chunk_encoding_pool);

    // The first poll queues the preparation on the blocked pool.
    let mut save = pin!(chunk_map.prepare_chunk_save_on_pool(&holder));
    let mut context = Context::from_waker(Waker::noop());
    assert!(save.as_mut().poll(&mut context).is_pending());
    drop_world(fixture);
    drop(release);

    let prepared = chunk_map
        .chunk_runtime
        .block_on(async { timeout(WAIT_TIMEOUT, save).await });
    let Ok(prepared) = prepared else {
        panic!("the save preparation should finish or give up");
    };
    assert!(prepared.is_none(), "there is no world left to save for");
    drain_pool(&chunk_map.chunk_encoding_pool);
    finish_chunk_tasks(&chunk_map);
}

#[test]
fn generation_queued_before_its_world_is_dropped_gives_up() {
    let fixture = fresh_test_world("dropped_world_generation");
    let world = &fixture.world;
    let chunk_map = Arc::clone(&world.chunk_map);
    let center = ChunkPos::new(0, 0);
    // Everything around the center has its terrain, so its features are all that is left.
    let carved =
        chunk_map.request_square(center, 1, ChunkStatus::Terrain, ChunkTicketKind::Command);
    drive_until_ready(&chunk_map, &carved);
    let release = block_pool(&chunk_map.generation_pool);

    let decorated =
        chunk_map.request_chunk(center, ChunkStatus::Features, ChunkTicketKind::Command);
    {
        let _runtime = chunk_map.chunk_runtime.enter();
        for _ in 0..SCHEDULING_PASSES {
            chunk_map.advance_scheduling();
            thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(
        matches!(decorated.poll(), ChunkRequestState::Pending { .. }),
        "the features step should wait on the blocked pool"
    );
    drop_world(fixture);
    drop(release);

    drain_pool(&chunk_map.generation_pool);
    drop(decorated);
    drop(carved);
    finish_chunk_tasks(&chunk_map);
    drain_pool(&chunk_map.generation_pool);
}
