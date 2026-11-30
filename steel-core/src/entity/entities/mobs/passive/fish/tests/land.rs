//! Fish out of water: flopping and suffocating.

use std::slice;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_blocks, vanilla_entities};
use steel_utils::BlockPos;

use super::{FLOOR_Y, IN_WATER, ON_LAND, pool, set, spawn, tick_all};
use crate::entity::entities::{CodEntity, TropicalFishEntity};
use crate::entity::{Entity, LivingEntity, SharedEntity, next_entity_id};
use crate::world::World;

/// Ticks for a fish dropped onto the floor to land.
const LANDING_TICKS: usize = 20;
/// How fast a fish swims down onto the pool floor.
const SWIM_DOWN: DVec3 = DVec3::new(0.0, -0.1, 0.0);
/// Air left one tick before drowning damage starts.
const LAST_BREATH: i32 = -19;

fn cod(world: &Arc<World>, position: DVec3) -> Arc<CodEntity> {
    spawn(
        world,
        CodEntity::new(
            &vanilla_entities::COD,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        ),
    )
}

#[test]
fn a_fish_on_dry_ground_flops_up_off_it() {
    let fixture = pool("fish_flops");
    let world = &fixture.world;
    let fish = cod(world, ON_LAND);
    let entity: SharedEntity = Arc::<CodEntity>::clone(&fish);

    let mut flopped = false;
    for _ in 0..LANDING_TICKS {
        let was_on_ground = fish.on_ground();
        tick_all(world, slice::from_ref(&entity));
        if was_on_ground && fish.velocity().y > 0.0 {
            flopped = true;
            break;
        }
    }

    assert!(flopped, "a grounded fish kicks itself into the air");
    assert!(!fish.on_ground());
}

#[test]
fn a_fish_on_the_pool_floor_does_not_flop() {
    let fixture = pool("fish_swims_calmly");
    let world = &fixture.world;
    // Swimming down onto the floor under water, the fish stands on ground just as a fish
    // that flops does, so only the water holds back the kick. A fish in open water stood on
    // nothing, and one swimming straight up there got as fast as a kick.
    let fish = cod(
        world,
        DVec3::new(IN_WATER.x, f64::from(FLOOR_Y + 1), IN_WATER.z),
    );
    let entity: SharedEntity = Arc::<CodEntity>::clone(&fish);

    for _ in 0..LANDING_TICKS {
        fish.set_velocity(SWIM_DOWN);
        tick_all(world, slice::from_ref(&entity));
        assert!(fish.velocity().y <= 0.0, "no flop kick in water");
    }
    assert!(
        fish.is_in_water() && fish.on_ground(),
        "the fish lies on the pool floor"
    );
}

#[test]
fn a_fish_loses_air_out_of_water_and_drowns() {
    let fixture = pool("fish_drowns");
    let world = &fixture.world;
    let fish = spawn(
        world,
        TropicalFishEntity::new(
            &vanilla_entities::TROPICAL_FISH,
            next_entity_id(),
            ON_LAND,
            Arc::downgrade(world),
        ),
    );
    let entity: SharedEntity = Arc::<TropicalFishEntity>::clone(&fish);
    let air = fish.air_supply();

    tick_all(world, slice::from_ref(&entity));
    assert_eq!(fish.air_supply(), air - 1, "one breath a tick on land");

    fish.set_air_supply(LAST_BREATH);
    let health = fish.get_health();
    tick_all(world, slice::from_ref(&entity));
    assert_eq!(fish.air_supply(), 0, "drowning resets the air");
    assert!(fish.get_health() < health, "it drowns");
}

#[test]
fn a_fish_in_water_refills_its_air() {
    let fixture = pool("fish_breathes");
    let world = &fixture.world;
    let fish = cod(world, IN_WATER);
    let entity: SharedEntity = Arc::<CodEntity>::clone(&fish);
    fish.set_air_supply(0);

    tick_all(world, slice::from_ref(&entity));

    assert_eq!(fish.air_supply(), 300);
}

#[test]
fn a_fish_bumping_a_ceiling_falls_rather_than_flopping() {
    let fixture = pool("fish_ceiling");
    let world = &fixture.world;
    // A one-block gap over the dry floor.
    let ceiling = BlockPos::new(14, FLOOR_Y + 2, 8);
    set(world, ceiling, &vanilla_blocks::STONE);
    let fish = cod(world, ON_LAND);
    let entity: SharedEntity = Arc::<CodEntity>::clone(&fish);
    fish.set_velocity(DVec3::new(0.0, 1.0, 0.0));

    tick_all(world, slice::from_ref(&entity));
    let at_ceiling = fish.position().y;
    assert!(
        fish.vertical_collision() && !fish.on_ground(),
        "it hits the ceiling"
    );
    tick_all(world, slice::from_ref(&entity));

    assert!(
        fish.position().y < at_ceiling,
        "only grounded fish flop, so it drops off the ceiling"
    );
}
