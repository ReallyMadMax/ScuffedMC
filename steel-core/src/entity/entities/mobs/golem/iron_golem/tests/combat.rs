//! What the golem fights, and how hard it hits.

use std::sync::Arc;

use steel_registry::{vanilla_attributes, vanilla_entities};

use super::super::{ATTACK_ANIMATION_TICKS, ATTACK_KNOCK_UP};
use super::{TestCreeper, field, is_target, on_floor, shared, spawn_golem, tick, tick_until};
use crate::entity::entities::PigEntity;
use crate::entity::entities::mobs::hostile::EndermiteEntity;
use crate::entity::{Entity, LivingEntity, Mob, NeutralMob, next_entity_id};
use crate::world::World;

/// Long enough for the enemy search, which rolls one chance in three, to run many times.
const SEARCH_TICKS: usize = 100;
/// Long enough to walk over and land a couple of hits.
const ATTACK_TICKS: usize = 200;
/// Vanilla's 15 attack damage hits for half of it plus up to one less than all of it.
const MIN_HIT: f32 = 7.5;
const MAX_HIT: f32 = 21.5;
/// Health that no golem hit can take in one go.
const TOUGH_TARGET_HEALTH: f64 = 100.0;

#[test]
fn hunts_hostile_mobs_but_leaves_creepers_alone() {
    let fixture = field("iron_golem_hunts_enemies");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let creeper = TestCreeper::spawn(world, on_floor(11.5, 8.5));

    for _ in 0..SEARCH_TICKS {
        tick(world, &golem);
        assert!(golem.target().is_none(), "a creeper is never a target");
    }
    assert!(!Mob::can_attack(golem.as_ref(), creeper.as_ref()));

    let endermite = Arc::new(EndermiteEntity::new(
        &vanilla_entities::ENDERMITE,
        next_entity_id(),
        on_floor(5.5, 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(shared(&endermite))
        .expect("the endermite attaches to the loaded chunk");

    assert!(
        tick_until(world, &golem, SEARCH_TICKS, || is_target(
            &golem,
            endermite.as_ref()
        )),
        "the golem goes after the endermite"
    );
    assert!(
        tick_until(world, &golem, ATTACK_TICKS, || endermite.is_dead_or_dying()),
        "and beats it"
    );
    assert!(!creeper.is_dead_or_dying());
    assert!(
        !golem.is_angry() && golem.persistent_anger_target().is_none(),
        "a dead mob is no grudge"
    );
}

/// A pig that survives any single golem hit.
fn tough_pig(world: &Arc<World>) -> Arc<PigEntity> {
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        on_floor(10.0, 8.5),
        Arc::downgrade(world),
    ));
    pig.attributes()
        .lock()
        .set_base_value(vanilla_attributes::MAX_HEALTH, TOUGH_TARGET_HEALTH);
    pig.set_health(pig.get_max_health());
    world
        .try_add_entity(shared(&pig))
        .expect("the pig attaches to the loaded chunk");
    pig
}

#[test]
fn a_hit_deals_half_to_one_and_a_half_attack_damage_and_throws_the_target_up() {
    let fixture = field("iron_golem_hit");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let pig = tough_pig(world);
    let rising_before = pig.velocity().y;

    assert!(golem.do_hurt_target(&shared(&golem), world, &shared(&pig)));

    let damage = pig.get_max_health() - pig.get_health();
    assert!(
        (MIN_HIT..=MAX_HIT).contains(&damage),
        "a golem hit dealt {damage}"
    );
    assert_eq!(
        damage.fract(),
        MIN_HIT.fract(),
        "whole steps above the minimum"
    );
    assert_eq!(pig.velocity().y - rising_before, ATTACK_KNOCK_UP);
    assert_eq!(golem.attack_animation_tick(), ATTACK_ANIMATION_TICKS);

    tick(world, &golem);
    assert_eq!(golem.attack_animation_tick(), ATTACK_ANIMATION_TICKS - 1);
}

#[test]
fn knockback_resistance_cancels_the_throw() {
    let fixture = field("iron_golem_hit_golem");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let other = spawn_golem(world, on_floor(10.5, 8.5));
    let rising_before = other.velocity().y;

    assert!(golem.do_hurt_target(&shared(&golem), world, &shared(&other)));

    assert!(other.get_health() < other.get_max_health());
    assert_eq!(
        other.velocity().y,
        rising_before,
        "a golem resists all knockback"
    );
}

/// Many times the one-in-twenty chance a push picks a fight.
const PUSHES: usize = 1000;

#[test]
fn bumping_into_an_enemy_now_and_then_picks_a_fight_but_never_with_a_creeper() {
    let fixture = field("iron_golem_push");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let creeper = TestCreeper::spawn(world, on_floor(9.0, 8.5));
    let endermite = Arc::new(EndermiteEntity::new(
        &vanilla_entities::ENDERMITE,
        next_entity_id(),
        on_floor(8.0, 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(shared(&endermite))
        .expect("the endermite attaches to the loaded chunk");

    for _ in 0..PUSHES {
        golem.push_entities_in_order(&[shared(&creeper)]);
    }
    assert!(
        golem.target().is_none(),
        "a creeper is never pushed into a fight"
    );

    assert!((0..PUSHES).any(|_| {
        golem.push_entities_in_order(&[shared(&endermite)]);
        is_target(&golem, endermite.as_ref())
    }));
}
