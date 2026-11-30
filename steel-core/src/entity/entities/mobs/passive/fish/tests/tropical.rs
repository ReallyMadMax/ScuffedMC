//! Tropical fish variants: packing, spawn groups and saving.

use std::sync::Arc;

use steel_registry::DyeColor;
use steel_registry::entity_variant::TropicalFishPattern;
use steel_registry::vanilla_entities;
use steel_utils::random::{Random as _, RandomSource};

use super::{IN_WATER, pool, save_and_load, spawn};
use crate::entity::entities::{TropicalFishEntity, TropicalFishVariant};
use crate::entity::{
    AbstractSchoolingFish, Entity, EntitySpawnReason, Mob, RemovalReason, SpawnGroupData,
    next_entity_id,
};
use crate::test_support::legacy_random_where;
use crate::world::World;

fn tropical_fish(world: &Arc<World>) -> Arc<TropicalFishEntity> {
    spawn(
        world,
        TropicalFishEntity::new(
            &vanilla_entities::TROPICAL_FISH,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    )
}

#[test]
fn variants_pack_into_vanilla_ints() {
    // Packed with vanilla `packVariant`: pattern id, then base color << 16 and pattern
    // color << 24. Flopper is the large base with index 0; clayfish is large index 5.
    let flopper =
        TropicalFishVariant::new(TropicalFishPattern::Flopper, DyeColor::Gray, DyeColor::Blue);
    assert_eq!(flopper.packed_id(), 1 | 7 << 16 | 11 << 24);
    let clayfish = TropicalFishVariant::new(
        TropicalFishPattern::Clayfish,
        DyeColor::Black,
        DyeColor::Black,
    );
    assert_eq!(clayfish.packed_id(), (1 | 5 << 8) | 15 << 16 | 15 << 24);
    for variant in TropicalFishVariant::COMMON_VARIANTS {
        assert_eq!(
            TropicalFishVariant::from_packed_id(variant.packed_id()),
            variant
        );
    }
    assert_eq!(TropicalFishVariant::DEFAULT.packed_id(), 0);
    assert_eq!(
        TropicalFishVariant::from_packed_id(0x7FFF_FFFF),
        TropicalFishVariant::new(TropicalFishPattern::Kob, DyeColor::White, DyeColor::White),
        "unknown parts fall back to kob and white"
    );
}

#[test]
fn spawn_variants_roll_from_vanilla_draws() {
    // Rolls just either side of 0.9 tell the common and the lone spawns apart.
    let just_under = |random: &mut RandomSource| (0.85..0.9).contains(&random.next_f32());
    let just_over = |random: &mut RandomSource| (0.9..0.95).contains(&random.next_f32());

    // Under 0.9: `nextInt(22)` picks a common variant that schools.
    let mut common = legacy_random_where(just_under);
    let mut reference = legacy_random_where(just_under);
    let _ = reference.next_f32();
    let index = reference.next_i32_bounded(22) as usize;
    assert_eq!(
        TropicalFishVariant::roll_spawn_variant(&mut common),
        (TropicalFishVariant::COMMON_VARIANTS[index], true)
    );
    assert_eq!(common.next_i64(), reference.next_i64());

    // Otherwise a lone fish: pattern `nextInt(12)`, then two `nextInt(16)` colors.
    let mut lone = legacy_random_where(just_over);
    let mut reference = legacy_random_where(just_over);
    let _ = reference.next_f32();
    let pattern = TropicalFishPattern::VALUES[reference.next_i32_bounded(12) as usize];
    let base_color = DyeColor::VALUES[reference.next_i32_bounded(16) as usize];
    let pattern_color = DyeColor::VALUES[reference.next_i32_bounded(16) as usize];
    assert_eq!(
        TropicalFishVariant::roll_spawn_variant(&mut lone),
        (
            TropicalFishVariant::new(pattern, base_color, pattern_color),
            false
        )
    );
    assert_eq!(lone.next_i64(), reference.next_i64());
}

#[test]
fn a_school_shares_its_leaders_variant_and_lone_fish_end_the_group() {
    let fixture = pool("tropical_fish_groups");
    let world = &fixture.world;
    let mut schooled = false;
    let mut lone = false;
    for _ in 0..200 {
        let leader = tropical_fish(world);
        let difficulty = world.get_current_difficulty_at(leader.block_position());
        let group_data = leader.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
        match group_data {
            Some(SpawnGroupData::TropicalFish(group)) => {
                schooled = true;
                assert_eq!(group.variant(), leader.variant());
                assert!(!leader.is_max_group_size_reached(1));
                let follower = tropical_fish(world);
                let _ = follower.finalize_spawn(
                    world,
                    difficulty,
                    EntitySpawnReason::Natural,
                    group_data,
                );
                assert_eq!(
                    follower.variant(),
                    leader.variant(),
                    "the school looks alike"
                );
                assert!(follower.is_follower());
            }
            Some(SpawnGroupData::School(_)) => {
                lone = true;
                assert!(
                    leader.is_max_group_size_reached(1),
                    "a lone fish ends its group"
                );
            }
            other => panic!("unexpected group data {other:?}"),
        }
        leader.set_removed(RemovalReason::Discarded);
        if schooled && lone {
            break;
        }
    }
    assert!(schooled && lone, "both kinds of spawn happen");
}

#[test]
fn tropical_fish_save_their_packed_variant() {
    let fixture = pool("tropical_fish_saving");
    let world = &fixture.world;
    let fish = tropical_fish(world);
    let variant = TropicalFishVariant::COMMON_VARIANTS[12];
    fish.set_variant(variant);
    let loaded = tropical_fish(world);

    let nbt = save_and_load(fish.as_ref(), loaded.as_ref());

    assert_eq!(nbt.int("Variant"), Some(variant.packed_id()));
    assert_eq!(loaded.variant(), variant);
    assert_eq!(loaded.packed_variant(), variant.packed_id());
}
