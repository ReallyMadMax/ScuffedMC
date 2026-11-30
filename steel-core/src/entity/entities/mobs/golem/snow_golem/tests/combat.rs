//! Snowballs at hostile mobs.

use std::sync::Arc;

use steel_registry::vanilla_entities;
use steel_utils::WorldAabb;

use super::{field, on_floor, shared, spawn_golem, tick};
use crate::entity::entities::mobs::hostile::EndermiteEntity;
use crate::entity::{Entity, Mob, SharedEntity, next_entity_id};
use crate::world::World;

/// Long enough to spot the target, roll one chance in five a few dozen times, and then
/// wait out the 20 ticks to the first throw.
const THROW_TICKS: usize = 200;
const SEARCH_SIZE: f64 = 32.0;

fn snowballs(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(on_floor(8.0, 8.0), SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
        |entity| entity.entity_type() == &vanilla_entities::SNOWBALL,
    )
}

#[test]
fn throws_its_snowballs_at_a_hostile_mob() {
    let fixture = field("snow_golem_throws");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 3.5));
    let endermite = Arc::new(EndermiteEntity::new(
        &vanilla_entities::ENDERMITE,
        next_entity_id(),
        on_floor(8.5, 9.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(shared(&endermite))
        .expect("the endermite attaches to the loaded chunk");

    let mut thrown = None;
    for _ in 0..THROW_TICKS {
        tick(world, &golem);
        if let Some(snowball) = snowballs(world).into_iter().next() {
            thrown = Some(snowball);
            break;
        }
    }
    let Some(snowball) = thrown else {
        panic!("the golem throws a snowball");
    };

    assert!(
        golem
            .target()
            .is_some_and(|target| target.id() == endermite.id())
    );
    let projectile = snowball
        .as_projectile()
        .expect("a snowball is a projectile");
    assert_eq!(
        projectile.get_owner().map(|owner| owner.uuid()),
        Some(golem.uuid())
    );
    assert!(snowball.velocity().z > 0.0, "thrown towards the endermite");
}
