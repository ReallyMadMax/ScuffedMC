use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_attributes, vanilla_items};

use super::{SKY, interact, sky, spawn_ghast, spawn_player, tick};
use crate::entity::{Entity, LivingEntity, LivingTravelInput, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;

/// Vanilla `getRiddenInput` scales rider input by this many times the flying speed.
const RIDDEN_SPEED_SCALE: f64 = 3.9_f32 as f64;
/// Vanilla `travel` flies at five thirds of the flying speed.
const TRAVEL_SPEED_SCALE: f32 = 5.0 / 3.0;
const AIR_DRAG: f64 = 0.91_f32 as f64;
const MAX_PASSENGERS: usize = 4;
/// Ticks past the load grace period and the still timeout itself.
const STILL_TIMEOUT_EXPIRY_TICKS: usize = 80;
/// The ghast is four blocks tall.
const GHAST_HEIGHT: f64 = 4.0;

fn harness(ghast: &super::HappyGhastEntity) {
    ghast.living_base().equipment().lock().set(
        EquipmentSlot::Body,
        ItemStack::new(&vanilla_items::WHITE_HARNESS),
    );
}

fn mount(player: &Player, ghast: &Arc<super::HappyGhastEntity>) -> bool {
    let vehicle: SharedEntity = Arc::<super::HappyGhastEntity>::clone(ghast);
    player.start_riding(&vehicle)
}

#[test]
fn players_only_ride_harnessed_adults_and_steer_them() {
    let fixture = sky("happy_ghast_ride");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    let player = spawn_player(world, "Rider", SKY);

    interact(&player, &ghast);
    assert!(
        !player.is_passenger(),
        "an unharnessed ghast cannot be ridden"
    );

    harness(&ghast);
    player.set_crouching(true);
    interact(&player, &ghast);
    assert!(!player.is_passenger(), "sneaking skips riding");

    player.set_crouching(false);
    assert!(interact(&player, &ghast).consumes_action());
    assert_eq!(
        player.vehicle().map(|vehicle| vehicle.id()),
        Some(ghast.id())
    );
    assert_eq!(
        ghast
            .controlling_passenger()
            .map(|controller| controller.id()),
        Some(player.id())
    );
}

#[test]
fn it_carries_at_most_four_riders() {
    let fixture = sky("happy_ghast_passengers");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    harness(&ghast);

    let mounted = (0..=MAX_PASSENGERS)
        .filter(|index| mount(&spawn_player(world, &format!("Rider{index}"), SKY), &ghast))
        .count();

    assert_eq!(mounted, MAX_PASSENGERS);
    assert_eq!(ghast.passengers().len(), MAX_PASSENGERS);
}

#[test]
fn rider_input_flies_at_vanilla_speed() {
    let fixture = sky("happy_ghast_ridden_speed");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    let player = spawn_player(world, "Rider", SKY);
    let flying_speed = ghast
        .attributes()
        .lock()
        .required_value(vanilla_attributes::FLYING_SPEED);

    player.set_travel_input(LivingTravelInput::new(0.0, 0.0, 1.0));
    let forward = ghast.ridden_input(&player, DVec3::ZERO);
    assert_eq!(
        forward,
        DVec3::new(0.0, 0.0, RIDDEN_SPEED_SCALE * flying_speed)
    );

    player.set_travel_input(LivingTravelInput::new(0.0, 0.0, -1.0));
    player.set_jumping(true);
    let backwards_and_up = ghast.ridden_input(&player, DVec3::ZERO);
    assert!((backwards_and_up.z + 0.5 * RIDDEN_SPEED_SCALE * flying_speed).abs() < 1.0e-9);
    assert!((backwards_and_up.y - 0.5 * RIDDEN_SPEED_SCALE * flying_speed).abs() < 1.0e-9);

    let entity: SharedEntity = Arc::<super::HappyGhastEntity>::clone(&ghast);
    let start = ghast.position();
    ghast.travel(&entity, forward);
    let push = forward.z * f64::from(flying_speed as f32 * TRAVEL_SPEED_SCALE);
    assert!(
        (ghast.position().z - start.z - push).abs() < 1.0e-6,
        "{}",
        ghast.position()
    );
    assert!((ghast.velocity().z - push * AIR_DRAG).abs() < 1.0e-6);
    assert_eq!(ghast.position().y, start.y, "no gravity pulls it down");
}

#[test]
fn a_player_standing_on_top_makes_it_hold_still() {
    let fixture = sky("happy_ghast_still");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    harness(&ghast);
    let rider = spawn_player(world, "Rider", SKY);
    assert!(mount(&rider, &ghast));
    assert!(
        !ghast.is_on_still_timeout(),
        "a rider alone keeps it moving"
    );

    let stander = spawn_player(world, "Stander", SKY + DVec3::new(0.0, GHAST_HEIGHT, 0.0));
    ghast.set_velocity(DVec3::new(0.2, 0.0, 0.0));
    tick(world, &ghast);

    assert!(ghast.is_on_still_timeout());
    assert!(ghast.stays_still(), "clients are told to hold it still");
    assert!(
        ghast.controlling_passenger().is_none(),
        "riders cannot steer it"
    );
    assert!(ghast.can_be_collided_with(Some(stander.as_ref())));

    assert!(
        stander
            .try_set_position(SKY + DVec3::new(20.0, 0.0, 0.0))
            .is_ok()
    );
    for _ in 0..STILL_TIMEOUT_EXPIRY_TICKS {
        tick(world, &ghast);
    }
    assert!(!ghast.is_on_still_timeout());
    assert!(!ghast.stays_still());
}
