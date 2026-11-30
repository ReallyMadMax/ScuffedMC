//! Vanilla `CatSpawner`: strays move into villages, and a black cat into every swamp hut.

use std::sync::Arc;

use glam::IVec3;
use steel_registry::structure::TerrainAdjustment;
use steel_registry::vanilla_game_rules::SPAWN_MOBS;
use steel_registry::{
    RegistryEntry as _, vanilla_biomes, vanilla_cat_variants, vanilla_entities, vanilla_poi_types,
};
use steel_utils::{BlockPos, BoundingBox, ChunkPos, Downcast as _, Identifier, WorldAabb};
use steel_worldgen::structure::{StructurePiece, StructureStart};

use super::{FLOOR_Y, cat, meadow, on_floor, spawn_player};
use crate::chunk::status::ChunkStatus;
use crate::entity::entities::CatEntity;
use crate::entity::{Mob, RemovalReason, SharedEntity};
use crate::test_support::{legacy_random, tick_test_world};
use crate::world::World;
use crate::world::custom_spawner::CatSpawner;

/// Vanilla `CatSpawner.TICK_DELAY`.
const TICK_DELAY: usize = 1200;
/// Spawn attempts tried per test, each from a fresh spawner and seed.
const ATTEMPTS: u64 = 32;

fn cats(world: &World) -> Vec<SharedEntity> {
    let area = WorldAabb::single(BlockPos::new(0, FLOOR_Y, 0).0).inflate(64.0);
    world.get_entities_in_aabb_matching(&area, |entity| {
        entity.entity_type() == &vanilla_entities::CAT
    })
}

fn remove_cats(world: &World) {
    for cat in cats(world) {
        cat.set_removed(RemovalReason::Discarded);
    }
}

/// Five claimed beds at the middle of the meadow: a village there.
fn found_village(world: &World) {
    let home = &vanilla_poi_types::HOME;
    let mut storage = world.poi_storage.lock();
    for z in 0..5 {
        let bed = BlockPos::new(0, FLOOR_Y + 1, z);
        storage.add(bed, home.id(), home.ticket_count);
        assert!(storage.reserve_ticket(bed));
    }
}

/// A swamp hut whose one piece spans the meadow's middle, origin included.
fn build_swamp_hut(world: &World) {
    let id = Identifier::vanilla_static("swamp_hut");
    let piece = StructurePiece::non_jigsaw(
        Identifier::vanilla_static("swamp_hut_piece"),
        BoundingBox::new(
            IVec3::new(-40, FLOOR_Y - 70, -40),
            IVec3::new(40, FLOOR_Y + 8, 40),
        ),
        0,
        None,
    );
    let start_chunk = ChunkPos::new(0, 0);
    let holder = |pos: ChunkPos| {
        world
            .chunk_map
            .chunks
            .read_sync(&pos, |_, holder| Arc::clone(holder))
            .expect("the test chunk is loaded")
    };
    let start_holder = holder(start_chunk);
    let Some(chunk) = start_holder.try_chunk(ChunkStatus::StructureStarts) else {
        panic!("the start chunk has structure starts");
    };
    chunk.structure_starts_mut().insert(
        id.clone(),
        StructureStart::new(
            id.clone(),
            start_chunk,
            vec![piece],
            TerrainAdjustment::None,
        ),
    );
    for x in -3..=2 {
        for z in -3..=2 {
            let referencing = holder(ChunkPos::new(x, z));
            let Some(chunk) = referencing.try_chunk(ChunkStatus::StructureReferences) else {
                panic!("the referencing chunk has structure references");
            };
            chunk
                .structure_references_mut()
                .entry(id.clone())
                .or_default()
                .insert(start_chunk);
        }
    }
}

#[test]
fn a_stray_cat_moves_into_a_village_of_more_than_four_homes() {
    let fixture = meadow("cat_spawner_village", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let _player = spawn_player(world, "Villager", on_floor(0, 0));
    found_village(world);

    for seed in 0..ATTEMPTS {
        CatSpawner::new().tick_with_random(world, &mut legacy_random(seed));
        let spawned = cats(world);
        assert_eq!(spawned.len(), 1, "seed {seed}");
        let cat = &spawned[0];
        assert!(
            cat.position().distance(on_floor(0, 0)) < 48.0,
            "seed {seed}: the cat spawned near the player at {}",
            cat.position()
        );
        assert!(
            !cat.as_mob().is_some_and(Mob::is_persistence_required),
            "village strays may wander off"
        );
        remove_cats(world);
    }
}

#[test]
fn a_village_with_five_cats_or_too_few_homes_gets_no_stray() {
    let fixture = meadow("cat_spawner_village_full", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let _player = spawn_player(world, "Villager", on_floor(0, 0));
    for seed in 0..ATTEMPTS {
        CatSpawner::new().tick_with_random(world, &mut legacy_random(seed));
    }
    assert!(cats(world).is_empty(), "no village, no strays");

    found_village(world);
    for x in 0..5 {
        let _ = cat(world, on_floor(x, 2));
    }
    for seed in 0..ATTEMPTS {
        CatSpawner::new().tick_with_random(world, &mut legacy_random(seed));
    }
    assert_eq!(cats(world).len(), 5);
}

#[test]
fn the_spawner_tries_once_every_minute() {
    let fixture = meadow("cat_spawner_delay", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let _player = spawn_player(world, "Villager", on_floor(0, 0));
    found_village(world);
    let mut spawner = CatSpawner::new();

    spawner.tick_with_random(world, &mut legacy_random(0));
    assert_eq!(cats(world).len(), 1);
    remove_cats(world);
    for tick in 1..TICK_DELAY {
        spawner.tick_with_random(world, &mut legacy_random(tick as u64));
        assert!(cats(world).is_empty(), "tick {tick} waits");
    }
    spawner.tick_with_random(world, &mut legacy_random(0));
    assert_eq!(cats(world).len(), 1);
}

#[test]
fn a_swamp_hut_gets_a_persistent_cat_black_by_the_huts_condition_but_not_a_second_nearby() {
    let fixture = meadow("cat_spawner_hut", &vanilla_biomes::SWAMP);
    let world = &fixture.world;
    let _player = spawn_player(world, "Witch", on_floor(0, 0));
    build_swamp_hut(world);

    CatSpawner::new().tick_with_random(world, &mut legacy_random(0));
    let spawned = cats(world);
    assert_eq!(spawned.len(), 1);
    let cat = spawned[0]
        .downcast_ref::<CatEntity>()
        .unwrap_or_else(|| panic!("a cat spawns as a cat"));
    assert!(cat.is_persistence_required());
    assert_eq!(cat.variant().key, vanilla_cat_variants::ALL_BLACK.key);

    CatSpawner::new().tick_with_random(world, &mut legacy_random(0));
    assert_eq!(cats(world).len(), 1, "the same spot already has its cat");
}

#[test]
fn the_overworld_tick_runs_the_cat_spawner_while_mobs_spawn() {
    let fixture = meadow("cat_spawner_world_tick", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let _player = spawn_player(world, "Villager", on_floor(0, 0));
    found_village(world);
    assert!(world.set_game_rule(&SPAWN_MOBS, false));

    tick_test_world(world, 1, true);
    assert!(cats(world).is_empty(), "no spawning, no cats");

    assert!(world.set_game_rule(&SPAWN_MOBS, true));
    tick_test_world(world, 2, true);
    assert_eq!(cats(world).len(), 1);
}

#[test]
fn a_village_of_four_homes_is_too_small_for_a_stray() {
    let fixture = meadow("cat_spawner_small_village", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let _player = spawn_player(world, "Villager", on_floor(0, 0));
    found_village(world);
    world
        .poi_storage
        .lock()
        .remove(BlockPos::new(0, FLOOR_Y + 1, 0));

    for seed in 0..ATTEMPTS {
        CatSpawner::new().tick_with_random(world, &mut legacy_random(seed));
    }
    assert!(cats(world).is_empty());
}
