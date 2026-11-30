//! Natural spawning of armadillos on badlands sand and goats on frozen peaks.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, ChunkPos, Identifier};

use super::packs::{mobs_of, move_world_spawn, random};
use super::{FLOOR_Y, add_player, fill_floor, loaded_world};
use crate::entity::{RemovalReason, SharedEntity};
use crate::test_support::TestWorld;
use crate::world::World;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

/// Spawn passes tried per test.
const PASSES: u64 = 256;
/// Vanilla `Mob.getMaxSpawnClusterSize`: a pass spawns at most this many mobs.
const MAX_CLUSTER_SIZE: usize = 4;
const START: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

fn world_with_floor(key: &'static str, biome: BiomeRef, floor: BlockRef) -> TestWorld {
    let fixture = loaded_world(key, biome, 1);
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            fill_floor(world, ChunkPos::new(x, z), floor.default_state());
        }
    }
    move_world_spawn(world, BlockPos::new(10_000, 64, 10_000));
    add_player(
        world,
        DVec3::new(8.5, f64::from(FLOOR_Y + 1), 44.5),
        GameType::Survival,
    );
    fixture
}

/// Runs creature spawn passes, checking and discarding each spawned mob, and returns
/// how many spawned.
fn spawn_passes(world: &Arc<World>, mut check: impl FnMut(&SharedEntity)) -> usize {
    let mut spawned = 0;
    for seed in 0..PASSES {
        NaturalSpawner::spawn_category_for_position(
            MobCategory::Creature,
            world,
            ChunkPos::new(0, 0),
            START,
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
            check(&mob);
            spawned += 1;
            mob.set_removed(RemovalReason::Discarded);
        }
    }
    spawned
}

fn on(world: &World, mob: &SharedEntity, tag: &Identifier) -> bool {
    world
        .get_block_state(mob.block_position().below())
        .get_block()
        .has_tag(tag)
}

fn assert_spawns_only(world: &Arc<World>, entity_type: EntityTypeRef, spawnable_on: &Identifier) {
    let spawned = spawn_passes(world, |mob| {
        assert_eq!(mob.entity_type(), entity_type);
        assert!(on(world, mob, spawnable_on));
    });
    assert!(spawned > 0, "{} spawns", entity_type.key);
}

#[test]
fn armadillos_spawn_on_badlands_red_sand() {
    let fixture = world_with_floor(
        "natural_spawner_armadillos",
        &vanilla_biomes::BADLANDS,
        &vanilla_blocks::RED_SAND,
    );
    assert_spawns_only(
        &fixture.world,
        &vanilla_entities::ARMADILLO,
        &BlockTag::ARMADILLO_SPAWNABLE_ON,
    );
}

#[test]
fn armadillos_do_not_spawn_on_badlands_stone() {
    let fixture = world_with_floor(
        "natural_spawner_armadillos_stone",
        &vanilla_biomes::BADLANDS,
        &vanilla_blocks::STONE,
    );
    let spawned = spawn_passes(&fixture.world, |mob| {
        panic!("{} spawned on stone", mob.entity_type().key);
    });
    assert_eq!(spawned, 0);
}

#[test]
fn goats_spawn_on_frozen_peak_ice() {
    let fixture = world_with_floor(
        "natural_spawner_goats",
        &vanilla_biomes::FROZEN_PEAKS,
        &vanilla_blocks::PACKED_ICE,
    );
    assert_spawns_only(
        &fixture.world,
        &vanilla_entities::GOAT,
        &BlockTag::GOATS_SPAWNABLE_ON,
    );
}

#[test]
fn goats_do_not_spawn_on_frozen_peak_sand() {
    let fixture = world_with_floor(
        "natural_spawner_goats_sand",
        &vanilla_biomes::FROZEN_PEAKS,
        &vanilla_blocks::SAND,
    );
    let spawned = spawn_passes(&fixture.world, |mob| {
        panic!("{} spawned on sand", mob.entity_type().key);
    });
    assert_eq!(spawned, 0);
}
