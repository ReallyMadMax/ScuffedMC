use std::sync::Weak;

use glam::DVec3;
use steel_registry::vanilla_attributes;

use super::FlyingMoveControl;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::control::test_flyer::TestFlyer;
use crate::entity::{Entity, LivingEntity, Mob};

const MAX_TURN: i32 = 180;
const SPEED_MODIFIER: f64 = 1.5;

fn flying_speed(mob: &TestFlyer) -> f32 {
    (SPEED_MODIFIER
        * mob
            .attributes()
            .lock()
            .required_value(vanilla_attributes::FLYING_SPEED)) as f32
}

#[test]
fn moving_up_turns_off_gravity_and_climbs_at_flying_speed() {
    let mob = TestFlyer::new(DVec3::new(0.5, 70.0, 0.5), Weak::new());
    mob.set_wanted_position(DVec3::new(0.5, 75.0, 4.5), SPEED_MODIFIER);

    FlyingMoveControl::new(MAX_TURN, true).tick(mob.as_ref());

    let speed = flying_speed(&mob);
    assert!(mob.is_no_gravity());
    assert_eq!(mob.travel_input().vertical(), speed);
    assert_eq!(mob.travel_input().forward(), speed);
    assert_eq!(
        mob.mob_base().controls().lock().move_control.operation(),
        MoveControlOperation::Wait
    );
}

#[test]
fn moving_down_flies_downwards() {
    let mob = TestFlyer::new(DVec3::new(0.5, 70.0, 0.5), Weak::new());
    mob.set_wanted_position(DVec3::new(0.5, 65.0, 0.5), SPEED_MODIFIER);

    FlyingMoveControl::new(MAX_TURN, true).tick(mob.as_ref());

    assert_eq!(mob.travel_input().vertical(), -flying_speed(&mob));
}

#[test]
fn waiting_keeps_gravity_off_only_for_hovering_flyers() {
    for (hovers_in_place, no_gravity) in [(true, true), (false, false)] {
        let mob = TestFlyer::new(DVec3::new(0.5, 70.0, 0.5), Weak::new());
        let control = FlyingMoveControl::new(MAX_TURN, hovers_in_place);
        mob.set_wanted_position(DVec3::new(0.5, 75.0, 0.5), SPEED_MODIFIER);
        control.tick(mob.as_ref());

        control.tick(mob.as_ref());

        assert_eq!(mob.is_no_gravity(), no_gravity, "hovers: {hovers_in_place}");
        assert_eq!(mob.travel_input().vertical(), 0.0);
        assert_eq!(mob.travel_input().forward(), 0.0);
    }
}
