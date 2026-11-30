use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;

use super::{SKY, sky, spawn_ghast, tick};
use crate::entity::entities::SnifferEntity;
use crate::entity::leash::Leashable;
use crate::entity::{Entity, SharedEntity, next_entity_id};

/// Straight below the ghast, far enough for the leash to pull, short of snapping.
const PULLED_OFFSET: DVec3 = DVec3::new(0.0, -9.0, 0.0);
/// One quarter of four ropes pulls about as hard as a single rope; without the
/// quarter it would be four times as strong.
const MAX_QUAD_PULL: f64 = 0.3;
const SYMMETRY_EPSILON: f64 = 1.0e-9;

#[test]
fn quad_leashed_mobs_make_it_a_leash_holder_and_pull_by_four_ropes() {
    let fixture = sky("happy_ghast_quad_leash");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    let holder: SharedEntity = Arc::<super::super::HappyGhastEntity>::clone(&ghast);
    let sniffer = Arc::new(SnifferEntity::new(
        &vanilla_entities::SNIFFER,
        next_entity_id(),
        SKY + PULLED_OFFSET,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SnifferEntity>::clone(&sniffer))
        .expect("the sniffer attaches to the loaded chunk");
    assert!(sniffer.set_leashed_to(&holder));

    sniffer.tick_leash();
    tick(world, &ghast);

    assert!(ghast.is_leash_holder());
    let pull = sniffer.velocity();
    assert!(
        pull.y > 0.0 && pull.y < MAX_QUAD_PULL,
        "four quarter-strength ropes pull it up: {pull}"
    );
    assert!(
        pull.x.abs() < SYMMETRY_EPSILON && pull.z.abs() < SYMMETRY_EPSILON,
        "the four corner ropes pull straight up, unlike one rope from the front: {pull}"
    );
}
