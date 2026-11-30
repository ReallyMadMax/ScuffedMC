//! Natural spawning of wolf packs in forests and parrots in jungles.

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities, vanilla_wolf_variants};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::packs::{mobs_of, move_world_spawn, random};
use super::{FLOOR_Y, add_player, fill_floor, loaded_world};
use crate::entity::entities::WolfEntity;
use crate::entity::{AgeableMob, RemovalReason, SharedEntity, TamableAnimal as _};
use crate::test_support::TestWorld;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

/// Spawn passes tried per test.
const PASSES: u64 = 256;
const START: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

/// A loaded `biome` floored with `floor`, its players and world spawn far from the start.
fn biome_world(key: &'static str, biome: BiomeRef, floor: BlockRef) -> TestWorld {
    let fixture = loaded_world(key, biome, 1);
    let world = &fixture.world;
    let floor = floor.default_state();
    for x in -1..=1 {
        for z in -1..=1 {
            fill_floor(world, ChunkPos::new(x, z), floor);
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

/// Runs [`PASSES`] creature passes, handing each pass's spawns of `entity_type` to `check`
/// and removing them; returns how many spawned.
fn spawn_passes(
    fixture: &TestWorld,
    entity_type: EntityTypeRef,
    mut check: impl FnMut(u64, &[SharedEntity]),
) -> usize {
    let world = &fixture.world;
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
        let pass: Vec<_> = mobs_of(world, MobCategory::Creature)
            .into_iter()
            .filter(|mob| mob.entity_type() == entity_type)
            .collect();
        check(seed, &pass);
        spawned += pass.len();
        for mob in mobs_of(world, MobCategory::Creature) {
            mob.set_removed(RemovalReason::Discarded);
        }
    }
    spawned
}

#[test]
fn forests_spawn_packs_of_wild_woods_wolves_without_pups() {
    let fixture = biome_world(
        "natural_spawner_forest_wolves",
        &vanilla_biomes::FOREST,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let mut largest_pack = 0;

    let spawned = spawn_passes(&fixture, &vanilla_entities::WOLF, |seed, pass| {
        largest_pack = largest_pack.max(pass.len());
        for wolf in pass {
            let wolf = wolf
                .downcast_ref::<WolfEntity>()
                .unwrap_or_else(|| panic!("a wolf spawns as a wolf"));
            assert!(
                wolf.variant().key == vanilla_wolf_variants::WOODS.key,
                "seed {seed}: {}",
                wolf.variant().key
            );
            assert!(!AgeableMob::is_baby(wolf), "seed {seed}");
            assert!(!wolf.is_tame());
        }
    });

    assert!(spawned > 0, "wolves spawn in the forest");
    assert!(largest_pack > 1, "wolves spawn in packs");
}

#[test]
fn forest_wolves_never_spawn_on_sand() {
    let fixture = biome_world(
        "natural_spawner_forest_wolves_sand",
        &vanilla_biomes::FOREST,
        &vanilla_blocks::SAND,
    );

    assert_eq!(
        spawn_passes(&fixture, &vanilla_entities::WOLF, |_, _| {}),
        0
    );
}

#[test]
fn jungles_spawn_parrots_on_grass() {
    let fixture = biome_world(
        "natural_spawner_jungle_parrots",
        &vanilla_biomes::JUNGLE,
        &vanilla_blocks::GRASS_BLOCK,
    );

    let spawned = spawn_passes(&fixture, &vanilla_entities::PARROT, |seed, pass| {
        for parrot in pass {
            assert!(
                !parrot.as_ageable_mob().is_some_and(AgeableMob::is_baby),
                "seed {seed}: parrots spawn grown"
            );
        }
    });

    assert!(spawned > 0, "parrots spawn in the jungle");
}

#[test]
fn jungle_parrots_never_spawn_on_sand() {
    let fixture = biome_world(
        "natural_spawner_jungle_parrots_sand",
        &vanilla_biomes::JUNGLE,
        &vanilla_blocks::SAND,
    );

    assert_eq!(
        spawn_passes(&fixture, &vanilla_entities::PARROT, |_, _| {}),
        0
    );
}
