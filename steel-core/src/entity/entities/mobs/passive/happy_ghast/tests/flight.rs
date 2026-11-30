use steel_utils::BlockPos;

use super::{SKY, sky, spawn_ghast, tick};
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::{Entity, LivingEntity, Mob};

/// Vanilla `MoveToTargetSink` gives up after 150 to 250 ticks; a ghastling covers a
/// few blocks well within that.
const MAX_FLIGHT_TICKS: usize = 250;
const WALK_TARGET_SPEED: f32 = 1.0;
const WALK_TARGET_CLOSE_ENOUGH: i32 = 0;
/// Flying navigation counts a node as reached within a block vertically and half the
/// ghastling's width horizontally.
const ARRIVAL_DISTANCE: f64 = 1.2;

#[test]
fn ghastlings_fly_up_to_a_walk_target_in_the_air() {
    let fixture = sky("happy_ghast_flight");
    let world = &fixture.world;
    let ghastling = spawn_ghast(world, SKY, true);
    let target = BlockPos::containing(SKY.x, SKY.y, SKY.z).offset(2, 4, 1);
    ghastling.living_base().brain().set_memory(
        &memory::WALK_TARGET,
        WalkTarget::to_block(target, WALK_TARGET_SPEED, WALK_TARGET_CLOSE_ENOUGH),
    );

    tick(world, &ghastling);
    assert_eq!(
        ghastling
            .mob_base()
            .navigation()
            .lock()
            .path()
            .map(|path| (path.target(), path.can_reach())),
        Some((target, true)),
        "a flying path leads straight to the target"
    );
    let arrived = (0..MAX_FLIGHT_TICKS).any(|_| {
        tick(world, &ghastling);
        ghastling.mob_base().navigation().lock().is_done()
    });

    assert!(arrived);
    let distance = ghastling.position().distance(target.get_bottom_center());
    assert!(
        distance < ARRIVAL_DISTANCE,
        "ended {distance} from the target at {}",
        ghastling.position()
    );
    assert!(ghastling.is_no_gravity(), "flying turns gravity off");
    assert_eq!(
        ghastling.mob_base().navigation().lock().navigation_type(),
        NavigationType::BabyFlying
    );
}
