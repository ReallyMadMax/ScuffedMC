//! Schools: spawn groups, the flock leader goal and the school size cap.

use std::iter;
use std::slice;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;

use super::{IN_WATER, pool, spawn, tick_all};
use crate::entity::ai::control::FishMoveControl;
use crate::entity::ai::goal::{FishSwimGoal, FollowFlockLeaderGoal, Goal as _};
use crate::entity::entities::{CodEntity, SalmonEntity};
use crate::entity::{
    AbstractFish, AbstractSchoolingFish, Entity, EntitySpawnReason, LivingEntity as _, Mob,
    RemovalReason, SchoolSpawnGroupData, SharedEntity, SpawnGroupData, next_entity_id,
};
use crate::world::World;

/// Vanilla's flock leader start delay is at most `reducedTickDelay(219)` goal checks.
const MAX_START_DELAY: usize = 110;

fn cod(world: &Arc<World>, offset: f64) -> Arc<CodEntity> {
    spawn(
        world,
        CodEntity::new(
            &vanilla_entities::COD,
            next_entity_id(),
            IN_WATER + DVec3::new(offset, 0.0, 0.0),
            Arc::downgrade(world),
        ),
    )
}

fn salmon(world: &Arc<World>, offset: f64) -> Arc<SalmonEntity> {
    spawn(
        world,
        SalmonEntity::new(
            &vanilla_entities::SALMON,
            next_entity_id(),
            IN_WATER + DVec3::new(offset, 0.0, 0.0),
            Arc::downgrade(world),
        ),
    )
}

/// Followers of `leader` among `fish`.
fn followers_of(leader: &dyn Entity, fish: &[SharedEntity]) -> usize {
    fish.iter()
        .filter(|other| {
            other
                .as_schooling_fish()
                .and_then(|fish| fish.schooling_base().leader())
                .is_some_and(|their_leader| their_leader.id() == leader.id())
        })
        .count()
}

#[test]
fn later_fish_of_a_spawn_group_follow_the_first() {
    let fixture = pool("fish_school_spawn_group");
    let world = &fixture.world;
    let leader = cod(world, 0.0);
    let difficulty = world.get_current_difficulty_at(leader.block_position());
    let group_data = leader.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert_eq!(
        group_data
            .and_then(SpawnGroupData::school)
            .map(SchoolSpawnGroupData::leader),
        Some(leader.uuid()),
        "the first fish of a group leads it"
    );

    let follower = cod(world, 1.0);
    let after_follower =
        follower.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, group_data);

    assert_eq!(
        after_follower, group_data,
        "the group data passes on unchanged"
    );
    assert!(follower.is_follower());
    assert!(
        !AbstractFish::can_random_swim(follower.as_ref()),
        "followers stop swimming at random"
    );
    assert!(leader.has_followers());
    assert_eq!(leader.schooling_base().school_size(), 2);
}

/// Runs `fish`'s own flock leader goal until its start delay is over and it has looked
/// for a school once. The fish stay put, unlike ticked fish that swim apart.
fn look_for_school(fish: &SharedEntity) {
    let Some(mob) = fish.as_pathfinder_mob() else {
        panic!("fish are pathfinder mobs");
    };
    let mut goal = FollowFlockLeaderGoal::new();
    for _ in 0..=MAX_START_DELAY {
        if goal.can_use(mob) {
            return;
        }
    }
}

#[test]
fn a_lone_fish_gathers_the_fish_around_it_into_a_school() {
    let fixture = pool("fish_school_gathers");
    let world = &fixture.world;
    let fish: Vec<SharedEntity> = (0..4)
        .map(|index| -> SharedEntity { cod(world, f64::from(index) * 0.5) })
        .collect();

    look_for_school(&fish[0]);

    let Some(leader) = fish[0].as_schooling_fish() else {
        panic!("cod school");
    };
    // The leader's own slot of the eight still leaves room for the other three.
    assert_eq!(followers_of(fish[0].as_ref(), &fish), 3);
    assert_eq!(leader.schooling_base().school_size(), 4);
    assert!(leader.can_random_swim(), "leaders still swim at random");
}

#[test]
fn schools_never_outgrow_the_max_school_size() {
    /// Vanilla `Salmon.getMaxSchoolSize`.
    const SALMON_MAX_SCHOOL_SIZE: i32 = 5;
    let fixture = pool("fish_school_size_cap");
    let world = &fixture.world;
    let fish: Vec<SharedEntity> = (0..9)
        .map(|index| -> SharedEntity { salmon(world, f64::from(index) * 0.4) })
        .collect();

    for one in &fish {
        look_for_school(one);
    }

    let mut schooled = 0;
    for leader in &fish {
        let Some(leader_fish) = leader.as_schooling_fish() else {
            panic!("salmon school");
        };
        let size = leader_fish.schooling_base().school_size();
        assert!(size <= SALMON_MAX_SCHOOL_SIZE, "a school of {size}");
        let followers = followers_of(leader.as_ref(), &fish);
        assert_eq!(
            size,
            1 + followers as i32,
            "the leader counts its followers"
        );
        schooled += followers;
    }
    assert!(schooled > 0, "the salmon school up");
}

#[test]
fn a_leader_with_room_left_takes_only_that_many_candidates_counting_itself() {
    let fixture = pool("fish_school_add_followers");
    let world = &fixture.world;
    let leader = salmon(world, 0.0);
    let others: Vec<Arc<SalmonEntity>> = (1..=5)
        .map(|index| salmon(world, f64::from(index)))
        .collect();
    let leader_entity: SharedEntity = Arc::<SalmonEntity>::clone(&leader);
    let candidates: Vec<SharedEntity> = iter::once(Arc::clone(&leader_entity))
        .chain(
            others
                .iter()
                .map(|other| -> SharedEntity { Arc::<SalmonEntity>::clone(other) }),
        )
        .collect();

    leader.add_followers(&leader_entity, &candidates);

    // Room for four, and the leader itself is the first of them.
    assert_eq!(leader.schooling_base().school_size(), 4);
    assert!(others[..3].iter().all(|other| other.is_follower()));
    assert!(others[3..].iter().all(|other| !other.is_follower()));
}

#[test]
fn a_follower_that_strays_too_far_leaves_the_school() {
    let fixture = pool("fish_school_strays");
    let world = &fixture.world;
    let leader = cod(world, 0.0);
    let follower = cod(world, 1.0);
    let leader_entity: SharedEntity = Arc::<CodEntity>::clone(&leader);
    follower.start_following(&leader_entity);
    assert!(follower.in_range_of_leader());

    assert!(
        follower
            .try_set_position(IN_WATER + DVec3::new(0.0, 12.0, 0.0))
            .is_ok()
    );
    assert!(!follower.in_range_of_leader(), "eleven blocks is the limit");
    follower.stop_following();

    assert!(!follower.is_follower());
    assert_eq!(leader.schooling_base().school_size(), 1);
}

#[test]
fn followers_never_swim_at_random() {
    /// Goal checks to try; a lone fish passes its one-in-twenty roll well within them.
    const TRIES: usize = 400;
    let fixture = pool("fish_follower_random_swim");
    let world = &fixture.world;
    let leader = cod(world, 0.0);
    let follower = cod(world, 1.0);
    let leader_entity: SharedEntity = Arc::<CodEntity>::clone(&leader);
    follower.start_following(&leader_entity);

    let mut goal = FishSwimGoal::new();
    assert!(
        (0..TRIES).all(|_| !goal.can_use(follower.as_ref())),
        "a follower swims after its leader"
    );
    assert!(
        (0..TRIES).any(|_| goal.can_use(leader.as_ref())),
        "a leader still swims at random"
    );
}

#[test]
fn a_leader_does_not_look_for_another_school() {
    let fixture = pool("fish_leader_stays");
    let world = &fixture.world;
    let fish: Vec<SharedEntity> = (0..4)
        .map(|index| -> SharedEntity { cod(world, f64::from(index) * 0.5) })
        .collect();
    let Some(follower) = fish[1].as_schooling_fish() else {
        panic!("cod school");
    };
    follower.start_following(&fish[0]);

    look_for_school(&fish[0]);

    assert_eq!(
        followers_of(fish[0].as_ref(), &fish),
        1,
        "the loners stay alone"
    );
}

#[test]
fn a_leader_whose_school_is_gone_becomes_a_lone_fish() {
    /// Ticks for the leader's one-in-two-hundred check to come up all but surely.
    const CHECK_TICKS: usize = 3_000;
    let fixture = pool("fish_school_disbands");
    let world = &fixture.world;
    let leader = cod(world, 0.0);
    let follower = cod(world, 1.0);
    let leader_entity: SharedEntity = Arc::<CodEntity>::clone(&leader);
    follower.start_following(&leader_entity);
    // The follower is gone without leaving the school, as when its chunk unloads.
    follower.set_removed(RemovalReason::Discarded);
    assert!(leader.has_followers());

    for _ in 0..CHECK_TICKS {
        tick_all(world, slice::from_ref(&leader_entity));
        if !leader.has_followers() {
            break;
        }
    }

    assert!(!leader.has_followers(), "the leader counts nobody near it");
}

#[test]
fn a_fish_stops_counting_as_a_follower_once_its_leader_dies() {
    let fixture = pool("fish_leader_dies");
    let world = &fixture.world;
    let leader = cod(world, 0.0);
    let follower = cod(world, 1.0);
    let leader_entity: SharedEntity = Arc::<CodEntity>::clone(&leader);
    follower.start_following(&leader_entity);
    assert!(follower.is_follower());

    leader.set_removed(RemovalReason::Killed);

    assert!(!follower.is_follower());
    assert!(
        AbstractFish::can_random_swim(follower.as_ref()),
        "it swims on alone"
    );
}

#[test]
fn only_schools_with_room_can_be_joined() {
    let fixture = pool("fish_school_room");
    let world = &fixture.world;
    let leader = salmon(world, 0.0);
    let leader_entity: SharedEntity = Arc::<SalmonEntity>::clone(&leader);
    assert!(!leader.can_be_followed(), "a lone fish leads no school");

    for index in 1..5 {
        salmon(world, f64::from(index)).start_following(&leader_entity);
        assert_eq!(
            leader.can_be_followed(),
            index < 4,
            "a salmon school of {} has room until it holds five",
            index + 1
        );
    }
}

#[test]
fn a_lone_fish_joins_a_school_with_room_rather_than_starting_its_own() {
    let fixture = pool("fish_school_joins");
    let world = &fixture.world;
    let fish: Vec<SharedEntity> = (0..3)
        .map(|index| -> SharedEntity { cod(world, f64::from(index) * 0.5) })
        .collect();
    let Some(follower) = fish[1].as_schooling_fish() else {
        panic!("cod school");
    };
    follower.start_following(&fish[0]);

    look_for_school(&fish[2]);

    assert_eq!(
        followers_of(fish[0].as_ref(), &fish),
        2,
        "the loner joins the school"
    );
    assert!(
        fish[0]
            .as_schooling_fish()
            .is_some_and(|leader| !leader.is_follower()),
        "the leader stays a leader"
    );
}

#[test]
fn the_fish_move_control_eases_towards_its_wanted_speed_and_floats() {
    let fixture = pool("fish_move_control");
    let world = &fixture.world;
    let fish = cod(world, 0.0);
    // One tick so the fish knows its eyes are underwater.
    let entity: SharedEntity = Arc::<CodEntity>::clone(&fish);
    tick_all(world, slice::from_ref(&entity));
    let target = fish.position() + DVec3::new(3.0, 0.0, 0.0);
    assert!(fish.is_eye_in_water());
    // The control only moves the fish while its navigation runs.
    fish.mob_base()
        .navigation()
        .lock()
        .set_direct_target(target, 1.0);
    fish.set_wanted_position(target, 1.0);
    fish.set_velocity(DVec3::ZERO);
    fish.set_mob_speed(0.0);

    FishMoveControl::tick(fish.as_ref());

    // Vanilla `Mth.lerp(0.125F, speed, speedModifier * movementSpeed)` from a standstill.
    let movement_speed = 0.7_f32;
    assert!((fish.get_speed() - 0.125 * movement_speed).abs() < 1e-6);
    // Eyes underwater push the fish up; the target is level, so nothing else does.
    assert!((fish.velocity().y - 0.005).abs() < 1e-9);
}
