//! Natural spawning of horses, donkeys, llamas, camels and zombie horses.

use glam::DVec3;
use steel_registry::attribute::AttributeRef;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    vanilla_attributes, vanilla_biomes, vanilla_blocks, vanilla_entities, vanilla_items,
    vanilla_world_clocks,
};
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::packs::{mobs_of, move_world_spawn, random};
use super::{FLOOR_Y, add_player, fill_floor, loaded_world};
use crate::entity::entities::{Camel as _, CamelEntity, Llama, LlamaEntity};
use crate::entity::{
    EntitySpawnPlacement, EntitySpawnReason, EntitySpawnRequest, RemovalReason, SharedEntity,
    SpawnPlacements, spawn_entity,
};
use crate::test_support::TestWorld;
use crate::world::natural_spawner::{NaturalSpawner, Unconstrained};

/// Spawn passes tried per test.
const PASSES: u64 = 256;
const START: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);
/// Vanilla's overworld midnight, in clock ticks.
const MIDNIGHT: i64 = 18_000;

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

/// Runs [`PASSES`] passes of `category`, handing each pass's spawns of `entity_type` to
/// `check` and removing them; returns how many spawned.
fn spawn_passes(
    fixture: &TestWorld,
    category: MobCategory,
    entity_type: EntityTypeRef,
    mut check: impl FnMut(&[SharedEntity]),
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
        let pass: Vec<_> = mobs_of(world, category)
            .into_iter()
            .filter(|mob| mob.entity_type() == entity_type)
            .collect();
        check(&pass);
        spawned += pass.len();
        for mob in mobs_of(world, category) {
            mob.set_removed(RemovalReason::Discarded);
        }
    }
    spawned
}

/// The base value of `attribute` for a spawned living mob.
fn base(mob: &SharedEntity, attribute: AttributeRef) -> f64 {
    mob.as_living_entity()
        .and_then(|living| living.attributes().lock().get_base_value(attribute))
        .expect("horses have the attribute")
}

#[test]
fn plains_spawn_horse_and_donkey_packs_with_rolled_attributes() {
    let fixture = biome_world(
        "natural_horses",
        &vanilla_biomes::PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );

    let mut rolled = false;
    let horses = spawn_passes(
        &fixture,
        MobCategory::Creature,
        &vanilla_entities::HORSE,
        |pass| {
            for horse in pass {
                let health = base(horse, vanilla_attributes::MAX_HEALTH);
                assert!(
                    (15.0..=30.0).contains(&health),
                    "a natural horse rolls 15 to 30 health"
                );
                rolled |= base(horse, vanilla_attributes::MOVEMENT_SPEED).to_bits()
                    != f64::from(0.225_f32).to_bits();
            }
        },
    );
    let fixture = biome_world(
        "natural_donkeys",
        &vanilla_biomes::PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let donkeys = spawn_passes(
        &fixture,
        MobCategory::Creature,
        &vanilla_entities::DONKEY,
        |_| {},
    );

    assert!(
        horses > 0 && donkeys > 0,
        "{horses} horses, {donkeys} donkeys"
    );
    assert!(rolled, "spawned horses roll their speed");
}

#[test]
fn deserts_spawn_standing_camels_on_sand() {
    let fixture = biome_world(
        "natural_camels",
        &vanilla_biomes::DESERT,
        &vanilla_blocks::SAND,
    );

    let camels = spawn_passes(
        &fixture,
        MobCategory::Creature,
        &vanilla_entities::CAMEL,
        |pass| {
            for camel in pass {
                let camel = camel.downcast_ref::<CamelEntity>().expect("a camel");
                assert!(!camel.is_camel_sitting(), "camels spawn on their feet");
            }
        },
    );

    assert!(camels > 0, "camels spawn in deserts");
}

#[test]
fn windswept_hills_spawn_llamas_of_rolled_strength() {
    let fixture = biome_world(
        "natural_llamas",
        &vanilla_biomes::WINDSWEPT_HILLS,
        &vanilla_blocks::GRASS_BLOCK,
    );

    let llamas = spawn_passes(
        &fixture,
        MobCategory::Creature,
        &vanilla_entities::LLAMA,
        |pass| {
            for llama in pass {
                let llama = llama.downcast_ref::<LlamaEntity>().expect("a llama");
                assert!((1..=5).contains(&llama.strength()));
            }
        },
    );

    assert!(llamas > 0, "llamas spawn in windswept hills");
}

#[test]
fn zombie_horses_spawn_in_dark_plains_as_monsters() {
    let fixture = biome_world(
        "natural_zombie_horses",
        &vanilla_biomes::PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let world = &fixture.world;
    assert!(
        world
            .set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, MIDNIGHT)
            .is_some()
    );

    let zombie_horses = spawn_passes(
        &fixture,
        MobCategory::Monster,
        &vanilla_entities::ZOMBIE_HORSE,
        |_| {},
    );

    assert!(zombie_horses > 0, "zombie horses spawn at night");

    let day_fixture = biome_world(
        "natural_zombie_horses_day",
        &vanilla_biomes::PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let by_day = spawn_passes(
        &day_fixture,
        MobCategory::Monster,
        &vanilla_entities::ZOMBIE_HORSE,
        |_| {},
    );
    assert_eq!(by_day, 0, "daylight keeps them away");
}

#[test]
fn every_horse_family_egg_spawns_its_mob_with_rolled_traits() {
    let fixture = biome_world(
        "equine_spawn_eggs",
        &vanilla_biomes::PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let world = &fixture.world;
    let eggs = [
        (&vanilla_entities::HORSE, &vanilla_items::HORSE_SPAWN_EGG),
        (&vanilla_entities::DONKEY, &vanilla_items::DONKEY_SPAWN_EGG),
        (&vanilla_entities::MULE, &vanilla_items::MULE_SPAWN_EGG),
        (
            &vanilla_entities::SKELETON_HORSE,
            &vanilla_items::SKELETON_HORSE_SPAWN_EGG,
        ),
        (
            &vanilla_entities::ZOMBIE_HORSE,
            &vanilla_items::ZOMBIE_HORSE_SPAWN_EGG,
        ),
        (&vanilla_entities::LLAMA, &vanilla_items::LLAMA_SPAWN_EGG),
        (
            &vanilla_entities::TRADER_LLAMA,
            &vanilla_items::TRADER_LLAMA_SPAWN_EGG,
        ),
        (&vanilla_entities::CAMEL, &vanilla_items::CAMEL_SPAWN_EGG),
    ];
    for (x, (entity_type, egg)) in (0..).step_by(3).zip(eggs) {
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
        if let Some(llama) = spawned.as_llama() {
            assert!(
                (1..=5).contains(&llama.strength()),
                "a spawned llama rolls its strength"
            );
        }
        if entity_type == &vanilla_entities::DONKEY || entity_type == &vanilla_entities::MULE {
            let health = base(&spawned, vanilla_attributes::MAX_HEALTH);
            assert!(
                (15.0..=30.0).contains(&health),
                "chested horses roll their health"
            );
        }
    }
}

#[test]
fn skeleton_horses_spawn_from_spawners_in_light_and_naturally_like_animals() {
    let fixture = biome_world(
        "skeleton_horse_rules",
        &vanilla_biomes::PLAINS,
        &vanilla_blocks::GRASS_BLOCK,
    );
    let world = &fixture.world;
    let check = |reason| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::SKELETON_HORSE,
            world,
            reason,
            START,
            &mut random(0),
        )
    };
    assert!(
        check(EntitySpawnReason::Natural),
        "lit grass suits an animal"
    );
    assert!(
        check(EntitySpawnReason::Spawner),
        "spawners only need light"
    );
    assert!(world.set_block(
        START.below(),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    assert!(!check(EntitySpawnReason::Natural), "animals need grass");
    assert!(
        check(EntitySpawnReason::Spawner),
        "spawners skip the floor check"
    );
}
