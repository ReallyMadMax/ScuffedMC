//! Held maps over chunks that are not loaded: the scan asks for them without waiting
//! and paints them on a later visit to their column.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use glam::DVec3;
use steel_registry::map_color::{MapColor, MapColorBrightness};
use steel_registry::steel_ticket_types::{MAP_UPDATE, MAP_UPDATE_TIMEOUT};
use steel_registry::ticket_type::TicketTypeRef;
use steel_registry::vanilla_blocks;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, SectionPos};

use super::{FLOOR_Y, init, new_map, player_at, set};
use crate::behavior::items::MapItem;
use crate::chunk::chunk_request::{
    ChunkRequest, ChunkRequestHandle, ChunkRequestState, ChunkTicketKind,
};
use crate::chunk::chunk_ticket_manager::ChunkTicketLevel;
use crate::chunk::chunk_ticket_storage::{ChunkTicketStorage, PersistentChunkTickets};
use crate::chunk::status::ChunkStatus;
use crate::map::{MAP_SIZE, MapItemSavedData, SharedMapData};
use crate::player::Player;
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk, tick_test_world};
use crate::world::World;

/// Chunks within this distance of the origin start loaded: every chunk a scan around a
/// player at the origin reads.
const LOADED_RADIUS: i32 = 8;
/// Scale of the zoomed-out maps, whose pixels each show one chunk.
const CHUNK_PIXEL_SCALE: u8 = 4;
/// The chunk the zoomed-out tests leave unloaded, far outside the player's view distance.
const MISSING: ChunkPos = ChunkPos::new(6, 0);
/// The pixel showing [`MISSING`]: a scale-4 map made at the origin is centered on block
/// 960, so pixel (x, y) shows chunk (x - 4, y - 4).
const MISSING_PIXEL: (i32, i32) = (10, 4);
/// Updates the phased scan takes to visit every column once.
const SCAN_PERIOD: i32 = 16;
/// Polls allowed while waiting for chunk work, a millisecond apart.
const MAX_POLLS: usize = 10_000;
/// Blocks along a chunk's side, so the columns over one chunk at scale 0.
const CHUNK_WIDTH: i32 = 16;

/// A world whose chunks around the origin are loaded and held, except some left unloaded,
/// with a player standing at the origin.
struct Area {
    fixture: TestWorld,
    /// Keeps the loaded chunks loaded while the world ticks.
    held: ChunkRequestHandle,
    player: Arc<Player>,
    ticks: u64,
}

impl Area {
    fn new(key: &'static str, unloaded: &[ChunkPos]) -> Self {
        init();
        let fixture = fresh_test_world(key);
        let world = &fixture.world;
        let mut positions = Vec::new();
        for x in -LOADED_RADIUS..=LOADED_RADIUS {
            for z in -LOADED_RADIUS..=LOADED_RADIUS {
                let pos = ChunkPos::new(x, z);
                if !unloaded.contains(&pos) {
                    insert_ready_full_chunk(world, pos);
                    positions.push(pos);
                }
            }
        }
        let held = world.chunk_map.request_chunks(ChunkRequest {
            status: ChunkStatus::Full,
            positions,
            ticket_kind: ChunkTicketKind::Command,
        });
        let (player, _) = player_at(world, "Cartographer", DVec3::new(0.5, 64.0, 0.5));
        let area = Self {
            fixture,
            held,
            player,
            ticks: 0,
        };
        area.settle(|| area.held.poll() == ChunkRequestState::Ready);
        for &pos in unloaded {
            assert!(!area.loaded(pos), "{pos:?} starts unloaded");
        }
        area
    }

    fn world(&self) -> &Arc<World> {
        &self.fixture.world
    }

    fn loaded(&self, pos: ChunkPos) -> bool {
        self.world()
            .chunk_map
            .with_full_chunk(pos, |_| ())
            .is_some()
    }

    fn update(&self, data: &SharedMapData) {
        MapItem::update(self.world(), &self.player, &mut data.lock());
    }

    /// One world tick, which ages timed tickets and runs chunk work.
    fn tick(&mut self) {
        self.ticks += 1;
        tick_test_world(self.world(), self.ticks, true);
    }

    /// Runs chunk work without ticking the world until `done` holds and no chunk work
    /// is left in flight.
    fn settle(&self, done: impl Fn() -> bool) {
        let chunk_map = &self.world().chunk_map;
        let _runtime = chunk_map.chunk_runtime.enter();
        for _ in 0..MAX_POLLS {
            chunk_map.advance_scheduling();
            if done() && self.idle() {
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("chunk work did not settle");
    }

    /// Whether no chunk is pinned by generation or saving, so timed tickets age.
    fn idle(&self) -> bool {
        let chunk_map = &self.world().chunk_map;
        let mut idle = chunk_map.pending_generation_tasks.lock().is_empty();
        chunk_map.chunks.iter_sync(|_, holder| {
            idle &= holder.is_ready_for_saving();
            idle
        });
        idle
    }

    fn ticket_types_at(&self, pos: ChunkPos) -> Vec<TicketTypeRef> {
        self.world()
            .chunk_map
            .with_ticket_storage(|storage| storage.ticket_types_at(pos))
    }

    /// Advances with every timed ticket added or refreshed.
    fn timed_generation(&self) -> u64 {
        self.world()
            .chunk_map
            .with_ticket_storage(ChunkTicketStorage::timed_generation)
    }

    /// Floors `chunk` with `state` at [`FLOOR_Y`].
    fn floor(&self, chunk: ChunkPos, state: BlockStateId) {
        for x in 0..CHUNK_WIDTH {
            for z in 0..CHUNK_WIDTH {
                let pos = BlockPos::new(
                    SectionPos::section_to_block_coord(chunk.0.x, x),
                    FLOOR_Y,
                    SectionPos::section_to_block_coord(chunk.0.y, z),
                );
                set(self.world(), pos, state);
            }
        }
    }

    /// Stops chunk work so no task outlives the test.
    fn stop(self) {
        let chunk_map = &self.world().chunk_map;
        chunk_map.stop_generation_refill_loop();
        chunk_map.task_tracker.close();
        chunk_map
            .chunk_runtime
            .block_on(chunk_map.task_tracker.wait());
    }
}

fn pixel(data: &MapItemSavedData, (x, y): (i32, i32)) -> u8 {
    data.colors()[(x + y * MAP_SIZE) as usize]
}

/// The color a grass floor over [`MISSING`] paints, a step up from the empty chunk north.
fn raised_grass() -> u8 {
    MapColor::GRASS.get_packed_id(MapColorBrightness::High)
}

#[test]
fn a_map_over_an_unloaded_chunk_requests_it_without_waiting() {
    let area = Area::new("map_load_request", &[MISSING]);
    let (_, data, _) = new_map(area.world(), 0, 0, CHUNK_PIXEL_SCALE);

    area.update(&data);

    let (column, row) = MISSING_PIXEL;
    assert_eq!(pixel(&data.lock(), MISSING_PIXEL), 0);
    assert_ne!(
        pixel(&data.lock(), (column, row + 1)),
        0,
        "the scan goes on past the unloaded chunk"
    );
    assert!(!area.loaded(MISSING), "the update does not load the chunk");
    assert_eq!(area.ticket_types_at(MISSING), [&MAP_UPDATE]);
    assert_eq!(
        area.world().chunk_map.persistent_chunk_tickets(),
        PersistentChunkTickets::default(),
        "like vanilla's unknown ticket, the request is not saved"
    );
    area.stop();
}

#[test]
fn a_requested_chunk_is_painted_on_a_later_visit_and_then_released() {
    let mut area = Area::new("map_load_paint", &[MISSING]);
    let (_, data, _) = new_map(area.world(), 0, 0, CHUNK_PIXEL_SCALE);
    area.update(&data);
    area.settle(|| area.loaded(MISSING));
    let holder = area
        .world()
        .chunk_map
        .chunks
        .read_sync(&MISSING, |_, holder| Arc::clone(holder))
        .expect("the requested chunk is loaded");
    assert_eq!(
        holder.load_level(),
        Some(ChunkTicketLevel::FULL_CHUNK),
        "loaded to Full like vanilla, so it does not tick"
    );
    area.floor(MISSING, vanilla_blocks::GRASS_BLOCK.default_state());

    // The first update scanned every column; the next visit to this one is its phase.
    let (column, _) = MISSING_PIXEL;
    for step in 2..=column {
        area.tick();
        area.update(&data);
        if step < column {
            assert_eq!(pixel(&data.lock(), MISSING_PIXEL), 0, "step {step}");
        }
    }
    assert_eq!(pixel(&data.lock(), MISSING_PIXEL), raised_grass());

    for _ in 0..=MAP_UPDATE_TIMEOUT {
        area.tick();
    }
    assert!(
        area.ticket_types_at(MISSING).is_empty(),
        "the ticket ran out"
    );
    assert!(
        !area.loaded(MISSING),
        "the chunk unloads once its ticket ends"
    );
    area.stop();
}

#[test]
fn a_chunk_still_loading_keeps_its_request_and_is_released_once_loaded() {
    let mut area = Area::new("map_load_slow", &[MISSING]);
    let (_, data, _) = new_map(area.world(), 0, 0, CHUNK_PIXEL_SCALE);
    area.update(&data);
    let holder = area
        .world()
        .chunk_map
        .chunks
        .read_sync(&MISSING, |_, holder| Arc::clone(holder))
        .expect("the loaded chunks around it give it a holder");
    // Generation pins the chunks it works on in the same way.
    let loading = holder.add_save_dependency();

    for _ in 0..2 * (MAP_UPDATE_TIMEOUT + 1) {
        area.tick();
    }
    assert_eq!(
        area.ticket_types_at(MISSING),
        [&MAP_UPDATE],
        "the request does not run out while the chunk loads"
    );

    drop(loading);
    area.settle(|| area.loaded(MISSING));
    for _ in 0..=MAP_UPDATE_TIMEOUT {
        area.tick();
    }
    assert!(
        area.ticket_types_at(MISSING).is_empty(),
        "the ticket ran out"
    );
    assert!(!area.loaded(MISSING));
    area.stop();
}

#[test]
fn a_chunk_ready_at_once_is_kept_until_its_column_comes_back() {
    let mut area = Area::new("map_load_instant", &[MISSING]);
    let own_hold =
        area.world()
            .chunk_map
            .request_chunk(MISSING, ChunkStatus::Full, ChunkTicketKind::Command);
    area.settle(|| own_hold.poll() == ChunkRequestState::Ready);
    let (_, data, _) = new_map(area.world(), 0, 0, CHUNK_PIXEL_SCALE);
    for _ in 0..SCAN_PERIOD {
        area.update(&data);
    }
    let painted = pixel(&data.lock(), MISSING_PIXEL);
    assert_ne!(painted, 0);
    area.floor(MISSING, vanilla_blocks::GRASS_BLOCK.default_state());
    // Its loaded neighbors keep it, with its blocks, just below Full.
    drop(own_hold);
    area.settle(|| !area.loaded(MISSING));

    let (column, _) = MISSING_PIXEL;
    let request_step = SCAN_PERIOD + column;
    for _ in SCAN_PERIOD + 1..=request_step {
        area.update(&data);
    }
    assert_eq!(area.ticket_types_at(MISSING), [&MAP_UPDATE]);
    assert_eq!(
        pixel(&data.lock(), MISSING_PIXEL),
        painted,
        "an unloaded chunk's pixel keeps its color"
    );

    // The chunk is Full from the next tick, so its ticket ages on every tick until then.
    for step in request_step + 1..=request_step + SCAN_PERIOD {
        area.tick();
        area.update(&data);
        if step < request_step + SCAN_PERIOD {
            assert_eq!(pixel(&data.lock(), MISSING_PIXEL), painted, "step {step}");
        }
    }
    assert_eq!(pixel(&data.lock(), MISSING_PIXEL), raised_grass());
    area.stop();
}

#[test]
fn loaded_chunks_are_painted_without_requests() {
    let area = Area::new("map_load_none", &[]);
    let (_, data, _) = new_map(area.world(), 0, 0, 0);
    let generation = area.timed_generation();

    for _ in 0..SCAN_PERIOD {
        area.update(&data);
    }

    assert_eq!(area.timed_generation(), generation, "nothing was requested");
    assert!(
        data.lock().colors().iter().all(|&color| color != 0),
        "the whole map is painted"
    );
    area.stop();
}

#[test]
fn each_missing_chunk_is_requested_once_per_column_visit() {
    // Two chunks down the same columns, past the Full chunks of the player's view.
    let missing = [ChunkPos::new(5, 0), ChunkPos::new(5, 1)];
    let area = Area::new("map_load_once", &missing);
    // Centered on block 128, so the scan around the player covers chunks 4 to 7 east.
    let (_, data, _) = new_map(area.world(), 128, 0, 0);
    let generation = area.timed_generation();

    area.update(&data);

    // A fresh map changes in every column, which carries the first update through all
    // the columns after its phase, so each column over the chunks is visited once.
    assert_eq!(
        area.timed_generation() - generation,
        missing.len() as u64 * CHUNK_WIDTH as u64,
        "one request per chunk per column visit, not per pixel"
    );
    for pos in missing {
        assert_eq!(area.ticket_types_at(pos), [&MAP_UPDATE], "{pos:?}");
    }
    area.stop();
}
