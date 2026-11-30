//! Breeding pandas: bamboo nearby, inherited genes and their attributes.

use std::sync::Arc;

use steel_registry::{vanilla_attributes, vanilla_blocks};
use steel_utils::Downcast as _;
use steel_utils::random::legacy_random::LegacyRandom;

use super::super::PandaEntity;
use super::super::gene::Gene;
use super::genes::SEED_SPREAD;
use super::{block_on_floor, field, on_floor, pandas, set, spawn_panda, tick, tick_until};
use crate::entity::{AgeableMob, Animal, LivingEntity as _, SharedEntity};
use crate::world::World;

const BREEDING_TICKS: usize = 3000;
/// Vanilla `PandaBreedGoal`: a panda that finds no bamboo sulks this long.
const UNHAPPY_TICKS: i32 = 32;
const IN_LOVE_TIME: i32 = 600;
/// Seeds tried for inheritance; enough for both orders and mutations to show.
const SEEDS: u64 = 2048;
/// Vanilla `setAttributes`.
const WEAK_MAX_HEALTH: f64 = 10.0;
const LAZY_MOVEMENT_SPEED: f64 = 0.07_f32 as f64;

fn baby(world: &World) -> Option<SharedEntity> {
    pandas(world).into_iter().find(|entity| {
        entity
            .downcast_ref::<PandaEntity>()
            .is_some_and(AgeableMob::is_baby)
    })
}

#[test]
fn pandas_in_love_will_not_breed_without_bamboo_nearby() {
    let fixture = field("panda_breed_no_bamboo");
    let world = &fixture.world;
    let mother = spawn_panda(world, on_floor(0, 0), Gene::Normal);
    let father = spawn_panda(world, on_floor(2, 0), Gene::Normal);
    mother.set_in_love_time(IN_LOVE_TIME);
    father.set_in_love_time(IN_LOVE_TIME);

    let mut sulked = false;
    for _ in 0..IN_LOVE_TIME {
        tick(world, &[&mother, &father]);
        sulked |= mother.unhappy_counter() == UNHAPPY_TICKS - 1
            || father.unhappy_counter() == UNHAPPY_TICKS - 1;
    }
    assert!(sulked, "a panda without bamboo sulks");
    assert!(baby(world).is_none());
}

#[test]
fn pandas_in_love_next_to_bamboo_have_a_cub() {
    let fixture = field("panda_breed_bamboo");
    let world = &fixture.world;
    set(world, block_on_floor(1, 3), &vanilla_blocks::BAMBOO);
    let mother = spawn_panda(world, on_floor(0, 0), Gene::Lazy);
    let father = spawn_panda(world, on_floor(2, 0), Gene::Worried);
    mother.set_in_love_time(IN_LOVE_TIME);
    father.set_in_love_time(IN_LOVE_TIME);

    assert!(
        tick_until(world, &[&mother, &father], BREEDING_TICKS, || baby(world)
            .is_some()),
        "a cub was born"
    );
    assert!(
        mother.get_age() > 0 && father.get_age() > 0,
        "both parents rest"
    );
}

#[test]
fn cubs_take_one_gene_from_each_parent_and_sometimes_mutate() {
    let fixture = field("panda_gene_inheritance");
    let world = &fixture.world;
    let lazy = spawn_panda(world, on_floor(0, 0), Gene::Lazy);
    let worried = spawn_panda(world, on_floor(2, 0), Gene::Worried);
    let cub = spawn_panda(world, on_floor(4, 0), Gene::Normal);

    let parent_genes = [Gene::Lazy, Gene::Worried];
    let (mut lazy_main, mut worried_main, mut mutated) = (0, 0, 0);
    let (mut main_mutations, mut hidden_mutations) = (0, 0);
    for seed in (0..SEEDS).map(|seed| seed.wrapping_mul(SEED_SPREAD)) {
        cub.set_gene_from_parents(&lazy, Some(&worried), &mut LegacyRandom::from_seed(seed));
        match (cub.main_gene(), cub.hidden_gene()) {
            (Gene::Lazy, Gene::Worried) => lazy_main += 1,
            (Gene::Worried, Gene::Lazy) => worried_main += 1,
            _ => mutated += 1,
        }
        main_mutations += u32::from(!parent_genes.contains(&cub.main_gene()));
        hidden_mutations += u32::from(!parent_genes.contains(&cub.hidden_gene()));
    }
    let seeds = SEEDS as u32;
    assert!(
        lazy_main > seeds / 3 && worried_main > seeds / 3,
        "both orders, about evenly"
    );
    assert!(
        main_mutations > 0 && hidden_mutations > 0,
        "either gene mutates"
    );
    // Each gene re-rolls one time in 32, sometimes into what it was.
    assert!(mutated > 0 && mutated < seeds / 8, "{mutated} mutations");

    let deterministic = |seed| {
        cub.set_gene_from_parents(&lazy, Some(&worried), &mut LegacyRandom::from_seed(seed));
        (cub.main_gene(), cub.hidden_gene())
    };
    assert_eq!(
        deterministic(7),
        deterministic(7),
        "seeded inheritance repeats"
    );
}

#[test]
fn weak_pandas_are_frail_and_lazy_pandas_slow() {
    let fixture = field("panda_gene_attributes");
    let world = &fixture.world;
    let weak = spawn_panda(world, on_floor(0, 0), Gene::Weak);
    let lazy = spawn_panda(world, on_floor(2, 0), Gene::Lazy);
    let normal = spawn_panda(world, on_floor(4, 0), Gene::Normal);
    let base = |panda: &Arc<PandaEntity>, attribute| {
        panda
            .attributes()
            .lock()
            .get_base_value(attribute)
            .unwrap_or_else(|| panic!("pandas have the attribute"))
    };

    assert!((base(&weak, vanilla_attributes::MAX_HEALTH) - WEAK_MAX_HEALTH).abs() < f64::EPSILON);
    assert!(
        (base(&lazy, vanilla_attributes::MOVEMENT_SPEED) - LAZY_MOVEMENT_SPEED).abs()
            < f64::EPSILON
    );
    assert!(base(&normal, vanilla_attributes::MAX_HEALTH) > WEAK_MAX_HEALTH);
    // A brown hidden gene behind a weak main gene shows as normal.
    let hidden_weak = spawn_panda(world, on_floor(6, 0), Gene::Weak);
    hidden_weak.set_hidden_gene(Gene::Brown);
    assert_eq!(hidden_weak.variant(), Gene::Normal);
    assert!(!hidden_weak.is_weak());
}
