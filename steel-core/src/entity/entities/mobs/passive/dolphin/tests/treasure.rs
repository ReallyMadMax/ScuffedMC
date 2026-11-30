//! Fed dolphins look for the nearest treasure structure and lead the way.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use glam::IVec3;
use steel_registry::structure::TerrainAdjustment;
use steel_registry::{vanilla_biomes, vanilla_blocks};
use steel_utils::{BlockPos, BoundingBox, ChunkPos, Identifier};
use steel_worldgen::structure::{StructurePiece, StructureStart};

use super::super::DolphinEntity;
use super::{IN_WATER, dolphin, pool, tick};
use crate::chunk::status::ChunkStatus;
use crate::entity::Entity as _;
use crate::test_support::{
    fresh_flat_test_world_with_structures, insert_ready_full_chunk, tick_test_world,
};
use crate::world::World;
use crate::worldgen::generator::ChunkGenerator as _;
use crate::worldgen::structure::StructureLocateCandidate;

/// Ticks a fed dolphin may take to settle its search.
const SEARCH_TICKS: u64 = 600;
/// Real time between ticks, for the chunk map to take the search's tickets.
const TICK_PAUSE: Duration = Duration::from_millis(5);
/// Load and simulation distance of the ocean world; nothing here is generated.
const DISTANCE: u8 = 2;
/// The dolphin's pool in chunk (0, 0).
const POOL_FLOOR_Y: i32 = 50;
const POOL_TOP_Y: i32 = 62;

/// The shipwrecks set's candidates in `origin`'s placement cell and the ring of cells around
/// it, in vanilla's scan order.
fn shipwreck_candidates(world: &World, origin: BlockPos) -> Vec<StructureLocateCandidate> {
    let structures = [
        Identifier::vanilla_static("shipwreck"),
        Identifier::vanilla_static("shipwreck_beached"),
    ];
    let Some(plan) = world
        .chunk_map
        .world_gen_context
        .generator
        .structure_generator()
        .and_then(|generator| generator.locate_plan_for_structures(&structures))
    else {
        panic!("the world places shipwrecks");
    };
    let mut candidates = plan.random_spread_candidates_at_radius(origin, 0);
    candidates.extend(plan.random_spread_candidates_at_radius(origin, 1));
    candidates
}

/// Loads `chunk` with a shipwreck start in it.
///
/// Steel's superflat chunks only generate structures that fit plains, which shipwrecks do
/// not.
fn add_shipwreck(world: &Arc<World>, chunk: ChunkPos) {
    let shipwreck = Identifier::vanilla_static("shipwreck");
    let holder = insert_ready_full_chunk(world, chunk);
    let Some(chunk_access) = holder.try_chunk(ChunkStatus::StructureStarts) else {
        panic!("the shipwreck chunk has structure starts");
    };
    let min = IVec3::new(chunk.0.x * 16, world.get_min_y(), chunk.0.y * 16);
    let piece = StructurePiece::non_jigsaw(
        Identifier::vanilla_static("shipwreck_piece"),
        BoundingBox::new(min, min + IVec3::new(15, 8, 15)),
        0,
        None,
    );
    chunk_access.structure_starts_mut().insert(
        shipwreck.clone(),
        StructureStart::new(shipwreck, chunk, vec![piece], TerrainAdjustment::None),
    );
}

/// Ticks the dolphin and lets the chunk map take the search's chunk tickets.
fn tick_with_world(world: &Arc<World>, dolphin: &Arc<DolphinEntity>, ticks: &mut u64) {
    tick(world, dolphin);
    tick_test_world(world, *ticks, true);
    *ticks += 1;
    thread::sleep(TICK_PAUSE);
}

#[test]
fn a_fed_dolphin_leads_the_way_to_a_shipwreck_and_stops_once_there() {
    super::init();
    let fixture = fresh_flat_test_world_with_structures(
        "dolphin_treasure",
        DISTANCE,
        vec![vanilla_blocks::BEDROCK.default_state()],
        &vanilla_biomes::WARM_OCEAN,
        &[Identifier::vanilla_static("shipwrecks")],
    );
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            for y in POOL_FLOOR_Y + 1..=POOL_TOP_Y {
                super::set(world, BlockPos::new(x, y, z), &vanilla_blocks::WATER);
            }
        }
    }
    let start = IN_WATER;
    // Every candidate chunk is loaded up front, so the search generates nothing. The
    // shipwreck sits in the ring around the origin's cell, which the scan reaches second.
    let candidates = shipwreck_candidates(world, BlockPos::containing(start.x, start.y, start.z));
    let [origin_cell, shipwreck_cell, ring @ ..] = candidates.as_slice() else {
        panic!("the origin's cell and the ring around it hold candidates");
    };
    for candidate in ring {
        insert_ready_full_chunk(world, candidate.chunk_pos);
    }
    insert_ready_full_chunk(world, origin_cell.chunk_pos);
    add_shipwreck(world, shipwreck_cell.chunk_pos);
    let dolphin = dolphin(world, start);
    dolphin.set_got_fish(true);

    let mut ticks = 0;
    while dolphin.treasure_pos().is_none() {
        tick_with_world(world, &dolphin, &mut ticks);
        assert!(
            dolphin.got_fish(),
            "the dolphin gave up before finding the shipwreck"
        );
        assert!(ticks < SEARCH_TICKS, "the search never finished");
    }

    assert_eq!(dolphin.treasure_pos(), Some(shipwreck_cell.locate_pos));
    assert!(
        dolphin.got_fish(),
        "the dolphin leads on while the shipwreck is far"
    );

    // Once there, the dolphin is done showing off.
    dolphin.state.lock().treasure_pos = Some(dolphin.block_position());
    while dolphin.got_fish() {
        tick_with_world(world, &dolphin, &mut ticks);
        assert!(
            ticks < SEARCH_TICKS * 2,
            "the dolphin never noticed it arrived"
        );
    }
}

#[test]
fn a_fed_dolphin_with_no_treasure_to_find_forgets_the_fish() {
    let fixture = pool("dolphin_no_treasure");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.set_got_fish(true);

    for _ in 0..10 {
        tick(world, &dolphin);
        if !dolphin.got_fish() {
            break;
        }
    }

    assert!(
        !dolphin.got_fish(),
        "a world without structures has no treasure"
    );
    assert!(dolphin.treasure_pos().is_none());
}
