//! Rabbit variants, the killer bunny, saving, food, sounds and spawn rules.

use std::sync::Weak;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_protocol::packets::game::SoundSource;
use steel_registry::attribute::AttributeRef;
use steel_registry::biome::BiomeRef;
use steel_registry::data_components::vanilla_components::RABBIT_VARIANT;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    RabbitVariant, sound_events, vanilla_attributes, vanilla_biomes, vanilla_blocks,
    vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::BlockPos;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::translations;
use text_components::TextComponent;

use super::{FLOOR_Y, load, meadow, on_floor, rabbit, save_and_load, set};
use crate::entity::damage::DamageSource;
use crate::entity::entities::RabbitEntity;
use crate::entity::{
    AgeableMob, Animal, Entity, EntitySpawnReason, LivingEntity, Mob, SpawnGroupData,
};
use crate::test_support::{legacy_random, legacy_random_where};

/// Vanilla `Rabbit.EVIL_ARMOR_VALUE`.
const EVIL_ARMOR: f64 = 8.0;
/// Vanilla `Rabbit.createAttributes` attack damage, and the evil modifier on top.
const ATTACK_DAMAGE: f64 = 3.0;
const EVIL_ATTACK_DAMAGE: f64 = ATTACK_DAMAGE + 5.0;
/// Vanilla `BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.24;
const BABY_HEIGHT: f32 = 0.4;

fn detached() -> RabbitEntity {
    super::init();
    RabbitEntity::new(&vanilla_entities::RABBIT, 1, DVec3::ZERO, Weak::new())
}

/// A random whose next `nextInt(100)` is `roll`.
fn rolling(roll: i32) -> RandomSource {
    legacy_random_where(|random| random.next_i32_bounded(100) == roll)
}

#[test]
fn snowy_biomes_have_white_rabbits_with_a_fifth_splotched() {
    super::init();
    let snowy: Option<BiomeRef> = Some(&vanilla_biomes::SNOWY_PLAINS);

    assert_eq!(
        RabbitEntity::random_variant(snowy, &mut rolling(79)),
        RabbitVariant::White
    );
    assert_eq!(
        RabbitEntity::random_variant(snowy, &mut rolling(80)),
        RabbitVariant::WhiteSplotched
    );
}

#[test]
fn desert_rabbits_are_gold() {
    super::init();
    for roll in [0, 99] {
        assert_eq!(
            RabbitEntity::random_variant(Some(&*vanilla_biomes::DESERT), &mut rolling(roll)),
            RabbitVariant::Gold
        );
    }
}

#[test]
fn other_biomes_have_brown_salt_and_pepper_and_black_rabbits() {
    super::init();
    let plains: Option<BiomeRef> = Some(&vanilla_biomes::PLAINS);
    for (roll, expected) in [
        (49, RabbitVariant::Brown),
        (50, RabbitVariant::Salt),
        (89, RabbitVariant::Salt),
        (90, RabbitVariant::Black),
    ] {
        assert_eq!(
            RabbitEntity::random_variant(plains, &mut rolling(roll)),
            expected,
            "roll {roll}"
        );
        assert_eq!(
            RabbitEntity::random_variant(None, &mut rolling(roll)),
            expected,
            "roll {roll} without a biome"
        );
    }
}

#[test]
fn a_bred_rabbit_mostly_takes_a_parents_coat() {
    super::init();
    let own = RabbitVariant::Black;
    let partner = Some(RabbitVariant::White);
    let biome = RabbitVariant::Gold;

    let mut partners_coat =
        legacy_random_where(|random| random.next_i32_bounded(20) != 0 && random.next_bool());
    assert_eq!(
        RabbitEntity::breed_variant(own, partner, biome, &mut partners_coat),
        RabbitVariant::White
    );
    let mut own_coat =
        legacy_random_where(|random| random.next_i32_bounded(20) != 0 && !random.next_bool());
    assert_eq!(
        RabbitEntity::breed_variant(own, partner, biome, &mut own_coat),
        RabbitVariant::Black
    );
    let mut wild_coat = legacy_random_where(|random| random.next_i32_bounded(20) == 0);
    assert_eq!(
        RabbitEntity::breed_variant(own, partner, biome, &mut wild_coat),
        RabbitVariant::Gold
    );
}

#[test]
fn a_rabbit_bred_with_another_animal_takes_its_own_coat_without_a_coin_flip() {
    super::init();
    // Vanilla only flips for the partner's coat when the partner is a rabbit.
    let mut random = legacy_random_where(|random| {
        random.next_i32_bounded(20) != 0 && random.next_i32_bounded(20) == 0
    });
    assert_eq!(
        RabbitEntity::breed_variant(RabbitVariant::Black, None, RabbitVariant::Gold, &mut random),
        RabbitVariant::Black
    );
    assert_eq!(random.next_i32_bounded(20), 0, "no boolean was drawn");
}

#[test]
fn the_rabbit_type_and_carrot_cooldown_round_trip_through_nbt() {
    let saved = detached();
    saved.set_variant(RabbitVariant::WhiteSplotched);
    saved.set_more_carrot_ticks(17);
    let loaded = detached();

    let nbt = save_and_load(&saved, &loaded);

    assert_eq!(
        nbt.int("RabbitType"),
        Some(RabbitVariant::WhiteSplotched.id())
    );
    assert_eq!(nbt.int("MoreCarrotTicks"), Some(17));
    assert_eq!(loaded.variant(), RabbitVariant::WhiteSplotched);
    assert_eq!(loaded.more_carrot_ticks(), 17);
}

#[test]
fn a_rabbit_saved_without_a_type_loads_brown() {
    let loaded = detached();
    loaded.set_variant(RabbitVariant::Gold);
    loaded.set_more_carrot_ticks(5);

    load(&loaded, &NbtCompound::new());

    assert_eq!(loaded.variant(), RabbitVariant::Brown);
    assert_eq!(loaded.more_carrot_ticks(), 0);
}

#[test]
fn an_unknown_rabbit_type_loads_brown() {
    let loaded = detached();
    let mut nbt = NbtCompound::new();
    nbt.insert("RabbitType", 42);

    load(&loaded, &nbt);

    assert_eq!(loaded.variant(), RabbitVariant::Brown);
}

fn attribute(rabbit: &RabbitEntity, attribute: AttributeRef) -> f64 {
    rabbit.attributes().lock().required_value(attribute)
}

#[test]
fn the_killer_bunny_is_armored_hits_harder_hunts_and_is_hostile() {
    let rabbit = detached();
    let goals = rabbit
        .mob_base()
        .goal_selector()
        .lock()
        .available_goal_count();
    let targets = rabbit
        .mob_base()
        .target_selector()
        .lock()
        .available_goal_count();
    assert_eq!(rabbit.sound_source(), SoundSource::Neutral);

    rabbit.set_variant(RabbitVariant::Evil);

    assert_eq!(attribute(&rabbit, vanilla_attributes::ARMOR), EVIL_ARMOR);
    assert_eq!(
        attribute(&rabbit, vanilla_attributes::ATTACK_DAMAGE),
        EVIL_ATTACK_DAMAGE
    );
    assert_eq!(
        rabbit.custom_name(),
        Some(
            translations::ENTITY_MINECRAFT_KILLER_BUNNY
                .msg()
                .component()
        )
    );
    assert_eq!(rabbit.sound_source(), SoundSource::Hostile);
    assert_eq!(
        rabbit
            .mob_base()
            .goal_selector()
            .lock()
            .available_goal_count(),
        goals + 1,
        "the melee attack goal"
    );
    assert_eq!(
        rabbit
            .mob_base()
            .target_selector()
            .lock()
            .available_goal_count(),
        targets + 3,
        "hurt-by, player and wolf targeting"
    );
}

#[test]
fn a_tamed_killer_bunny_loses_its_bite_but_keeps_its_armor_and_goals() {
    let rabbit = detached();
    rabbit.set_variant(RabbitVariant::Evil);
    let goals = rabbit
        .mob_base()
        .goal_selector()
        .lock()
        .available_goal_count();

    rabbit.set_variant(RabbitVariant::Brown);

    assert_eq!(attribute(&rabbit, vanilla_attributes::ARMOR), EVIL_ARMOR);
    assert_eq!(
        attribute(&rabbit, vanilla_attributes::ATTACK_DAMAGE),
        ATTACK_DAMAGE
    );
    assert_eq!(
        rabbit
            .mob_base()
            .goal_selector()
            .lock()
            .available_goal_count(),
        goals
    );
    assert_eq!(rabbit.sound_source(), SoundSource::Neutral);
}

#[test]
fn the_killer_bunny_keeps_a_name_it_already_has() {
    let rabbit = detached();
    let name = TextComponent::plain("Caerbannog");
    rabbit.set_custom_name(Some(name.clone()));

    rabbit.set_variant(RabbitVariant::Evil);

    assert_eq!(rabbit.custom_name(), Some(name));
}

#[test]
fn a_saved_killer_bunny_loads_armed() {
    let saved = detached();
    saved.set_variant(RabbitVariant::Evil);
    let loaded = detached();

    save_and_load(&saved, &loaded);

    assert_eq!(loaded.variant(), RabbitVariant::Evil);
    assert_eq!(
        attribute(&loaded, vanilla_attributes::ATTACK_DAMAGE),
        EVIL_ATTACK_DAMAGE
    );
}

#[test]
fn rabbits_eat_carrots_golden_carrots_and_dandelions() {
    let rabbit = detached();
    for item in [
        &vanilla_items::CARROT,
        &vanilla_items::GOLDEN_CARROT,
        &vanilla_items::DANDELION,
    ] {
        assert!(rabbit.is_food(&ItemStack::new(item)), "{}", item.key);
    }
    assert!(!rabbit.is_food(&ItemStack::new(&vanilla_items::WHEAT)));
}

#[test]
fn rabbits_hop_hurt_and_die_with_their_own_sounds() {
    let rabbit = detached();
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);

    assert_eq!(
        rabbit.ambient_sound(),
        Some(&sound_events::ENTITY_RABBIT_AMBIENT)
    );
    assert_eq!(
        rabbit.hurt_sound(&source),
        Some(&sound_events::ENTITY_RABBIT_HURT)
    );
    assert_eq!(
        rabbit.death_sound(),
        Some(&sound_events::ENTITY_RABBIT_DEATH)
    );
}

#[test]
fn a_baby_rabbit_is_small() {
    let rabbit = detached();
    rabbit.set_baby(true);
    rabbit.refresh_dimensions();

    let dimensions = rabbit.base().dimensions();
    assert_eq!(dimensions.width, BABY_WIDTH);
    assert_eq!(dimensions.height, BABY_HEIGHT);
}

#[test]
fn rabbits_spawn_on_lit_grass_snow_and_sand_but_not_stone() {
    let fixture = meadow("rabbit_spawn_rule", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rule = RabbitEntity::SPAWN_RULE;
    let check = |x: i32| {
        rule(
            &vanilla_entities::RABBIT,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(x, FLOOR_Y + 1, 0),
            &mut legacy_random(0),
        )
    };
    set(
        world,
        BlockPos::new(1, FLOOR_Y, 0),
        &vanilla_blocks::SNOW_BLOCK,
    );
    set(world, BlockPos::new(2, FLOOR_Y, 0), &vanilla_blocks::SAND);
    set(world, BlockPos::new(3, FLOOR_Y, 0), &vanilla_blocks::STONE);

    assert!(check(0), "grass");
    assert!(check(1), "snow");
    assert!(check(2), "sand");
    assert!(!check(3), "stone");
}

#[test]
fn a_spawn_group_shares_one_variant_and_its_later_members_are_babies() {
    let fixture = meadow("rabbit_spawn_group", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let first = rabbit(world, on_floor(0, 0));
    let second = rabbit(world, on_floor(1, 0));
    let difficulty = world.get_current_difficulty_at(first.block_position());

    let group = Mob::finalize_spawn(
        first.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        None,
    );
    let Some(SpawnGroupData::Rabbit(rabbit_group)) = group else {
        panic!("the first rabbit starts a rabbit group, got {group:?}");
    };
    assert_eq!(rabbit_group.variant(), first.variant());
    let _ = Mob::finalize_spawn(
        second.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        group,
    );

    assert_eq!(second.variant(), first.variant());
    assert!(!AgeableMob::is_baby(first.as_ref()));
    assert!(
        AgeableMob::is_baby(second.as_ref()),
        "vanilla's rabbit group always spawns babies after the first"
    );
}

#[test]
fn desert_spawns_are_gold() {
    let fixture = meadow("rabbit_desert_spawn", &vanilla_biomes::DESERT);
    let world = &fixture.world;
    let rabbit = rabbit(world, on_floor(0, 0));
    let difficulty = world.get_current_difficulty_at(rabbit.block_position());

    let _ = Mob::finalize_spawn(
        rabbit.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        None,
    );

    assert_eq!(rabbit.variant(), RabbitVariant::Gold);
}

#[test]
fn a_killer_bunny_spawn_egg_component_arms_the_spawned_rabbit() {
    let fixture = meadow("rabbit_spawn_egg_variant", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let rabbit = rabbit(world, on_floor(0, 0));
    let mut egg = ItemStack::new(&vanilla_items::RABBIT_SPAWN_EGG);
    egg.set(RABBIT_VARIANT, RabbitVariant::Evil);

    rabbit.apply_implicit_item_components(&egg);

    assert_eq!(rabbit.variant(), RabbitVariant::Evil);
    assert_eq!(
        attribute(&rabbit, vanilla_attributes::ATTACK_DAMAGE),
        EVIL_ATTACK_DAMAGE
    );
}
