//! Spawn passes: pack spawning, the distance rules and the spawn position checks.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::MobCategory;
use steel_registry::mob_spawn_settings::SpawnerData;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_dimension_types, vanilla_entities};
use steel_utils::random::RandomSource;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::value_providers::IntProvider;
use steel_utils::{BlockPos, ChunkPos, Identifier};

use super::{
    FLOOR_Y, add_player, fill_floor, fill_layer, init, insert_entity_ticking_chunk, loaded_world,
    stone,
};
use crate::entity::{Entity as _, SharedEntity};
use crate::level_data::RespawnData;
use crate::test_support::{
    TestWorld, fresh_test_world_with_dimension_type, insert_ready_full_chunk_with_biome,
};
use crate::world::World;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

/// Seeds tried per test, enough for every outcome to show up.
const SEEDS: u64 = 64;
/// Most mobs one plains spawn pass places: vanilla `AbstractHorse.getMaxSpawnClusterSize`,
/// above the default of four.
const MAX_CLUSTER_SIZE: usize = 6;
/// Pack steps move at most this far per axis, for at most four steps.
const MAX_PACK_REACH: i32 = 5 * 4;
const MIN_SPAWN_DISTANCE: f64 = 24.0;
/// Odd multiplier spreading test seeds over the seed space.
const SEED_SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;
pub(super) const START: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

/// A legacy random for `seed`, spread out: consecutive legacy seeds start nearly alike.
pub(super) fn random(seed: u64) -> RandomSource {
    RandomSource::Legacy(LegacyRandom::from_seed(seed.wrapping_mul(SEED_SPREAD)))
}

/// Grass over the loaded chunks, with the world spawn far away.
pub(super) fn grass_world(key: &'static str) -> TestWorld {
    let fixture = loaded_world(key, &vanilla_biomes::PLAINS, 1);
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            fill_floor(
                world,
                ChunkPos::new(x, z),
                vanilla_blocks::GRASS_BLOCK.default_state(),
            );
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    fixture
}

pub(super) fn move_world_spawn(world: &Arc<World>, pos: BlockPos) {
    world.set_effective_respawn_data(RespawnData::of(world.key.clone(), pos, 0.0, 0.0));
}

pub(super) fn mobs_of(world: &World, category: MobCategory) -> Vec<SharedEntity> {
    world
        .entity_manager()
        .get_accessible_entities()
        .into_iter()
        .filter(|entity| entity.is_mob() && entity.entity_type().mob_category == category)
        .collect()
}

fn creature_pass(world: &Arc<World>, chunk: ChunkPos, start: BlockPos, seed: u64) -> usize {
    let before = mobs_of(world, MobCategory::Creature).len();
    NaturalSpawner::spawn_category_for_position(
        MobCategory::Creature,
        world,
        chunk,
        start,
        &mut Unconstrained,
        &mut random(seed),
    );
    mobs_of(world, MobCategory::Creature).len() - before
}

#[test]
fn creature_packs_spawn_on_plains_grass_around_the_start() {
    init();
    let fixture = grass_world("natural_spawner_packs");
    let world = &fixture.world;
    let player = add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);

    for seed in 0..SEEDS {
        let spawned = creature_pass(world, ChunkPos::new(0, 0), START, seed);
        assert!(spawned <= MAX_CLUSTER_SIZE, "seed {seed} spawned {spawned}");
    }

    let creatures = mobs_of(world, MobCategory::Creature);
    assert!(!creatures.is_empty(), "plains grass spawns creatures");
    for mob in &creatures {
        let entity_type = mob.entity_type();
        assert!(
            [
                &vanilla_entities::COW,
                &vanilla_entities::SHEEP,
                &vanilla_entities::PIG,
                &vanilla_entities::CHICKEN,
                &vanilla_entities::HORSE,
                &vanilla_entities::DONKEY
            ]
            .contains(&entity_type),
            "unexpected {}",
            entity_type.key
        );
        let position = mob.position();
        assert_eq!(
            position.y,
            f64::from(START.y()),
            "packs keep the start height"
        );
        assert!((position.x - 8.5).abs() <= f64::from(MAX_PACK_REACH));
        assert!((position.z - 8.5).abs() <= f64::from(MAX_PACK_REACH));
        assert!(position.distance(player.position()) > MIN_SPAWN_DISTANCE);
        assert_eq!(
            position.x - 0.5,
            (position.x - 0.5).floor(),
            "mobs stand on block centers"
        );
    }
}

#[test]
fn packs_keep_their_distance_from_players() {
    init();
    let fixture = grass_world("natural_spawner_player_distance");
    let world = &fixture.world;
    let player = add_player(world, DVec3::new(8.5, 64.0, 30.5), GameType::Survival);

    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }

    let creatures = mobs_of(world, MobCategory::Creature);
    assert!(!creatures.is_empty());
    for mob in &creatures {
        assert!(mob.position().distance_squared(player.position()) > MIN_SPAWN_DISTANCE.powi(2));
    }
}

#[test]
fn spectators_and_missing_players_stop_packs() {
    init();
    let fixture = grass_world("natural_spawner_no_players");
    let world = &fixture.world;
    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    assert!(
        mobs_of(world, MobCategory::Creature)
            .iter()
            .all(|mob| mob.entity_type() == &vanilla_entities::RABBIT),
        "no camel spawns"
    );
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Spectator);
    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    assert!(
        mobs_of(world, MobCategory::Creature)
            .iter()
            .all(|mob| mob.entity_type() == &vanilla_entities::RABBIT),
        "no camel spawns"
    );
}

#[test]
fn packs_keep_away_from_the_world_spawn_in_its_dimension_only() {
    init();
    let fixture = grass_world("natural_spawner_world_spawn");
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 100.5), GameType::Survival);
    move_world_spawn(world, START);

    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    let creatures = mobs_of(world, MobCategory::Creature);
    for mob in &creatures {
        assert!(!START.closer_to_center_than(mob.position(), MIN_SPAWN_DISTANCE));
    }

    // A world spawn in another dimension does not keep mobs away.
    world.set_effective_respawn_data(RespawnData::of(
        Identifier::vanilla_static("elsewhere"),
        START,
        0.0,
        0.0,
    ));
    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    assert!(
        mobs_of(world, MobCategory::Creature)
            .iter()
            .any(|mob| START.closer_to_center_than(mob.position(), MIN_SPAWN_DISTANCE))
    );
}

#[test]
fn packs_only_wander_into_chunks_whose_entities_tick() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "natural_spawner",
        "entity_ticking_neighbors",
        &vanilla_dimension_types::OVERWORLD,
    );
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            let pos = ChunkPos::new(x, z);
            if pos == ChunkPos::new(0, 0) {
                insert_entity_ticking_chunk(world, pos, &vanilla_biomes::PLAINS);
            } else {
                insert_ready_full_chunk_with_biome(world, pos, &vanilla_biomes::PLAINS);
            }
            fill_floor(world, pos, vanilla_blocks::GRASS_BLOCK.default_state());
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);

    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    let creatures = mobs_of(world, MobCategory::Creature);
    assert!(!creatures.is_empty());
    for mob in &creatures {
        assert_eq!(
            ChunkPos::from_entity_pos(mob.position()),
            ChunkPos::new(0, 0)
        );
    }
}

#[test]
fn a_start_inside_a_redstone_conductor_spawns_nothing() {
    init();
    let fixture = grass_world("natural_spawner_conductor_start");
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);
    // One stone block at the start; the packs would find grass all around it.
    assert!(world.set_block(START, stone(), UpdateFlags::UPDATE_CLIENTS));
    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    assert!(
        mobs_of(world, MobCategory::Creature)
            .iter()
            .all(|mob| mob.entity_type() == &vanilla_entities::RABBIT),
        "no camel spawns"
    );
}

/// Fills the floor-top layer of the loaded grass with `state`.
fn cover_grass(world: &Arc<World>, y: i32, state: steel_utils::BlockStateId) {
    for x in -1..=1 {
        for z in -1..=1 {
            fill_layer(world, ChunkPos::new(x, z), y, state);
        }
    }
}

#[test]
fn placement_rules_keep_mobs_out_of_blocks_that_prevent_spawning() {
    init();
    let fixture = grass_world("natural_spawner_rails");
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);
    // Rails let nothing spawn inside them, though the grass under them suits animals.
    cover_grass(world, FLOOR_Y + 1, vanilla_blocks::RAIL.default_state());
    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    assert!(
        mobs_of(world, MobCategory::Creature)
            .iter()
            .all(|mob| mob.entity_type() == &vanilla_entities::RABBIT),
        "no camel spawns"
    );
}

#[test]
fn spawn_boxes_must_be_clear_of_blocks() {
    init();
    let fixture = grass_world("natural_spawner_slab_ceiling");
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);
    // Bottom slabs a block above the grass leave room for mobs less than a block tall.
    cover_grass(world, FLOOR_Y + 2, vanilla_blocks::OAK_SLAB.default_state());
    for seed in 0..SEEDS {
        creature_pass(world, ChunkPos::new(0, 0), START, seed);
    }
    let creatures = mobs_of(world, MobCategory::Creature);
    assert!(!creatures.is_empty());
    for mob in &creatures {
        assert!(
            mob.entity_type().dimensions.height < 1.0,
            "{} does not fit under the slabs",
            mob.entity_type().key
        );
    }
}

#[test]
fn unimplemented_types_are_skipped() {
    init();
    // Plains monsters are mostly hostile mobs Steel has not implemented; of them only
    // zombie horses can spawn, so every pass places zombie horses or nothing.
    let fixture = grass_world("natural_spawner_unimplemented");
    let world = &fixture.world;
    add_player(world, DVec3::new(8.5, 64.0, 60.5), GameType::Survival);
    let zombie = SpawnerData {
        entity_type: &vanilla_entities::ZOMBIE,
        count: IntProvider::Constant(4),
    };
    assert!(NaturalSpawner::mobs_at(world, MobCategory::Monster, START).contains(&zombie));
    assert!(!NaturalSpawner::is_valid_spawn_position_for_type(
        world,
        MobCategory::Monster,
        &zombie,
        START,
        40.0 * 40.0,
        &mut random(0),
    ));
    for seed in 0..SEEDS {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Monster,
            world,
            ChunkPos::new(0, 0),
            START,
            &mut Unconstrained,
            &mut random(seed),
        );
    }
    assert!(
        mobs_of(world, MobCategory::Monster)
            .iter()
            .all(|mob| mob.entity_type() == &vanilla_entities::ZOMBIE_HORSE),
        "only zombie horses spawn"
    );
}

#[test]
fn monsters_that_cannot_spawn_far_need_a_player_within_despawn_range() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "natural_spawner",
        "far_monsters",
        &vanilla_dimension_types::THE_NETHER,
    );
    let world = &fixture.world;
    insert_entity_ticking_chunk(world, ChunkPos::new(0, 0), &vanilla_biomes::NETHER_WASTES);
    fill_floor(
        world,
        ChunkPos::new(0, 0),
        vanilla_blocks::NETHERRACK.default_state(),
    );
    let Some(magma_cube) = NaturalSpawner::mobs_at(world, MobCategory::Monster, START)
        .entries()
        .iter()
        .find(|entry| entry.data.entity_type == &vanilla_entities::MAGMA_CUBE)
        .map(|entry| entry.data.clone())
    else {
        panic!("nether wastes offer magma cubes");
    };

    let near = 100.0_f64.powi(2);
    let far = 129.0_f64.powi(2);
    assert!(NaturalSpawner::is_valid_spawn_position_for_type(
        world,
        MobCategory::Monster,
        &magma_cube,
        START,
        near,
        &mut random(0),
    ));
    assert!(!NaturalSpawner::is_valid_spawn_position_for_type(
        world,
        MobCategory::Monster,
        &magma_cube,
        START,
        far,
        &mut random(0),
    ));
    // An entry the position does not offer is refused.
    let other_count = SpawnerData {
        count: IntProvider::Constant(9),
        ..magma_cube
    };
    assert!(!NaturalSpawner::is_valid_spawn_position_for_type(
        world,
        MobCategory::Monster,
        &other_count,
        START,
        near,
        &mut random(0),
    ));
}

#[test]
fn random_positions_stay_in_the_chunk_up_to_just_above_its_surface() {
    init();
    let fixture = grass_world("natural_spawner_random_pos");
    let world = &fixture.world;
    let mut random = random(7);
    let mut reached_top = false;
    for _ in 0..4096 {
        let pos = NaturalSpawner::get_random_pos_within(world, ChunkPos::new(-1, 0), &mut random);
        assert_eq!(ChunkPos::from_block_pos(pos), ChunkPos::new(-1, 0));
        assert!(pos.y() >= world.get_min_y());
        assert!(pos.y() <= FLOOR_Y + 1, "{pos:?} is above the surface");
        reached_top |= pos.y() == FLOOR_Y + 1;
    }
    assert!(reached_top);
}

#[test]
fn rivers_rarely_offer_water_ambient_mobs() {
    init();
    let river = loaded_world("natural_spawner_river", &vanilla_biomes::RIVER, 0);
    let ocean = loaded_world("natural_spawner_ocean", &vanilla_biomes::WARM_OCEAN, 0);
    let mut picks = 0;
    // One stream: the first draws of consecutive legacy seeds are nearly equal.
    let mut random = random(11);
    for _ in 0..1000 {
        if NaturalSpawner::get_random_spawn_mob_at(
            &river.world,
            MobCategory::WaterAmbient,
            &mut random,
            START,
        )
        .is_some()
        {
            picks += 1;
        }
        assert!(
            NaturalSpawner::get_random_spawn_mob_at(
                &ocean.world,
                MobCategory::WaterAmbient,
                &mut random,
                START
            )
            .is_some()
        );
    }
    // Vanilla keeps 2% of the picks.
    assert!((1..60).contains(&picks), "{picks} river picks");
}
