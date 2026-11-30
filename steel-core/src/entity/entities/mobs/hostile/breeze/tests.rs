use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::BreezeEntity;
use super::behaviors::Shoot;
use crate::bootstrap::init_globals;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ArrowEntity, BreezeWindChargeEntity, PigEntity, WindChargeEntity};
use crate::entity::{
    Entity, LivingEntity, Mob, Projectile as _, ProjectileDeflection, SharedEntity, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const BREEZE_POS: DVec3 = DVec3::new(4.5, 64.0, 8.5);
const PLAYER_POS: DVec3 = DVec3::new(12.5, 64.0, 8.5);
const FLOOR_Y: i32 = 63;
/// Enough ticks to inhale (15) and fire.
const SHOOT_TICKS: i64 = 25;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    fixture
}

fn breeze(world: &Arc<World>) -> Arc<BreezeEntity> {
    let breeze = Arc::new(BreezeEntity::new(
        &vanilla_entities::BREEZE,
        next_entity_id(),
        BREEZE_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<BreezeEntity>::clone(&breeze))
        .expect("breeze should attach to the loaded chunk");
    breeze
}

fn player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Challenger", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(PLAYER_POS).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn wind_charges(world: &World) -> Vec<SharedEntity> {
    let area = steel_utils::WorldAabb::new(0.0, 60.0, 0.0, 16.0, 70.0, 16.0);
    world.get_entities_of_class_matching(&area, |entity| {
        entity.downcast_ref::<BreezeWindChargeEntity>().is_some()
    })
}

#[test]
fn a_breeze_only_attacks_players_and_iron_golems() {
    let fixture = world("breeze_can_attack");
    let world = &fixture.world;
    let breeze = breeze(world);
    let player = player(world);
    let pig = PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        PLAYER_POS,
        Arc::downgrade(world),
    );

    assert!(Mob::can_attack(breeze.as_ref(), player.as_ref()));
    assert!(!Mob::can_attack(breeze.as_ref(), &pig));
}

#[test]
fn breezes_shrug_off_other_breezes() {
    let fixture = world("breeze_immunity");
    let world = &fixture.world;
    let breeze = breeze(world);
    let other: SharedEntity = self::breeze(world);
    let source = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, other);
    assert!(breeze.is_invulnerable_to(world, &source));
}

#[test]
fn a_breeze_reflects_arrows_but_not_wind_charges() {
    let fixture = world("breeze_deflection");
    let world = &fixture.world;
    let breeze = breeze(world);
    let arrow = ArrowEntity::new(
        &vanilla_entities::ARROW,
        next_entity_id(),
        PLAYER_POS,
        Arc::downgrade(world),
    );
    let charge = WindChargeEntity::new(
        &vanilla_entities::WIND_CHARGE,
        next_entity_id(),
        PLAYER_POS,
        Arc::downgrade(world),
    );

    assert_eq!(breeze.deflection(&arrow), ProjectileDeflection::Reverse);
    assert_eq!(breeze.deflection(&charge), ProjectileDeflection::None);
}

#[test]
fn a_shot_wind_charge_flies_at_the_target_and_belongs_to_the_breeze() {
    let fixture = world("breeze_wind_charge");
    let world = &fixture.world;
    let breeze = breeze(world);
    let player = player(world);
    let owner: SharedEntity = Arc::<BreezeEntity>::clone(&breeze);
    let target = LivingEntityHandle::new(Arc::<Player>::clone(&player))
        .expect("players are living entities");

    Shoot::shoot_wind_charge(world, &breeze, &owner, &target);

    let charges = wind_charges(world);
    assert_eq!(charges.len(), 1);
    let charge = charges[0]
        .downcast_ref::<BreezeWindChargeEntity>()
        .expect("a breeze wind charge");
    assert_eq!(
        charge.get_owner().map(|owner| owner.id()),
        Some(breeze.id())
    );
    assert!(charge.velocity().x > 0.0, "it flies toward the player");
}

#[test]
fn a_breeze_told_to_shoot_inhales_then_fires() {
    let fixture = world("breeze_shoot_brain");
    let world = &fixture.world;
    let breeze = breeze(world);
    let player = player(world);
    let brain = breeze.living_base().brain();
    brain.set_memory(
        &memory::ATTACK_TARGET,
        LivingEntityHandle::new(Arc::<Player>::clone(&player)).expect("living"),
    );
    brain.set_memory(&memory::BREEZE_SHOOT, ());

    for tick in 1..=SHOOT_TICKS {
        advance_test_game_time_to(world, tick);
        Arc::<BreezeEntity>::clone(&breeze).tick();
        if !wind_charges(world).is_empty() {
            return;
        }
    }
    panic!("the breeze never fired");
}
