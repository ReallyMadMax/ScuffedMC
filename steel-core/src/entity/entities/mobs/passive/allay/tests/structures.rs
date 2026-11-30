//! Structures place allays: woodland mansion markers and pillager outpost cages.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::components::EntityData;
use steel_registry::data_components::vanilla_components::ENTITY_DATA;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::Downcast as _;

use super::super::AllayEntity;
use super::{ALLAY_START, floor};
use crate::entity::ENTITIES;

/// Mansion "Group of Allays" markers create allays through the entity registry, and
/// outpost cage templates load theirs through it.
#[test]
fn the_entity_registry_creates_allays_for_structures() {
    let fixture = floor("allay_structure_spawn");
    let world = &fixture.world;

    let entity = ENTITIES
        .create(
            &vanilla_entities::ALLAY,
            ALLAY_START + DVec3::Y,
            Arc::downgrade(world),
        )
        .expect("allays are registered");

    assert!(entity.downcast_ref::<AllayEntity>().is_some());
    assert!(entity.as_mob().is_some(), "structure spawning needs a mob");
}

#[test]
fn the_allay_spawn_egg_spawns_allays() {
    let fixture = floor("allay_spawn_egg");
    let world = &fixture.world;
    let egg = ItemStack::new(&vanilla_items::ALLAY_SPAWN_EGG);
    let entity_type = egg
        .get(ENTITY_DATA)
        .map(EntityData::entity_type)
        .expect("the egg names its entity");

    let entity = ENTITIES
        .create(entity_type, ALLAY_START, Arc::downgrade(world))
        .expect("the egg's entity is registered");

    assert!(entity.downcast_ref::<AllayEntity>().is_some());
}
