//! Two riders, refusing to move while sitting, and dashing.

use glam::DVec3;
use steel_protocol::packets::game::{PlayerCommandAction, SPlayerCommand};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_attributes, vanilla_items};

use super::{desert, interact, on_floor, shared, spawn_camel, spawn_player, tick};
use crate::behavior::InteractionResult;
use crate::entity::entities::Camel as _;
use crate::entity::{AbstractHorse, Entity, LivingEntity, LivingTravelInput};
use crate::inventory::equipment::EquipmentSlot;

/// Vanilla `DASH_COOLDOWN_TICKS`.
const DASH_COOLDOWN_TICKS: i32 = 55;

fn saddle(camel: &super::CamelEntity) {
    camel.living_base().equipment().lock().set(
        EquipmentSlot::Saddle,
        ItemStack::new(&vanilla_items::SADDLE),
    );
}

#[test]
fn a_camel_carries_two_players_and_the_first_steers() {
    let fixture = desert("camel_two_riders");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    camel.stand_up_instantly();
    saddle(&camel);
    let driver = spawn_player(world, "Driver", on_floor(0, 2));
    let passenger = spawn_player(world, "Passenger", on_floor(0, 3));
    let third = spawn_player(world, "Third", on_floor(0, 4));

    assert_eq!(
        interact(&driver, camel.as_ref()),
        InteractionResult::Consume
    );
    assert_eq!(
        interact(&passenger, camel.as_ref()),
        InteractionResult::Consume
    );
    assert_eq!(interact(&third, camel.as_ref()), InteractionResult::Fail);

    assert_eq!(camel.passengers().len(), 2);
    assert_eq!(
        camel.controlling_passenger().map(|rider| rider.id()),
        Some(driver.id())
    );
    let front = camel.passenger_attachment_point(driver.as_ref());
    let back = camel.passenger_attachment_point(passenger.as_ref());
    assert!(
        (front - back).length() > 1.0,
        "the riders sit one behind the other"
    );
}

#[test]
fn a_sitting_camel_ignores_steering_until_urged_forward() {
    let fixture = desert("camel_refuse_to_move");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    saddle(&camel);
    let driver = spawn_player(world, "Driver", on_floor(0, 2));
    assert!(driver.start_riding(&shared(&camel)));
    camel.sit_down();
    for _ in 0..45 {
        tick(world, &[]);
    }

    driver.set_travel_input(LivingTravelInput::new(1.0, 0.0, 0.0));
    assert_eq!(camel.ridden_input(&driver, DVec3::ZERO), DVec3::ZERO);
    assert!(!camel.can_jump(), "no dashing while seated");

    driver.set_travel_input(LivingTravelInput::new(0.0, 0.0, 1.0));
    camel.tick_ridden(&driver, DVec3::ZERO);
    assert!(!camel.is_camel_sitting(), "pressing forward stands it up");
}

#[test]
fn the_jump_bar_dashes_and_the_dash_cools_down() {
    let fixture = desert("camel_dash");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    camel.stand_up_instantly();
    saddle(&camel);
    let driver = spawn_player(world, "Driver", on_floor(0, 2));
    assert!(driver.start_riding(&shared(&camel)));
    let mobs = [shared(&camel)];
    for _ in 0..60 {
        tick(world, &mobs);
    }

    driver.handle_player_command(SPlayerCommand {
        entity_id: driver.id(),
        action: PlayerCommandAction::StartRidingJump,
        data: 80,
    });
    assert!(camel.is_dashing());
    assert_eq!(camel.jump_cooldown(), DASH_COOLDOWN_TICKS);

    let speed = camel
        .attributes()
        .lock()
        .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32;
    driver.set_sprinting(true);
    assert_eq!(
        camel.ridden_speed(&driver),
        speed,
        "no sprint bonus while cooling down"
    );

    camel.base().set_on_ground(true);
    for _ in 0..7 {
        tick(world, &mobs);
    }
    assert!(
        !camel.is_dashing(),
        "the dash ends once grounded below fifty ticks of cooldown"
    );
    for _ in 0..DASH_COOLDOWN_TICKS {
        tick(world, &mobs);
    }
    assert_eq!(camel.jump_cooldown(), 0);
    assert!(
        (camel.ridden_speed(&driver) - (speed + 0.1)).abs() < 1e-6,
        "sprinting adds 0.1"
    );
}

#[test]
fn a_dash_leaps_forward_by_the_movement_speed() {
    let fixture = desert("camel_dash_leap");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    camel.stand_up_instantly();
    camel.set_rotation((0.0, 0.0));
    camel.set_velocity(DVec3::ZERO);
    let speed = camel
        .attributes()
        .lock()
        .required_value(vanilla_attributes::MOVEMENT_SPEED);
    let jump = f64::from(camel.get_jump_power());

    camel.execute_riders_jump(1.0, DVec3::new(0.0, 0.0, 1.0));

    let velocity = camel.velocity();
    let forward = f64::from(22.2222_f32) * speed;
    assert!(
        (velocity.z - forward).abs() < 1e-4,
        "{velocity:?} vs {forward}"
    );
    assert!((velocity.y - f64::from(1.4285_f32) * jump).abs() < 1e-4);
    assert!(camel.is_dashing());
    assert_eq!(camel.jump_cooldown(), DASH_COOLDOWN_TICKS);
}
