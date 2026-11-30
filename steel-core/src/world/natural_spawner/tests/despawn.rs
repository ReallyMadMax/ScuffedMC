//! Vanilla `Mob.checkDespawn` against real players, which natural spawning relies on to
//! free up the mob caps.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_biomes, vanilla_entities};
use steel_utils::types::{Difficulty, GameType};

use super::{add_entity, add_player, loaded_world, on_floor};
use crate::entity::SharedEntity;
use crate::world::World;

/// Vanilla `MobCategory.MONSTER.getDespawnDistance`.
const DESPAWN_DISTANCE: f64 = 128.0;
/// Vanilla `getNoDespawnDistance`.
const NO_DESPAWN_DISTANCE: f64 = 32.0;
/// Idle ticks after which far mobs may despawn at random.
const RANDOM_DESPAWN_IDLE_TICKS: i32 = 601;
/// Despawn checks for a 1 in 800 chance to show up.
const RANDOM_DESPAWN_CHECKS: usize = 20_000;

fn player_at_distance(world: &Arc<World>, distance: f64, game_type: GameType) {
    let origin = on_floor(0, 0);
    add_player(
        world,
        DVec3::new(origin.x + distance, origin.y, origin.z),
        game_type,
    );
}

fn add_slime_and_cow(world: &Arc<World>) -> (SharedEntity, SharedEntity) {
    (
        add_entity(world, &vanilla_entities::SLIME, on_floor(0, 0)),
        add_entity(world, &vanilla_entities::COW, on_floor(0, 0)),
    )
}

#[test]
fn far_monsters_despawn_and_animals_stay() {
    let fixture = loaded_world("despawn_far", &vanilla_biomes::PLAINS, 0);
    let world = &fixture.world;
    let (slime, cow) = add_slime_and_cow(world);
    // Without players nothing despawns.
    slime.check_despawn();
    assert!(!slime.is_removed());

    player_at_distance(world, DESPAWN_DISTANCE + 1.0, GameType::Survival);
    slime.check_despawn();
    cow.check_despawn();
    assert!(slime.is_removed());
    assert!(!cow.is_removed(), "animals do not despawn when far away");
}

#[test]
fn persistent_mobs_and_spectator_distances_keep_mobs() {
    let fixture = loaded_world("despawn_persistent", &vanilla_biomes::PLAINS, 0);
    let world = &fixture.world;
    let (slime, _) = add_slime_and_cow(world);
    let persistent = add_entity(world, &vanilla_entities::SLIME, on_floor(0, 0));
    let Some(persistent_mob) = persistent.as_mob() else {
        panic!("a slime is a mob");
    };
    persistent_mob.set_persistence_required();
    // A spectator nearby does not count as the nearest player.
    player_at_distance(world, 2.0, GameType::Spectator);
    player_at_distance(world, DESPAWN_DISTANCE + 1.0, GameType::Survival);

    persistent.check_despawn();
    slime.check_despawn();
    assert!(!persistent.is_removed());
    assert!(slime.is_removed());
}

#[test]
fn peaceful_removes_mobs_not_allowed_in_peaceful() {
    let fixture = loaded_world("despawn_peaceful", &vanilla_biomes::PLAINS, 0);
    let world = &fixture.world;
    let (slime, cow) = add_slime_and_cow(world);
    player_at_distance(world, 2.0, GameType::Survival);
    world.set_difficulty(Difficulty::Peaceful);

    slime.check_despawn();
    cow.check_despawn();
    assert!(slime.is_removed());
    assert!(!cow.is_removed());
}

/// Runs despawn checks on an idle slime with a player `distance` away, returning the slime.
fn idle_slime_checks(key: &'static str, distance: f64) -> SharedEntity {
    let fixture = loaded_world(key, &vanilla_biomes::PLAINS, 0);
    let world = &fixture.world;
    let slime = add_entity(world, &vanilla_entities::SLIME, on_floor(0, 0));
    player_at_distance(world, distance, GameType::Survival);
    let Some(mob) = slime.as_mob() else {
        panic!("a slime is a mob");
    };
    for _ in 0..RANDOM_DESPAWN_CHECKS {
        mob.set_no_action_time(RANDOM_DESPAWN_IDLE_TICKS);
        slime.check_despawn();
        if slime.is_removed() {
            break;
        }
    }
    slime
}

#[test]
fn idle_mobs_beyond_the_no_despawn_distance_despawn_at_random() {
    let near = idle_slime_checks("despawn_random_near", NO_DESPAWN_DISTANCE - 1.0);
    assert!(!near.is_removed());
    let Some(near_mob) = near.as_mob() else {
        panic!("a slime is a mob");
    };
    assert_eq!(
        near_mob.no_action_time(),
        0,
        "a close player resets the idle time"
    );

    let far = idle_slime_checks("despawn_random_far", NO_DESPAWN_DISTANCE + 1.0);
    assert!(far.is_removed());
}
