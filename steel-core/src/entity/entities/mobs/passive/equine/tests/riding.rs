//! Steering, the jump bar and falls while ridden.

use glam::DVec3;
use steel_protocol::packets::game::{PlayerCommandAction, SPlayerCommand};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_attributes, vanilla_damage_types, vanilla_entities, vanilla_items};

use super::super::HorseEntity;
use super::{field, on_floor, ride, shared, spawn, spawn_player, tame};
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractHorse, Entity, LivingEntity, LivingTravelInput, PlayerRideableJumping,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;

fn saddle(horse: &HorseEntity) {
    horse.living_base().equipment().lock().set(
        EquipmentSlot::Saddle,
        ItemStack::new(&vanilla_items::SADDLE),
    );
}

fn command(player: &Player, action: PlayerCommandAction, data: i32) {
    player.handle_player_command(SPlayerCommand {
        entity_id: player.id(),
        action,
        data,
    });
}

#[test]
fn riders_steer_at_half_speed_sideways_and_a_quarter_backwards() {
    let fixture = field("horse_ridden_input");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    saddle(&horse);
    ride(&player, &shared(&horse));

    player.set_travel_input(LivingTravelInput::new(1.0, 0.0, -1.0));
    assert_eq!(
        horse.ridden_input(&player, DVec3::ZERO),
        DVec3::new(0.5, 0.0, -0.25)
    );
    player.set_travel_input(LivingTravelInput::new(0.0, 0.0, 1.0));
    assert_eq!(
        horse.ridden_input(&player, DVec3::ZERO),
        DVec3::new(0.0, 0.0, 1.0)
    );

    let speed = horse
        .attributes()
        .lock()
        .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32;
    assert_eq!(horse.ridden_speed(&player), speed);

    player.set_rotation((90.0, 40.0));
    horse.tick_ridden(&player, DVec3::ZERO);
    assert_eq!(
        horse.rotation(),
        (90.0, 20.0),
        "it turns with the rider, half the pitch"
    );
    assert_eq!(horse.y_body_rot(), 90.0);
}

#[test]
fn a_rearing_horse_stands_still_under_its_rider() {
    let fixture = field("horse_rear_still");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    saddle(&horse);
    ride(&player, &shared(&horse));
    horse.base().set_on_ground(true);
    player.set_travel_input(LivingTravelInput::new(0.0, 0.0, 1.0));

    horse.make_mad();

    assert!(horse.is_standing() && horse.is_immobile());
    assert_eq!(horse.ridden_input(&player, DVec3::ZERO), DVec3::ZERO);
}

#[test]
fn charging_the_jump_bar_rears_a_saddled_horse() {
    let fixture = field("horse_jump_bar");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    ride(&player, &shared(&horse));

    command(&player, PlayerCommandAction::StartRidingJump, 40);
    assert!(!horse.is_standing(), "an unsaddled horse cannot jump");

    saddle(&horse);
    command(&player, PlayerCommandAction::StartRidingJump, 0);
    assert!(!horse.is_standing(), "an empty jump bar does nothing");
    command(&player, PlayerCommandAction::StartRidingJump, 40);
    assert!(horse.is_standing());
    command(&player, PlayerCommandAction::StopRidingJump, 0);
    assert!(horse.is_standing(), "releasing the bar keeps the rear");

    player.set_travel_input(LivingTravelInput::new(0.0, 0.0, 1.0));
    horse.base().set_on_ground(true);
    assert_eq!(
        horse.ridden_input(&player, DVec3::ZERO),
        DVec3::new(0.0, 0.0, 1.0),
        "a jump's rear still lets the horse move"
    );
}

#[test]
fn riders_jumps_leap_by_the_jump_strength_and_push_forward() {
    let fixture = field("horse_riders_jump");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    tame(horse.as_ref());
    saddle(&horse);
    horse
        .attributes()
        .lock()
        .set_base_value(vanilla_attributes::JUMP_STRENGTH, 0.8);

    assert_eq!(horse.player_jump_pending_scale(90), 1.0);
    assert_eq!(horse.player_jump_pending_scale(45), 0.6);
    horse.set_rotation((0.0, 0.0));
    horse.execute_riders_jump(0.5, DVec3::new(0.0, 0.0, 1.0));

    let velocity = horse.velocity();
    assert!(
        (velocity.y - 0.4).abs() < 1e-6,
        "half the 0.8 strength: {velocity:?}"
    );
    assert!(
        (velocity.z - 0.2).abs() < 1e-6,
        "pushed forward by 0.4 times the scale"
    );
    assert!(velocity.x.abs() < 1e-6);
}

#[test]
fn falls_hurt_the_horse_by_half_and_its_rider_too() {
    let fixture = field("horse_fall");
    let world = &fixture.world;
    let horse = spawn(
        world,
        HorseEntity::new,
        &vanilla_entities::HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    tame(horse.as_ref());
    ride(&player, &shared(&horse));
    let health = horse.get_health();
    let player_health = player.get_health();
    let fall = DamageSource::environment(&vanilla_damage_types::FALL);

    assert!(
        !horse.cause_living_fall_damage(5.0, 1.0, &fall),
        "six blocks are safe"
    );
    assert!(horse.cause_living_fall_damage(10.0, 1.0, &fall));

    assert_eq!(
        horse.get_health(),
        health - 2.0,
        "(10 - 6) blocks at half damage"
    );
    assert!(
        player.get_health() < player_health,
        "the rider takes the fall too"
    );
}
