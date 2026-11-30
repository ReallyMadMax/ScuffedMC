//! Fox variants, trust, saving, food, sounds and spawn rules.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::biome::BiomeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    FoxVariant, sound_events, vanilla_biomes, vanilla_blocks, vanilla_damage_types,
    vanilla_entities, vanilla_items,
};
use steel_utils::random::{Random, RandomSource};
use steel_utils::{BlockPos, UuidExt as _};
use uuid::Uuid;

use super::{FLOOR_Y, fox, load, meadow, on_floor, save_and_load, set, spawn_player};
use crate::entity::damage::DamageSource;
use crate::entity::entities::FoxEntity;
use crate::entity::{
    AgeableMob, Animal, Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::{legacy_random, legacy_random_where};

fn detached() -> FoxEntity {
    super::init();
    FoxEntity::new(&vanilla_entities::FOX, 1, DVec3::ZERO, Weak::new())
}

#[test]
fn snowy_biomes_have_snow_foxes_and_the_rest_red_ones() {
    super::init();
    let snowy: [BiomeRef; 3] = [
        &vanilla_biomes::SNOWY_TAIGA,
        &vanilla_biomes::GROVE,
        &vanilla_biomes::SNOWY_PLAINS,
    ];
    for biome in snowy {
        assert_eq!(FoxEntity::variant_for_biome(Some(biome)), FoxVariant::Snow);
    }
    assert_eq!(
        FoxEntity::variant_for_biome(Some(&vanilla_biomes::TAIGA)),
        FoxVariant::Red
    );
    assert_eq!(FoxEntity::variant_for_biome(None), FoxVariant::Red);
}

#[test]
fn a_kit_takes_either_parents_coat() {
    super::init();
    let mut own = legacy_random_where(Random::next_bool);
    assert_eq!(
        FoxEntity::breed_variant(FoxVariant::Snow, FoxVariant::Red, &mut own),
        FoxVariant::Snow
    );
    let mut partners = legacy_random_where(|random| !random.next_bool());
    assert_eq!(
        FoxEntity::breed_variant(FoxVariant::Snow, FoxVariant::Red, &mut partners),
        FoxVariant::Red
    );
}

#[test]
fn a_fox_trusts_two_at_most_the_newest_replacing_the_second() {
    let fox = detached();
    let [first, second, third] = [1, 2, 3].map(Uuid::from_u128);

    fox.add_trusted(first);
    fox.add_trusted(second);
    assert_eq!(fox.trusted(), vec![first, second]);
    fox.add_trusted(third);

    assert_eq!(fox.trusted(), vec![first, third]);
}

#[test]
fn type_trust_and_poses_round_trip_through_nbt() {
    let saved = detached();
    saved.set_variant(FoxVariant::Snow);
    let [first, second] = [7, 9].map(Uuid::from_u128);
    saved.add_trusted(first);
    saved.add_trusted(second);
    saved.set_sleeping(true);
    saved.set_sitting(true);
    saved.set_is_crouching(true);
    let loaded = detached();
    loaded.add_trusted(Uuid::from_u128(42));

    let nbt = save_and_load(&saved, &loaded);

    assert_eq!(
        nbt.string("Type").map(|name| name.to_str().into_owned()),
        Some("snow".to_owned())
    );
    assert_eq!(nbt.byte("Sleeping"), Some(1));
    assert_eq!(nbt.byte("Sitting"), Some(1));
    assert_eq!(nbt.byte("Crouching"), Some(1));
    assert_eq!(loaded.variant(), FoxVariant::Snow);
    assert_eq!(
        loaded.trusted(),
        vec![first, second],
        "loading replaces trust"
    );
    assert!(loaded.is_sleeping() && loaded.is_sitting() && loaded.is_crouching());
}

#[test]
fn trusted_players_are_saved_as_a_list_of_uuids() {
    let saved = detached();
    let trusted = Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
    saved.add_trusted(trusted);
    let mut nbt = NbtCompound::new();

    saved.save_additional(&mut nbt);

    let Some(NbtTag::List(NbtList::IntArray(list))) = nbt.get("Trusted").cloned() else {
        panic!("Trusted is a list of int arrays: {:?}", nbt.get("Trusted"));
    };
    assert_eq!(list, vec![trusted.to_int_array().to_vec()]);
}

#[test]
fn a_fox_saved_without_a_type_loads_red() {
    let loaded = detached();
    loaded.set_variant(FoxVariant::Snow);

    load(&loaded, &NbtCompound::new());

    assert_eq!(loaded.variant(), FoxVariant::Red);
    assert!(loaded.trusted().is_empty());
}

#[test]
fn foxes_eat_sweet_and_glow_berries() {
    let fox = detached();
    for item in [&vanilla_items::SWEET_BERRIES, &vanilla_items::GLOW_BERRIES] {
        assert!(fox.is_food(&ItemStack::new(item)), "{}", item.key);
    }
    assert!(!fox.is_food(&ItemStack::new(&vanilla_items::CHICKEN)));
}

#[test]
fn a_sleeping_fox_snores_and_hurt_foxes_yelp() {
    let fox = detached();
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);
    fox.set_sleeping(true);

    assert_eq!(fox.ambient_sound(), Some(&sound_events::ENTITY_FOX_SLEEP));
    assert_eq!(
        fox.hurt_sound(&source),
        Some(&sound_events::ENTITY_FOX_HURT)
    );
    assert_eq!(fox.death_sound(), Some(&sound_events::ENTITY_FOX_DEATH));
}

#[test]
fn foxes_spawn_on_lit_grass_snow_podzol_and_coarse_dirt() {
    let fixture = meadow("fox_spawn_rule", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let floors = [
        &vanilla_blocks::GRASS_BLOCK,
        &vanilla_blocks::SNOW_BLOCK,
        &vanilla_blocks::PODZOL,
        &vanilla_blocks::COARSE_DIRT,
    ];
    for (x, floor) in (1..).zip(floors.iter().skip(1)) {
        set(world, BlockPos::new(x, FLOOR_Y, 0), floor);
    }
    set(world, BlockPos::new(8, FLOOR_Y, 0), &vanilla_blocks::STONE);
    let check = |x: i32| {
        (FoxEntity::SPAWN_RULE)(
            &vanilla_entities::FOX,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(x, FLOOR_Y + 1, 0),
            &mut legacy_random(0),
        )
    };

    for x in 0..floors.len() as i32 {
        assert!(check(x), "{}", floors[x as usize].key);
    }
    assert!(!check(8), "stone");
}

#[test]
fn the_third_fox_of_a_spawn_group_is_a_kit_of_the_groups_coat() {
    let fixture = meadow("fox_spawn_group", &vanilla_biomes::SNOWY_TAIGA);
    let world = &fixture.world;
    let foxes: Vec<_> = (0..3).map(|x| fox(world, on_floor(x * 2, 0))).collect();
    let difficulty = world.get_current_difficulty_at(foxes[0].block_position());
    let mut group = None;

    for fox in &foxes {
        group = Mob::finalize_spawn(
            fox.as_ref(),
            world,
            difficulty,
            EntitySpawnReason::Natural,
            group,
        );
    }

    for fox in &foxes {
        assert_eq!(fox.variant(), FoxVariant::Snow);
    }
    assert!(!AgeableMob::is_baby(foxes[0].as_ref()));
    assert!(!AgeableMob::is_baby(foxes[1].as_ref()));
    assert!(AgeableMob::is_baby(foxes[2].as_ref()));
}

#[test]
fn a_fifth_of_spawned_foxes_carry_something_in_their_mouths() {
    super::init();
    // Vanilla rolls 0.2 to carry, then which: emerald, egg, rabbit foot or hide, wheat,
    // leather or feather.
    let carried = |random: &mut RandomSource| {
        FoxEntity::spawn_mouth_item(random).map(|item| item.item().key.clone())
    };
    let mut nothing = legacy_random_where(|random| random.next_f32() >= 0.2);
    assert_eq!(carried(&mut nothing), None);
    let mut just_over = legacy_random_where(|random| (0.2..0.25).contains(&random.next_f32()));
    assert_eq!(carried(&mut just_over), None);
    for (odds_from, odds_to, item) in [
        (0.0, 0.05, &vanilla_items::EMERALD),
        (0.05, 0.2, &vanilla_items::EGG),
        (0.4, 0.6, &vanilla_items::WHEAT),
        (0.6, 0.8, &vanilla_items::LEATHER),
        (0.8, 1.0, &vanilla_items::FEATHER),
    ] {
        let mut random = legacy_random_where(|random| {
            random.next_f32() < 0.2 && (odds_from..odds_to).contains(&random.next_f32())
        });
        assert_eq!(carried(&mut random), Some(item.key.clone()), "{}", item.key);
    }
    let mut foot = legacy_random_where(|random| {
        random.next_f32() < 0.2 && (0.2..0.4).contains(&random.next_f32()) && random.next_bool()
    });
    assert_eq!(
        carried(&mut foot),
        Some(vanilla_items::RABBIT_FOOT.key.clone())
    );
    let mut hide = legacy_random_where(|random| {
        random.next_f32() < 0.2 && (0.2..0.4).contains(&random.next_f32()) && !random.next_bool()
    });
    assert_eq!(
        carried(&mut hide),
        Some(vanilla_items::RABBIT_HIDE.key.clone())
    );
}

#[test]
fn a_kit_from_a_spawn_egg_trusts_whoever_used_it() {
    let fixture = meadow("fox_spawn_egg_kit", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(2, 0));
    let parent = fox(world, on_floor(0, 0));
    let kit = fox(world, on_floor(0, 1));
    kit.set_baby(true);
    let kit_entity: SharedEntity = Arc::clone(&kit) as _;

    parent.on_offspring_spawned_from_egg(&player, &kit_entity);

    assert_eq!(kit.trusted(), vec![player.uuid()]);
}

#[test]
fn dispensers_only_fill_a_foxs_mouth() {
    let fox = detached();

    assert!(!fox.can_equip_with_dispenser(&ItemStack::new(&vanilla_items::IRON_HELMET)));
    assert!(fox.can_dispenser_equip_into_slot(EquipmentSlot::MainHand));
    fox.set_can_pick_up_loot(false);
    assert!(!fox.can_dispenser_equip_into_slot(EquipmentSlot::MainHand));
}
