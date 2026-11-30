//! Vanilla `WanderingTraderSpawner`: when and where traders turn up.

use std::sync::Arc;

use steel_registry::{RegistryEntry as _, vanilla_entities, vanilla_game_rules, vanilla_poi_types};
use steel_utils::random::RandomSource;
use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::super::spawner::{
    DEFAULT_SPAWN_DELAY, MIN_SPAWN_CHANCE, WanderingTraderData, WanderingTraderSpawner,
};
use super::{field, on_floor, spawn_player};
use crate::entity::entities::{TraderLlamaEntity, WanderingTraderEntity};
use crate::entity::leash::Leashable as _;
use crate::entity::{AgeableMob, Entity as _, Mob as _, SharedEntity};
use crate::test_support::{TestWorld, legacy_random, tick_test_world};
use crate::world::World;

/// Vanilla `DEFAULT_TICK_DELAY`.
const TICK_DELAY: usize = 1200;
/// Seeds to try before concluding no roll ever spawns a trader in the test field.
const SEEDS: u64 = 256;

fn traders(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::new(-64.0, -64.0, -64.0, 64.0, 320.0, 64.0),
        |entity| entity.entity_type() == &vanilla_entities::WANDERING_TRADER,
    )
}

/// A spawner about to attempt a spawn on its next wake, with the maximum chance.
fn due_spawner(random: RandomSource) -> WanderingTraderSpawner {
    WanderingTraderSpawner::with_random(
        WanderingTraderData {
            spawn_delay: i32::try_from(TICK_DELAY).expect("small delay"),
            spawn_chance: 75,
        },
        random,
    )
}

fn tick_spawner(world: &Arc<World>, spawner: &mut WanderingTraderSpawner, ticks: usize) {
    for _ in 0..ticks {
        spawner.tick(world);
    }
}

#[test]
fn the_spawn_delay_runs_down_once_a_minute_and_the_chance_rises() {
    let fixture = field("wandering_trader_spawner_delay");
    let world = &fixture.world;
    let mut spawner =
        WanderingTraderSpawner::with_random(WanderingTraderData::default(), legacy_random(0));

    tick_spawner(world, &mut spawner, TICK_DELAY - 1);
    assert_eq!(spawner.data().spawn_delay, DEFAULT_SPAWN_DELAY);
    tick_spawner(world, &mut spawner, 1);
    assert_eq!(
        spawner.data().spawn_delay,
        DEFAULT_SPAWN_DELAY - i32::try_from(TICK_DELAY).expect("small delay")
    );

    // A day later the attempt comes; with no player there is nobody to visit, which
    // vanilla counts as a success and resets the chance.
    tick_spawner(
        world,
        &mut spawner,
        DEFAULT_SPAWN_DELAY as usize - TICK_DELAY,
    );
    assert_eq!(spawner.data().spawn_delay, DEFAULT_SPAWN_DELAY);
    assert!(spawner.data().spawn_chance >= MIN_SPAWN_CHANCE);
    assert!(traders(world).is_empty());
}

#[test]
fn the_game_rule_stops_the_spawner() {
    let fixture = field("wandering_trader_spawner_rule");
    let world = &fixture.world;
    world.set_game_rule(&vanilla_game_rules::SPAWN_WANDERING_TRADERS, false);
    let mut spawner = due_spawner(legacy_random(0));

    tick_spawner(world, &mut spawner, TICK_DELAY * 2);

    assert_eq!(spawner.data().spawn_delay, 1200, "nothing counts down");
}

/// The first seed whose roll spawns a trader in the test field, and the trader.
fn spawned_trader(
    key: &'static str,
    with_bell: Option<BlockPos>,
) -> (TestWorld, SharedEntity, BlockPos) {
    for seed in 0..SEEDS {
        let fixture = field(key);
        let world = &fixture.world;
        let player = spawn_player(world, on_floor(8.5, 8.5));
        if let Some(bell) = with_bell {
            let meeting = &vanilla_poi_types::MEETING;
            world
                .poi_storage
                .lock()
                .add(bell, meeting.id(), meeting.ticket_count);
        }
        let mut spawner = due_spawner(legacy_random(seed));
        tick_spawner(world, &mut spawner, TICK_DELAY);
        if let Some(trader) = traders(world).into_iter().next() {
            assert_eq!(
                spawner.data().spawn_chance,
                MIN_SPAWN_CHANCE,
                "a spawn resets the chance"
            );
            return (fixture, trader, player.block_position());
        }
    }
    panic!("no seed below {SEEDS} spawned a trader");
}

fn as_trader(entity: &SharedEntity) -> &WanderingTraderEntity {
    entity
        .downcast_ref::<WanderingTraderEntity>()
        .expect("a wandering trader")
}

#[test]
fn a_trader_comes_to_a_random_player_and_heads_for_them() {
    let (_fixture, trader, player_pos) = spawned_trader("wandering_trader_spawner_player", None);
    let trader = as_trader(&trader);

    assert_eq!(trader.despawn_delay(), 48_000);
    assert_eq!(trader.wander_target(), Some(player_pos));
    assert_eq!(trader.home_position(), player_pos);
    assert_eq!(trader.home_radius(), 16);
}

#[test]
fn a_trader_heads_for_a_bell_near_the_player() {
    let bell = BlockPos::new(20, 64, 20);
    let (_fixture, trader, _player_pos) =
        spawned_trader("wandering_trader_spawner_bell", Some(bell));
    let trader = as_trader(&trader);

    assert_eq!(trader.wander_target(), Some(bell));
    assert_eq!(trader.home_position(), bell);
}

#[test]
fn the_world_tick_runs_the_overworld_spawner() {
    for seed in 0..SEEDS {
        let fixture = field("wandering_trader_spawner_world");
        let world = &fixture.world;
        let _player = spawn_player(world, on_floor(8.5, 8.5));
        *world.wandering_trader_spawner.lock() = Some(due_spawner(legacy_random(seed)));
        for tick in 0..TICK_DELAY as u64 {
            tick_test_world(world, tick, true);
        }
        if !traders(world).is_empty() {
            return;
        }
    }
    panic!("no seed below {SEEDS} spawned a trader through the world tick");
}

/// Vanilla `spawn`: the two `tryToSpawnLlamaFor` attempts.
const TRADER_LLAMAS: usize = 2;

#[test]
fn a_trader_arrives_leading_two_adult_trader_llamas() {
    let (fixture, trader, _) = spawned_trader("wandering_trader_spawner_llamas", None);
    let llamas = fixture.world.get_entities_in_aabb_matching(
        &WorldAabb::new(-64.0, -64.0, -64.0, 64.0, 320.0, 64.0),
        |entity| entity.entity_type() == &vanilla_entities::TRADER_LLAMA,
    );

    assert_eq!(llamas.len(), TRADER_LLAMAS);
    for llama in &llamas {
        let llama = llama
            .downcast_ref::<TraderLlamaEntity>()
            .expect("a trader llama");
        assert_eq!(
            llama.leash_holder().map(|holder| holder.id()),
            Some(trader.id()),
            "led by the trader"
        );
        assert!(!AgeableMob::is_baby(llama), "event spawns are adults");
        assert!(llama.position().distance(trader.position()) <= 6.0);
    }
}
