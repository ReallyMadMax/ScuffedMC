//! The ocelot's goals: shyness, trust, stalking and hunting, and breeding.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_data::EntityPose;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{GameType, InteractionHand};
use steel_utils::{BlockPos, WorldAabb};

use super::super::goals::{OcelotAvoidEntityGoal, OcelotTemptGoal};
use super::{meadow, ocelot, on_floor, set, shared, spawn_player, tick, tick_until};
use crate::entity::ai::goal::Goal as _;
use crate::entity::entities::{ChickenEntity, OcelotEntity, TurtleEntity};
use crate::entity::{Animal, Entity, LivingEntity, Mob, PathfinderMob, next_entity_id};
use crate::player::Player;
use crate::world::World;

const FLEE_TICKS: usize = 600;
/// The flight spot is random; one of this many tries finds one in the open.
const FLEE_TRIES: usize = 50;
const TEMPT_TICKS: usize = 200;
const HUNT_TICKS: usize = 1200;
const BREEDING_TICKS: usize = 1200;
/// Vanilla `Ocelot.mobInteract`: one in three fish wins an ocelot's trust, so this many
/// feedings all but surely do.
const TRUST_FEEDINGS: usize = 60;
/// Vanilla `Ocelot.mobInteract` only tames within this distance, squared.
const TAMING_DISTANCE_SQR: f64 = 9.0;
/// A step beyond that reach.
const BEYOND_TAMING_DISTANCE: f64 = 4.0;

fn hold(player: &Player, item: ItemRef) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, ItemStack::new(item));
}

fn held_count(player: &Player) -> i32 {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .count()
}

fn chicken(world: &Arc<World>, x: i32, z: i32) -> Arc<ChickenEntity> {
    let chicken = Arc::new(ChickenEntity::new(
        &vanilla_entities::CHICKEN,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ChickenEntity>::clone(&chicken))
        .expect("the chicken attaches to the loaded chunk");
    chicken
}

fn turtle(world: &Arc<World>, x: i32, z: i32, baby: bool) -> Arc<TurtleEntity> {
    let turtle = Arc::new(TurtleEntity::new(
        &vanilla_entities::TURTLE,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    turtle.set_baby(baby);
    world
        .try_add_entity(Arc::<TurtleEntity>::clone(&turtle))
        .expect("the turtle attaches to the loaded chunk");
    turtle
}

#[test]
fn a_wary_ocelot_flees_nearby_players() {
    let fixture = meadow("ocelot_flees", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let ocelot = ocelot(world, on_floor(3, 0));

    assert!(
        tick_until(world, &[shared(&ocelot)], FLEE_TICKS, || {
            ocelot.position().distance(player.position()) > 8.0
        }),
        "the ocelot fled, ending at {}",
        ocelot.position()
    );
}

#[test]
fn only_wary_ocelots_fear_survival_players() {
    let fixture = meadow("ocelot_avoid_goal", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let ocelot = ocelot(world, on_floor(3, 0));
    ocelot.remove_free_will();
    assert!(tick_until(world, &[shared(&ocelot)], 20, || ocelot.on_ground()));
    let mut goal = OcelotAvoidEntityGoal::new();
    let mut scared = || (0..FLEE_TRIES).any(|_| goal.can_use(ocelot.as_ref()));

    assert!(scared(), "a survival player");
    player.restore_game_modes(GameType::Creative, None);
    assert!(!scared(), "a creative player");
    player.restore_game_modes(GameType::Survival, None);
    ocelot.set_trusting(true);
    assert!(!scared(), "a trusting ocelot");
}

/// An ocelot tempted by `player`'s fish, `player` within taming reach.
fn tempted_ocelot(world: &Arc<World>, player: &Player) -> Arc<OcelotEntity> {
    let ocelot = ocelot(world, on_floor(2, 0));
    hold(player, &vanilla_items::COD);
    assert!(
        tick_until(world, &[shared(&ocelot)], TEMPT_TICKS, || ocelot
            .is_tempted()),
        "the fish tempts the ocelot"
    );
    ocelot
}

#[test]
fn fish_offered_to_a_tempted_ocelot_up_close_wins_its_trust() {
    let fixture = meadow("ocelot_trust", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let ocelot = tempted_ocelot(world, &player);
    assert!(
        ocelot.position().distance_squared(player.position()) < TAMING_DISTANCE_SQR,
        "the ocelot crept close, to {}",
        ocelot.position()
    );
    let mut fed = 0;

    while fed < TRUST_FEEDINGS && !ocelot.is_trusting() {
        hold(&player, &vanilla_items::COD);
        let _ = ocelot.mob_interact(&player, InteractionHand::MainHand);
        fed += 1;
        assert_eq!(held_count(&player), 0, "each try costs a fish");
        assert!(!ocelot.is_in_love(), "a wary ocelot is tamed, not bred");
    }

    assert!(ocelot.is_trusting(), "{fed} fish");
}

#[test]
fn fish_offered_to_a_tempted_ocelot_from_afar_only_makes_it_fall_in_love() {
    let fixture = meadow("ocelot_trust_from_afar", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let ocelot = tempted_ocelot(world, &player);
    let away = ocelot.position() + DVec3::new(0.0, 0.0, BEYOND_TAMING_DISTANCE);
    assert!(player.try_set_position(away).is_ok());
    assert!(ocelot.is_tempted());
    hold(&player, &vanilla_items::COD);

    let _ = ocelot.mob_interact(&player, InteractionHand::MainHand);

    assert!(!ocelot.is_trusting());
    assert!(ocelot.is_in_love(), "fed like any animal");
}

#[test]
fn fish_fed_to_an_untempted_ocelot_only_makes_it_fall_in_love() {
    let fixture = meadow("ocelot_untempted", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let ocelot = ocelot(world, on_floor(1, 0));
    hold(&player, &vanilla_items::COD);

    let _ = ocelot.mob_interact(&player, InteractionHand::MainHand);

    assert!(!ocelot.is_trusting());
    assert!(ocelot.is_in_love());
}

#[test]
fn a_tempted_ocelot_creeps_towards_the_fish() {
    let fixture = meadow("ocelot_creeps", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    hold(&player, &vanilla_items::SALMON);
    let ocelot = ocelot(world, on_floor(7, 0));

    assert!(
        tick_until(world, &[shared(&ocelot)], TEMPT_TICKS, || {
            ocelot.pose() == EntityPose::Sneaking
        }),
        "the ocelot crouched"
    );
}

#[test]
fn ocelots_stalk_chickens_and_pounce() {
    let fixture = meadow("ocelot_hunts_chickens", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let chicken = chicken(world, 6, 6);
    let ocelot = ocelot(world, on_floor(0, 0));
    let health = chicken.get_health();
    let mut crouched = false;

    assert!(
        tick_until(world, &[shared(&ocelot)], HUNT_TICKS, || {
            crouched |= ocelot.pose() == EntityPose::Sneaking;
            chicken.get_health() < health
        }),
        "the ocelot caught the chicken"
    );
    assert!(crouched, "the ocelot stalked");
}

#[test]
fn an_ocelot_crouches_at_its_creeping_speed_and_sprints_at_its_dashing_speed() {
    let fixture = meadow("ocelot_gait", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let ocelot = ocelot(world, on_floor(0, 0));
    let gait_at = |speed: f64| {
        ocelot
            .mob_base()
            .controls()
            .lock()
            .move_control
            .set_wanted_position(on_floor(5, 0), speed);
        ocelot.update_gait();
        (ocelot.pose(), ocelot.is_sprinting())
    };

    assert_eq!(gait_at(0.6), (EntityPose::Sneaking, false));
    assert_eq!(gait_at(1.33), (EntityPose::Standing, true));
    assert_eq!(gait_at(0.8), (EntityPose::Standing, false));
    ocelot.mob_base().controls().lock().move_control.set_wait();
    ocelot.update_gait();
    assert_eq!(
        (ocelot.pose(), ocelot.is_sprinting()),
        (EntityPose::Standing, false)
    );
}

#[test]
fn ocelots_hunt_baby_turtles_on_land() {
    let fixture = meadow("ocelot_hunts_turtles", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let baby = turtle(world, 5, 0, true);
    let ocelot = ocelot(world, on_floor(0, 0));

    assert!(tick_until(world, &[shared(&ocelot)], HUNT_TICKS, || {
        ocelot
            .target()
            .is_some_and(|target| target.uuid() == baby.uuid())
    }));
}

#[test]
fn ocelots_leave_adult_turtles_alone() {
    let fixture = meadow("ocelot_spares_turtles", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let adult = turtle(world, 5, 0, false);
    let ocelot = ocelot(world, on_floor(0, 0));

    for _ in 0..HUNT_TICKS / 4 {
        tick(world, &[shared(&ocelot)]);
        assert!(
            ocelot
                .target()
                .is_none_or(|target| target.uuid() != adult.uuid())
        );
    }
}

#[test]
fn only_baby_turtles_out_of_the_water_are_prey() {
    let fixture = meadow("ocelot_turtle_prey", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let pool = BlockPos::new(-5, super::FLOOR_Y, 0);
    set(world, pool.below(), &vanilla_blocks::STONE);
    set(world, pool, &vanilla_blocks::WATER);
    let on_land = turtle(world, 5, 0, true);
    let adult = turtle(world, 7, 0, false);
    let swimmer = turtle(world, -5, 0, true);
    assert!(swimmer.try_set_position(pool.get_bottom_center()).is_ok());
    for turtle in [&on_land, &adult, &swimmer] {
        turtle.remove_free_will();
    }
    let turtles = [shared(&on_land), shared(&adult), shared(&swimmer)];
    assert!(tick_until(world, &turtles, 20, || swimmer.is_in_water()));

    assert!(TurtleEntity::is_baby_on_land(on_land.as_ref()));
    assert!(!TurtleEntity::is_baby_on_land(adult.as_ref()));
    assert!(!TurtleEntity::is_baby_on_land(swimmer.as_ref()));
}

#[test]
fn trusting_ocelots_breed_with_fish() {
    let fixture = meadow("ocelot_breeding", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(-10, -10));
    let first = ocelot(world, on_floor(0, 4));
    let second = ocelot(world, on_floor(2, 4));
    for parent in [&first, &second] {
        parent.set_trusting(true);
        hold(&player, &vanilla_items::COD);
        let _ = parent.mob_interact(&player, InteractionHand::MainHand);
        assert!(parent.is_in_love());
    }
    let near = || {
        world
            .get_entities_in_aabb_matching(
                &WorldAabb::of_size(on_floor(1, 4), 16.0, 8.0, 16.0),
                |entity| entity.entity_type() == &vanilla_entities::OCELOT,
            )
            .len()
    };

    assert!(
        tick_until(
            world,
            &[shared(&first), shared(&second)],
            BREEDING_TICKS,
            || { near() > 2 }
        ),
        "the pair breeds"
    );
}

/// Whether `ocelot`'s tempt goal keeps going after the tempting player steps a little.
fn stays_tempted_when_the_player_moves(world: &Arc<World>, ocelot: &OcelotEntity) -> bool {
    let player = spawn_player(world, on_floor(0, 0));
    hold(&player, &vanilla_items::COD);
    let mut goal = OcelotTemptGoal::new();
    assert!(goal.can_use(ocelot));
    goal.start(ocelot);
    assert!(goal.can_continue_to_use(ocelot));
    assert!(player.try_set_position(on_floor(0, 1)).is_ok());
    goal.can_continue_to_use(ocelot)
}

#[test]
fn a_moving_player_scares_off_only_a_wary_ocelot() {
    let wary_fixture = meadow("ocelot_scared", &vanilla_biomes::JUNGLE);
    let wary = ocelot(&wary_fixture.world, on_floor(3, 0));
    assert!(!stays_tempted_when_the_player_moves(
        &wary_fixture.world,
        &wary
    ));

    let trusting_fixture = meadow("ocelot_not_scared", &vanilla_biomes::JUNGLE);
    let trusting = ocelot(&trusting_fixture.world, on_floor(3, 0));
    trusting.set_trusting(true);
    assert!(stays_tempted_when_the_player_moves(
        &trusting_fixture.world,
        &trusting
    ));
}
