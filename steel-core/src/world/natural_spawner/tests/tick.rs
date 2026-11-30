//! The per-tick spawning pass: game rules, peaceful, the persistent cadence and which chunks
//! spawn.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::dimension_type::DimensionTypeRef;
use steel_registry::entity_type::MobCategory;
use steel_registry::{
    vanilla_biomes, vanilla_blocks, vanilla_dimension_types, vanilla_entities, vanilla_game_rules,
};
use steel_utils::types::{Difficulty, GameType};
use steel_utils::{BlockPos, BlockStateId, ChunkPos};

use super::packs::{mobs_of, move_world_spawn};
use super::{add_player, fill_layer, init, insert_entity_ticking_chunk};
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world_with_dimension_type,
    insert_ready_full_chunk_with_biome,
};
use crate::world::World;

/// Spawning ticks per check; enough for a low floor to spawn something.
const TICKS: usize = 40;
/// A tick that is not a multiple of vanilla's 400-tick persistent cadence.
const TRANSIENT_TICK: i64 = 401;
/// The next persistent tick after [`TRANSIENT_TICK`].
const PERSISTENT_TICK: i64 = 800;

/// The floor one block above the world bottom, so most spawn attempts start on it.
fn low_floor_y(world: &World) -> i32 {
    world.get_min_y() + 1
}

/// Entity-ticking chunks around chunk (0, 0) with a `floor` one above the world bottom, a
/// survival player nearby and the world spawn far away.
fn low_floor_world(
    key: &'static str,
    dimension_type: DimensionTypeRef,
    biome: BiomeRef,
    floor: BlockStateId,
) -> TestWorld {
    init();
    let fixture = fresh_test_world_with_dimension_type("natural_spawner", key, dimension_type);
    let world = &fixture.world;
    for x in -2..=2_i32 {
        for z in -2..=2_i32 {
            let pos = ChunkPos::new(x, z);
            if x.abs().max(z.abs()) == 2 {
                // Biome zoom samples a neighbour chunk near the edge, so the border
                // carries the biome too without spawning anything itself.
                insert_ready_full_chunk_with_biome(world, pos, biome);
                continue;
            }
            insert_entity_ticking_chunk(world, pos, biome);
            fill_layer(world, pos, low_floor_y(world), floor);
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    let player_y = f64::from(low_floor_y(world) + 1);
    add_player(world, DVec3::new(8.5, player_y, 40.5), GameType::Survival);
    fixture
}

fn plains(key: &'static str) -> TestWorld {
    init();
    low_floor_world(
        key,
        &vanilla_dimension_types::OVERWORLD,
        &vanilla_biomes::PLAINS,
        vanilla_blocks::GRASS_BLOCK.default_state(),
    )
}

fn basalt_deltas(key: &'static str) -> TestWorld {
    init();
    low_floor_world(
        key,
        &vanilla_dimension_types::THE_NETHER,
        &vanilla_biomes::BASALT_DELTAS,
        vanilla_blocks::BASALT.default_state(),
    )
}

fn tick_spawning(world: &Arc<World>) {
    for _ in 0..TICKS {
        world.chunk_map.tick_spawning_chunks(world);
    }
}

#[test]
#[expect(clippy::float_cmp, reason = "spawns stand exactly on the floor")]
fn creatures_only_spawn_on_persistent_ticks() {
    let fixture = plains("tick_persistent");
    let world = &fixture.world;

    advance_test_game_time_to(world, TRANSIENT_TICK);
    tick_spawning(world);
    assert!(mobs_of(world, MobCategory::Creature).is_empty());

    advance_test_game_time_to(world, PERSISTENT_TICK);
    tick_spawning(world);
    let creatures = mobs_of(world, MobCategory::Creature);
    assert!(!creatures.is_empty());
    let floor_top = f64::from(low_floor_y(world) + 1);
    assert!(creatures.iter().all(|mob| mob.position().y == floor_top));
}

#[test]
fn the_global_cap_bounds_each_tick() {
    let fixture = plains("tick_global_cap");
    let world = &fixture.world;
    advance_test_game_time_to(world, PERSISTENT_TICK);
    for _ in 0..TICKS {
        let before = mobs_of(world, MobCategory::Creature).len();
        world.chunk_map.tick_spawning_chunks(world);
        // One player gives a creature cap of 10, checked when the tick starts.
        if before >= 10 {
            assert_eq!(mobs_of(world, MobCategory::Creature).len(), before);
        }
    }
    assert!(mobs_of(world, MobCategory::Creature).len() >= 10);
}

#[test]
fn the_spawn_mobs_rule_stops_natural_spawning() {
    let fixture = plains("tick_spawn_mobs");
    let world = &fixture.world;
    advance_test_game_time_to(world, PERSISTENT_TICK);
    assert!(world.set_game_rule(&vanilla_game_rules::SPAWN_MOBS, false));
    tick_spawning(world);
    assert!(mobs_of(world, MobCategory::Creature).is_empty());

    // Spawning chunks still age.
    let inhabited = world
        .chunk_map
        .with_full_chunk(ChunkPos::new(0, 0), |chunk| chunk.common().inhabited_time());
    assert_eq!(inhabited, Some(TICKS as i64));
}

#[test]
fn monsters_follow_the_spawn_monsters_rule_and_peaceful() {
    let fixture = basalt_deltas("tick_monsters");
    let world = &fixture.world;
    advance_test_game_time_to(world, TRANSIENT_TICK);

    assert!(world.set_game_rule(&vanilla_game_rules::SPAWN_MONSTERS, false));
    assert!(!world.spawn_enemies());
    tick_spawning(world);
    assert!(mobs_of(world, MobCategory::Monster).is_empty());

    world.set_difficulty(Difficulty::Peaceful);
    assert!(world.set_game_rule(&vanilla_game_rules::SPAWN_MONSTERS, true));
    assert!(world.spawn_enemies());
    tick_spawning(world);
    assert!(
        mobs_of(world, MobCategory::Monster).is_empty(),
        "magma cubes and ghasts are not allowed in peaceful"
    );

    world.set_difficulty(Difficulty::Normal);
    tick_spawning(world);
    let monsters = mobs_of(world, MobCategory::Monster);
    assert!(!monsters.is_empty());
    assert!(monsters.iter().all(|mob| {
        mob.entity_type() == &vanilla_entities::MAGMA_CUBE
            || mob.entity_type() == &vanilla_entities::GHAST
    }));
}

#[test]
fn spawn_enemies_ignores_the_spawn_mobs_rule_like_vanilla() {
    let fixture = basalt_deltas("tick_spawn_enemies_flag");
    let world = &fixture.world;
    world.update_mob_spawning_flags();
    assert!(world.spawn_enemies());

    // Vanilla only refreshes the flag for `spawn_monsters` and difficulty changes.
    assert!(world.set_game_rule(&vanilla_game_rules::SPAWN_MOBS, false));
    assert!(world.spawn_enemies());
    world.set_difficulty(Difficulty::Hard);
    assert!(!world.spawn_enemies());
    assert!(world.set_game_rule(&vanilla_game_rules::SPAWN_MOBS, true));
    assert!(!world.spawn_enemies());
    world.update_mob_spawning_flags();
    assert!(world.spawn_enemies());
}

#[test]
fn only_entity_ticking_chunks_near_a_player_spawn() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "natural_spawner",
        "tick_eligible_chunks",
        &vanilla_dimension_types::OVERWORLD,
    );
    let world = &fixture.world;
    let grass = vanilla_blocks::GRASS_BLOCK.default_state();
    let floor_y = low_floor_y(world);
    // An entity-ticking chunk, a block-ticking one, and an entity-ticking one in the corner
    // of the player's spawn square but beyond 128 blocks of them.
    let ticking = ChunkPos::new(0, 0);
    let block_ticking = ChunkPos::new(3, 0);
    let far = ChunkPos::new(-5, 4);
    insert_entity_ticking_chunk(world, ticking, &vanilla_biomes::PLAINS);
    insert_ready_full_chunk_with_biome(world, block_ticking, &vanilla_biomes::PLAINS);
    insert_entity_ticking_chunk(world, far, &vanilla_biomes::PLAINS);
    for pos in [ticking, block_ticking, far] {
        fill_layer(world, pos, floor_y, grass);
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(
        world,
        DVec3::new(56.5, f64::from(floor_y + 1), -60.5),
        GameType::Survival,
    );
    advance_test_game_time_to(world, PERSISTENT_TICK);

    for _ in 0..4 * TICKS {
        world.chunk_map.tick_spawning_chunks(world);
    }
    let creatures = mobs_of(world, MobCategory::Creature);
    assert!(!creatures.is_empty());
    assert!(
        creatures
            .iter()
            .all(|mob| ChunkPos::from_entity_pos(mob.position()) == ticking)
    );
    for (pos, ticks) in [(ticking, 4 * TICKS), (block_ticking, 4 * TICKS), (far, 0)] {
        let inhabited = world
            .chunk_map
            .with_full_chunk(pos, |chunk| chunk.common().inhabited_time());
        assert_eq!(inhabited, Some(ticks as i64), "{pos:?}");
    }
}

#[test]
fn spectators_alone_spawn_nothing() {
    init();
    let fixture = fresh_test_world_with_dimension_type(
        "natural_spawner",
        "tick_spectator",
        &vanilla_dimension_types::OVERWORLD,
    );
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            let pos = ChunkPos::new(x, z);
            insert_entity_ticking_chunk(world, pos, &vanilla_biomes::PLAINS);
            fill_layer(
                world,
                pos,
                low_floor_y(world),
                vanilla_blocks::GRASS_BLOCK.default_state(),
            );
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(world, DVec3::new(8.5, -60.0, 40.5), GameType::Spectator);
    advance_test_game_time_to(world, PERSISTENT_TICK);
    tick_spawning(world);
    assert!(mobs_of(world, MobCategory::Creature).is_empty());
}
