//! Froglights from magma cubes a frog eats.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::{
    init_vanilla_registry, vanilla_damage_types, vanilla_entities, vanilla_frog_variants,
    vanilla_items,
};
use steel_utils::random::RandomSource;
use steel_utils::random::legacy_random::LegacyRandom;

use steel_utils::Downcast as _;

use super::super::FrogEntity;
use super::{meadow, on_floor, pen, spawn_frog, tick_until};
use crate::entity::entities::{ItemEntity, MagmaCubeEntity};
use crate::entity::{
    AbstractCubeMob, Entity, LivingEntity, entity_loot_ref, init_entities, next_entity_id,
};
use crate::loot::{DamageSourceInfo, EntityRef, LootContext, vanilla_loot_tables};
use crate::test_support::dropped_items;

/// Ticks within which a frog catches and eats nearby food.
const TONGUE_TICKS: usize = 600;
/// Walls frogs cannot long-jump over.
const PEN_HEIGHT: i32 = 3;

#[test]
fn a_frog_tongue_kills_a_small_magma_cube_into_the_froglight_of_its_variant() {
    for (variant, froglight, key) in [
        (
            &vanilla_frog_variants::WARM,
            &vanilla_items::PEARLESCENT_FROGLIGHT,
            "frog_eats_magma_cube_warm",
        ),
        (
            &vanilla_frog_variants::TEMPERATE,
            &vanilla_items::OCHRE_FROGLIGHT,
            "frog_eats_magma_cube_temperate",
        ),
        (
            &vanilla_frog_variants::COLD,
            &vanilla_items::VERDANT_FROGLIGHT,
            "frog_eats_magma_cube_cold",
        ),
    ] {
        let fixture = meadow(key);
        let world = &fixture.world;
        init_entities();
        pen(world, 8..=12, 6..=10, PEN_HEIGHT);
        let frog = spawn_frog(world, on_floor(9.5, 8.5));
        frog.set_variant(variant);
        let magma_cube = Arc::new(MagmaCubeEntity::new(
            &vanilla_entities::MAGMA_CUBE,
            next_entity_id(),
            on_floor(11.0, 8.5),
            Arc::downgrade(world),
        ));
        magma_cube.set_size(1, true);
        world
            .try_add_entity(Arc::<MagmaCubeEntity>::clone(&magma_cube))
            .expect("the magma cube attaches to the loaded chunk");

        assert!(
            tick_until(world, &[&frog], TONGUE_TICKS, || magma_cube.is_removed()),
            "{}: the frog eats the magma cube",
            variant.key
        );
        assert!(magma_cube.is_dead_or_dying(), "eaten by the tongue");
        let items: Vec<_> = dropped_items(world, magma_cube.position())
            .iter()
            .filter_map(|entity| {
                entity
                    .downcast_ref::<ItemEntity>()
                    .map(ItemEntity::get_item)
            })
            .collect();
        assert_eq!(items.len(), 1, "{}: {items:?}", variant.key);
        assert!(
            items[0].is(froglight) && items[0].count() == 1,
            "{}: {items:?}",
            variant.key
        );
    }
}

#[test]
fn frogs_leave_larger_magma_cubes_alone() {
    let fixture = meadow("frog_ignores_large_magma_cube");
    let world = &fixture.world;
    init_entities();
    pen(world, 8..=12, 6..=10, PEN_HEIGHT);
    let frog = spawn_frog(world, on_floor(9.5, 8.5));
    let magma_cube = Arc::new(MagmaCubeEntity::new(
        &vanilla_entities::MAGMA_CUBE,
        next_entity_id(),
        on_floor(11.0, 8.5),
        Arc::downgrade(world),
    ));
    magma_cube.set_size(2, true);
    world
        .try_add_entity(Arc::<MagmaCubeEntity>::clone(&magma_cube))
        .expect("the magma cube attaches to the loaded chunk");

    assert!(!tick_until(world, &[&frog], TONGUE_TICKS, || {
        magma_cube.is_removed() || frog.tongue_target().is_some()
    }));
    assert_eq!(magma_cube.size(), 2);
}

#[test]
fn magma_cubes_eaten_by_frogs_drop_the_froglight_of_the_frog_variant() {
    init_vanilla_registry();
    for (variant, froglight) in [
        (
            &vanilla_frog_variants::WARM,
            &vanilla_items::PEARLESCENT_FROGLIGHT,
        ),
        (
            &vanilla_frog_variants::TEMPERATE,
            &vanilla_items::OCHRE_FROGLIGHT,
        ),
        (
            &vanilla_frog_variants::COLD,
            &vanilla_items::VERDANT_FROGLIGHT,
        ),
    ] {
        let frog = FrogEntity::new(
            &vanilla_entities::FROG,
            next_entity_id(),
            DVec3::ZERO,
            Weak::new(),
        );
        frog.set_variant(variant);
        let mut rng = RandomSource::Legacy(LegacyRandom::from_seed(1));
        let magma_cube = EntityRef {
            entity_type: Some(&vanilla_entities::MAGMA_CUBE.key),
            ..EntityRef::default()
        };
        let mut context = LootContext::new(&mut rng)
            .with_origin(DVec3::ZERO)
            .with_this_entity(magma_cube)
            .with_killer_entity(entity_loot_ref(&frog, None))
            .with_damage_source(DamageSourceInfo {
                damage_type: Some(&vanilla_damage_types::MOB_ATTACK.key),
                tags: &[],
                is_direct: true,
            });

        let drops = vanilla_loot_tables::ENTITIES_MAGMA_CUBE
            .get_random_items(&mut context)
            .expect("magma cube loot evaluates when a frog eats it");

        assert_eq!(drops.len(), 1, "{}: {drops:?}", variant.key);
        assert!(drops[0].is(froglight), "{}: {drops:?}", variant.key);
    }
}
