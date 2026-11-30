//! Natural spawning of amphibians: turtles on warm beach sand and axolotls in the water of
//! lush caves.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::MobCategory;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, Identifier};

use super::packs::{mobs_of, move_world_spawn, random};
use super::{FLOOR_Y, add_player, fill_floor, fill_layer, loaded_world};
use crate::entity::entities::{AxolotlEntity, TurtleEntity};
use crate::entity::{AgeableMob, Entity, RemovalReason};
use crate::world::World;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

/// Spawn passes tried per test.
const PASSES: u64 = 256;
/// Vanilla `Mob.getMaxSpawnClusterSize`: a pass spawns at most this many mobs.
const MAX_CLUSTER_SIZE: usize = 4;
/// The lush cave pool: clay floor, then water up to `CAVE_WATER_TOP_Y`.
const CAVE_FLOOR_Y: i32 = 20;
const CAVE_WATER_TOP_Y: i32 = 24;

fn players_far_from_spawn(world: &Arc<World>, y: i32) {
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(
        world,
        DVec3::new(8.5, f64::from(y), 44.5),
        GameType::Survival,
    );
}

fn on(world: &World, pos: BlockPos, tag: &Identifier) -> bool {
    world.get_block_state(pos.below()).get_block().has_tag(tag)
}

#[test]
fn turtles_spawn_in_groups_on_beach_sand_calling_their_spawn_home() {
    let fixture = loaded_world("natural_spawner_turtles", &vanilla_biomes::BEACH, 1);
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            fill_floor(
                world,
                ChunkPos::new(x, z),
                vanilla_blocks::SAND.default_state(),
            );
        }
    }
    players_far_from_spawn(world, FLOOR_Y + 1);
    let start = BlockPos::new(8, FLOOR_Y + 1, 8);
    let mut spawned = 0;

    for seed in 0..PASSES {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Creature,
            world,
            ChunkPos::new(0, 0),
            start,
            &mut Unconstrained,
            &mut random(seed),
        );
        let pass = mobs_of(world, MobCategory::Creature);
        assert!(
            pass.len() <= MAX_CLUSTER_SIZE,
            "seed {seed}: {}",
            pass.len()
        );
        for mob in pass {
            assert_eq!(mob.entity_type(), &vanilla_entities::TURTLE);
            let Some(turtle) = mob.downcast_ref::<TurtleEntity>() else {
                panic!("a turtle spawns as a turtle");
            };
            assert!(on(world, turtle.block_position(), &BlockTag::SAND));
            assert_eq!(turtle.home_pos(), turtle.block_position(), "seed {seed}");
            spawned += 1;
            mob.set_removed(RemovalReason::Discarded);
        }
    }
    assert!(spawned > 0, "turtles spawn on the beach");
}

#[test]
fn turtles_do_not_spawn_on_beach_grass() {
    let fixture = loaded_world("natural_spawner_turtles_grass", &vanilla_biomes::BEACH, 1);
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
    players_far_from_spawn(world, FLOOR_Y + 1);

    for seed in 0..PASSES / 4 {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Creature,
            world,
            ChunkPos::new(0, 0),
            BlockPos::new(8, FLOOR_Y + 1, 8),
            &mut Unconstrained,
            &mut random(seed),
        );
        assert!(mobs_of(world, MobCategory::Creature).is_empty());
    }
}

#[test]
fn axolotls_spawn_in_lush_cave_water_over_clay_in_common_variants_with_babies() {
    let fixture = loaded_world("natural_spawner_axolotls", &vanilla_biomes::LUSH_CAVES, 1);
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            let chunk = ChunkPos::new(x, z);
            fill_layer(
                world,
                chunk,
                CAVE_FLOOR_Y,
                vanilla_blocks::CLAY.default_state(),
            );
            for y in CAVE_FLOOR_Y + 1..=CAVE_WATER_TOP_Y {
                fill_layer(world, chunk, y, vanilla_blocks::WATER.default_state());
            }
        }
    }
    players_far_from_spawn(world, CAVE_WATER_TOP_Y + 1);
    let start = BlockPos::new(8, CAVE_FLOOR_Y + 1, 8);
    let mut spawned = 0;
    let mut babies = 0;

    for seed in 0..PASSES {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Axolotls,
            world,
            ChunkPos::new(0, 0),
            start,
            &mut Unconstrained,
            &mut random(seed),
        );
        let pass = mobs_of(world, MobCategory::Axolotls);
        assert!(
            pass.len() <= MAX_CLUSTER_SIZE,
            "seed {seed}: {}",
            pass.len()
        );
        for mob in pass {
            let Some(axolotl) = mob.downcast_ref::<AxolotlEntity>() else {
                panic!("an axolotl spawns as an axolotl");
            };
            let pos = axolotl.block_position();
            assert_eq!(
                world.get_block_state(pos).get_block(),
                &vanilla_blocks::WATER
            );
            assert!(on(world, pos, &BlockTag::AXOLOTLS_SPAWNABLE_ON));
            assert!(axolotl.variant().is_common());
            if AgeableMob::is_baby(axolotl) {
                babies += 1;
            }
            spawned += 1;
            mob.set_removed(RemovalReason::Discarded);
        }
    }
    assert!(spawned > 0, "axolotls spawn in lush caves");
    assert!(babies > 0, "later members of a group are babies");
}
