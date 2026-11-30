//! Pandas fighting back: aggressive pandas rally, others bite once and let it go.

use std::sync::Arc;

use steel_registry::{vanilla_damage_types, vanilla_items};
use steel_utils::Downcast as _;

use super::super::PandaEntity;
use super::super::gene::Gene;
use super::{field, on_floor, shared, spawn_panda, spawn_player, tick};
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, Mob};
use crate::player::Player;
use crate::test_support::dropped_items;
use crate::world::World;

const FIGHT_TICKS: usize = 600;
/// Ticks the pandas live before the hit, so the hit is newer than any goal has seen.
const WARMUP_TICKS: usize = 2;

fn hit(world: &World, panda: &Arc<PandaEntity>, player: &Arc<Player>) {
    let attack = DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, shared(player));
    assert!(panda.hurt_server(world, &attack, 1.0));
}

fn targets(panda: &PandaEntity, player: &Player) -> bool {
    panda
        .target()
        .is_some_and(|target| target.id() == player.id())
}

/// Ticks the pandas, letting the unticked player's hurt cooldown run out as its own tick
/// would, until `done` holds.
fn fight_until(
    world: &World,
    pandas: &[&Arc<PandaEntity>],
    player: &Player,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..FIGHT_TICKS).any(|_| {
        tick(world, pandas);
        player.living_base().decrement_invulnerable_time();
        done()
    })
}

#[test]
fn an_aggressive_panda_fights_back_and_rallies_aggressive_pandas() {
    let fixture = field("panda_aggressive");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Aggressive);
    let ally = spawn_panda(world, on_floor(3, 3), Gene::Aggressive);
    let bystander = spawn_panda(world, on_floor(-3, 3), Gene::Normal);
    let lazy = spawn_panda(world, on_floor(-3, -3), Gene::Lazy);
    let player = spawn_player(world, on_floor(0, 3));
    let all = [&panda, &ally, &bystander, &lazy];
    for _ in 0..WARMUP_TICKS {
        tick(world, &all);
    }

    hit(world, &panda, &player);
    let full = player.get_health();
    assert!(fight_until(world, &all, &player, || player.get_health() < full));
    assert!(targets(&panda, &player), "an aggressive panda keeps at it");
    assert!(targets(&ally, &player), "aggressive pandas join in");
    assert!(!targets(&bystander, &player), "other pandas stay out of it");
    assert!(!targets(&lazy, &player), "even lazy ones");
}

#[test]
fn a_gentle_panda_bites_back_once_and_lets_it_go() {
    let fixture = field("panda_bite_once");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let player = spawn_player(world, on_floor(0, 3));
    for _ in 0..WARMUP_TICKS {
        tick(world, &[&panda]);
    }

    hit(world, &panda, &player);
    let full = player.get_health();
    assert!(
        fight_until(world, &[&panda], &player, || player.get_health() < full),
        "the panda bites"
    );
    let bitten = player.get_health();
    assert!(
        fight_until(world, &[&panda], &player, || panda.target().is_none()),
        "then gives up the fight"
    );
    assert!(
        (player.get_health() - bitten).abs() < f32::EPSILON,
        "after a single bite"
    );
}

#[test]
fn getting_hurt_gets_a_panda_up() {
    let fixture = field("panda_hurt_stands");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    panda.sit(true);

    assert!(panda.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC),
        1.0
    ));
    assert!(!panda.is_sitting());
}

#[test]
fn a_panda_drops_its_bamboo_when_it_dies() {
    let fixture = field("panda_death_loot");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let player = spawn_player(world, on_floor(0, 3));
    let attack = DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, shared(&player));

    assert!(panda.hurt_server(world, &attack, f32::MAX));
    assert!(panda.is_dead_or_dying());
    let bamboo: i32 = dropped_items(world, panda.position())
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .map(ItemEntity::get_item)
        .filter(|stack| stack.is(&vanilla_items::BAMBOO))
        .map(|stack| stack.count)
        .sum();
    assert_eq!(bamboo, 1);
}
