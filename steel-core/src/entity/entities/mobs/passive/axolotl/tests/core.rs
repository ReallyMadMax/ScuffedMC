//! An axolotl's variant on disk, on spawning and in its young, its size and where it spawns.

use std::sync::Arc;

use simdnbt::owned::NbtCompound;
use steel_registry::data_components::vanilla_components::AXOLOTL_VARIANT;
use steel_registry::entity_variant::AxolotlVariant;
use steel_registry::item_stack::ItemStack;
use steel_registry::{sound_events, vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::random::Random as _;
use steel_utils::{BlockPos, Downcast as _};

use super::{FLOOR_Y, IN_WATER, ON_LAND, axolotl, load, load_persistent, pool, set, tick};
use crate::entity::ai::brain::memory;
use crate::entity::entities::AxolotlEntity;
use crate::entity::{
    AgeableMob, Bucketable as _, ENTITIES, Entity, EntitySpawnReason, LivingEntity, Mob,
    RemovalReason, SharedEntity, SpawnPlacements,
};
use crate::test_support::{legacy_random, legacy_random_where};

/// Vanilla `Axolotl.RARE_VARIANT_CHANCE`: one in this many offspring is rare.
const RARE_VARIANT_CHANCE: i32 = 1200;
const HUNTING_COOLDOWN: i64 = 1500;
/// Spawn rolls tried to see every common variant.
const SPAWN_ROLLS: usize = 400;
const EPSILON: f32 = 1e-5;

#[test]
fn axolotls_save_their_variant_by_id_and_whether_they_came_from_a_bucket() {
    let fixture = pool("axolotl_saving");
    let world = &fixture.world;
    let saved = axolotl(world, IN_WATER);
    saved.set_variant(AxolotlVariant::Cyan);
    saved.set_from_bucket(true);
    saved.living_base().brain().set_memory_with_expiry(
        &memory::HAS_HUNTING_COOLDOWN,
        true,
        HUNTING_COOLDOWN,
    );
    let loaded = axolotl(world, IN_WATER);

    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);
    saved.save_persistent_living_data(&mut nbt);
    load(loaded.as_ref(), &nbt);
    load_persistent(loaded.as_ref(), &nbt);

    assert_eq!(nbt.int("Variant"), Some(AxolotlVariant::Cyan.id()));
    assert_eq!(nbt.byte("FromBucket"), Some(1));
    let cooldown = nbt
        .compound("Brain")
        .and_then(|brain| brain.compound("memories"))
        .and_then(|memories| memories.compound("minecraft:has_hunting_cooldown"));
    assert_eq!(
        cooldown.and_then(|cooldown| cooldown.long("ttl")),
        Some(HUNTING_COOLDOWN),
        "the hunting cooldown is saved with its brain"
    );
    assert_eq!(loaded.variant(), AxolotlVariant::Cyan);
    assert!(loaded.from_bucket());
    assert_eq!(
        loaded
            .living_base()
            .brain()
            .time_until_expiry(&memory::HAS_HUNTING_COOLDOWN),
        Some(HUNTING_COOLDOWN)
    );

    let mut unknown = NbtCompound::new();
    unknown.insert("Variant", 99_i32);
    load(loaded.as_ref(), &unknown);
    assert_eq!(
        loaded.variant(),
        AxolotlVariant::Lucy,
        "unknown ids fall back to lucy"
    );
    assert!(!loaded.from_bucket());
}

#[test]
fn a_spawned_group_shares_two_common_variants_and_its_later_members_are_babies() {
    let fixture = pool("axolotl_spawn_group");
    let world = &fixture.world;
    let mut seen = Vec::new();
    for _ in 0..SPAWN_ROLLS / 4 {
        let members: Vec<_> = (0..4).map(|_| axolotl(world, IN_WATER)).collect();
        let difficulty = world.get_current_difficulty_at(members[0].block_position());
        let mut group = None;
        for member in &members {
            group = member.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, group);
        }
        let variants: Vec<_> = members.iter().map(|member| member.variant()).collect();
        let mut distinct = variants.clone();
        distinct.sort_by_key(|variant| variant.id());
        distinct.dedup();
        assert!(
            distinct.len() <= 2,
            "a group has two variants: {variants:?}"
        );
        assert!(
            variants.iter().all(|variant| variant.is_common()),
            "{variants:?}"
        );
        let baby = |index: usize| AgeableMob::is_baby(members[index].as_ref());
        assert!(!baby(0) && !baby(1));
        assert!(
            baby(2) && baby(3),
            "a group's third member onwards is a baby"
        );
        seen.extend(variants);
        for member in members {
            member.set_removed(RemovalReason::Discarded);
        }
    }
    seen.sort_by_key(|variant| variant.id());
    seen.dedup();
    assert_eq!(seen.len(), 4, "every common variant spawns: {seen:?}");
}

#[test]
fn an_axolotl_poured_from_a_bucket_keeps_its_variant_and_spawns_no_group() {
    let fixture = pool("axolotl_spawn_bucket");
    let world = &fixture.world;
    let poured = axolotl(world, IN_WATER);
    poured.set_variant(AxolotlVariant::Blue);
    let difficulty = world.get_current_difficulty_at(poured.block_position());

    let group = poured.finalize_spawn(world, difficulty, EntitySpawnReason::Bucket, None);

    assert!(group.is_none());
    assert_eq!(poured.variant(), AxolotlVariant::Blue);
}

#[test]
fn offspring_take_a_parents_variant_or_rarely_turn_blue() {
    let rare = legacy_random_where(|random| random.next_i32_bounded(RARE_VARIANT_CHANCE) == 0);
    let mut rare = rare;
    assert_eq!(
        AxolotlEntity::breed_variant(AxolotlVariant::Gold, AxolotlVariant::Wild, &mut rare),
        AxolotlVariant::Blue
    );

    let mut own = legacy_random_where(|random| {
        random.next_i32_bounded(RARE_VARIANT_CHANCE) != 0 && random.next_bool()
    });
    assert_eq!(
        AxolotlEntity::breed_variant(AxolotlVariant::Gold, AxolotlVariant::Wild, &mut own),
        AxolotlVariant::Gold
    );

    let mut partner = legacy_random_where(|random| {
        random.next_i32_bounded(RARE_VARIANT_CHANCE) != 0 && !random.next_bool()
    });
    assert_eq!(
        AxolotlEntity::breed_variant(AxolotlVariant::Gold, AxolotlVariant::Wild, &mut partner),
        AxolotlVariant::Wild
    );

    let mut blues = 0;
    let mut random = legacy_random(7);
    for _ in 0..RARE_VARIANT_CHANCE * 10 {
        if AxolotlEntity::breed_variant(AxolotlVariant::Lucy, AxolotlVariant::Lucy, &mut random)
            == AxolotlVariant::Blue
        {
            blues += 1;
        }
    }
    assert!((1..=30).contains(&blues), "about one in 1200: {blues}");
}

#[test]
fn baby_axolotls_have_their_own_small_size() {
    let fixture = pool("axolotl_baby_size");
    let world = &fixture.world;
    let baby = axolotl(world, IN_WATER);

    baby.set_age(baby.get_baby_start_age());

    let dimensions = baby.base().dimensions();
    assert!((dimensions.width - 0.375).abs() < EPSILON, "{dimensions:?}");
    assert!((dimensions.height - 0.21).abs() < EPSILON);
    assert!((dimensions.eye_height - 0.093_75).abs() < EPSILON);

    baby.set_age(0);
    let adult = vanilla_entities::AXOLOTL.dimensions;
    assert!((baby.base().dimensions().width - adult.width).abs() < EPSILON);
}

#[test]
fn axolotls_spawn_in_water_over_clay() {
    let fixture = pool("axolotl_spawn_rule");
    let world = &fixture.world;
    let check = |pos: BlockPos| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::AXOLOTL,
            world,
            EntitySpawnReason::Natural,
            pos,
            &mut legacy_random(0),
        )
    };
    let over_clay = BlockPos::new(3, FLOOR_Y + 1, 3);
    assert!(check(over_clay));

    set(world, BlockPos::new(4, FLOOR_Y, 3), &vanilla_blocks::STONE);
    assert!(!check(BlockPos::new(4, FLOOR_Y + 1, 3)), "not over stone");
    assert!(
        !check(BlockPos::new(3, FLOOR_Y + 2, 3)),
        "only directly over the spawnable floor"
    );
}

#[test]
fn the_axolotl_factory_and_spawn_egg_variant_make_axolotls() {
    let fixture = pool("axolotl_factory");
    let world = &fixture.world;
    let Some(entity) = ENTITIES.create(&vanilla_entities::AXOLOTL, IN_WATER, Arc::downgrade(world))
    else {
        panic!("axolotls have a factory");
    };
    let Some(created) = entity.downcast_ref::<AxolotlEntity>() else {
        panic!("the factory makes an axolotl");
    };
    let mut egg = ItemStack::new(&vanilla_items::AXOLOTL_SPAWN_EGG);
    egg.set(AXOLOTL_VARIANT, AxolotlVariant::Gold);

    created.apply_implicit_item_components(&egg);

    assert_eq!(created.variant(), AxolotlVariant::Gold);
}

#[test]
fn axolotls_make_water_or_air_noises_and_hush_while_playing_dead() {
    let fixture = pool("axolotl_sounds");
    let world = &fixture.world;
    let swimmer = axolotl(world, IN_WATER);
    let walker = axolotl(world, ON_LAND);
    let entities: [SharedEntity; 2] = [
        Arc::clone(&swimmer) as SharedEntity,
        Arc::clone(&walker) as SharedEntity,
    ];
    tick(world, &[&entities[0], &entities[1]]);

    assert_eq!(
        swimmer.ambient_sound(),
        Some(&sound_events::ENTITY_AXOLOTL_IDLE_WATER)
    );
    assert_eq!(
        walker.ambient_sound(),
        Some(&sound_events::ENTITY_AXOLOTL_IDLE_AIR)
    );
    assert!(swimmer.can_be_seen_as_enemy());
    swimmer.set_playing_dead(true);
    assert!(
        !swimmer.can_be_seen_as_enemy(),
        "nothing targets an axolotl playing dead"
    );
}

#[test]
fn wild_axolotls_despawn_unless_named_or_from_a_bucket() {
    let fixture = pool("axolotl_despawn");
    let world = &fixture.world;
    let wild = axolotl(world, IN_WATER);
    assert!(wild.remove_when_far_away(f64::MAX));

    wild.set_from_bucket(true);
    assert!(!wild.remove_when_far_away(f64::MAX));
    assert!(wild.requires_custom_persistence());

    wild.set_from_bucket(false);
    wild.set_custom_name(Some(text_components::TextComponent::plain("Wooper")));
    assert!(!wild.remove_when_far_away(f64::MAX));
}
