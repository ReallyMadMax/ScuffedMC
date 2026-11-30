//! The fox's hunts: which prey it picks by coat, stalking, pouncing, face-planting into
//! snow, and polar bears hunting foxes.

use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::{FoxVariant, vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::BlockPos;

use super::super::goals::{FaceplantGoal, FoxPounceGoal, StalkPreyGoal};
use super::{
    FLOOR_Y, fox, load, meadow, on_floor, save_and_load, set, shared, spawned_fox, tick, tick_until,
};
use crate::entity::ai::goal::Goal as _;
use crate::entity::entities::{
    ChickenEntity, CodEntity, FoxEntity, PolarBearEntity, PufferfishEntity, RabbitEntity,
    TurtleEntity,
};
use crate::entity::{
    AgeableMob, Entity, LivingEntity, Mob, PathfinderMob, SharedEntity, next_entity_id,
};
use crate::world::World;

const TARGET_TICKS: usize = 600;
const HUNT_TICKS: usize = 1800;
/// Vanilla's fox target goal rolls one in ten, reduced, each tick, so a cub that would
/// target foxes all but surely does within this many ticks.
const CUB_WATCH_TICKS: usize = 200;
/// Vanilla `StalkPreyGoal`: prey within six blocks is crouched at, farther prey walked
/// to.
const STALK_DISTANCE: i32 = 6;
/// Vanilla `MAX_CROUCH_AMOUNT` over its step of 0.2 a tick is 25 ticks; this is plenty.
const CROUCH_TICKS: usize = 60;
/// Vanilla `FoxPounceGoal.start`: the leap's push towards the prey, and its lift.
const POUNCE_HORIZONTAL: f64 = 0.8;
const POUNCE_LIFT: f64 = 0.9;
/// Vanilla `isPathClear` checks three blocks up from the fox's feet.
const PATH_CHECK_HEIGHT: i32 = 3;

fn add<E: Entity + 'static>(world: &Arc<World>, entity: E) -> Arc<E> {
    let entity = Arc::new(entity);
    world
        .try_add_entity(Arc::<E>::clone(&entity))
        .expect("the entity attaches to the loaded chunk");
    entity
}

fn targets(fox: &dyn Mob, prey: &dyn Entity) -> bool {
    fox.target()
        .is_some_and(|target| target.uuid() == prey.uuid())
}

fn target_priorities(fox: &dyn Mob) -> Vec<i32> {
    fox.mob_base()
        .target_selector()
        .lock()
        .available_goal_priorities()
}

#[test]
fn red_foxes_hunt_on_land_first_and_snow_foxes_fish_first() {
    let fixture = meadow("fox_prey_priorities", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let red = spawned_fox(world, on_floor(0, 0));
    assert_eq!(red.variant(), FoxVariant::Red);
    assert_eq!(target_priorities(red.as_ref()), vec![3, 4, 4, 6]);

    let snowy_fixture = meadow("fox_prey_priorities_snow", &vanilla_biomes::SNOWY_TAIGA);
    let world = &snowy_fixture.world;
    let snow = spawned_fox(world, on_floor(0, 0));
    assert_eq!(snow.variant(), FoxVariant::Snow);
    assert_eq!(target_priorities(snow.as_ref()), vec![3, 4, 6, 6]);
}

#[test]
fn only_spawned_or_loaded_foxes_hunt() {
    let fixture = meadow("fox_hunts_once_set_up", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let created = fox(world, on_floor(0, 0));
    assert_eq!(
        target_priorities(created.as_ref()),
        vec![3],
        "vanilla only sets up hunting in finalizeSpawn and when loading"
    );

    let loaded = fox(world, on_floor(2, 0));
    save_and_load(created.as_ref(), loaded.as_ref());
    assert_eq!(target_priorities(loaded.as_ref()), vec![3, 4, 4, 6]);
    load(loaded.as_ref(), &NbtCompound::new());
    assert_eq!(
        target_priorities(loaded.as_ref()),
        vec![3, 4, 4, 6],
        "the prey goals are only set up once"
    );
}

#[test]
fn foxes_stalk_crouch_and_pounce_on_chickens() {
    let fixture = meadow("fox_hunts_chickens", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let chicken = add(
        world,
        ChickenEntity::new(
            &vanilla_entities::CHICKEN,
            next_entity_id(),
            on_floor(12, 0),
            Arc::downgrade(world),
        ),
    );
    let fox = spawned_fox(world, on_floor(0, 0));
    let health = chicken.get_health();
    let mut crouched = false;
    let mut pounced = false;

    assert!(
        tick_until(world, &[shared(&fox)], HUNT_TICKS, || {
            crouched |= fox.is_crouching();
            pounced |= fox.is_pouncing();
            chicken.get_health() < health
        }),
        "the fox caught the chicken, ending at {}",
        fox.position()
    );
    assert!(crouched, "the fox crouched to stalk");
    assert!(pounced, "the fox pounced");
}

#[test]
fn foxes_hunt_rabbits() {
    let fixture = meadow("fox_hunts_rabbits", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let rabbit = add(
        world,
        RabbitEntity::new(
            &vanilla_entities::RABBIT,
            next_entity_id(),
            on_floor(8, 0),
            Arc::downgrade(world),
        ),
    );
    let fox = spawned_fox(world, on_floor(0, 0));

    assert!(tick_until(
        world,
        &[shared(&fox)],
        TARGET_TICKS,
        || targets(fox.as_ref(), rabbit.as_ref())
    ));
}

#[test]
fn foxes_hunt_schooling_fish_but_not_pufferfish() {
    let fixture = meadow("fox_hunts_fish", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let puffer = add(
        world,
        PufferfishEntity::new(
            &vanilla_entities::PUFFERFISH,
            next_entity_id(),
            on_floor(4, 0),
            Arc::downgrade(world),
        ),
    );
    let fox = spawned_fox(world, on_floor(0, 0));
    for _ in 0..TARGET_TICKS / 2 {
        tick(world, &[shared(&fox)]);
        assert!(!targets(fox.as_ref(), puffer.as_ref()), "a pufferfish");
    }

    let cod = add(
        world,
        CodEntity::new(
            &vanilla_entities::COD,
            next_entity_id(),
            on_floor(-4, 0),
            Arc::downgrade(world),
        ),
    );
    assert!(tick_until(
        world,
        &[shared(&fox)],
        TARGET_TICKS,
        || targets(fox.as_ref(), cod.as_ref())
    ));
}

#[test]
fn foxes_hunt_baby_turtles_on_land() {
    let fixture = meadow("fox_hunts_turtles", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let turtle = add(
        world,
        TurtleEntity::new(
            &vanilla_entities::TURTLE,
            next_entity_id(),
            on_floor(6, 0),
            Arc::downgrade(world),
        ),
    );
    turtle.set_baby(true);
    let fox = spawned_fox(world, on_floor(0, 0));

    assert!(tick_until(
        world,
        &[shared(&fox)],
        TARGET_TICKS,
        || targets(fox.as_ref(), turtle.as_ref())
    ));
}

#[test]
fn a_pounce_into_snow_ends_face_first_for_a_moment() {
    let fixture = meadow("fox_faceplants", &vanilla_biomes::SNOWY_TAIGA);
    let world = &fixture.world;
    let snow = BlockPos::new(0, FLOOR_Y + 1, 0);
    set(world, snow, &vanilla_blocks::SNOW);
    let far_prey = add(
        world,
        ChickenEntity::new(
            &vanilla_entities::CHICKEN,
            next_entity_id(),
            on_floor(10, 0),
            Arc::downgrade(world),
        ),
    );
    let fox = fox(world, DVec3::new(0.5, f64::from(FLOOR_Y + 1) + 0.125, 0.5));
    let prey: SharedEntity = Arc::<ChickenEntity>::clone(&far_prey);
    assert!(fox.set_target(Some(&prey)));
    fox.set_on_ground(true);
    fox.base().set_x_rot(30.0);
    fox.set_velocity(DVec3::new(0.0, -0.1, 0.0));
    let entity = shared(&fox);
    let mut pounce = FoxPounceGoal::new();

    pounce.tick(fox.as_ref(), &entity);

    assert!(fox.is_faceplanted());
    assert!(fox.target().is_none(), "the prey got away");
    let mut faceplant = FaceplantGoal::new();
    assert!(faceplant.can_use(fox.as_ref()));
    faceplant.start(fox.as_ref());
    let mut ticks = 0;
    while faceplant.can_continue_to_use(fox.as_ref()) {
        faceplant.tick(fox.as_ref(), &entity);
        ticks += 1;
        assert!(ticks < 100);
    }
    faceplant.stop(fox.as_ref());
    assert!(!fox.is_faceplanted());
    // Vanilla `adjustedTickDelay(40)` for a goal ticked every other tick.
    assert_eq!(ticks, 20);
}

#[test]
fn adult_polar_bears_hunt_foxes_and_cubs_do_not() {
    let fixture = meadow("polar_bears_hunt_foxes", &vanilla_biomes::SNOWY_TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    fox.remove_free_will();
    let bear = add(
        world,
        PolarBearEntity::new(
            &vanilla_entities::POLAR_BEAR,
            next_entity_id(),
            on_floor(6, 0),
            Arc::downgrade(world),
        ),
    );
    let cub = add(
        world,
        PolarBearEntity::new(
            &vanilla_entities::POLAR_BEAR,
            next_entity_id(),
            on_floor(-6, 0),
            Arc::downgrade(world),
        ),
    );
    cub.set_baby(true);
    let entities = [shared(&bear), shared(&cub)];
    let mut bear_targeted = false;
    let mut cub_targeted = false;
    let mut watched = 0;

    // The adult finds the fox soon enough, and the cub has as long to do the same.
    assert!(tick_until(world, &entities, TARGET_TICKS, || {
        bear_targeted |= targets(bear.as_ref(), fox.as_ref());
        cub_targeted |= targets(cub.as_ref(), fox.as_ref());
        watched += 1;
        bear_targeted && watched >= CUB_WATCH_TICKS
    }));
    assert!(!cub_targeted);
    assert!(AgeableMob::is_baby(cub.as_ref()));
}

/// A fox without goals targeting a chicken `distance` blocks east, neither of them ticked
/// but the fox.
fn fox_eyeing_chicken(world: &Arc<World>, distance: i32) -> (Arc<FoxEntity>, Arc<ChickenEntity>) {
    let fox = fox(world, on_floor(0, 0));
    fox.remove_free_will();
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    let chicken = add(
        world,
        ChickenEntity::new(
            &vanilla_entities::CHICKEN,
            next_entity_id(),
            on_floor(distance, 0),
            Arc::downgrade(world),
        ),
    );
    let prey: SharedEntity = Arc::<ChickenEntity>::clone(&chicken);
    assert!(fox.set_target(Some(&prey)));
    (fox, chicken)
}

#[test]
fn foxes_walk_up_to_prey_beyond_six_blocks_and_crouch_closer() {
    let fixture = meadow("fox_stalk_distance", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let (fox, chicken) = fox_eyeing_chicken(world, STALK_DISTANCE + 2);
    let mut goal = StalkPreyGoal::new();
    assert!(goal.can_use(fox.as_ref()), "prey eight blocks off");

    assert!(
        chicken
            .try_set_position(on_floor(STALK_DISTANCE - 1, 0))
            .is_ok()
    );
    assert!(!goal.can_use(fox.as_ref()), "prey five blocks off");
    goal.tick(fox.as_ref(), &shared(&fox));
    assert!(fox.is_crouching());
    assert!(fox.is_interested());
}

#[test]
fn only_a_fully_crouched_fox_in_the_open_pounces() {
    let fixture = meadow("fox_pounce_gate", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let (fox, _chicken) = fox_eyeing_chicken(world, 3);
    let mut goal = FoxPounceGoal::new();
    fox.set_is_crouching(true);
    assert!(!goal.can_use(fox.as_ref()), "a fox still crouching down");
    assert!(
        tick_until(world, &[shared(&fox)], CROUCH_TICKS, || fox
            .is_fully_crouched()),
        "the fox crouched all the way down"
    );
    assert!(goal.can_use(fox.as_ref()), "a crouched fox in the open");

    for height in 1..=PATH_CHECK_HEIGHT {
        set(
            world,
            BlockPos::new(2, FLOOR_Y + height, 0),
            &vanilla_blocks::STONE,
        );
    }

    assert!(!goal.can_use(fox.as_ref()), "a wall in the way");
    assert!(!fox.is_crouching(), "a fox with no way through stands up");
}

#[test]
fn a_pounce_leaps_up_and_towards_the_prey() {
    let fixture = meadow("fox_pounce_leap", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let (fox, _chicken) = fox_eyeing_chicken(world, 3);
    let before = fox.velocity();
    let mut goal = FoxPounceGoal::new();

    goal.start(fox.as_ref());

    let push = fox.velocity() - before;
    assert!(
        push.distance(DVec3::new(POUNCE_HORIZONTAL, POUNCE_LIFT, 0.0)) < 1e-9,
        "{push}"
    );
    assert!(fox.is_pouncing());
}
