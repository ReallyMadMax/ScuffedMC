//! Salmon sizes: spawn weights, dimensions and saving.

use std::sync::Arc;

use steel_registry::data_components::vanilla_components::SALMON_SIZE;
use steel_registry::entity_variant::SalmonVariant;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::random::Random as _;

use super::{IN_WATER, pool, save_and_load, spawn};
use crate::entity::entities::SalmonEntity;
use crate::entity::{Entity, EntitySpawnReason, Mob, next_entity_id};
use crate::test_support::legacy_random;
use crate::world::World;

fn salmon(world: &Arc<World>) -> Arc<SalmonEntity> {
    spawn(
        world,
        SalmonEntity::new(
            &vanilla_entities::SALMON,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    )
}

#[test]
fn salmon_sizes_scale_the_bounding_box() {
    let fixture = pool("salmon_sizes");
    let world = &fixture.world;
    let fish = salmon(world);
    let base = vanilla_entities::SALMON.dimensions;
    assert_eq!(fish.variant(), SalmonVariant::Medium, "salmon start medium");

    for (variant, scale) in [
        (SalmonVariant::Small, 0.5),
        (SalmonVariant::Large, 1.5),
        (SalmonVariant::Medium, 1.0),
    ] {
        fish.set_variant(variant);
        let dimensions = fish.base().dimensions();
        assert!(
            (dimensions.width - base.width * scale).abs() < 1e-6,
            "{variant:?}"
        );
        assert!(
            (dimensions.height - base.height * scale).abs() < 1e-6,
            "{variant:?}"
        );
    }
}

#[test]
fn salmon_spawn_sizes_follow_vanilla_weights_from_one_next_int() {
    // Vanilla `WeightedList.getRandom` rolls `nextInt(95)` over small 30, medium 50, large 15.
    for seed in 0..256 {
        let mut reference = legacy_random(seed);
        let roll = reference.next_i32_bounded(95);
        let expected = match roll {
            0..30 => SalmonVariant::Small,
            30..80 => SalmonVariant::Medium,
            _ => SalmonVariant::Large,
        };
        let mut random = legacy_random(seed);
        assert_eq!(
            SalmonEntity::random_spawn_variant(&mut random),
            expected,
            "seed {seed}"
        );
        assert_eq!(
            random.next_i64(),
            reference.next_i64(),
            "seed {seed}: one draw"
        );
    }
}

#[test]
fn a_spawned_salmon_rolls_its_size_and_a_spawn_egg_can_set_it() {
    let fixture = pool("salmon_spawn_size");
    let world = &fixture.world;
    let fish = salmon(world);
    let difficulty = world.get_current_difficulty_at(fish.block_position());
    let mut seen = Vec::new();
    for _ in 0..200 {
        let _ = fish.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
        if !seen.contains(&fish.variant()) {
            seen.push(fish.variant());
        }
    }
    assert_eq!(seen.len(), 3, "every size spawns, saw {seen:?}");

    let mut egg = ItemStack::new(&vanilla_items::SALMON_SPAWN_EGG);
    egg.set(SALMON_SIZE, SalmonVariant::Small);
    fish.apply_implicit_item_components(&egg);
    assert_eq!(fish.variant(), SalmonVariant::Small);
}

#[test]
fn salmon_save_their_size_by_name() {
    let fixture = pool("salmon_saving");
    let world = &fixture.world;
    let fish = salmon(world);
    fish.set_variant(SalmonVariant::Large);
    let loaded = salmon(world);

    let nbt = save_and_load(fish.as_ref(), loaded.as_ref());

    assert_eq!(
        nbt.string("type").map(ToString::to_string).as_deref(),
        Some("large")
    );
    assert_eq!(loaded.variant(), SalmonVariant::Large);
    let width = vanilla_entities::SALMON.dimensions.width * 1.5;
    assert!((loaded.base().dimensions().width - width).abs() < 1e-6);
}
