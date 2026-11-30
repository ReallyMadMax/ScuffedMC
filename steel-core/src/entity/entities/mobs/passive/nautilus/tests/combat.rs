//! Anger at attackers, charging, and the occasional pufferfish hunt.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_damage_types, vanilla_entities};

use super::super::{NautilusAi, NautilusEntity};
use super::{
    IN_WATER, MAX_AI_TICKS, nautilus, sea, shared, spawn_player, tame_nautilus, tick_until,
};
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{CodEntity, PufferfishEntity};
use crate::entity::{Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity, next_entity_id};
use crate::player::Player;
use crate::world::World;

/// Vanilla `NautilusAi.TIME_BETWEEN_NON_PLAYER_ATTACKS`.
const MIN_NON_PLAYER_ATTACK_COOLDOWN: i32 = 2400;
const MAX_NON_PLAYER_ATTACK_COOLDOWN: i32 = 3600;
/// Calls after which a 50% pick has come up but for a one in 10^60 chance.
const MAX_PICKS: usize = 200;

fn pufferfish(world: &Arc<World>, position: DVec3) -> Arc<PufferfishEntity> {
    let fish = Arc::new(PufferfishEntity::new(
        &vanilla_entities::PUFFERFISH,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PufferfishEntity>::clone(&fish))
        .expect("the pufferfish attaches to the loaded chunk");
    fish.refresh_fluid_contact();
    fish
}

fn cod(world: &Arc<World>, position: DVec3) -> Arc<CodEntity> {
    let fish = Arc::new(CodEntity::new(
        &vanilla_entities::COD,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CodEntity>::clone(&fish))
        .expect("the cod attaches to the loaded chunk");
    fish.refresh_fluid_contact();
    fish
}

fn attack_cooldown(nautilus: &NautilusEntity) -> Option<i32> {
    nautilus
        .living_base()
        .brain()
        .get_memory(&memory::ATTACK_TARGET_COOLDOWN)
}

/// Stress-tested: a wild nautilus hurt by a swimming player charges and hits them.
#[test]
fn a_wild_nautilus_charges_the_player_who_hurt_it() {
    let fixture = sea("nautilus_charges_attacker");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let player = spawn_player(world, "Attacker", IN_WATER + DVec3::new(5.0, 0.0, 0.0));
    player.refresh_fluid_contact();
    let attacker: SharedEntity = Arc::<Player>::clone(&player);
    assert!(nautilus.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker),
        1.0
    ));
    assert_eq!(
        nautilus.living_base().brain().get_memory(&memory::ANGRY_AT),
        Some(player.uuid())
    );
    let health = player.get_health();
    let entity = shared(&nautilus);

    let hit = tick_until(world, &[&entity], MAX_AI_TICKS, || {
        player.refresh_fluid_contact();
        player.get_health() < health
    });

    assert!(hit, "the charge hit the player");
    assert!(
        nautilus
            .living_base()
            .brain()
            .has_memory_value(&memory::CHARGE_COOLDOWN_TICKS),
        "it waits before charging again"
    );
}

#[test]
fn a_tame_nautilus_never_seeks_a_target() {
    let fixture = sea("nautilus_tame_peaceful");
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", IN_WATER + DVec3::new(0.0, 4.0, 0.0));
    let nautilus = tame_nautilus(world, IN_WATER, &owner);
    let player = spawn_player(world, "Other", IN_WATER + DVec3::new(3.0, 0.0, 0.0));
    player.refresh_fluid_contact();
    let attacker: SharedEntity = Arc::<Player>::clone(&player);
    assert!(nautilus.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker),
        1.0
    ));

    assert!(NautilusAi::find_nearest_valid_attack_target(world, nautilus.as_ref()).is_none());
}

#[test]
fn spawning_starts_the_pufferfish_hunt_cooldown() {
    let fixture = sea("nautilus_spawn_cooldown");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let difficulty = world.get_current_difficulty_at(nautilus.block_position());

    let _ = nautilus.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    let cooldown = attack_cooldown(&nautilus).expect("the cooldown is set");
    assert!((MIN_NON_PLAYER_ATTACK_COOLDOWN..=MAX_NON_PLAYER_ATTACK_COOLDOWN).contains(&cooldown));
}

#[test]
fn off_cooldown_it_sometimes_picks_a_nearby_pufferfish_and_cools_down() {
    let fixture = sea("nautilus_hunts_pufferfish");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let fish = pufferfish(world, IN_WATER + DVec3::new(3.0, 0.0, 0.0));
    let cod = cod(world, IN_WATER + DVec3::new(-1.5, 0.0, 0.0));
    let entity = shared(&nautilus);
    let fish_entity: SharedEntity = Arc::<PufferfishEntity>::clone(&fish);
    let cod_entity: SharedEntity = Arc::<CodEntity>::clone(&cod);
    let seen = tick_until(
        world,
        &[&entity, &fish_entity, &cod_entity],
        MAX_AI_TICKS,
        || {
            nautilus
                .living_base()
                .brain()
                .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
                .is_some_and(|visible| {
                    visible.contains(nautilus.as_ref(), fish.as_ref())
                        && visible.contains(nautilus.as_ref(), cod.as_ref())
                })
        },
    );
    assert!(seen, "the nautilus sees the pufferfish and the closer cod");

    let mut picked = None;
    for _ in 0..MAX_PICKS {
        nautilus
            .living_base()
            .brain()
            .erase_memory(&memory::ATTACK_TARGET_COOLDOWN);
        picked = NautilusAi::find_nearest_valid_attack_target(world, nautilus.as_ref());
        let cooldown = attack_cooldown(&nautilus).expect("each pick starts the cooldown");
        assert!(
            (MIN_NON_PLAYER_ATTACK_COOLDOWN..=MAX_NON_PLAYER_ATTACK_COOLDOWN).contains(&cooldown)
        );
        if picked.is_some() {
            break;
        }
    }

    assert_eq!(
        picked.and_then(|target| target.living().map(Entity::id)),
        Some(fish.id())
    );
    assert!(
        NautilusAi::find_nearest_valid_attack_target(world, nautilus.as_ref()).is_none(),
        "on cooldown it picks nothing"
    );
}
