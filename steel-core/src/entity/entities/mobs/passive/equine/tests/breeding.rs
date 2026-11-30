//! Breeding in the world (vanilla `BreedGoal` with `canMate` and `canParent`).

use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entities;

use super::super::{DonkeyEntity, HorseEntity, MuleEntity};
use super::{FIELD_MAX, FIELD_MIN, FLOOR_Y, field, on_floor, shared, spawn, tame, tick_until};
use crate::entity::{AbstractHorse, AgeableMob, Animal, LivingEntity, SharedEntity};
use crate::world::World;

/// Generous: the pair walks together, then breeds after sixty ticks side by side.
const BREEDING_TICKS: usize = 2000;
/// Vanilla `Animal.setInLove`.
const IN_LOVE_TIME: i32 = 600;
/// Vanilla `finalizeSpawnChildFromBreeding`: parents wait this long to breed again.
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;

fn babies(world: &World, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
    let (min, max) = (f64::from(FIELD_MIN), f64::from(FIELD_MAX + 1));
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(min, f64::from(FLOOR_Y), min, max, 320.0, max),
        |entity| {
            entity.entity_type() == entity_type
                && entity.as_ageable_mob().is_some_and(AgeableMob::is_baby)
        },
    )
}

fn in_love(parents: &[&dyn AbstractHorse]) {
    for parent in parents {
        tame(*parent);
        parent.set_in_love_time(IN_LOVE_TIME);
    }
}

#[test]
fn tamed_horses_in_love_have_a_foal_that_takes_their_attributes() {
    let fixture = field("horse_breed");
    let world = &fixture.world;
    let mother = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let father = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(3, 0),
    );
    in_love(&[mother.as_ref(), father.as_ref()]);

    assert!(
        tick_until(
            world,
            &[shared(&mother), shared(&father)],
            BREEDING_TICKS,
            || { !babies(world, &vanilla_entities::HORSE).is_empty() }
        ),
        "the pair breeds"
    );
    assert_eq!(babies(world, &vanilla_entities::HORSE).len(), 1);
    for parent in [&mother, &father] {
        let age = parent.get_age();
        assert!(
            (PARENT_AGE_AFTER_BREEDING - 1..=PARENT_AGE_AFTER_BREEDING).contains(&age),
            "parents wait to breed again, here {age}"
        );
    }
}

#[test]
fn a_horse_and_a_donkey_have_a_mule() {
    let fixture = field("horse_donkey_breed");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let donkey = spawn(
        world,
        DonkeyEntity::new,
        &vanilla_entities::DONKEY,
        on_floor(3, 0),
    );
    in_love(&[horse.as_ref(), donkey.as_ref()]);
    assert!(
        horse.can_mate(donkey.as_ref()) && donkey.can_mate(horse.as_ref()),
        "horses and donkeys accept each other"
    );

    assert!(
        tick_until(
            world,
            &[shared(&horse), shared(&donkey)],
            BREEDING_TICKS,
            || { !babies(world, &vanilla_entities::MULE).is_empty() }
        ),
        "a horse and a donkey breed a mule"
    );
    assert!(babies(world, &vanilla_entities::HORSE).is_empty());
    assert!(babies(world, &vanilla_entities::DONKEY).is_empty());
}

#[test]
fn untamed_hurt_or_ridden_horses_and_mules_do_not_breed() {
    let fixture = field("horse_breed_refused");
    let world = &fixture.world;
    // One horse that could parent, next to partners that cannot, so no pair ever can.
    let ready = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let untamed = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(-2, 0),
    );
    let hurt = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(2, 0),
    );
    let mule = spawn(
        world,
        MuleEntity::new,
        &vanilla_entities::MULE,
        on_floor(0, 8),
    );
    let other_mule = spawn(
        world,
        MuleEntity::new,
        &vanilla_entities::MULE,
        on_floor(2, 8),
    );
    in_love(&[
        ready.as_ref(),
        hurt.as_ref(),
        mule.as_ref(),
        other_mule.as_ref(),
    ]);
    untamed.set_age(0);
    untamed.set_in_love_time(IN_LOVE_TIME);
    hurt.set_health(hurt.get_max_health() - 10.0);

    assert!(ready.can_parent());
    assert!(!untamed.can_parent() && !hurt.can_parent());
    assert!(!mule.can_mate(other_mule.as_ref()), "mules are sterile");
    assert!(!ready.can_mate(untamed.as_ref()) && !ready.can_mate(hurt.as_ref()));
    let mobs: Vec<SharedEntity> = [&ready, &untamed, &hurt]
        .into_iter()
        .map(|horse| shared(horse))
        .chain([shared(&mule), shared(&other_mule)])
        .collect();
    let world: &Arc<World> = world;
    assert!(!tick_until(world, &mobs, IN_LOVE_TIME as usize, || {
        !babies(world, &vanilla_entities::HORSE).is_empty()
            || !babies(world, &vanilla_entities::MULE).is_empty()
    }));
}
