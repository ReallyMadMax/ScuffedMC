//! Size-dependent cube loot through the `minecraft:type_specific/cube_mob` predicate.

use std::sync::Weak;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_damage_types, vanilla_entities, vanilla_frog_variants,
    vanilla_items,
};
use steel_utils::random::RandomSource;
use steel_utils::random::legacy_random::LegacyRandom;

use super::super::{MagmaCubeEntity, SlimeEntity};
use crate::entity::entities::{FrogEntity, PigEntity};
use crate::entity::{AbstractCubeMob, Entity, entity_loot_ref};
use crate::loot::{DamageSourceInfo, LootContext, LootTable, vanilla_loot_tables};

/// Rolls of each table; enough to see every random count.
const ROLLS: usize = 64;
const SEED: u64 = 12_345;

fn slime(size: i32) -> SlimeEntity {
    let slime = SlimeEntity::new(&vanilla_entities::SLIME, 1, DVec3::ZERO, Weak::new());
    slime.set_size(size, true);
    slime
}

fn magma_cube(size: i32) -> MagmaCubeEntity {
    let magma_cube =
        MagmaCubeEntity::new(&vanilla_entities::MAGMA_CUBE, 1, DVec3::ZERO, Weak::new());
    magma_cube.set_size(size, true);
    magma_cube
}

fn rng() -> RandomSource {
    RandomSource::Legacy(LegacyRandom::from_seed(SEED))
}

/// Rolls `table` for `this` killed by `killer`, or by nothing.
fn drops(
    table: &LootTable,
    this: &dyn Entity,
    killer: Option<&dyn Entity>,
    rng: &mut RandomSource,
) -> Vec<ItemStack> {
    let mut context = LootContext::new(rng)
        .with_origin(DVec3::ZERO)
        .with_this_entity(entity_loot_ref(this, None))
        .with_damage_source(DamageSourceInfo {
            damage_type: Some(&vanilla_damage_types::MOB_ATTACK.key),
            tags: &[],
            is_direct: true,
        });
    if let Some(killer) = killer {
        context = context.with_killer_entity(entity_loot_ref(killer, None));
    }
    // Vanilla rolls negative counts into empty stacks, which drop nothing.
    table
        .get_random_items(&mut context)
        .unwrap_or_else(|error| panic!("{} evaluates: {error}", table.key))
        .into_iter()
        .filter(|item| !item.is_empty())
        .collect()
}

fn frog() -> FrogEntity {
    let frog = FrogEntity::new(&vanilla_entities::FROG, 2, DVec3::ZERO, Weak::new());
    frog.set_variant(&vanilla_frog_variants::TEMPERATE);
    frog
}

#[test]
fn only_the_smallest_slimes_drop_slime_balls() {
    init_vanilla_registry();
    let frog = frog();
    let table = &vanilla_loot_tables::ENTITIES_SLIME;
    let tiny = slime(1);
    let small = slime(2);

    let mut rng = rng();
    let eaten = drops(table, &tiny, Some(&frog), &mut rng);
    assert_eq!(eaten.len(), 1, "{eaten:?}");
    assert!(eaten[0].is(&vanilla_items::SLIME_BALL) && eaten[0].count() == 1);
    assert_eq!(drops(table, &small, Some(&frog), &mut rng), []);

    let mut dropped_any = false;
    for roll in 0..ROLLS {
        let killed = drops(table, &tiny, None, &mut rng);
        assert!(
            killed
                .iter()
                .all(|item| item.is(&vanilla_items::SLIME_BALL) && item.count() <= 2)
        );
        dropped_any |= !killed.is_empty();
        assert_eq!(drops(table, &small, None, &mut rng), [], "roll {roll}");
    }
    assert!(dropped_any, "a tiny slime sometimes drops slime balls");
}

#[test]
fn magma_cubes_larger_than_the_smallest_drop_magma_cream() {
    init_vanilla_registry();
    let table = &vanilla_loot_tables::ENTITIES_MAGMA_CUBE;
    let tiny = magma_cube(1);
    let small = magma_cube(2);
    let large = magma_cube(4);
    let mut rng = rng();
    let mut dropped_cream = [false; 2];
    for roll in 0..ROLLS {
        assert_eq!(drops(table, &tiny, None, &mut rng), [], "roll {roll}");
        for (index, cube) in [&small, &large].into_iter().enumerate() {
            let killed = drops(table, cube, None, &mut rng);
            assert!(
                killed
                    .iter()
                    .all(|item| item.is(&vanilla_items::MAGMA_CREAM)),
                "size {}: {killed:?}",
                cube.size()
            );
            dropped_cream[index] |= !killed.is_empty();
        }
    }
    assert_eq!(dropped_cream, [true; 2]);
}

#[test]
fn the_cube_predicate_rejects_other_mobs() {
    init_vanilla_registry();
    let frog = frog();
    let pig = PigEntity::new(&vanilla_entities::PIG, 3, DVec3::ZERO, Weak::new());
    assert_eq!(
        drops(
            &vanilla_loot_tables::ENTITIES_SLIME,
            &pig,
            Some(&frog),
            &mut rng()
        ),
        []
    );
}
