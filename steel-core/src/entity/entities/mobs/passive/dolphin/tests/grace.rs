//! Dolphins give swimming players Dolphin's Grace.

use glam::DVec3;
use steel_registry::vanilla_mob_effects;

use super::{IN_WATER, dolphin, pool, spawn_player, tick};
use crate::entity::{Entity, LivingEntity};

/// Ticks within which the dolphin's goals notice the player.
const NOTICE_TICKS: usize = 10;
/// Vanilla `DolphinSwimWithPlayerGoal` grants the effect for this many ticks.
const GRACE_TICKS: i32 = 100;

#[test]
fn a_dolphin_graces_a_nearby_swimming_player() {
    let fixture = pool("dolphin_grace");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    let player = spawn_player(world, IN_WATER + DVec3::new(3.0, 0.0, 0.0));
    player.set_shared_swimming(true);
    assert!(player.is_swimming());

    for _ in 0..NOTICE_TICKS {
        tick(world, &dolphin);
        if player.has_mob_effect(vanilla_mob_effects::DOLPHINS_GRACE) {
            break;
        }
    }

    let Some(grace) = player.mob_effect(vanilla_mob_effects::DOLPHINS_GRACE) else {
        panic!("the swimming player gets Dolphin's Grace");
    };
    assert!(grace.duration() <= GRACE_TICKS && grace.duration() > GRACE_TICKS - 5);
}

#[test]
fn a_dolphin_ignores_players_that_are_not_swimming() {
    let fixture = pool("dolphin_no_grace");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    let player = spawn_player(world, IN_WATER + DVec3::new(3.0, 0.0, 0.0));

    for _ in 0..NOTICE_TICKS {
        tick(world, &dolphin);
    }

    assert!(!player.has_mob_effect(vanilla_mob_effects::DOLPHINS_GRACE));
}
