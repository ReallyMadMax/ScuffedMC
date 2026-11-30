//! Global and per-player mob caps, the category filter and the spawn potential.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::MobCategory;
use steel_registry::{vanilla_biomes, vanilla_entities};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, ChunkPos};

use super::{StandInMob, add_entity, add_player, loaded_world, on_floor};
use crate::world::World;
use crate::world::natural_spawner::{NaturalSpawner, SpawnCallbacks as _, SpawnState};

/// Far enough apart that the two players' spawn squares do not overlap.
const FAR_CHUNK_X: i32 = 40;

fn far_player_position() -> DVec3 {
    DVec3::new(f64::from(FAR_CHUNK_X * 16 + 8), 64.0, 8.0)
}

fn add_cows(world: &Arc<World>, count: i32) {
    for i in 0..count {
        add_entity(world, &vanilla_entities::COW, on_floor(i - 8, 3));
    }
}

#[test]
fn the_global_cap_scales_with_the_players_spawn_chunks() {
    let fixture = loaded_world("natural_spawner_global_cap", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Survival);
    add_cows(world, 9);

    let mut state = SpawnState::default();
    state.create(world);
    assert_eq!(state.spawnable_chunk_count(), 289);
    assert_eq!(
        state.mob_category_counts()[MobCategory::Creature.index()],
        9
    );
    assert!(state.can_spawn_for_category_global(MobCategory::Creature));

    add_cows(world, 1);
    state.create(world);
    assert!(!state.can_spawn_for_category_global(MobCategory::Creature));

    // A second player doubles the spawnable chunks, and so the cap.
    add_player(world, far_player_position(), GameType::Survival);
    state.create(world);
    assert_eq!(state.spawnable_chunk_count(), 2 * 289);
    assert!(state.can_spawn_for_category_global(MobCategory::Creature));
}

#[test]
fn persistent_and_misc_entities_are_not_counted() {
    let fixture = loaded_world("natural_spawner_uncounted", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Survival);
    let persistent = add_entity(world, &vanilla_entities::COW, on_floor(2, 2));
    let Some(persistent) = persistent.as_mob() else {
        panic!("a cow is a mob");
    };
    persistent.set_persistence_required();
    add_entity(world, &vanilla_entities::COW, on_floor(4, 4));
    add_entity(world, &vanilla_entities::SNOWBALL, on_floor(6, 6));

    let mut state = SpawnState::default();
    state.create(world);

    assert_eq!(
        state.mob_category_counts()[MobCategory::Creature.index()],
        1
    );
    assert_eq!(state.mob_category_counts()[MobCategory::Misc.index()], 0);
}

#[test]
fn the_local_cap_counts_mobs_per_nearby_player() {
    let fixture = loaded_world("natural_spawner_local_cap", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Survival);
    add_player(world, far_player_position(), GameType::Survival);
    add_cows(world, 10);

    let mut state = SpawnState::default();
    state.create(world);

    assert!(state.can_spawn_for_category_global(MobCategory::Creature));
    assert!(!state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(0, 0)));
    assert!(state.can_spawn_for_category_local(MobCategory::Monster, ChunkPos::new(0, 0)));
    assert!(
        state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(FAR_CHUNK_X, 0))
    );
    // No player is close to a chunk between them.
    assert!(
        !state
            .can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(FAR_CHUNK_X / 2, 0))
    );
}

#[test]
fn spectators_widen_the_global_cap_but_have_no_local_cap() {
    let fixture = loaded_world("natural_spawner_spectator_caps", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Spectator);

    let mut state = SpawnState::default();
    state.create(world);

    assert_eq!(state.spawnable_chunk_count(), 289);
    assert!(state.can_spawn_for_category_global(MobCategory::Creature));
    assert!(!state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(0, 0)));
}

#[test]
fn filtered_categories_drop_enemies_persistent_and_capped_categories() {
    let fixture = loaded_world("natural_spawner_filtered", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Survival);

    let mut state = SpawnState::default();
    state.create(world);
    let all = NaturalSpawner::get_filtered_spawning_categories(&state, true, true);
    assert_eq!(
        all.as_slice(),
        &[
            MobCategory::Monster,
            MobCategory::Creature,
            MobCategory::Ambient,
            MobCategory::Axolotls,
            MobCategory::UndergroundWaterCreature,
            MobCategory::WaterCreature,
            MobCategory::WaterAmbient,
        ]
    );

    let friendly = NaturalSpawner::get_filtered_spawning_categories(&state, false, true);
    assert!(!friendly.contains(&MobCategory::Monster));
    assert!(friendly.contains(&MobCategory::Creature));

    let transient = NaturalSpawner::get_filtered_spawning_categories(&state, true, false);
    assert!(!transient.contains(&MobCategory::Creature));
    assert!(transient.contains(&MobCategory::Monster));

    add_cows(world, 10);
    state.create(world);
    let capped = NaturalSpawner::get_filtered_spawning_categories(&state, true, true);
    assert!(!capped.contains(&MobCategory::Creature));
    assert!(capped.contains(&MobCategory::Ambient));
}

#[test]
fn spawn_costs_keep_charged_mobs_apart() {
    // Soul sand valley charges skeletons 0.7 within an energy budget of 0.15.
    let fixture = loaded_world(
        "natural_spawner_potential",
        &vanilla_biomes::SOUL_SAND_VALLEY,
        1,
    );
    let world = &fixture.world;
    add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Survival);
    StandInMob::add(world, &vanilla_entities::SKELETON, on_floor(0, 0));

    let mut state = SpawnState::default();
    state.create(world);
    let skeleton = &vanilla_entities::SKELETON;
    let floor = BlockPos::containing(0.5, f64::from(super::FLOOR_Y + 1), 0.5);

    // 0.7 * 0.7 / 3 exceeds the budget; at 4 blocks it fits.
    assert!(!state.can_spawn(world, skeleton, floor.offset(3, 0, 0)));
    assert!(state.can_spawn(world, skeleton, floor.offset(4, 0, 0)));
    // Types without a cost always fit.
    assert!(state.can_spawn(world, &vanilla_entities::COW, floor.offset(1, 0, 0)));

    // A spawn charges the field where it lands.
    let spawned = StandInMob::detached(skeleton, on_floor(12, 0));
    state.after_spawn(world, &spawned);
    assert!(!state.can_spawn(world, skeleton, floor.offset(9, 0, 0)));
    assert_eq!(state.mob_category_counts()[MobCategory::Monster.index()], 2);
}

#[test]
fn mobs_outside_full_chunks_are_not_counted() {
    let fixture = loaded_world("natural_spawner_unloaded_mobs", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 8.5), GameType::Survival);
    add_entity(world, &vanilla_entities::COW, on_floor(2, 2));
    add_entity(world, &vanilla_entities::COW, on_floor(18, 2));
    // The second cow's chunk drops out of the chunk map while its entities stay indexed.
    assert!(
        world
            .chunk_map
            .chunks
            .remove_sync(&ChunkPos::new(1, 0))
            .is_some()
    );

    let mut state = SpawnState::default();
    state.create(world);
    assert_eq!(
        state.mob_category_counts()[MobCategory::Creature.index()],
        1
    );
}

#[test]
fn spawns_count_toward_the_local_cap() {
    let fixture = loaded_world(
        "natural_spawner_local_after_spawn",
        &vanilla_biomes::PLAINS,
        1,
    );
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 8.5), GameType::Survival);
    add_player(world, far_player_position(), GameType::Survival);

    let mut state = SpawnState::default();
    state.create(world);
    for i in 0..MobCategory::Creature.max_instances_per_chunk() {
        let cow = StandInMob::detached(&vanilla_entities::COW, on_floor(i, 4));
        state.after_spawn(world, &cow);
    }
    // Two players double the global cap; the local cap near the first is full.
    assert!(state.can_spawn_for_category_global(MobCategory::Creature));
    assert!(!state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(0, 0)));
}

#[test]
fn local_caps_reach_128_blocks_of_a_tracked_player() {
    let fixture = loaded_world("natural_spawner_local_reach", &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    let player = add_player(world, DVec3::new(8.0, 64.0, 8.0), GameType::Survival);

    let mut state = SpawnState::default();
    state.create(world);
    // Chunk (7, 0)'s center is 112 blocks away; chunk (8, 8)'s, in the spawn square's corner,
    // is 181.
    assert!(state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(7, 0)));
    assert!(!state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(8, 8)));
    assert!(
        state
            .players()
            .any_player_close_enough_for_spawning(ChunkPos::new(7, 0))
    );
    assert!(
        !state
            .players()
            .any_player_close_enough_for_spawning(ChunkPos::new(8, 8))
    );

    // A player the chunk map does not track has no spawn chunks and no local cap.
    *player.last_tracking_view.lock() = None;
    state.create(world);
    assert_eq!(state.spawnable_chunk_count(), 0);
    assert!(!state.can_spawn_for_category_local(MobCategory::Creature, ChunkPos::new(0, 0)));
}
