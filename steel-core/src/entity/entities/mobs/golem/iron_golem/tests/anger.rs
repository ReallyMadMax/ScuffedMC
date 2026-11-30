//! Holding a grudge (vanilla `NeutralMob`).

use std::sync::Arc;

use steel_registry::vanilla_damage_types;
use steel_registry::vanilla_game_rules::{FORGIVE_DEAD_PLAYERS, UNIVERSAL_ANGER};
use steel_utils::TICKS_PER_SECOND;

use super::super::PERSISTENT_ANGER_SECONDS_MAX;
use super::{field, is_target, on_floor, shared, spawn_golem, spawn_player, tick, tick_until};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::{Entity, EntityReference, LivingEntity, Mob, NO_ANGER_END_TIME, NeutralMob};
use crate::player::Player;
use crate::test_support::advance_test_game_time_to;

/// Long enough for the target goals, whose player search rolls one chance in five, to react.
const REACT_TICKS: usize = 200;
/// Ticks the golem lives before it is hit, so the hit is newer than any goal has seen.
const WARMUP_TICKS: usize = 2;
/// The longest the golem stays angry once its target is gone.
const LONGEST_ANGER: i64 = PERSISTENT_ANGER_SECONDS_MAX * TICKS_PER_SECOND as i64;
const HIT_DAMAGE: f32 = 1.0;

fn player_hit(player: &Arc<Player>) -> DamageSource {
    DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, shared(player))
}

#[test]
fn a_player_who_hits_it_is_fought_until_the_anger_wears_off() {
    let fixture = field("iron_golem_grudge");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 11.5));
    for _ in 0..WARMUP_TICKS {
        tick(world, &golem);
    }

    assert!(golem.hurt_server(world, &player_hit(&player), HIT_DAMAGE));
    assert!(
        tick_until(world, &golem, REACT_TICKS, || is_target(
            &golem,
            player.as_ref()
        )),
        "the golem turns on the player"
    );
    assert!(golem.is_angry());
    assert_eq!(
        golem.persistent_anger_target().map(|target| target.uuid()),
        Some(player.uuid())
    );

    // Out of the golem's follow range, the player is no longer chased, but not forgiven.
    let far_away = on_floor(8.5, 30.5);
    assert!(player.try_set_position(far_away).is_ok());
    assert!(tick_until(world, &golem, REACT_TICKS, || golem
        .target()
        .is_none()));
    assert!(golem.is_angry());

    // Back in sight, the grudge alone picks the fight up again.
    assert!(player.try_set_position(on_floor(8.5, 14.5)).is_ok());
    assert!(
        tick_until(world, &golem, REACT_TICKS, || is_target(
            &golem,
            player.as_ref()
        )),
        "the golem remembers the player"
    );
    assert!(player.try_set_position(far_away).is_ok());
    assert!(tick_until(world, &golem, REACT_TICKS, || golem
        .target()
        .is_none()));

    advance_test_game_time_to(world, world.game_time() + LONGEST_ANGER);
    tick(world, &golem);
    assert!(!golem.is_angry());
    assert!(golem.persistent_anger_target().is_none());
    assert_eq!(golem.persistent_anger_end_time(), NO_ANGER_END_TIME);
}

#[test]
fn the_anger_lasts_as_long_as_its_target_is_around() {
    let fixture = field("iron_golem_anger_kept");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 11.5));
    assert!(golem.set_target(Some(&shared(&player))));

    golem.update_persistent_anger(world, true);
    assert_eq!(
        golem.persistent_anger_target().map(|target| target.uuid()),
        Some(player.uuid()),
        "the target becomes the grudge"
    );

    advance_test_game_time_to(world, world.game_time() + LONGEST_ANGER);
    golem.update_persistent_anger(world, true);
    assert!(
        golem.is_angry(),
        "the timer restarts while the target is there"
    );

    assert!(golem.set_target(None));
    advance_test_game_time_to(world, world.game_time() + LONGEST_ANGER);
    golem.update_persistent_anger(world, true);
    assert!(!golem.is_angry());
    assert!(golem.persistent_anger_target().is_none());
}

#[test]
fn a_player_built_golem_never_turns_on_players() {
    let fixture = field("iron_golem_player_built");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_player_created(true);
    let player = spawn_player(world, on_floor(8.5, 11.5));
    for _ in 0..WARMUP_TICKS {
        tick(world, &golem);
    }

    assert!(
        !TargetingConditions::for_combat()
            .ignore_line_of_sight()
            .test(world, Some(golem.as_ref()), player.as_ref()),
        "target searches ask the golem itself whether it may attack"
    );

    assert!(golem.hurt_server(world, &player_hit(&player), HIT_DAMAGE));
    for _ in 0..REACT_TICKS {
        tick(world, &golem);
        assert!(golem.target().is_none());
    }
}

#[test]
fn universal_anger_turns_a_hit_into_anger_at_the_nearest_player() {
    let fixture = field("iron_golem_universal_anger");
    let world = &fixture.world;
    assert!(world.set_game_rule(&UNIVERSAL_ANGER, true));
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let attacker = spawn_player(world, on_floor(8.5, 13.5));
    let bystander = spawn_player(world, on_floor(8.5, 10.5));
    for _ in 0..WARMUP_TICKS {
        tick(world, &golem);
    }

    assert!(golem.hurt_server(world, &player_hit(&attacker), HIT_DAMAGE));
    assert!(
        tick_until(world, &golem, REACT_TICKS, || is_target(
            &golem,
            bystander.as_ref()
        )),
        "the nearest player gets the blame"
    );
    assert_eq!(
        golem.persistent_anger_target().map(|target| target.uuid()),
        Some(bystander.uuid())
    );
}

#[test]
fn a_dead_player_is_forgiven_only_under_forgive_dead_players() {
    let fixture = field("iron_golem_forgives");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let death = DamageSource::environment(&vanilla_damage_types::GENERIC);
    let hold_grudge_until_death = |forgive: bool| {
        let player = spawn_player(world, on_floor(8.5, 11.5));
        golem.set_persistent_anger_target(Some(EntityReference::from_entity(&shared(&player))));
        golem.start_persistent_anger_timer();
        assert!(world.set_game_rule(&FORGIVE_DEAD_PLAYERS, forgive));
        LivingEntity::die(player.as_ref(), &death);
        player
    };

    let unforgiven = hold_grudge_until_death(false);
    assert!(golem.persistent_anger_target().is_some());
    assert!(golem.is_angry());
    golem.player_died(world, &unforgiven);
    assert!(
        golem.persistent_anger_target().is_some(),
        "the golem itself checks the rule too"
    );

    hold_grudge_until_death(true);
    assert!(golem.persistent_anger_target().is_none());
    assert!(!golem.is_angry());
}
