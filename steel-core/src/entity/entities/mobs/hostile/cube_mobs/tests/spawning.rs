//! Where slimes and magma cubes may spawn, and the sizes they spawn at.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities, vanilla_world_clocks};
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::super::{MagmaCubeEntity, SlimeEntity};
use steel_utils::random::RandomSource;

use super::{SLIME_CHUNK_ROLL_BOUND, field, slime_chunk_roll, surface_rolls};
use crate::chunk::chunk_holder::ChunkHolder;
use crate::chunk::light::{LightSection, LightSectionData};
use crate::chunk::status::ChunkStatus;
use crate::entity::{AbstractCubeMob, EntitySpawnReason, LivingEntity, Mob, next_entity_id};
use crate::test_support::insert_ready_full_chunk_with_biome;
use crate::world::World;

/// Seed-0 slime and plain chunks, computed with vanilla `seedSlimeChunk` on a JVM.
const SLIME_CHUNK: ChunkPos = ChunkPos::new(-2, 0);
const NOT_SLIME_CHUNK: ChunkPos = ChunkPos::new(3, 3);
const OTHER_NOT_SLIME_CHUNK: ChunkPos = ChunkPos::new(4, 4);
/// Below the slime chunk height limit of 40.
const DEEP_Y: i32 = 30;
/// Between the surface spawn heights of 50 and 70.
const SURFACE_Y: i32 = 60;
const DAY_TICKS: i64 = 24_000;
/// The new moon is the fifth phase.
const NEW_MOON_TICKS: i64 = 4 * DAY_TICKS;

/// A position in the middle of `chunk` at `y`, with stone under it.
fn spawn_spot(world: &Arc<World>, chunk: ChunkPos, y: i32) -> BlockPos {
    let pos = BlockPos::new(chunk.0.x * 16 + 8, y, chunk.0.y * 16 + 8);
    assert!(world.set_block(
        pos.below(),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    pos
}

fn check(
    world: &Arc<World>,
    reason: EntitySpawnReason,
    pos: BlockPos,
    rng: &mut RandomSource,
) -> bool {
    SlimeEntity::check_slime_spawn_rules(&vanilla_entities::SLIME, world, reason, pos, rng)
}

/// Turns off the sky light of the section holding `pos`.
fn darken(holder: &ChunkHolder, pos: BlockPos) {
    let Some(chunk) = holder.try_chunk(ChunkStatus::Empty) else {
        panic!("test chunk should be available");
    };
    let mut light = chunk.light_mut();
    let Some(section) = light.sky.section_mut(pos.y() >> 4) else {
        panic!("test section should be inside light range");
    };
    *section = LightSection::visible(LightSectionData::homogeneous(0));
}

#[test]
fn slimes_spawn_deep_in_slime_chunks_only() {
    let fixture = field("cube_mob_spawn_slime_chunk");
    let world = &fixture.world;
    assert_eq!(world.seed(), 0, "the expected slime chunks are for seed 0");
    assert!(SlimeEntity::is_slime_chunk(SLIME_CHUNK, 0));
    assert!(!SlimeEntity::is_slime_chunk(NOT_SLIME_CHUNK, 0));
    for chunk in [SLIME_CHUNK, NOT_SLIME_CHUNK] {
        insert_ready_full_chunk_with_biome(world, chunk, &vanilla_biomes::PLAINS);
    }
    let natural = EntitySpawnReason::Natural;

    let deep = spawn_spot(world, SLIME_CHUNK, DEEP_Y);
    assert!(check(world, natural, deep, &mut slime_chunk_roll(0)));
    assert!(
        !check(
            world,
            natural,
            deep,
            &mut slime_chunk_roll(SLIME_CHUNK_ROLL_BOUND - 1)
        ),
        "only one spawn in ten goes ahead"
    );
    let high = spawn_spot(world, SLIME_CHUNK, 40);
    assert!(
        !check(world, natural, high, &mut slime_chunk_roll(0)),
        "too high"
    );
    let elsewhere = spawn_spot(world, NOT_SLIME_CHUNK, DEEP_Y);
    assert!(!check(world, natural, elsewhere, &mut slime_chunk_roll(0)));
    assert!(
        !check(world, natural, deep.above(), &mut slime_chunk_roll(0)),
        "slimes still need a surface"
    );

    world.set_difficulty(Difficulty::Peaceful);
    assert!(!check(world, natural, deep, &mut slime_chunk_roll(0)));
}

#[test]
fn slimes_spawn_on_dark_swamp_surfaces_by_moonlight() {
    let fixture = field("cube_mob_spawn_swamp");
    let world = &fixture.world;
    let swamp = insert_ready_full_chunk_with_biome(world, NOT_SLIME_CHUNK, &vanilla_biomes::SWAMP);
    let plains = OTHER_NOT_SLIME_CHUNK;
    let plains_holder = insert_ready_full_chunk_with_biome(world, plains, &vanilla_biomes::PLAINS);
    let natural = EntitySpawnReason::Natural;

    let pos = spawn_spot(world, NOT_SLIME_CHUNK, SURFACE_Y);
    assert!(
        !check(world, natural, pos, &mut surface_rolls(true)),
        "too bright under the open sky"
    );
    darken(&swamp, pos);
    assert!(
        check(world, natural, pos, &mut surface_rolls(true)),
        "full moon, dark"
    );
    assert!(
        !check(world, natural, pos, &mut surface_rolls(false)),
        "the chance roll fails"
    );

    let low = spawn_spot(world, NOT_SLIME_CHUNK, 50);
    darken(&swamp, low);
    assert!(
        !check(world, natural, low, &mut surface_rolls(true)),
        "too low"
    );

    let plains_pos = spawn_spot(world, plains, SURFACE_Y);
    darken(&plains_holder, plains_pos);
    assert!(
        !check(world, natural, plains_pos, &mut surface_rolls(true)),
        "not a swamp"
    );

    assert_eq!(
        world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, NEW_MOON_TICKS),
        Some(())
    );
    assert!(
        !check(world, natural, pos, &mut surface_rolls(true)),
        "no surface slimes under a new moon"
    );
}

#[test]
fn spawners_skip_every_slime_rule_and_magma_cubes_need_nothing() {
    let fixture = field("cube_mob_spawn_spawner");
    let world = &fixture.world;
    let floor = BlockPos::new(8, super::FLOOR_Y + 1, 8);
    let spawner = EntitySpawnReason::Spawner;
    assert!(check(world, spawner, floor, &mut slime_chunk_roll(0)));
    assert!(
        check(world, spawner, floor.above(), &mut slime_chunk_roll(0)),
        "spawners skip the surface check too"
    );
    assert!(!check(
        world,
        EntitySpawnReason::Natural,
        floor,
        &mut slime_chunk_roll(0)
    ));

    let in_air = floor.above().above();
    assert!(MagmaCubeEntity::check_magma_cube_spawn_rules(
        &vanilla_entities::MAGMA_CUBE,
        world,
        EntitySpawnReason::Natural,
        in_air,
        &mut slime_chunk_roll(0)
    ));
    world.set_difficulty(Difficulty::Peaceful);
    assert!(!MagmaCubeEntity::check_magma_cube_spawn_rules(
        &vanilla_entities::MAGMA_CUBE,
        world,
        EntitySpawnReason::Natural,
        in_air,
        &mut slime_chunk_roll(0)
    ));
}

#[test]
fn spawned_cubes_are_one_two_or_four_wide_at_full_health() {
    let fixture = field("cube_mob_spawn_size");
    let world = &fixture.world;
    let mut seen = [false; 3];
    // Enough spawns to see every size at least once with near certainty.
    for _ in 0..200 {
        let slime = SlimeEntity::new(
            &vanilla_entities::SLIME,
            next_entity_id(),
            DVec3::ZERO,
            Arc::downgrade(world),
        );
        let difficulty = world.get_current_difficulty_at(BlockPos::ZERO);
        let _ = slime.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
        let size = slime.size();
        let index = match size {
            1 => 0,
            2 => 1,
            4 => 2,
            _ => panic!("spawned at size {size}"),
        };
        seen[index] = true;
        assert_eq!(slime.get_health(), (size * size) as f32);
        assert!(!slime.is_baby(), "cubes never spawn as babies");
    }
    assert_eq!(seen, [true; 3]);
}
