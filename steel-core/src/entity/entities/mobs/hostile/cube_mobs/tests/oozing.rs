//! Oozing mobs leaving slimes behind when they die.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_game_rules::MAX_ENTITY_CRAMMING;
use steel_registry::{vanilla_entities, vanilla_mob_effects};

use super::{cubes_of_type, field, on_floor, spawn_slime, tick_until};
use crate::entity::entities::PigEntity;
use crate::entity::{Entity, LivingEntity, MobEffectInstance, RemovalReason, next_entity_id};
use crate::world::World;

/// Death takes 20 ticks before the corpse is removed; allow a little slack.
const DEATH_TICKS: usize = 40;
const OOZING_TICKS: i32 = 600;

fn oozing_pig(world: &Arc<World>, position: DVec3) -> Arc<PigEntity> {
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PigEntity>::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    assert!(pig.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::OOZING,
        OOZING_TICKS,
        0
    )));
    pig
}

fn kill_and_remove(world: &Arc<World>, pig: &Arc<PigEntity>) {
    pig.kill(world);
    assert!(
        tick_until(world, pig, DEATH_TICKS, || pig.is_removed()),
        "the dead pig is removed"
    );
}

#[test]
fn an_oozing_mob_leaves_two_size_two_slimes_where_it_died() {
    let fixture = field("cube_mob_oozing");
    let world = &fixture.world;
    let pig = oozing_pig(world, on_floor(0.5, 0.5));
    kill_and_remove(world, &pig);

    let slimes = cubes_of_type(world, &vanilla_entities::SLIME, pig.as_ref());
    assert_eq!(slimes.len(), 2);
    for slime in &slimes {
        let cube = slime.as_cube_mob().expect("an oozing slime is a cube mob");
        assert_eq!(cube.size(), 2);
        assert_eq!(cube.get_health(), 4.0);
        let offset = slime.position() - pig.position();
        assert_eq!((offset.x, offset.y, offset.z), (0.0, 0.5, 0.0));
    }
}

#[test]
fn oozing_respects_the_cramming_limit_and_only_killing() {
    let fixture = field("cube_mob_oozing_cramming");
    let world = &fixture.world;
    world.set_game_rule(&MAX_ENTITY_CRAMMING, 3);
    let crammed_at = on_floor(0.5, 0.5);
    let existing = [
        spawn_slime(world, crammed_at, 1),
        spawn_slime(world, crammed_at, 1),
    ];
    let pig = oozing_pig(world, crammed_at);
    kill_and_remove(world, &pig);
    assert_eq!(
        cubes_of_type(world, &vanilla_entities::SLIME, pig.as_ref()).len(),
        existing.len() + 1,
        "only one more slime fits under the limit"
    );

    world.set_game_rule(&MAX_ENTITY_CRAMMING, 0);
    let uncapped = oozing_pig(world, on_floor(8.5, 8.5));
    let before = cubes_of_type(world, &vanilla_entities::SLIME, uncapped.as_ref()).len();
    kill_and_remove(world, &uncapped);
    assert_eq!(
        cubes_of_type(world, &vanilla_entities::SLIME, uncapped.as_ref()).len(),
        before + 2,
        "a limit below one turns cramming off"
    );

    let discarded = oozing_pig(world, on_floor(-8.5, -8.5));
    let before = cubes_of_type(world, &vanilla_entities::SLIME, discarded.as_ref()).len();
    discarded.set_removed(RemovalReason::Discarded);
    assert_eq!(
        cubes_of_type(world, &vanilla_entities::SLIME, discarded.as_ref()).len(),
        before
    );
    assert!(
        discarded.active_mob_effects().is_empty(),
        "removal forgets the effects"
    );
}
