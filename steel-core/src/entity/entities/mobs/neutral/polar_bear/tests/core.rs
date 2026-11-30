//! Polar bear saving, food, sounds, dimensions, anger time and spawn rules.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    sound_events, vanilla_biomes, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items,
};
use steel_utils::BlockPos;
use steel_utils::types::InteractionHand;

use super::{FLOOR_Y, bear, field, on_floor, save_and_load, set, spawn_player};
use crate::entity::damage::DamageSource;
use crate::entity::entities::PolarBearEntity;
use crate::entity::{
    AgeableMob, Animal, Entity, EntityReference, EntitySpawnReason, LivingEntity, Mob, NeutralMob,
    SharedEntity,
};
use crate::test_support::legacy_random;
use crate::world::World;

/// Vanilla `PERSISTENT_ANGER_TIME`, `TimeUtil.rangeOfSeconds(20, 39)`, in ticks.
const MIN_ANGER_TICKS: i64 = 20 * 20;
const MAX_ANGER_TICKS: i64 = 39 * 20;
const ANGER_SAMPLES: usize = 10_000;
/// Vanilla `BABY_DIMENSIONS`.
const BABY_SIZE: f32 = 0.7;
const BABY_EYE_HEIGHT: f32 = 0.34375;

fn detached() -> PolarBearEntity {
    super::init();
    PolarBearEntity::new(&vanilla_entities::POLAR_BEAR, 1, DVec3::ZERO, Weak::new())
}

#[test]
fn polar_bears_stay_angry_twenty_to_thirty_nine_seconds() {
    let fixture = field("polar_bear_anger_time", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let bear = bear(world, on_floor(0, 0));
    let mut seen = BTreeSet::new();

    // Enough draws that missing either end of the 381 is all but impossible.
    for _ in 0..ANGER_SAMPLES {
        bear.start_persistent_anger_timer();
        let remaining = bear.persistent_anger_end_time() - world.game_time();
        assert!(
            (MIN_ANGER_TICKS..=MAX_ANGER_TICKS).contains(&remaining),
            "{remaining}"
        );
        seen.insert(remaining);
    }
    assert!(seen.contains(&MIN_ANGER_TICKS) && seen.contains(&MAX_ANGER_TICKS));
}

#[test]
fn a_polar_bears_anger_round_trips_through_nbt() {
    let fixture = field("polar_bear_anger_nbt", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(4, 4));
    let saved = bear(world, on_floor(0, 0));
    saved.set_persistent_anger_target(Some(EntityReference::from_entity(
        &(Arc::clone(&player) as SharedEntity),
    )));
    saved.start_persistent_anger_timer();
    let loaded = bear(world, on_floor(1, 1));

    let nbt = save_and_load(saved.as_ref(), loaded.as_ref());

    assert!(nbt.long("anger_end_time").is_some());
    assert_eq!(
        loaded.persistent_anger_end_time(),
        saved.persistent_anger_end_time()
    );
    assert!(loaded.is_angry());
    assert_eq!(
        loaded.persistent_anger_target().map(|target| target.uuid()),
        Some(player.uuid())
    );
}

#[test]
fn polar_bears_cannot_be_bred_with_any_food() {
    let fixture = field("polar_bear_no_food", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(3, 0));
    let bear = bear(world, on_floor(0, 0));
    for item in [
        &vanilla_items::COD,
        &vanilla_items::SALMON,
        &vanilla_items::WHEAT,
    ] {
        assert!(!bear.is_food(&ItemStack::new(item)), "{}", item.key);
        player
            .inventory
            .lock()
            .set_item_in_hand(InteractionHand::MainHand, ItemStack::new(item));
        let _ = bear.mob_interact(&player, InteractionHand::MainHand);
        assert!(!bear.is_in_love());
    }
}

#[test]
fn cubs_and_adults_sound_different_but_hurt_alike() {
    let adult = detached();
    let cub = detached();
    cub.set_baby(true);
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);

    assert_eq!(
        adult.ambient_sound(),
        Some(&sound_events::ENTITY_POLAR_BEAR_AMBIENT)
    );
    assert_eq!(
        cub.ambient_sound(),
        Some(&sound_events::ENTITY_POLAR_BEAR_AMBIENT_BABY)
    );
    for bear in [&adult, &cub] {
        assert_eq!(
            bear.hurt_sound(&source),
            Some(&sound_events::ENTITY_POLAR_BEAR_HURT)
        );
        assert_eq!(
            bear.death_sound(),
            Some(&sound_events::ENTITY_POLAR_BEAR_DEATH)
        );
    }
}

#[test]
fn a_cub_is_small() {
    let cub = detached();
    cub.set_baby(true);
    cub.refresh_dimensions();

    let dimensions = cub.base().dimensions();
    assert_eq!(dimensions.width, BABY_SIZE);
    assert_eq!(dimensions.height, BABY_SIZE);
    assert_eq!(dimensions.eye_height, BABY_EYE_HEIGHT);
}

#[test]
fn polar_bears_spawn_like_animals_on_land_but_on_ice_in_frozen_oceans() {
    let check = |world: &Arc<World>, x: i32| {
        (PolarBearEntity::SPAWN_RULE)(
            &vanilla_entities::POLAR_BEAR,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(x, FLOOR_Y + 1, 0),
            &mut legacy_random(0),
        )
    };
    let land_fixture = field("polar_bear_spawn_land", &vanilla_biomes::SNOWY_PLAINS);
    let land = &land_fixture.world;
    set(land, BlockPos::new(1, FLOOR_Y, 0), &vanilla_blocks::ICE);
    assert!(check(land, 0), "grass on land");
    assert!(!check(land, 1), "ice on land");

    let ocean_fixture = field("polar_bear_spawn_ocean", &vanilla_biomes::FROZEN_OCEAN);
    let ocean = &ocean_fixture.world;
    set(ocean, BlockPos::new(1, FLOOR_Y, 0), &vanilla_blocks::ICE);
    assert!(!check(ocean, 0), "grass in a frozen ocean");
    assert!(check(ocean, 1), "ice in a frozen ocean");
}

#[test]
fn every_polar_bear_after_the_first_in_a_spawn_group_is_a_cub() {
    let fixture = field("polar_bear_spawn_group", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let first = bear(world, on_floor(0, 0));
    let second = bear(world, on_floor(2, 0));
    let difficulty = world.get_current_difficulty_at(first.block_position());

    let group = Mob::finalize_spawn(
        first.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        None,
    );
    let _ = Mob::finalize_spawn(
        second.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        group,
    );

    assert!(!AgeableMob::is_baby(first.as_ref()));
    assert!(AgeableMob::is_baby(second.as_ref()));
}
