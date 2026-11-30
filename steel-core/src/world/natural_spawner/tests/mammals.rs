//! Natural spawning of rabbits, foxes, polar bears and ocelots in their biomes.

use glam::DVec3;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    FoxVariant, RabbitVariant, vanilla_biomes, vanilla_blocks, vanilla_entities, vanilla_items,
};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::packs::{mobs_of, move_world_spawn, random};
use super::{FLOOR_Y, add_player, fill_floor, loaded_world};
use crate::entity::entities::{FoxEntity, RabbitEntity};
use crate::entity::{
    AgeableMob, EntitySpawnPlacement, EntitySpawnReason, EntitySpawnRequest, RemovalReason,
    SharedEntity, spawn_entity,
};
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
    check: impl FnMut(u64, &[SharedEntity]),
) -> usize {
    spawn_category_passes(fixture, MobCategory::Creature, entity_type, check)
}

/// Like [`spawn_passes`], for the spawn lists of `category`.
fn spawn_category_passes(
    fixture: &TestWorld,
    category: MobCategory,
    entity_type: EntityTypeRef,
    mut check: impl FnMut(u64, &[SharedEntity]),
) -> usize {
    let world = &fixture.world;
    let mut spawned = 0;
    for seed in 0..PASSES {
        NaturalSpawner::spawn_category_for_position(
            category,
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

fn rabbits(pass: &[SharedEntity]) -> Vec<&RabbitEntity> {
    pass.iter()
        .map(|mob| {
            mob.downcast_ref::<RabbitEntity>()
                .unwrap_or_else(|| panic!("a rabbit spawns as a rabbit"))
        })
        .collect()
}

#[test]
fn snowy_plains_spawn_groups_of_white_rabbits_with_babies() {
    let fixture = biome_world(
        "natural_spawner_snowy_rabbits",
        &vanilla_biomes::SNOWY_PLAINS,
        &vanilla_blocks::SNOW_BLOCK,
    );
    let mut babies = 0;

    let spawned = spawn_passes(&fixture, &vanilla_entities::RABBIT, |seed, pass| {
        for rabbit in rabbits(pass) {
            assert!(
                matches!(
                    rabbit.variant(),
                    RabbitVariant::White | RabbitVariant::WhiteSplotched
                ),
                "seed {seed}: {:?}",
                rabbit.variant()
            );
            babies += usize::from(AgeableMob::is_baby(rabbit));
        }
    });

    assert!(spawned > 0, "rabbits spawn in the snow");
    assert!(babies > 0, "later members of a rabbit group are babies");
}

#[test]
fn deserts_spawn_gold_rabbits_on_sand() {
    let fixture = biome_world(
        "natural_spawner_desert_rabbits",
        &vanilla_biomes::DESERT,
        &vanilla_blocks::SAND,
    );

    let spawned = spawn_passes(&fixture, &vanilla_entities::RABBIT, |seed, pass| {
        for rabbit in rabbits(pass) {
            assert_eq!(rabbit.variant(), RabbitVariant::Gold, "seed {seed}");
        }
    });

    assert!(spawned > 0, "rabbits spawn in the desert");
}

#[test]
fn snowy_plains_spawn_polar_bears_on_grass() {
    let fixture = biome_world(
        "natural_spawner_snowy_polar_bears",
        &vanilla_biomes::SNOWY_PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );

    let spawned = spawn_passes(&fixture, &vanilla_entities::POLAR_BEAR, |_, _| {});

    assert!(spawned > 0, "polar bears spawn on snowy grass");
}

#[test]
fn frozen_oceans_spawn_polar_bears_on_ice_with_cubs() {
    let fixture = biome_world(
        "natural_spawner_frozen_ocean_polar_bears",
        &vanilla_biomes::FROZEN_OCEAN,
        &vanilla_blocks::ICE,
    );
    let mut cubs = 0;

    let spawned = spawn_passes(&fixture, &vanilla_entities::POLAR_BEAR, |_, pass| {
        cubs += pass
            .iter()
            .filter(|bear| bear.as_ageable_mob().is_some_and(AgeableMob::is_baby))
            .count();
    });

    assert!(spawned > 0, "polar bears spawn on frozen ocean ice");
    assert!(cubs > 0, "later bears of a group are cubs");
}

#[test]
fn jungles_spawn_ocelots_from_their_monster_list_on_grass() {
    let fixture = biome_world(
        "natural_spawner_jungle_ocelots",
        &vanilla_biomes::JUNGLE,
        &vanilla_blocks::GRASS_BLOCK,
    );

    let spawned = spawn_category_passes(
        &fixture,
        MobCategory::Monster,
        &vanilla_entities::OCELOT,
        |_, _| {},
    );

    assert!(spawned > 0, "ocelots spawn in the jungle");
}

#[test]
fn jungle_ocelots_never_spawn_on_stone() {
    let fixture = biome_world(
        "natural_spawner_jungle_ocelots_stone",
        &vanilla_biomes::JUNGLE,
        &vanilla_blocks::STONE,
    );

    let spawned = spawn_category_passes(
        &fixture,
        MobCategory::Monster,
        &vanilla_entities::OCELOT,
        |_, _| {},
    );

    assert_eq!(spawned, 0, "ocelots need grass or leaves");
}

fn foxes(pass: &[SharedEntity]) -> Vec<&FoxEntity> {
    pass.iter()
        .map(|mob| {
            mob.downcast_ref::<FoxEntity>()
                .unwrap_or_else(|| panic!("a fox spawns as a fox"))
        })
        .collect()
}

#[test]
fn taigas_spawn_red_fox_packs_on_grass_with_kits() {
    let fixture = biome_world(
        "natural_spawner_taiga_foxes",
        &vanilla_biomes::TAIGA,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let mut kits = 0;
    let mut carrying = 0;

    let spawned = spawn_passes(&fixture, &vanilla_entities::FOX, |seed, pass| {
        for fox in foxes(pass) {
            assert_eq!(fox.variant(), FoxVariant::Red, "seed {seed}");
            kits += usize::from(AgeableMob::is_baby(fox));
            carrying += usize::from(!fox.mouth_item().is_empty());
        }
    });

    assert!(spawned > 0, "foxes spawn in the taiga");
    assert!(kits > 0, "the third fox of a pack is a kit");
    assert!(carrying > 0, "some foxes spawn carrying something");
}

#[test]
fn snowy_taigas_spawn_snow_foxes_on_snow() {
    let fixture = biome_world(
        "natural_spawner_snowy_taiga_foxes",
        &vanilla_biomes::SNOWY_TAIGA,
        &vanilla_blocks::SNOW_BLOCK,
    );

    let spawned = spawn_passes(&fixture, &vanilla_entities::FOX, |seed, pass| {
        for fox in foxes(pass) {
            assert_eq!(fox.variant(), FoxVariant::Snow, "seed {seed}");
        }
    });

    assert!(spawned > 0, "foxes spawn in the snowy taiga");
}

#[test]
fn spawn_eggs_make_finalized_mammals() {
    let fixture = biome_world(
        "spawn_egg_mammals",
        &vanilla_biomes::SNOWY_TAIGA,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let world = &fixture.world;
    for (x, entity_type, egg) in [
        (
            0,
            &vanilla_entities::RABBIT,
            &vanilla_items::RABBIT_SPAWN_EGG,
        ),
        (3, &vanilla_entities::FOX, &vanilla_items::FOX_SPAWN_EGG),
        (
            6,
            &vanilla_entities::POLAR_BEAR,
            &vanilla_items::POLAR_BEAR_SPAWN_EGG,
        ),
        (
            9,
            &vanilla_entities::OCELOT,
            &vanilla_items::OCELOT_SPAWN_EGG,
        ),
    ] {
        let egg = ItemStack::new(egg);
        let request = EntitySpawnRequest {
            entity_type,
            placement: EntitySpawnPlacement::Block {
                pos: BlockPos::new(x, FLOOR_Y + 1, 0),
                try_move_down: true,
                moved_up: false,
            },
            reason: EntitySpawnReason::SpawnItemUse,
            finalize_spawn: true,
            play_ambient_sound: false,
            item_stack: Some(&egg),
            user_is_operator: false,
        };
        let Ok(spawned) = spawn_entity(world, request) else {
            panic!("{} spawns from its egg", entity_type.key);
        };
        assert_eq!(spawned.entity_type(), entity_type);
    }
    let snowy = mobs_of(world, MobCategory::Creature);
    let rabbit = snowy
        .iter()
        .find_map(|mob| mob.downcast_ref::<RabbitEntity>())
        .unwrap_or_else(|| panic!("the rabbit spawned"));
    assert!(
        matches!(
            rabbit.variant(),
            RabbitVariant::White | RabbitVariant::WhiteSplotched
        ),
        "the egg's rabbit has the biome's coat"
    );
    let fox = snowy
        .iter()
        .find_map(|mob| mob.downcast_ref::<FoxEntity>())
        .unwrap_or_else(|| panic!("the fox spawned"));
    assert_eq!(
        fox.variant(),
        FoxVariant::Snow,
        "the egg's fox has the biome's coat"
    );
}
