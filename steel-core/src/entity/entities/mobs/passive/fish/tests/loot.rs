//! What water mobs drop when they die.

use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::Downcast as _;

use super::{IN_WATER, pool};
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::{ENTITIES, LivingEntity, RemovalReason, SharedEntity};
use crate::loot::{LootContext, vanilla_loot_tables};
use crate::test_support::{dropped_items, legacy_random};
use crate::world::World;

/// More damage than any of these mobs has health.
const LETHAL_DAMAGE: f32 = 100.0;
/// Dolphin loot seeds tried; its cod drop is a coin flip.
const DOLPHIN_LOOT_SEEDS: u64 = 32;

fn kill(world: &Arc<World>, entity_type: EntityTypeRef) -> Vec<ItemRef> {
    let Some(entity) = ENTITIES.create(entity_type, IN_WATER, Arc::downgrade(world)) else {
        panic!("{} is implemented", entity_type.key);
    };
    world
        .try_add_entity(Arc::clone(&entity))
        .expect("the mob attaches to the loaded chunk");
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);
    let _ = entity.hurt(world, &source, LETHAL_DAMAGE);
    assert!(
        entity
            .as_living_entity()
            .is_some_and(LivingEntity::is_dead_or_dying),
        "{} dies",
        entity_type.key
    );
    drops_around(world, &entity)
}

fn drops_around(world: &World, entity: &SharedEntity) -> Vec<ItemRef> {
    dropped_items(world, entity.position())
        .iter()
        .filter_map(|item| {
            item.downcast_ref::<ItemEntity>()
                .map(|item| item.get_item().item())
        })
        .collect()
}

#[test]
fn fish_and_glow_squids_drop_their_vanilla_loot() {
    let fixture = pool("water_mob_loot");
    let world = &fixture.world;
    for (entity_type, expected) in [
        (&vanilla_entities::COD, &vanilla_items::COD),
        (&vanilla_entities::SALMON, &vanilla_items::SALMON),
        (&vanilla_entities::PUFFERFISH, &vanilla_items::PUFFERFISH),
        (
            &vanilla_entities::TROPICAL_FISH,
            &vanilla_items::TROPICAL_FISH,
        ),
        (&vanilla_entities::GLOW_SQUID, &vanilla_items::GLOW_INK_SAC),
    ] {
        let drops = kill(world, entity_type);
        assert!(
            drops.iter().any(|item| item.key == expected.key),
            "{} dropped {drops:?}",
            entity_type.key
        );
        for entity in dropped_items(world, IN_WATER) {
            entity.set_removed(RemovalReason::Discarded);
        }
    }
}

#[test]
fn dolphins_sometimes_drop_cod() {
    let mut dropped_cod = false;
    for seed in 0..DOLPHIN_LOOT_SEEDS {
        let mut random = legacy_random(seed);
        let mut context = LootContext::new(&mut random);
        let drops = vanilla_loot_tables::ENTITIES_DOLPHIN
            .get_random_items(&mut context)
            .expect("dolphin loot evaluates");
        assert!(
            drops.iter().all(|drop| drop.is(&vanilla_items::COD)),
            "{drops:?}"
        );
        dropped_cod |= !drops.is_empty();
    }
    assert!(dropped_cod);
}
