//! Fish spawn rules: surface water, and tropical fish at any height where biomes allow it.

use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::{BlockPos, ChunkPos};

use super::{FLOOR_Y, init, set};
use crate::entity::{EntitySpawnReason, SpawnPlacements};
use crate::test_support::{
    TestWorld, fresh_test_world, insert_ready_full_chunk_with_biome, legacy_random,
};
use crate::world::{LevelReader as _, World};

/// Vanilla `checkSurfaceWaterAnimalSpawnRules`: the lowest spawn, this far below sea level.
const SURFACE_DEPTH: i32 = 13;

fn check(entity_type: EntityTypeRef, world: &Arc<World>, pos: BlockPos) -> bool {
    SpawnPlacements::check_spawn_rules(
        entity_type,
        world,
        EntitySpawnReason::Natural,
        pos,
        &mut legacy_random(0),
    )
}

/// Water from [`FLOOR_Y`] up past sea level in chunk (0, 0), plains, and chunk (1, 0),
/// lush caves.
fn columns(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk_with_biome(world, ChunkPos::new(0, 0), &vanilla_biomes::PLAINS);
    insert_ready_full_chunk_with_biome(world, ChunkPos::new(1, 0), &vanilla_biomes::LUSH_CAVES);
    for x in [8, 24] {
        for y in FLOOR_Y - 30..=world.sea_level() + 2 {
            set(world, BlockPos::new(x, y, 8), &vanilla_blocks::WATER);
        }
    }
    fixture
}

#[test]
fn surface_fish_spawn_in_water_down_to_thirteen_below_sea_level() {
    let fixture = columns("fish_surface_spawn_rule");
    let world = &fixture.world;
    let sea_level = world.sea_level();
    let at = |y: i32| BlockPos::new(8, y, 8);
    for fish in [
        &vanilla_entities::COD,
        &vanilla_entities::SALMON,
        &vanilla_entities::PUFFERFISH,
        &vanilla_entities::TROPICAL_FISH,
    ] {
        assert!(check(fish, world, at(sea_level)), "{}", fish.key);
        assert!(
            check(fish, world, at(sea_level - SURFACE_DEPTH)),
            "{}",
            fish.key
        );
        assert!(
            !check(fish, world, at(sea_level - SURFACE_DEPTH - 1)),
            "{}",
            fish.key
        );
        assert!(!check(fish, world, at(sea_level + 1)), "{}", fish.key);
    }

    set(world, at(sea_level - 4), &vanilla_blocks::AIR);
    assert!(
        !check(&vanilla_entities::COD, world, at(sea_level - 5)),
        "water above"
    );
    assert!(
        !check(&vanilla_entities::COD, world, at(sea_level - 3)),
        "water below"
    );
}

#[test]
fn tropical_fish_spawn_at_any_height_in_lush_caves() {
    let fixture = columns("fish_tropical_spawn_rule");
    let world = &fixture.world;
    let deep = world.sea_level() - SURFACE_DEPTH - 10;
    let lush = BlockPos::new(24, deep, 8);
    let plains = BlockPos::new(8, deep, 8);

    assert!(check(&vanilla_entities::TROPICAL_FISH, world, lush));
    assert!(!check(&vanilla_entities::TROPICAL_FISH, world, plains));
    assert!(
        !check(&vanilla_entities::COD, world, lush),
        "only tropical fish go deep"
    );
}
