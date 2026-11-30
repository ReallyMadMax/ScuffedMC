//! Natural spawning in water: schools of fish, squid and dolphins near the surface and glow
//! squids in dark water deep below.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::packs::{mobs_of, move_world_spawn, random};
use super::{add_player, fill_layer, loaded_world};
use crate::chunk::light::{LightSection, LightSectionData};
use crate::chunk::status::ChunkStatus;
use crate::entity::entities::TropicalFishEntity;
use crate::entity::{AbstractSchoolingFish as _, Entity, RemovalReason, SharedEntity};
use crate::test_support::TestWorld;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};
use crate::world::{LevelReader as _, World};

/// Spawn passes tried per test, enough for every spawn entry to show up.
const PASSES: u64 = 512;
/// Vanilla `checkSurfaceWaterAnimalSpawnRules`: the sea reaches this far below sea level.
const SURFACE_DEPTH: i32 = 13;
/// Vanilla `AbstractFish.getMaxSpawnClusterSize`, and the default school size.
const FISH_CLUSTER_SIZE: usize = 8;
/// Vanilla `checkNautilusSpawnRules`: from 25 to 5 blocks below sea level.
const NAUTILUS_MAX_DEPTH: i32 = 25;
const NAUTILUS_MIN_DEPTH: i32 = 5;
/// The deep pool's water, below `checkGlowSquidSpawnRules`' sea level - 33.
const DEEP_FLOOR_Y: i32 = 15;
const DEEP_WATER_TOP_Y: i32 = 30;

/// Lukewarm ocean over the loaded chunks: water from the sea floor up to sea level, a
/// survival player above it and the world spawn far away.
fn lukewarm_sea(key: &'static str) -> TestWorld {
    let fixture = loaded_world(key, &vanilla_biomes::LUKEWARM_OCEAN, 1);
    let world = &fixture.world;
    let sea_level = world.sea_level();
    for x in -1..=1 {
        for z in -1..=1 {
            let chunk = ChunkPos::new(x, z);
            fill_layer(
                world,
                chunk,
                sea_level - SURFACE_DEPTH,
                vanilla_blocks::STONE.default_state(),
            );
            for y in sea_level - SURFACE_DEPTH + 1..=sea_level {
                fill_layer(world, chunk, y, vanilla_blocks::WATER.default_state());
            }
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(
        world,
        DVec3::new(8.5, f64::from(sea_level + 1), 44.5),
        GameType::Survival,
    );
    fixture
}

/// The mobs of `category` one pass from a random spot in chunk (0, 0) spawns.
fn chunk_pass(world: &Arc<World>, category: MobCategory, seed: u64) -> Vec<SharedEntity> {
    let before: Vec<i32> = mobs_of(world, category)
        .iter()
        .map(|mob| mob.id())
        .collect();
    NaturalSpawner::spawn_category_for_chunk(
        category,
        world,
        ChunkPos::new(0, 0),
        &mut Unconstrained,
        &mut random(seed),
    );
    mobs_of(world, category)
        .into_iter()
        .filter(|mob| !before.contains(&mob.id()))
        .collect()
}

fn is_water(world: &World, pos: BlockPos) -> bool {
    world.get_block_state(pos).get_block() == &vanilla_blocks::WATER
}

#[test]
fn ocean_fish_spawn_in_schools_near_the_surface() {
    let fixture = lukewarm_sea("natural_spawner_ocean_fish");
    let world = &fixture.world;
    let sea_level = world.sea_level();
    let mut seen: Vec<EntityTypeRef> = Vec::new();
    let mut tropical_schools = 0;
    let mut largest_pass = 0;

    for seed in 0..PASSES {
        let spawned = chunk_pass(world, MobCategory::WaterAmbient, seed);
        assert!(
            spawned.len() <= FISH_CLUSTER_SIZE,
            "seed {seed}: {}",
            spawned.len()
        );
        largest_pass = largest_pass.max(spawned.len());
        for fish in &spawned {
            let entity_type = fish.entity_type();
            assert!(
                [
                    &vanilla_entities::COD,
                    &vanilla_entities::PUFFERFISH,
                    &vanilla_entities::TROPICAL_FISH
                ]
                .contains(&entity_type),
                "unexpected {}",
                entity_type.key
            );
            let pos = fish.block_position();
            assert!(
                is_water(world, pos),
                "{} spawned out of water",
                entity_type.key
            );
            assert!(pos.y() <= sea_level && pos.y() >= sea_level - SURFACE_DEPTH);
            if !seen.contains(&entity_type) {
                seen.push(entity_type);
            }
        }

        // Each of a pass's packs is one entry's school: the fish follow the pack's first fish
        // and, for tropical fish, look like it.
        for fish in &spawned {
            let Some(follower) = fish.downcast_ref::<TropicalFishEntity>() else {
                continue;
            };
            let Some(leader) = follower.schooling_base().leader() else {
                continue;
            };
            let Some(leader) = leader.downcast_ref::<TropicalFishEntity>() else {
                panic!("seed {seed}: a tropical fish follows another kind");
            };
            assert!(
                spawned.iter().any(|other| other.id() == leader.id()),
                "seed {seed}: the leader spawned in the same pass"
            );
            assert_eq!(follower.variant(), leader.variant(), "seed {seed}");
            tropical_schools += 1;
        }
        for fish in spawned {
            fish.set_removed(RemovalReason::Discarded);
        }
    }

    assert_eq!(
        seen.len(),
        3,
        "cod, pufferfish and tropical fish all spawn: {seen:?}"
    );
    assert!(tropical_schools > 0, "tropical fish spawn in schools");
    assert_eq!(
        largest_pass, FISH_CLUSTER_SIZE,
        "a pass fills a whole school"
    );
}

#[test]
fn squid_dolphins_and_nautiluses_spawn_in_ocean_water() {
    let fixture = lukewarm_sea("natural_spawner_ocean_creatures");
    let world = &fixture.world;
    let sea_level = world.sea_level();
    let mut seen: Vec<EntityTypeRef> = Vec::new();

    for seed in 0..PASSES {
        for mob in chunk_pass(world, MobCategory::WaterCreature, seed) {
            let entity_type = mob.entity_type();
            assert!(
                [
                    &vanilla_entities::SQUID,
                    &vanilla_entities::DOLPHIN,
                    &vanilla_entities::NAUTILUS
                ]
                .contains(&entity_type),
                "unexpected {}",
                entity_type.key
            );
            let pos = mob.block_position();
            assert!(is_water(world, pos));
            if entity_type == &vanilla_entities::NAUTILUS {
                assert!(
                    pos.y() >= sea_level - NAUTILUS_MAX_DEPTH
                        && pos.y() <= sea_level - NAUTILUS_MIN_DEPTH,
                    "nautilus at y {}",
                    pos.y()
                );
                assert!(is_water(world, pos.above()) && is_water(world, pos.below()));
            }
            if !seen.contains(&entity_type) {
                seen.push(entity_type);
            }
            mob.set_removed(RemovalReason::Discarded);
        }
    }

    assert_eq!(
        seen.len(),
        3,
        "squid, dolphins and nautiluses all spawn: {seen:?}"
    );
}

#[test]
fn glow_squids_spawn_in_dark_water_deep_below_the_sea() {
    let fixture = loaded_world(
        "natural_spawner_glow_squid",
        &vanilla_biomes::LUKEWARM_OCEAN,
        1,
    );
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            let chunk = ChunkPos::new(x, z);
            fill_layer(
                world,
                chunk,
                DEEP_FLOOR_Y,
                vanilla_blocks::STONE.default_state(),
            );
            for y in DEEP_FLOOR_Y + 1..=DEEP_WATER_TOP_Y {
                fill_layer(world, chunk, y, vanilla_blocks::WATER.default_state());
            }
            let holder = world
                .chunk_map
                .chunks
                .read_sync(&chunk, |_, holder| Arc::clone(holder))
                .expect("the test chunk is loaded");
            let Some(chunk_access) = holder.try_chunk(ChunkStatus::Empty) else {
                panic!("the test chunk is available");
            };
            let mut light = chunk_access.light_mut();
            let Some(section) = light.sky.section_mut(DEEP_WATER_TOP_Y >> 4) else {
                panic!("the deep pool's section has light");
            };
            *section = LightSection::visible(LightSectionData::homogeneous(0));
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(
        world,
        DVec3::new(8.5, f64::from(DEEP_WATER_TOP_Y + 1), 44.5),
        GameType::Survival,
    );
    let start = BlockPos::new(8, DEEP_FLOOR_Y + 5, 8);
    assert_eq!(world.raw_brightness(start, 0), 0, "the deep pool is dark");

    let mut spawned = 0;
    for seed in 0..PASSES {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::UndergroundWaterCreature,
            world,
            ChunkPos::new(0, 0),
            start,
            &mut Unconstrained,
            &mut random(seed),
        );
        for mob in mobs_of(world, MobCategory::UndergroundWaterCreature) {
            assert_eq!(mob.entity_type(), &vanilla_entities::GLOW_SQUID);
            assert!(is_water(world, mob.block_position()));
            spawned += 1;
            mob.set_removed(RemovalReason::Discarded);
        }
    }
    assert!(spawned > 0, "glow squids spawn in the dark");
}
