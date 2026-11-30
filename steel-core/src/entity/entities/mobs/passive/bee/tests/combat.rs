//! Stinging, losing the stinger and dying, and drowning.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_mob_effects};
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, TICKS_PER_SECOND};

use super::super::{BeeEntity, POISON_SECONDS_HARD, POISON_SECONDS_NORMAL, STING_DEATH_COUNTDOWN};
use super::{center, field, on_floor, set, shared, spawn_bee, tick, tick_until};
use crate::entity::entities::PigEntity;
use crate::entity::{Entity, EntityReference, LivingEntity, Mob, NeutralMob, next_entity_id};
use crate::test_support::TestWorld;
use crate::world::World;

/// Vanilla `customServerAiStep`: a bee takes no drowning damage for this many ticks.
const DROWN_GRACE_TICKS: usize = 20;
const POOL_DEPTH: i32 = 6;

fn spawn_pig(world: &Arc<World>, position: DVec3) -> Arc<PigEntity> {
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PigEntity>::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    pig
}

/// An angry bee and the pig it just stung on `difficulty`, with the pig's poison duration.
struct Sting {
    _fixture: TestWorld,
    bee: Arc<BeeEntity>,
    pig: Arc<PigEntity>,
    poison: Option<i32>,
}

fn sting_on(key: &'static str, difficulty: Difficulty) -> Sting {
    let fixture = field(key);
    let world = &fixture.world;
    world.set_difficulty(difficulty);
    let bee = spawn_bee(world, center(on_floor(0, 0)));
    let pig = spawn_pig(world, center(on_floor(1, 0)));
    bee.set_persistent_anger_target(Some(EntityReference::from_entity(&shared(&pig))));
    bee.set_time_to_remain_angry(i64::from(TICKS_PER_SECOND) * 10);
    let bee_entity = shared(&bee);
    let pig_entity = shared(&pig);

    assert!(
        bee.do_hurt_target(&bee_entity, world, &pig_entity),
        "the sting lands"
    );
    let poison = pig
        .mob_effect(vanilla_mob_effects::POISON)
        .map(|effect| effect.duration());
    Sting {
        _fixture: fixture,
        bee,
        pig,
        poison,
    }
}

#[test]
fn a_sting_poisons_for_ten_seconds_on_normal_and_eighteen_on_hard() {
    let easy = sting_on("bee_sting_easy", Difficulty::Easy);
    assert_eq!(easy.poison, None, "easy stings carry no poison");

    let normal = sting_on("bee_sting_normal", Difficulty::Normal);
    assert_eq!(
        normal.poison,
        Some(POISON_SECONDS_NORMAL * TICKS_PER_SECOND)
    );

    let hard = sting_on("bee_sting_hard", Difficulty::Hard);
    assert_eq!(hard.poison, Some(POISON_SECONDS_HARD * TICKS_PER_SECOND));
}

#[test]
fn stinging_costs_the_stinger_and_ends_the_anger() {
    let sting = sting_on("bee_sting_loses_stinger", Difficulty::Normal);
    let (bee, pig) = (&sting.bee, &sting.pig);

    assert!(bee.has_stung());
    assert!(!bee.is_angry());
    assert!(bee.persistent_anger_target().is_none());
    assert!(bee.target().is_none());
    assert_eq!(pig.stinger_count(), 1, "the stinger stays in the pig");
    assert!(pig.get_health() < pig.get_max_health());
}

#[test]
fn a_bee_without_its_stinger_dies_within_the_countdown() {
    let fixture = field("bee_sting_death");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0)));
    bee.set_has_stung(true);

    let mut ticks = 0;
    let died = tick_until(world, &bee, STING_DEATH_COUNTDOWN as usize + 1, || {
        ticks += 1;
        bee.is_dead_or_dying()
    });
    assert!(died, "the bee dies by the end of its countdown");
    // Vanilla rolls every fifth tick, with the odds shrinking towards certainty.
    assert_eq!(ticks % 5, 0, "death comes on a rolled tick, not at {ticks}");
}

#[test]
fn a_bee_with_its_stinger_lives_on() {
    let fixture = field("bee_sting_keeps_living");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0)));

    for _ in 0..STING_DEATH_COUNTDOWN {
        tick(world, &bee);
    }
    assert!(!bee.is_dead_or_dying());
}

#[test]
fn a_bee_starts_drowning_after_twenty_ticks_under_water() {
    let fixture = field("bee_drowning");
    let world = &fixture.world;
    // A glass-walled well, so the bee can only drift up out of it.
    let bottom = on_floor(0, 0);
    for y in 0..POOL_DEPTH {
        for dx in -1..=1 {
            for dz in -1..=1 {
                let pos = BlockPos::new(bottom.x() + dx, bottom.y() + y, bottom.z() + dz);
                let block = if dx == 0 && dz == 0 {
                    &vanilla_blocks::WATER
                } else {
                    &vanilla_blocks::GLASS
                };
                set(world, pos, block);
            }
        }
    }
    let bee = spawn_bee(world, DVec3::new(0.5, f64::from(bottom.y()), 0.5));
    let full = bee.get_max_health();

    for _ in 0..DROWN_GRACE_TICKS {
        tick(world, &bee);
    }
    assert!(bee.is_in_water(), "the bee is still under water");
    assert!(
        (bee.get_health() - full).abs() < f32::EPSILON,
        "no drowning yet"
    );

    tick(world, &bee);
    assert!(
        bee.get_health() < full,
        "the bee drowns from the 21st tick on"
    );
}
