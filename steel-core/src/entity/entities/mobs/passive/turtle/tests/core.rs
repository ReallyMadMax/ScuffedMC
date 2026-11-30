//! A turtle's home and egg on disk, its size, growing up, lightning and spawning.

use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_rules::MOB_DROPS;
use steel_registry::{
    sound_events, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::{
    BEACH_CHUNKS, BEACH_Y, beach, in_sea, load, on_beach, save_and_load, set, spawn_player, tick,
    turtle,
};
use crate::behavior::InteractionResult;
use crate::chunk::light::{LightSection, LightSectionData};
use crate::chunk::status::ChunkStatus;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ItemEntity, LightningBoltEntity, TurtleEntity};
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, Animal, ENTITIES, Entity, EntitySpawnReason, LivingEntity, Mob, SpawnPlacements,
    next_entity_id,
};
use crate::test_support::{dropped_items, legacy_random};
use crate::world::{LevelReader as _, World};

/// Vanilla `AgeableMob.BABY_START_AGE`.
const BABY_AGE: i32 = -24_000;
/// Vanilla `Turtle.BABY_SCALE`.
const BABY_SCALE: f32 = 0.3;
const EPSILON: f32 = 1e-5;

fn items_near(world: &World, center: DVec3) -> Vec<ItemStack> {
    dropped_items(world, center)
        .iter()
        .filter_map(|entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .map(ItemEntity::get_item)
        })
        .collect()
}

#[test]
fn a_turtle_saves_its_home_and_whether_it_carries_an_egg() {
    let fixture = beach("turtle_saving");
    let world = &fixture.world;
    let saved = turtle(world, on_beach(12, 4));
    saved.set_home_pos(BlockPos::new(20, BEACH_Y, 4));
    saved.set_has_egg(true);
    let loaded = turtle(world, on_beach(30, 9));

    let nbt = save_and_load(saved.as_ref(), loaded.as_ref());

    assert_eq!(
        nbt.int_array("home_pos").map(<[i32]>::to_vec),
        Some(vec![20, BEACH_Y, 4])
    );
    assert_eq!(nbt.byte("has_egg"), Some(1));
    assert!(
        !nbt.contains("travel_pos"),
        "vanilla 26.3 keeps the travel target in memory only"
    );
    assert_eq!(loaded.home_pos(), BlockPos::new(20, BEACH_Y, 4));
    assert!(loaded.has_egg());
}

#[test]
fn a_turtle_saved_without_a_home_takes_its_position_as_home() {
    let fixture = beach("turtle_loading_homeless");
    let world = &fixture.world;
    let loaded = turtle(world, on_beach(30, 9));
    loaded.set_home_pos(BlockPos::ZERO);
    loaded.set_has_egg(true);

    load(loaded.as_ref(), &NbtCompound::new());

    assert_eq!(loaded.home_pos(), loaded.block_position());
    assert!(!loaded.has_egg(), "a missing flag means no egg");
}

#[test]
fn a_freshly_spawned_turtle_calls_its_spawn_position_home() {
    let fixture = beach("turtle_finalize_home");
    let world = &fixture.world;
    let spawned = turtle(world, on_beach(25, 7));
    spawned.set_home_pos(BlockPos::ZERO);
    let difficulty = world.get_current_difficulty_at(spawned.block_position());

    let _ = spawned.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    assert_eq!(spawned.home_pos(), BlockPos::new(25, BEACH_Y, 7));
}

#[test]
fn turtles_fall_in_love_with_seagrass_unless_they_carry_an_egg() {
    let fixture = beach("turtle_seagrass_love");
    let world = &fixture.world;
    let player = spawn_player(world, on_beach(14, 8));
    let feed = |turtle: &TurtleEntity| {
        player.inventory.lock().set_item_in_hand(
            InteractionHand::MainHand,
            ItemStack::with_count(&vanilla_items::SEAGRASS, 2),
        );
        turtle.mob_interact(&player, InteractionHand::MainHand)
    };
    let held = || {
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .count()
    };

    let free = turtle(world, on_beach(12, 8));
    assert_eq!(feed(&free), InteractionResult::SuccessServer);
    assert!(free.is_in_love());
    assert_eq!(held(), 1, "the seagrass is eaten");

    let carrying = turtle(world, on_beach(16, 8));
    carrying.set_has_egg(true);
    assert_ne!(feed(&carrying), InteractionResult::SuccessServer);
    assert!(!carrying.is_in_love());
    assert_eq!(held(), 2, "a turtle with an egg refuses the seagrass");
}

#[test]
fn baby_turtles_are_three_tenths_the_size_of_adults() {
    let fixture = beach("turtle_baby_size");
    let world = &fixture.world;
    let adult_dimensions = vanilla_entities::TURTLE.dimensions;
    let baby = turtle(world, on_beach(20, 8));

    baby.set_age(BABY_AGE);

    let dimensions = baby.base().dimensions();
    assert!((dimensions.width - adult_dimensions.width * BABY_SCALE).abs() < EPSILON);
    assert!((dimensions.height - adult_dimensions.height * BABY_SCALE).abs() < EPSILON);
    assert!((dimensions.eye_height - adult_dimensions.eye_height * BABY_SCALE).abs() < EPSILON);
    assert!((baby.get_age_scale() - BABY_SCALE).abs() < EPSILON);

    baby.set_age(0);
    assert!((baby.base().dimensions().width - adult_dimensions.width).abs() < EPSILON);
    assert!((baby.get_age_scale() - 1.0).abs() < EPSILON);
}

#[test]
fn a_baby_turtle_drops_a_scute_when_it_grows_up() {
    let fixture = beach("turtle_scute");
    let world = &fixture.world;
    let position = on_beach(20, 8);
    let baby = turtle(world, position);
    baby.set_age(-1);
    assert!(items_near(world, position).is_empty());

    tick(world, &[&baby]);

    assert!(!AgeableMob::is_baby(baby.as_ref()));
    let drops = items_near(world, position);
    assert_eq!(drops.len(), 1, "one scute: {drops:?}");
    assert!(drops[0].is(&vanilla_items::TURTLE_SCUTE));

    baby.set_age(BABY_AGE);
    assert_eq!(
        items_near(world, position).len(),
        1,
        "turning back into a baby drops nothing"
    );
}

#[test]
fn a_growing_turtle_drops_no_scute_without_mob_drops() {
    let fixture = beach("turtle_scute_no_drops");
    let world = &fixture.world;
    world.set_game_rule(&MOB_DROPS, false);
    let position = on_beach(20, 8);
    let baby = turtle(world, position);
    baby.set_age(-1);

    tick(world, &[&baby]);

    assert!(!AgeableMob::is_baby(baby.as_ref()));
    assert!(items_near(world, position).is_empty());
}

#[test]
fn lightning_kills_a_turtle_outright_and_it_drops_a_bowl() {
    let fixture = beach("turtle_lightning");
    let world = &fixture.world;
    let position = on_beach(20, 8);
    let struck = turtle(world, position);
    let bolt = LightningBoltEntity::new(
        &vanilla_entities::LIGHTNING_BOLT,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    );

    struck.thunder_hit(world, &bolt);

    assert!(struck.is_dead_or_dying(), "health {}", struck.get_health());
    assert!(
        items_near(world, position)
            .iter()
            .any(|item| item.is(&vanilla_items::BOWL)),
        "the lightning-only loot pool drops a bowl"
    );
}

#[test]
fn turtles_spawn_on_lit_sand_up_to_three_blocks_above_sea_level() {
    let fixture = beach("turtle_spawn_rule");
    let world = &fixture.world;
    let natural = EntitySpawnReason::Natural;
    let check = |pos: BlockPos| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::TURTLE,
            world,
            natural,
            pos,
            &mut legacy_random(0),
        )
    };
    let sea_level = world.sea_level;
    let column = |y: i32| BlockPos::new(30, y, 8);
    assert!(check(column(BEACH_Y)), "on the beach");

    for y in BEACH_Y..sea_level + 4 {
        set(world, column(y), &vanilla_blocks::SAND);
    }
    assert!(check(column(sea_level + 3)), "three above sea level");
    assert!(
        !check(column(sea_level + 4)),
        "four above sea level is too high"
    );

    set(
        world,
        BlockPos::new(31, BEACH_Y - 1, 8),
        &vanilla_blocks::STONE,
    );
    assert!(!check(BlockPos::new(31, BEACH_Y, 8)), "not on stone");
}

#[test]
fn turtles_do_not_spawn_on_dark_sand() {
    let fixture = beach("turtle_spawn_rule_dark");
    let world = &fixture.world;
    let pos = BlockPos::new(20, BEACH_Y, 8);
    let holder = world
        .chunk_map
        .chunks
        .read_sync(&ChunkPos::from_block_pos(pos), |_, holder| {
            Arc::clone(holder)
        })
        .unwrap_or_else(|| panic!("the beach chunk is loaded"));
    let Some(chunk) = holder.try_chunk(ChunkStatus::Empty) else {
        panic!("the beach chunk is available");
    };
    {
        let mut light = chunk.light_mut();
        let Some(section) = light.sky.section_mut(pos.y() >> 4) else {
            panic!("the beach section has light");
        };
        *section = LightSection::visible(LightSectionData::homogeneous(0));
    }
    assert_eq!(world.raw_brightness(pos, 0), 0, "the beach is dark");

    assert!(!SpawnPlacements::check_spawn_rules(
        &vanilla_entities::TURTLE,
        world,
        EntitySpawnReason::Natural,
        pos,
        &mut legacy_random(0),
    ));
}

#[test]
fn the_turtle_factory_makes_turtles() {
    let fixture = beach("turtle_factory");
    let world = &fixture.world;
    let Some(entity) = ENTITIES.create(
        &vanilla_entities::TURTLE,
        on_beach(BEACH_CHUNKS * 8, 8),
        Arc::downgrade(world),
    ) else {
        panic!("turtles have a factory");
    };
    assert!(entity.downcast_ref::<TurtleEntity>().is_some());
}

#[test]
fn adult_turtles_only_make_ambient_noise_on_land() {
    let fixture = beach("turtle_ambient_sound");
    let world = &fixture.world;
    let on_land = turtle(world, on_beach(20, 8));
    for _ in 0..5 {
        tick(world, &[&on_land]);
    }
    assert!(on_land.on_ground());
    assert_eq!(
        on_land.ambient_sound(),
        Some(&sound_events::ENTITY_TURTLE_AMBIENT_LAND)
    );

    on_land.set_age(BABY_AGE);
    assert_eq!(on_land.ambient_sound(), None, "babies keep quiet");

    let swimming = turtle(world, in_sea(3, 8));
    tick(world, &[&swimming]);
    assert!(swimming.is_in_water());
    assert_eq!(swimming.ambient_sound(), None);
}

#[test]
fn turtle_hurt_and_death_sounds_depend_on_age() {
    let fixture = beach("turtle_hurt_sound");
    let world = &fixture.world;
    let adult = turtle(world, on_beach(20, 8));
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);
    assert_eq!(
        adult.hurt_sound(&source),
        Some(&sound_events::ENTITY_TURTLE_HURT)
    );
    assert_eq!(
        adult.death_sound(),
        Some(&sound_events::ENTITY_TURTLE_DEATH)
    );

    adult.set_age(BABY_AGE);
    assert_eq!(
        adult.hurt_sound(&source),
        Some(&sound_events::ENTITY_TURTLE_HURT_BABY)
    );
    assert_eq!(
        adult.death_sound(),
        Some(&sound_events::ENTITY_TURTLE_DEATH_BABY)
    );
}

#[test]
fn turtles_cannot_be_leashed() {
    let fixture = beach("turtle_leash");
    let world = &fixture.world;
    let leashed = turtle(world, on_beach(20, 8));
    assert!(!leashed.can_be_leashed());
}
