//! Breeding tame nautiluses.

use crate::entity::OwnableEntity as _;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::components::EntityData;
use steel_registry::data_components::vanilla_components::ENTITY_DATA;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::{Downcast as _, WorldAabb};

use super::super::NautilusEntity;
use super::{
    IN_WATER, MAX_AI_TICKS, nautilus, sea, shared, spawn_player, tame_nautilus, tick_until,
};
use crate::entity::{AgeableMob, Animal, ENTITIES, Entity, SharedEntity, TamableAnimal};
use crate::world::World;

/// Edge length of the box searched for babies.
const SEARCH_SIZE: f64 = 32.0;

fn babies(world: &World) -> Vec<Arc<dyn Entity>> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(IN_WATER, SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
        |entity| {
            entity
                .downcast_ref::<NautilusEntity>()
                .is_some_and(AgeableMob::is_baby)
        },
    )
}

/// Stress-tested: two tame nautiluses in love swim together and have a baby that
/// shares their owner.
#[test]
fn tame_parents_have_a_tame_baby_with_the_same_owner() {
    let fixture = sea("nautilus_breeding");
    let world = &fixture.world;
    let player = spawn_player(world, "Breeder", IN_WATER + DVec3::new(0.0, 4.0, 4.0));
    let first = tame_nautilus(world, IN_WATER, &player);
    let second = tame_nautilus(world, IN_WATER + DVec3::new(2.0, 0.0, 0.0), &player);
    first.set_in_love(Some(&player));
    second.set_in_love(Some(&player));
    let entities: Vec<SharedEntity> = vec![shared(&first), shared(&second)];
    let entities: Vec<&SharedEntity> = entities.iter().collect();

    let bred = tick_until(world, &entities, MAX_AI_TICKS, || !babies(world).is_empty());

    assert!(bred, "a baby was born");
    let babies = babies(world);
    let baby = babies[0]
        .downcast_ref::<NautilusEntity>()
        .expect("a baby nautilus");
    assert_eq!(baby.entity_type().key, vanilla_entities::NAUTILUS.key);
    assert!(baby.is_tame());
    assert_eq!(
        baby.owner_reference().map(|owner| owner.uuid()),
        Some(player.uuid())
    );
    assert!(!first.is_in_love() && !second.is_in_love());
}

#[test]
fn a_wild_parent_has_a_wild_baby() {
    let fixture = sea("nautilus_breeding_wild");
    let world = &fixture.world;
    let wild = nautilus(world, IN_WATER);
    let partner = nautilus(world, IN_WATER + DVec3::X);

    let baby = wild
        .get_breed_offspring(world, partner.as_ref())
        .expect("a baby");
    let baby = baby.downcast_ref::<NautilusEntity>().expect("a nautilus");

    assert!(!baby.is_tame());
    assert_eq!(baby.owner_reference().map(|owner| owner.uuid()), None);
}

#[test]
fn the_nautilus_spawn_egg_spawns_nautiluses() {
    let fixture = sea("nautilus_spawn_egg");
    let world = &fixture.world;
    let egg = ItemStack::new(&vanilla_items::NAUTILUS_SPAWN_EGG);
    let entity_type = egg
        .get(ENTITY_DATA)
        .map(EntityData::entity_type)
        .expect("the egg names its entity");

    let entity = ENTITIES
        .create(entity_type, IN_WATER, Arc::downgrade(world))
        .expect("the egg's entity is registered");

    assert!(entity.downcast_ref::<NautilusEntity>().is_some());
}
