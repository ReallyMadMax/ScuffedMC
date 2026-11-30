use std::sync::Arc;

use glam::DVec3;
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_mob_effects,
};
use steel_utils::types::{Difficulty, GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::goals::GuardianAttackGoal;
use super::{ElderGuardianEntity, Guardian as _, GuardianEntity};
use crate::behavior::init_behaviors;
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{SquidEntity, ZombieEntity};
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk, legacy_random,
};
use crate::world::World;

const GUARDIAN_POS: DVec3 = DVec3::new(8.5, 40.0, 8.5);

/// A chunk flooded from y 30 to 50.
fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            for y in 30..50 {
                let _ = fixture.world.set_block(
                    BlockPos::new(x, y, z),
                    vanilla_blocks::WATER.default_state(),
                    UpdateFlags::UPDATE_CLIENTS,
                );
            }
        }
    }
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

fn add<E: Entity + 'static>(world: &Arc<World>, entity: E) -> Arc<E> {
    let entity = Arc::new(entity);
    world
        .try_add_entity(Arc::<E>::clone(&entity))
        .expect("the entity attaches to the loaded chunk");
    entity
}

fn guardian(world: &Arc<World>) -> Arc<GuardianEntity> {
    add(
        world,
        GuardianEntity::new(
            &vanilla_entities::GUARDIAN,
            next_entity_id(),
            GUARDIAN_POS,
            Arc::downgrade(world),
        ),
    )
}

fn elder_guardian(world: &Arc<World>) -> Arc<ElderGuardianEntity> {
    add(
        world,
        ElderGuardianEntity::new(
            &vanilla_entities::ELDER_GUARDIAN,
            next_entity_id(),
            GUARDIAN_POS,
            Arc::downgrade(world),
        ),
    )
}

fn squid(world: &Arc<World>, offset: DVec3) -> Arc<SquidEntity> {
    add(
        world,
        SquidEntity::new(
            &vanilla_entities::SQUID,
            next_entity_id(),
            GUARDIAN_POS + offset,
            Arc::downgrade(world),
        ),
    )
}

fn player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Diver", next_entity_id()).build();
    player.set_client_loaded(true);
    let _ = player.set_game_mode(GameType::Survival);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

#[test]
fn guardians_aim_at_players_squid_and_axolotls_beyond_three_blocks() {
    let fixture = world("guardian_targets");
    let world = &fixture.world;
    let guardian = guardian(world);
    let near = squid(world, DVec3::new(2.0, 0.0, 0.0));
    let far = squid(world, DVec3::new(5.0, 0.0, 0.0));
    let zombie = add(
        world,
        ZombieEntity::new(
            &vanilla_entities::ZOMBIE,
            next_entity_id(),
            GUARDIAN_POS + DVec3::new(0.0, 0.0, 5.0),
            Arc::downgrade(world),
        ),
    );

    assert!(!GuardianEntity::is_attack_target(
        near.as_ref(),
        guardian.as_ref()
    ));
    assert!(GuardianEntity::is_attack_target(
        far.as_ref(),
        guardian.as_ref()
    ));
    assert!(!GuardianEntity::is_attack_target(
        zombie.as_ref(),
        guardian.as_ref()
    ));
}

fn charge_laser(guardian: &dyn Mob, entity: &SharedEntity, ticks: i32) -> GuardianAttackGoal {
    let mut goal = GuardianAttackGoal::new();
    assert!(goal.can_use(guardian.as_pathfinder_mob().expect("guardians path")));
    goal.start(guardian.as_pathfinder_mob().expect("guardians path"));
    for _ in 0..ticks {
        goal.tick(
            guardian.as_pathfinder_mob().expect("guardians path"),
            entity,
        );
    }
    goal
}

#[test]
fn the_laser_charges_for_four_seconds_before_it_hurts() {
    let fixture = world("guardian_laser");
    let world = &fixture.world;
    let guardian = guardian(world);
    let target = squid(world, DVec3::new(6.0, 0.0, 0.0));
    let target_entity: SharedEntity = Arc::<SquidEntity>::clone(&target);
    assert!(guardian.set_target(Some(&target_entity)));
    let entity: SharedEntity = Arc::<GuardianEntity>::clone(&guardian);

    let _ = charge_laser(guardian.as_ref(), &entity, 89);
    assert!((target.get_health() - target.get_max_health()).abs() < f32::EPSILON);
    assert!(guardian.has_active_attack_target(), "the beam is locked on");

    let _ = charge_laser(guardian.as_ref(), &entity, 91);
    assert!(
        target.get_health() < target.get_max_health(),
        "the beam lands"
    );
}

#[test]
fn elder_lasers_charge_faster() {
    let fixture = world("elder_guardian_laser");
    let world = &fixture.world;
    let elder = elder_guardian(world);
    let target = squid(world, DVec3::new(6.0, 0.0, 0.0));
    let target_entity: SharedEntity = Arc::<SquidEntity>::clone(&target);
    assert!(elder.set_target(Some(&target_entity)));
    let entity: SharedEntity = Arc::<ElderGuardianEntity>::clone(&elder);

    let _ = charge_laser(elder.as_ref(), &entity, 71);

    assert!(target.get_health() < target.get_max_health());
}

#[test]
fn hitting_a_still_guardian_pricks_the_attacker() {
    let fixture = world("guardian_thorns");
    let world = &fixture.world;
    let guardian = guardian(world);
    let attacker = squid(world, DVec3::X);
    let attacker_entity: SharedEntity = Arc::<SquidEntity>::clone(&attacker);
    let hit = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker_entity);

    assert!(guardian.hurt_server(world, &hit, 1.0));

    assert!(
        (attacker.get_max_health() - attacker.get_health() - 2.0).abs() < 1.0e-5,
        "two thorns damage"
    );
}

#[test]
fn elder_guardians_stay_and_tire_nearby_players() {
    let fixture = world("elder_guardian_fatigue");
    let world = &fixture.world;
    let elder = elder_guardian(world);
    let player = player(world, GUARDIAN_POS + DVec3::new(0.0, 0.0, 4.0));
    assert!(elder.is_persistence_required());

    elder
        .base()
        .set_tick_count(1200 - elder.id().rem_euclid(1200));
    let entity: SharedEntity = Arc::<ElderGuardianEntity>::clone(&elder);
    elder.custom_server_ai_step(&entity);

    let fatigue = player
        .mob_effect(vanilla_mob_effects::MINING_FATIGUE)
        .expect("mining fatigue");
    assert_eq!(fatigue.amplifier(), 2);
    assert_eq!(fatigue.duration(), 6000);
    assert!(elder.has_home(), "it settles where it is");
}

#[test]
fn guardians_spawn_only_in_deep_water() {
    let fixture = world("guardian_spawn_rule");
    let world = &fixture.world;
    let mut random = legacy_random(0);
    let rule = GuardianEntity::SPAWN_RULE;

    assert!((0..32).any(|_| rule(
        &vanilla_entities::GUARDIAN,
        world,
        EntitySpawnReason::Natural,
        BlockPos::new(8, 40, 8),
        &mut random
    )));
    assert!(!rule(
        &vanilla_entities::GUARDIAN,
        world,
        EntitySpawnReason::Natural,
        BlockPos::new(8, 60, 8),
        &mut random
    ));
}
