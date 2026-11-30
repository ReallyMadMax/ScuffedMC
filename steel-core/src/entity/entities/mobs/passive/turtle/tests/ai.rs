//! The turtle's goals: breeding into an egg, heading home, laying the egg, panicking,
//! temptation, travelling and its amphibious movement.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, WorldAabb};

use super::super::goals::{TurtleGoHomeGoal, TurtleTravelGoal};
use super::super::move_control::TurtleMoveControl;
use super::{
    BEACH_CHUNKS, BEACH_Y, SEA_FLOOR_Y, SEA_TOP_Y, SHORE_X, beach, in_sea, on_beach, spawn_player,
    tick, tick_until, turtle,
};
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::TurtleEntity;
use crate::entity::{AgeableMob, Animal, Entity, LivingEntity, Mob, PathfinderMob, SharedEntity};
use crate::world::World;

/// Vanilla `Turtle.TurtleBreedGoal.breed`: both parents wait this long before breeding again.
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;
/// Vanilla `TurtleLayEggGoal`: a turtle that laid its egg stays in love this long.
const IN_LOVE_AFTER_LAYING: i32 = 600;
/// Vanilla `TurtleLayEggGoal`: a turtle digs at least this long before laying...
const LAY_EGG_DIG_TICKS: usize = 200;
/// ...and eggs come in clutches of one to four.
const MAX_CLUTCH: u8 = 4;
/// Vanilla `TurtleGoHomeGoal` stops this close to home.
/// Vanilla `TurtleLayEggGoal` only runs this close to home.
const LAYING_DISTANCE: f64 = 9.0;
/// The go-home trip runs along the sea from this z to a home by the shore at this z.
const HOMING_START_Z: i32 = -10;
const HOMING_HOME_Z: i32 = 24;
/// Vanilla `TurtlePanicGoal` looks for water this far away.
const PANIC_WATER_RANGE: i32 = 7;
/// Vanilla `TurtleTravelGoal` heads up to this far away on each horizontal axis.
const TRAVEL_REACH: i32 = 512;
/// Vanilla `TurtleTravelGoal` changes depth by at most this much.
const TRAVEL_DEPTH_CHANGE: i32 = 4;
/// Vanilla `getWalkTargetValue` for water and sand.
const PREFERRED_WALK_TARGET_VALUE: f32 = 10.0;
/// Vanilla `Turtle.travelInWater`: an idle turtle sinks this fast.
const IDLE_SINK_SPEED: f64 = 0.005;
/// Vanilla `TurtleMoveControl`: the upward push in water...
const MOVE_CONTROL_BUOYANCY: f64 = 0.005;
/// ...and how far the speed eases to the wanted speed each tick.
const MOVE_CONTROL_SPEED_LERP: f32 = 0.125;
/// The turtle's `movement_speed` attribute.
const TURTLE_SPEED: f32 = 0.25;
const START_SPEED: f32 = 0.2;

/// Stone pens are this tall, too high for a turtle to climb.
const PEN_HEIGHT: i32 = 3;
/// The corners of a pen round the far end of the beach, away from home.
const AWAY_PEN_MIN: BlockPos = BlockPos::new(37, BEACH_Y, 5);
const AWAY_PEN_MAX: BlockPos = BlockPos::new(43, BEACH_Y, 11);
/// The corners of a two-by-two pen that laying turtles start in, its middle their home.
///
/// On an open beach laying took anywhere from 200 to over 4000 ticks. Vanilla
/// `TurtleGoHomeGoal` has no flags, so it restarts beside the laying goal whenever an
/// egg-carrying turtle's navigation is done and paths it towards spots up to 16 blocks off.
/// And the laying goal's paths may stop a step short: they end at any node one step from
/// the nest, and a turtle's two-block-wide nodes put it 1.5 blocks from such a nest, out of
/// its one-block reach, until the goal gives up and searches again. This pen has room for
/// one node only, in the middle of its four sand blocks and in reach of each, so every
/// path ends where the turtle can lay.
const NEST_PEN_MIN: BlockPos = BlockPos::new(24, BEACH_Y, 8);
const NEST_PEN_MAX: BlockPos = BlockPos::new(25, BEACH_Y, 9);

const BREEDING_TICKS: usize = 600;
/// Nearly three times the slowest of 720 measured trips (about 2600 ticks).
const HOMING_TICKS: usize = 7200;
/// Three times the 200 ticks all of 600 measured turtles in the nesting pen took to lay.
const LAYING_TICKS: usize = 600;
const PANIC_TICKS: usize = 200;
const TEMPT_TICKS: usize = 200;
const TRAVEL_TICKS: usize = 20;
const TO_WATER_TICKS: usize = 1200;

fn turtles_near(world: &World, center: DVec3) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(&WorldAabb::of_size(center, 16.0, 8.0, 16.0), |entity| {
        entity.entity_type() == &vanilla_entities::TURTLE
    })
}

fn experience_orbs_near(world: &World, center: DVec3) -> usize {
    world
        .get_entities_in_aabb_matching(&WorldAabb::of_size(center, 8.0, 8.0, 8.0), |entity| {
            entity.entity_type() == &vanilla_entities::EXPERIENCE_ORB
        })
        .len()
}

fn turtle_eggs(world: &World) -> Vec<(BlockPos, u8)> {
    (0..BEACH_CHUNKS * 16)
        .flat_map(|x| (-16..32).map(move |z| BlockPos::new(x, BEACH_Y, z)))
        .filter_map(|pos| {
            let state = world.get_block_state(pos);
            (state.get_block() == &vanilla_blocks::TURTLE_EGG)
                .then(|| (pos, state.get_value(&BlockStateProperties::EGGS)))
        })
        .collect()
}

fn is_water(world: &World, pos: BlockPos) -> bool {
    world.get_block_state(pos).get_block() == &vanilla_blocks::WATER
}

/// Walls in the beach blocks from `min` to `max` with stone a turtle cannot climb.
fn pen(world: &Arc<World>, min: BlockPos, max: BlockPos) {
    for x in min.x() - 1..=max.x() + 1 {
        for z in min.z() - 1..=max.z() + 1 {
            let inside = (min.x()..=max.x()).contains(&x) && (min.z()..=max.z()).contains(&z);
            if !inside {
                for y in 0..PEN_HEIGHT {
                    super::set(
                        world,
                        BlockPos::new(x, min.y() + y, z),
                        &vanilla_blocks::STONE,
                    );
                }
            }
        }
    }
}

/// An egg-carrying turtle in the nesting pen, at home in its middle.
fn nesting_mother(world: &Arc<World>) -> Arc<TurtleEntity> {
    pen(world, NEST_PEN_MIN, NEST_PEN_MAX);
    let middle = DVec3::new(
        f64::from(NEST_PEN_MAX.x()),
        f64::from(BEACH_Y),
        f64::from(NEST_PEN_MAX.z()),
    );
    let mother = turtle(world, middle);
    mother.set_has_egg(true);
    mother
}

#[test]
fn turtles_bred_with_seagrass_make_an_egg_instead_of_a_baby() {
    let fixture = beach("turtle_breeding");
    let world = &fixture.world;
    let player = spawn_player(world, on_beach(30, 2));
    let first = turtle(world, on_beach(20, 8));
    let second = turtle(world, on_beach(22, 8));
    for parent in [&first, &second] {
        player.inventory.lock().set_item_in_hand(
            InteractionHand::MainHand,
            ItemStack::new(&vanilla_items::SEAGRASS),
        );
        let _ = parent.mob_interact(&player, InteractionHand::MainHand);
        assert!(parent.is_in_love());
    }

    assert!(
        tick_until(world, &[&first, &second], BREEDING_TICKS, || {
            first.has_egg() || second.has_egg()
        }),
        "the pair breeds"
    );
    tick(world, &[&first, &second]);

    assert!(
        first.has_egg() != second.has_egg(),
        "exactly one parent carries the egg"
    );
    for parent in [&first, &second] {
        // Up to two ticks of cooldown have passed since breeding.
        let age = parent.get_age();
        assert!(
            (PARENT_AGE_AFTER_BREEDING - 2..=PARENT_AGE_AFTER_BREEDING).contains(&age),
            "{age}"
        );
        assert!(!parent.is_in_love());
    }
    assert_eq!(
        turtles_near(world, on_beach(21, 8)).len(),
        2,
        "no baby hatches from breeding"
    );
    assert_eq!(experience_orbs_near(world, on_beach(21, 8)), 1);
}

#[test]
fn a_turtle_carrying_an_egg_leaves_breeding_to_its_partner() {
    let fixture = beach("turtle_breeding_with_egg");
    let world = &fixture.world;
    let carrying = turtle(world, on_beach(20, 8));
    let other = turtle(world, on_beach(22, 8));
    carrying.set_has_egg(true);
    for parent in [&carrying, &other] {
        parent.set_in_love(None);
    }

    assert!(
        tick_until(world, &[&carrying, &other], BREEDING_TICKS, || !other
            .is_in_love()),
        "the pair breeds"
    );

    assert!(
        other.has_egg(),
        "only the free turtle's own goal breeds, so it takes the egg"
    );
    assert!(carrying.has_egg());
}

#[test]
fn a_turtle_carrying_an_egg_swims_home_to_its_beach() {
    let fixture = beach("turtle_going_home");
    let world = &fixture.world;
    // Far from home the go-home goal favors steps through water, so the home sits by the
    // shore at the far end of the sea, as turtle homes do.
    let swimmer = turtle(world, in_sea(4, HOMING_START_Z));
    let home = BlockPos::new(SHORE_X + 3, BEACH_Y, HOMING_HOME_Z);
    swimmer.set_home_pos(home);
    swimmer.set_has_egg(true);
    let mut went_home = false;

    let arrived = tick_until(world, &[&swimmer], HOMING_TICKS, || {
        went_home |= swimmer.is_going_home();
        !swimmer.is_in_water() && home.closer_to_center_than(swimmer.position(), LAYING_DISTANCE)
    });

    assert!(went_home, "the go-home goal ran");
    assert!(
        arrived,
        "the turtle reached its beach, ending at {}",
        swimmer.position()
    );
}

#[test]
fn a_turtle_lays_its_egg_in_the_sand_at_home() {
    let fixture = beach("turtle_laying");
    let world = &fixture.world;
    let mother = nesting_mother(world);
    let mut digging_ticks = 0;

    assert!(
        tick_until(world, &[&mother], LAYING_TICKS, || {
            if mother.is_laying_egg() {
                digging_ticks += 1;
            }
            !turtle_eggs(world).is_empty()
        }),
        "the egg is laid"
    );

    assert!(
        digging_ticks >= LAY_EGG_DIG_TICKS,
        "the turtle digs for {digging_ticks} ticks before laying"
    );
    let eggs = turtle_eggs(world);
    assert_eq!(eggs.len(), 1, "{eggs:?}");
    let (pos, count) = eggs[0];
    assert!((1..=MAX_CLUTCH).contains(&count), "{count} eggs");
    assert!(
        mother
            .home_pos()
            .closer_to_center_than(pos.get_center(), LAYING_DISTANCE + 1.0),
        "laid at home: {pos:?}"
    );
    assert!(
        world
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::SAND)
    );
    assert!(!mother.has_egg());
    assert!(!mother.is_laying_egg());
    // Love ticks down once in the tick the egg is laid.
    assert!(
        (IN_LOVE_AFTER_LAYING - 1..=IN_LOVE_AFTER_LAYING).contains(&mother.in_love_time()),
        "{}",
        mother.in_love_time()
    );
}

#[test]
fn a_turtle_penned_in_away_from_home_keeps_its_egg() {
    let fixture = beach("turtle_laying_away");
    let world = &fixture.world;
    pen(world, AWAY_PEN_MIN, AWAY_PEN_MAX);
    let mother = turtle(
        world,
        on_beach(
            AWAY_PEN_MIN.x().midpoint(AWAY_PEN_MAX.x()),
            AWAY_PEN_MIN.z().midpoint(AWAY_PEN_MAX.z()),
        ),
    );
    mother.set_home_pos(BlockPos::new(12, BEACH_Y, 8));
    mother.set_has_egg(true);

    for _ in 0..LAYING_TICKS {
        tick(world, &[&mother]);
    }

    assert!(turtle_eggs(world).is_empty(), "eggs are only laid at home");
    assert!(mother.has_egg());
}

#[test]
fn a_hurt_turtle_on_the_beach_panics_towards_the_water() {
    let fixture = beach("turtle_panic");
    let world = &fixture.world;
    let player = spawn_player(world, on_beach(40, 2));
    let hurt = turtle(world, on_beach(SHORE_X + 3, 8));
    let attack = DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK)
        .with_causing_entity(Arc::clone(&player) as SharedEntity);
    assert!(hurt.hurt_server(world, &attack, 1.0));

    let mut target = None;
    assert!(
        tick_until(world, &[&hurt], PANIC_TICKS, || {
            target = hurt.mob_base().navigation().lock().target_pos();
            hurt.is_panicking() && target.is_some()
        }),
        "the turtle panics"
    );

    let Some(target) = target else {
        unreachable!("checked above");
    };
    assert!(is_water(world, target), "flees into water at {target:?}");
    let start = BlockPos::new(SHORE_X + 3, BEACH_Y, 8);
    assert!(
        (target.x() - start.x()).abs() + (target.z() - start.z()).abs() <= PANIC_WATER_RANGE,
        "{target:?}"
    );
}

#[test]
fn turtles_follow_players_holding_seagrass() {
    let fixture = beach("turtle_tempting");
    let world = &fixture.world;
    let player = spawn_player(world, on_beach(30, 8));
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::SEAGRASS),
    );
    let follower = turtle(world, on_beach(22, 8));
    let start = follower.position().distance(player.position());

    for _ in 0..TEMPT_TICKS {
        tick(world, &[&follower]);
    }

    let end = follower.position().distance(player.position());
    assert!(end < start - 3.0, "from {start} to {end}");
}

#[test]
fn a_swimming_turtle_sets_out_for_far_away_spots_it_cannot_reach_through_unloaded_chunks() {
    let fixture = beach("turtle_travel");
    let world = &fixture.world;
    let voyager = turtle(world, in_sea(3, 8));
    let start = voyager.block_position();
    let mut targets = Vec::new();

    for _ in 0..TRAVEL_TICKS {
        tick(world, &[&voyager]);
        if let Some(travel) = voyager.travel_pos()
            && targets.last() != Some(&travel)
        {
            targets.push(travel);
        }
        assert!(
            voyager.mob_base().navigation().lock().is_done(),
            "no step is taken while the chunks around it are not loaded"
        );
    }

    assert!(
        targets.len() > 1,
        "the stuck goal restarts with a new target: {targets:?}"
    );
    for travel in targets {
        assert!((travel.x() - start.x()).abs() <= TRAVEL_REACH);
        assert!((travel.z() - start.z()).abs() <= TRAVEL_REACH);
        assert!(
            travel.y() == start.y()
                || (travel.y() < world.sea_level
                    && (travel.y() - start.y()).abs() <= TRAVEL_DEPTH_CHANGE),
            "{travel:?} from {start:?}"
        );
    }
}

#[test]
fn a_baby_turtle_on_the_beach_crawls_to_the_sea() {
    let fixture = beach("turtle_baby_to_water");
    let world = &fixture.world;
    let hatchling = turtle(world, on_beach(SHORE_X + 4, 8));
    hatchling.set_age(hatchling.get_baby_start_age());

    assert!(
        tick_until(world, &[&hatchling], TO_WATER_TICKS, || hatchling
            .is_in_water()),
        "the hatchling reaches the water, ending at {}",
        hatchling.position()
    );
}

#[test]
fn turtles_prefer_walking_to_water_and_sand() {
    let fixture = beach("turtle_walk_targets");
    let world = &fixture.world;
    let walker = turtle(world, on_beach(20, 8));
    let water = BlockPos::new(3, SEA_TOP_Y, 8);
    let sand_top = BlockPos::new(20, BEACH_Y, 8);
    let stone_top = BlockPos::new(20, BEACH_Y, 12);
    super::set(world, stone_top.below(), &vanilla_blocks::STONE);

    assert_eq!(
        walker.get_walk_target_value(water),
        PREFERRED_WALK_TARGET_VALUE
    );
    assert_eq!(
        walker.get_walk_target_value(sand_top),
        PREFERRED_WALK_TARGET_VALUE
    );
    assert!(walker.get_walk_target_value(stone_top) < PREFERRED_WALK_TARGET_VALUE);

    walker.set_going_home(true);
    assert!(
        walker.get_walk_target_value(water) < PREFERRED_WALK_TARGET_VALUE,
        "a turtle heading home no longer favors water"
    );
    assert_eq!(
        walker.get_walk_target_value(sand_top),
        PREFERRED_WALK_TARGET_VALUE
    );
}

#[test]
fn a_travelling_turtle_only_paths_to_water() {
    let fixture = beach("turtle_stable_destination");
    let world = &fixture.world;
    let walker = turtle(world, on_beach(20, 8));
    let water = BlockPos::new(3, SEA_TOP_Y, 8);
    let beach_top = BlockPos::new(20, BEACH_Y, 8);
    let midair = BlockPos::new(20, BEACH_Y + 2, 8);

    assert!(walker.is_stable_destination(beach_top));
    assert!(walker.is_stable_destination(water));
    assert!(!walker.is_stable_destination(midair));

    walker.set_travel_pos(Some(BlockPos::new(400, SEA_FLOOR_Y + 2, 8)));
    assert!(walker.is_stable_destination(water));
    assert!(!walker.is_stable_destination(beach_top));
}

#[test]
fn an_idle_turtle_sinks_in_water_unless_it_is_nearly_home() {
    let fixture = beach("turtle_sinking");
    let world = &fixture.world;
    let swimmer = turtle(world, in_sea(3, 8));
    let entity: SharedEntity = Arc::<TurtleEntity>::clone(&swimmer);
    swimmer.set_home_pos(BlockPos::new(3, SEA_TOP_Y, 8));

    swimmer.set_velocity(DVec3::ZERO);
    let _ = swimmer.travel_in_water(&entity, DVec3::ZERO, 0.08, false, swimmer.position().y);
    assert!((swimmer.velocity().y + IDLE_SINK_SPEED).abs() < 1e-9);

    swimmer.set_going_home(true);
    swimmer.set_velocity(DVec3::ZERO);
    let _ = swimmer.travel_in_water(&entity, DVec3::ZERO, 0.08, false, swimmer.position().y);
    assert!(
        swimmer.velocity().y.abs() < 1e-9,
        "a turtle heading home near its beach floats"
    );

    swimmer.set_home_pos(BlockPos::new(40, BEACH_Y, 8));
    swimmer.set_velocity(DVec3::ZERO);
    let _ = swimmer.travel_in_water(&entity, DVec3::ZERO, 0.08, false, swimmer.position().y);
    assert!((swimmer.velocity().y + IDLE_SINK_SPEED).abs() < 1e-9);
}

#[test]
fn the_trip_home_ends_seven_blocks_from_home() {
    let fixture = beach("turtle_go_home_goal");
    let world = &fixture.world;
    let walker = turtle(world, on_beach(20, 8));
    walker.set_home_pos(BlockPos::new(30, BEACH_Y, 8));
    let mut goal = TurtleGoHomeGoal::new(1.0);

    goal.start(walker.as_ref());
    assert!(walker.is_going_home());
    assert!(goal.can_continue_to_use(walker.as_ref()), "ten blocks away");

    walker.set_home_pos(BlockPos::new(25, BEACH_Y, 8));
    assert!(
        !goal.can_continue_to_use(walker.as_ref()),
        "five blocks away"
    );
    goal.stop(walker.as_ref());
    assert!(!walker.is_going_home());
}

#[test]
fn a_turtle_in_love_stops_travelling_and_forgets_where_it_went() {
    let fixture = beach("turtle_travel_goal");
    let world = &fixture.world;
    let swimmer = turtle(world, in_sea(3, 8));
    let mut goal = TurtleTravelGoal::new(1.0);

    goal.start(swimmer.as_ref());
    assert!(swimmer.travel_pos().is_some());
    assert!(swimmer.move_to_pos(in_sea(5, 4), 1.0));
    assert!(goal.can_continue_to_use(swimmer.as_ref()));

    swimmer.set_in_love(None);
    assert!(
        !goal.can_continue_to_use(swimmer.as_ref()),
        "love ends the trip"
    );
    goal.stop(swimmer.as_ref());
    assert!(swimmer.travel_pos().is_none());
}

/// Runs one move control tick heading `ahead` of `walker` from `speed`, returning the new
/// speed and the vertical velocity it gained.
fn move_control_step(walker: &TurtleEntity, speed: f32, ahead: DVec3) -> (f32, f64) {
    let target = walker.position() + ahead;
    assert!(walker.move_to_pos(target, 1.0), "the turtle can path ahead");
    walker
        .mob_base()
        .controls()
        .lock()
        .move_control
        .set_wanted_position(target, 1.0);
    walker.set_mob_speed(speed);
    walker.set_velocity(DVec3::ZERO);
    TurtleMoveControl::tick(walker);
    (walker.get_speed(), walker.velocity().y)
}

#[test]
fn the_turtle_move_control_halves_its_speed_on_land_and_far_from_home_then_eases_in() {
    let fixture = beach("turtle_move_control");
    let world = &fixture.world;
    let walker = turtle(world, on_beach(20, 8));
    let swimmer = turtle(world, in_sea(3, 8));
    for _ in 0..5 {
        tick(world, &[&walker, &swimmer]);
    }
    assert!(walker.on_ground() && !walker.is_in_water());
    assert!(swimmer.is_in_water());
    swimmer.set_home_pos(BlockPos::new(40, BEACH_Y, 8));
    // Vanilla `Mth.lerp(0.125F, speed, speedModifier * MOVEMENT_SPEED)` after halving.
    let eased = |halved: f32| halved + MOVE_CONTROL_SPEED_LERP * (TURTLE_SPEED - halved);

    let (speed, lift) = move_control_step(&walker, START_SPEED, DVec3::new(4.0, 0.0, 0.0));
    assert!(
        (speed - eased(START_SPEED / 2.0)).abs() < 1e-6,
        "on land: {speed}"
    );
    assert!(lift.abs() < 1e-9);

    let (speed, lift) = move_control_step(&swimmer, START_SPEED, DVec3::new(0.0, 0.0, -4.0));
    assert!(
        (speed - eased(START_SPEED / 2.0)).abs() < 1e-6,
        "far from home in water: {speed}"
    );
    assert!(
        (lift - MOVE_CONTROL_BUOYANCY).abs() < 1e-9,
        "water lifts a level swimmer: {lift}"
    );
}

#[test]
fn a_turtle_only_nests_in_sand_with_room_above() {
    let fixture = beach("turtle_laying_open_sand");
    let world = &fixture.world;
    let mother = nesting_mother(world);
    // The laying goal searches outwards from the turtle, so the sand under it is the first it
    // finds: only the block across the pen has room for eggs.
    let home = mother.block_position();
    let open = BlockPos::new(
        NEST_PEN_MIN.x() + NEST_PEN_MAX.x() - home.x(),
        BEACH_Y,
        NEST_PEN_MIN.z() + NEST_PEN_MAX.z() - home.z(),
    );
    for x in NEST_PEN_MIN.x()..=NEST_PEN_MAX.x() {
        for z in NEST_PEN_MIN.z()..=NEST_PEN_MAX.z() {
            let pos = BlockPos::new(x, BEACH_Y, z);
            if pos != open {
                super::set(world, pos, &vanilla_blocks::DEAD_BUSH);
            }
        }
    }

    assert!(
        tick_until(world, &[&mother], LAYING_TICKS, || !turtle_eggs(world)
            .is_empty()),
        "the egg is laid"
    );

    assert_eq!(
        turtle_eggs(world).first().map(|(pos, _)| *pos),
        Some(open),
        "the one sand block without a bush on it"
    );
}
