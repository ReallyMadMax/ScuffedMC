//! Puffing up at threats, deflating, and stinging what touches a puffed fish.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{vanilla_entities, vanilla_mob_effects};
use steel_utils::types::GameType;

use super::super::pufferfish::{PUFF_STATE_FULL, PUFF_STATE_MID, PUFF_STATE_SMALL};
use super::{IN_WATER, WATER_TOP_Y, pool, save_and_load, spawn, spawn_player, tick_all};
use crate::entity::entities::{CodEntity, PigEntity, PufferfishEntity};
use crate::entity::{Entity, LivingEntity, RemovalReason, SharedEntity, next_entity_id};
use crate::world::World;

/// Vanilla `Pufferfish.tick`: full puff once the inflate counter passes 40...
const TICKS_TO_FULL: usize = 42;
/// ...and back to small after more than 60 then more than 100 deflating ticks.
const TICKS_TO_SMALL: usize = 60 + 1 + 100 + 1;
/// A threat this close makes the fish puff.
const NEAR: DVec3 = DVec3::new(1.0, 0.0, 0.0);
/// A threat this far away is out of the two-block puff range.
const FAR: DVec3 = DVec3::new(6.0, 0.0, 0.0);
/// A threat that leaves waits this high over the water, out of the puff range of anywhere
/// the fish can swim. Parked [`FAR`] off a roaming fish, it sometimes stood on the bank
/// beside the pool, and a fish that swam to that edge puffed up at it again.
const AWAY_HEIGHT: f64 = 12.0;
/// Vanilla `Pufferfish.getScale` per puff state.
const SCALES: [f32; 3] = [0.5, 0.7, 1.0];

fn pufferfish(world: &Arc<World>) -> Arc<PufferfishEntity> {
    spawn(
        world,
        PufferfishEntity::new(
            &vanilla_entities::PUFFERFISH,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    )
}

/// Where a threat that leaves the fish waits.
fn away() -> DVec3 {
    DVec3::new(IN_WATER.x, f64::from(WATER_TOP_Y) + AWAY_HEIGHT, IN_WATER.z)
}

fn tick(world: &World, fish: &Arc<PufferfishEntity>) {
    let entity: SharedEntity = Arc::<PufferfishEntity>::clone(fish);
    tick_all(world, &[entity]);
}

#[test]
fn a_pufferfish_puffs_up_near_a_threat_and_deflates_once_it_leaves() {
    let fixture = pool("pufferfish_puffs");
    let world = &fixture.world;
    let fish = pufferfish(world);
    let base_width = vanilla_entities::PUFFERFISH.dimensions.width;
    assert_eq!(fish.puff_state(), PUFF_STATE_SMALL);
    assert!((fish.base().dimensions().width - base_width * SCALES[0]).abs() < 1e-6);
    // Pigs scare pufferfish without the fish fleeing them, as it would a player.
    let pig = spawn(
        world,
        PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            IN_WATER + NEAR,
            Arc::downgrade(world),
        ),
    );

    // Record the tick each state starts at; the puff goal itself starts on the goal
    // selector's schedule, but the state machine then runs on exact tick counts.
    let mut changes = vec![(0, PUFF_STATE_SMALL)];
    for tick_index in 1..=TICKS_TO_FULL * 2 {
        // The pig keeps up with the fish, so the threat never leaves the puff range.
        assert!(pig.try_set_position(fish.position() + NEAR).is_ok());
        tick(world, &fish);
        if changes.last().map(|(_, state)| *state) != Some(fish.puff_state()) {
            changes.push((tick_index, fish.puff_state()));
        }
    }
    let [_, (mid_at, PUFF_STATE_MID), (full_at, PUFF_STATE_FULL)] = changes.as_slice() else {
        panic!("it swells in two steps, got {changes:?}");
    };
    assert_eq!(
        full_at - mid_at,
        40,
        "full once the inflate counter passes 40"
    );
    assert!((fish.base().dimensions().width - base_width * SCALES[2]).abs() < 1e-6);

    pig.set_removed(RemovalReason::Discarded);
    let mut changes = vec![(0, PUFF_STATE_FULL)];
    for tick_index in 1..=TICKS_TO_SMALL * 2 {
        tick(world, &fish);
        if changes.last().map(|(_, state)| *state) != Some(fish.puff_state()) {
            changes.push((tick_index, fish.puff_state()));
        }
    }
    let [_, (mid_at, PUFF_STATE_MID), (small_at, PUFF_STATE_SMALL)] = changes.as_slice() else {
        panic!("it shrinks back in two steps, got {changes:?}");
    };
    assert!(
        (61..=63).contains(mid_at),
        "mid once the deflate timer passes 60, after the goal stops: {mid_at}"
    );
    assert_eq!(
        small_at - mid_at,
        40,
        "small once the deflate timer passes 100"
    );
}

#[test]
fn a_returning_threat_restarts_the_deflate_countdown() {
    /// Ticks the fish deflates before the threat comes back, short of the 60 to shrink.
    const PARTIAL_DEFLATE_TICKS: usize = 40;
    let fixture = pool("pufferfish_puffs_again");
    let world = &fixture.world;
    let fish = pufferfish(world);
    let pig = spawn(
        world,
        PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            IN_WATER + NEAR,
            Arc::downgrade(world),
        ),
    );
    let stay_near =
        |fish: &PufferfishEntity| assert!(pig.try_set_position(fish.position() + NEAR).is_ok());
    while fish.puff_state() != PUFF_STATE_FULL {
        stay_near(&fish);
        tick(world, &fish);
    }

    // The threat leaves for a while, then comes back before the fish shrinks.
    assert!(pig.try_set_position(away()).is_ok());
    for _ in 0..PARTIAL_DEFLATE_TICKS {
        tick(world, &fish);
    }
    for _ in 0..PARTIAL_DEFLATE_TICKS {
        stay_near(&fish);
        tick(world, &fish);
    }
    assert_eq!(fish.puff_state(), PUFF_STATE_FULL);

    assert!(pig.try_set_position(away()).is_ok());
    let mut ticks = 0;
    while fish.puff_state() == PUFF_STATE_FULL {
        tick(world, &fish);
        ticks += 1;
        assert!(ticks < TICKS_TO_SMALL, "the fish shrinks eventually");
    }
    assert!(
        (61..=63).contains(&ticks),
        "the countdown starts over once the threat leaves again: {ticks}"
    );
}

#[test]
fn creative_players_do_not_scare_a_pufferfish() {
    let fixture = pool("pufferfish_creative");
    let world = &fixture.world;
    let fish = pufferfish(world);
    let player = spawn_player(world, IN_WATER + NEAR);
    player.restore_game_modes(GameType::Creative, None);

    for _ in 0..TICKS_TO_FULL {
        tick(world, &fish);
    }

    assert_eq!(fish.puff_state(), PUFF_STATE_SMALL);
}

#[test]
fn other_fish_do_not_scare_a_pufferfish() {
    let fixture = pool("pufferfish_not_scared");
    let world = &fixture.world;
    let fish = pufferfish(world);
    let _cod = spawn(
        world,
        CodEntity::new(
            &vanilla_entities::COD,
            next_entity_id(),
            IN_WATER + NEAR,
            Arc::downgrade(world),
        ),
    );

    for _ in 0..TICKS_TO_FULL {
        tick(world, &fish);
    }

    assert_eq!(fish.puff_state(), PUFF_STATE_SMALL);
}

#[test]
fn a_puffed_pufferfish_stings_and_poisons_mobs_it_touches() {
    let fixture = pool("pufferfish_stings_mobs");
    let world = &fixture.world;
    let fish = pufferfish(world);
    fish.set_puff_state(PUFF_STATE_FULL);
    let pig = spawn(
        world,
        PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    );
    let health = pig.get_health();

    tick(world, &fish);

    // A full fish hurts for `1 + 2` and poisons for `60 * 2` ticks.
    assert!((health - pig.get_health() - 3.0).abs() < f32::EPSILON);
    let Some(poison) = pig.mob_effect(vanilla_mob_effects::POISON) else {
        panic!("the sting poisons");
    };
    assert_eq!(poison.duration(), 120);
    assert_eq!(poison.amplifier(), 0);
}

#[test]
fn a_puffed_pufferfish_stings_players_that_touch_it() {
    let fixture = pool("pufferfish_stings_players");
    let world = &fixture.world;
    let fish = pufferfish(world);
    let player = spawn_player(world, IN_WATER + FAR);
    let health = player.get_health();

    Arc::<PufferfishEntity>::clone(&fish).player_touch(&player);
    assert!(
        (player.get_health() - health).abs() < f32::EPSILON,
        "a deflated fish is harmless"
    );

    fish.set_puff_state(PUFF_STATE_MID);
    Arc::<PufferfishEntity>::clone(&fish).player_touch(&player);

    assert!((health - player.get_health() - 2.0).abs() < f32::EPSILON);
    let Some(poison) = player.mob_effect(vanilla_mob_effects::POISON) else {
        panic!("the sting poisons");
    };
    assert_eq!(poison.duration(), 60);
}

#[test]
fn puff_state_saves_and_clamps_on_load() {
    let fixture = pool("pufferfish_saving");
    let world = &fixture.world;
    let fish = pufferfish(world);
    fish.set_puff_state(PUFF_STATE_MID);
    let loaded = pufferfish(world);

    let nbt = save_and_load(fish.as_ref(), loaded.as_ref());
    assert_eq!(nbt.int("PuffState"), Some(PUFF_STATE_MID));
    assert_eq!(loaded.puff_state(), PUFF_STATE_MID);
    let width = vanilla_entities::PUFFERFISH.dimensions.width * SCALES[1];
    assert!((loaded.base().dimensions().width - width).abs() < 1e-6);

    let mut over_full = NbtCompound::new();
    over_full.insert("PuffState", 9);
    let mut bytes = Vec::new();
    over_full.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice()))
        .unwrap_or_else(|error| panic!("test nbt reads back: {error}"));
    loaded.load_additional((&borrowed).into());
    assert_eq!(
        loaded.puff_state(),
        PUFF_STATE_FULL,
        "vanilla caps the state at full"
    );
}
