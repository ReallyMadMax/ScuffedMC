//! Taming, sitting, collars, feeding, breeding, saving, variants and spawn rules.

use std::sync::Arc;

use steel_registry::dye_color::DyeColor;
use steel_registry::{
    vanilla_biomes, vanilla_blocks, vanilla_cat_sound_variants, vanilla_cat_variants,
    vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::random::Random;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, Downcast as _};

use super::{
    FLOOR_Y, cat, held, hold, meadow, on_floor, save_and_load, set, spawn_player, tamed_cat,
};
use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{CatEntity, ItemEntity};
use crate::entity::{
    Animal, Entity, EntitySpawnReason, LivingEntity, Mob, OwnableEntity as _, SharedEntity,
    TamableAnimal, next_entity_id,
};
use crate::player::Player;
use crate::test_support::{dropped_items, legacy_random, legacy_random_where};

fn interact(cat: &CatEntity, player: &Player) -> InteractionResult {
    Mob::mob_interact(cat, player, InteractionHand::MainHand)
}

#[test]
fn raw_fish_tames_a_cat_one_time_in_three_and_sits_it_down() {
    let fixture = meadow("cat_tame_roll", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, "Tamer", on_floor(0, 0));
    let lucky = cat(world, on_floor(2, 0));
    let unlucky = cat(world, on_floor(-2, 0));

    assert!(lucky.try_to_tame(
        &player,
        &mut legacy_random_where(|random| random.next_i32_bounded(3) == 0)
    ));
    assert!(lucky.is_tame());
    assert!(lucky.is_owned_by(player.as_ref()));
    assert!(lucky.is_ordered_to_sit());

    assert!(!unlucky.try_to_tame(
        &player,
        &mut legacy_random_where(|random| random.next_i32_bounded(3) != 0)
    ));
    assert!(!unlucky.is_tame());
    assert!(unlucky.owner_reference().is_none());
}

#[test]
fn feeding_a_wild_cat_fish_uses_it_and_keeps_the_cat_around() {
    let fixture = meadow("cat_wild_feeding", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, "Feeder", on_floor(0, 0));
    let stray = cat(world, on_floor(2, 0));
    hold(&player, &vanilla_items::SALMON, 2);

    assert_eq!(interact(&stray, &player), InteractionResult::Success);
    assert_eq!(held(&player).count(), 1);
    assert!(stray.is_persistence_required());
}

#[test]
fn only_the_owner_dyes_the_collar_and_only_a_new_color_uses_the_dye() {
    let fixture = meadow("cat_collar", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 2));
    let cat = tamed_cat(world, on_floor(2, 0), &owner);
    assert_eq!(cat.collar_color(), DyeColor::Red);

    hold(&owner, &vanilla_items::CYAN_DYE, 2);
    assert_eq!(interact(&cat, &owner), InteractionResult::Success);
    assert_eq!(cat.collar_color(), DyeColor::Cyan);
    assert_eq!(held(&owner).count(), 1);
    assert!(cat.is_persistence_required());
    let _ = interact(&cat, &owner);
    assert_eq!(held(&owner).count(), 1, "the same color takes no dye");

    hold(&stranger, &vanilla_items::LIME_DYE, 1);
    let _ = interact(&cat, &stranger);
    assert_eq!(cat.collar_color(), DyeColor::Cyan);
    assert_eq!(held(&stranger).count(), 1);
}

#[test]
fn a_hurt_tame_cat_heals_by_the_fish_nutrition_and_a_healthy_one_falls_in_love() {
    let fixture = meadow("cat_feeding", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let cat = tamed_cat(world, on_floor(2, 0), &owner);
    cat.set_health(4.0);
    hold(&owner, &vanilla_items::COD, 2);

    assert_eq!(interact(&cat, &owner), InteractionResult::Success);
    assert_eq!(cat.get_health(), 6.0, "raw cod has two nutrition");
    assert_eq!(held(&owner).count(), 1);

    cat.set_health(cat.get_max_health());
    let _ = interact(&cat, &owner);
    assert!(cat.is_in_love());
}

#[test]
fn the_owner_toggles_sitting_and_a_stranger_cannot() {
    let fixture = meadow("cat_sit_order", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 2));
    let cat = tamed_cat(world, on_floor(2, 0), &owner);

    assert_eq!(interact(&cat, &owner), InteractionResult::Success);
    assert!(cat.is_ordered_to_sit());
    assert_eq!(interact(&cat, &stranger), InteractionResult::Pass);
    assert!(cat.is_ordered_to_sit());
    let _ = interact(&cat, &owner);
    assert!(!cat.is_ordered_to_sit());
}

#[test]
fn saving_keeps_the_owner_sitting_order_coat_voice_and_collar() {
    let fixture = meadow("cat_nbt", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let cat = tamed_cat(world, on_floor(2, 0), &owner);
    cat.set_ordered_to_sit(true);
    cat.set_variant(&vanilla_cat_variants::CALICO);
    cat.set_sound_variant(&vanilla_cat_sound_variants::ROYAL);
    cat.set_collar_color(DyeColor::Purple);

    let loaded = CatEntity::new(
        &vanilla_entities::CAT,
        next_entity_id(),
        on_floor(4, 0),
        Arc::downgrade(world),
    );
    let nbt = save_and_load(cat.as_ref(), &loaded);

    assert_eq!(nbt.byte("CollarColor"), Some(DyeColor::Purple.id() as i8));
    assert_eq!(
        loaded.owner_reference().map(|owner| owner.uuid()),
        Some(owner.uuid())
    );
    assert!(loaded.is_tame());
    assert!(loaded.is_ordered_to_sit());
    assert_eq!(loaded.variant().key, vanilla_cat_variants::CALICO.key);
    assert_eq!(
        loaded.sound_variant().key,
        vanilla_cat_sound_variants::ROYAL.key
    );
    assert_eq!(loaded.collar_color(), DyeColor::Purple);
}

#[test]
fn only_tame_cats_mate() {
    let fixture = meadow("cat_can_mate", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let first = cat(world, on_floor(2, 0));
    let second = cat(world, on_floor(3, 0));
    first.set_in_love(None);
    second.set_in_love(None);
    assert!(!first.can_mate(second.as_ref()));

    first.tame(&owner);
    assert!(!first.can_mate(second.as_ref()), "the partner is wild");
    second.tame(&owner);
    assert!(first.can_mate(second.as_ref()));
    assert!(!first.can_mate(first.as_ref()));
}

#[test]
fn kittens_take_a_parent_coat_and_of_tame_parents_the_owner_and_a_mixed_collar() {
    let fixture = meadow("cat_offspring", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let mother = tamed_cat(world, on_floor(2, 0), &owner);
    let father = tamed_cat(world, on_floor(3, 0), &owner);
    mother.set_variant(&vanilla_cat_variants::SIAMESE);
    father.set_variant(&vanilla_cat_variants::TABBY);
    mother.set_collar_color(DyeColor::Blue);
    father.set_collar_color(DyeColor::White);

    let kitten = cat(world, on_floor(4, 0));
    mother.initialize_offspring(
        &father,
        &kitten,
        &mut legacy_random_where(Random::next_bool),
    );
    assert_eq!(kitten.variant().key, vanilla_cat_variants::SIAMESE.key);
    assert!(kitten.is_tame());
    assert!(kitten.is_owned_by(owner.as_ref()));
    assert_eq!(
        kitten.collar_color(),
        DyeColor::LightBlue,
        "blue and white dyes craft light blue"
    );

    let other = cat(world, on_floor(5, 0));
    mother.initialize_offspring(
        &father,
        &other,
        &mut legacy_random_where(|r| !r.next_bool()),
    );
    assert_eq!(other.variant().key, vanilla_cat_variants::TABBY.key);

    let stray = cat(world, on_floor(6, 0));
    let stray_kitten = cat(world, on_floor(7, 0));
    stray.initialize_offspring(&mother, &stray_kitten, &mut legacy_random(0));
    assert!(!stray_kitten.is_tame());
}

#[test]
fn a_cat_spawning_outside_a_swamp_hut_takes_any_coat() {
    let fixture = meadow("cat_variants_open", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let pos = BlockPos::new(0, FLOOR_Y + 1, 0);
    let coats: Vec<_> = (0..64)
        .filter_map(|seed| CatEntity::select_variant(world, pos, &mut legacy_random(seed)))
        .map(|variant| variant.key.clone())
        .collect();

    assert_eq!(coats.len(), 64, "every spawn picks a coat");
    assert!(
        coats.iter().any(|coat| *coat != coats[0]),
        "coats vary: {coats:?}"
    );
}

#[test]
fn cats_spawn_like_animals() {
    let fixture = meadow("cat_spawn_rule", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    set(world, BlockPos::new(1, FLOOR_Y, 0), &vanilla_blocks::STONE);
    let check = |x: i32| {
        (CatEntity::SPAWN_RULE)(
            &vanilla_entities::CAT,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(x, FLOOR_Y + 1, 0),
            &mut legacy_random(0),
        )
    };

    assert!(check(0), "grass");
    assert!(!check(1), "stone");
}

#[test]
fn only_an_untamed_cat_that_has_been_around_a_while_despawns() {
    let fixture = meadow("cat_despawn", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stray = cat(world, on_floor(2, 0));
    let pet = tamed_cat(world, on_floor(3, 0), &owner);
    assert!(!stray.remove_when_far_away(0.0), "a fresh stray stays");
    for _ in 0..=2400 {
        stray.advance_tick_count();
        pet.advance_tick_count();
    }

    assert!(stray.remove_when_far_away(0.0));
    assert!(!pet.remove_when_far_away(0.0));
}

#[test]
fn a_cat_drops_string() {
    let fixture = meadow("cat_loot", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let hunter = spawn_player(world, "Hunter", on_floor(-3, 0));
    let attacker: SharedEntity = Arc::<Player>::clone(&hunter);
    let drops = (0..16).find_map(|seed| {
        let victim = cat(world, on_floor(0, 2));
        victim.set_death_loot_table_seed(seed);
        victim.die(&DamageSource::direct(
            &vanilla_damage_types::PLAYER_ATTACK,
            Arc::clone(&attacker),
        ));
        let drops = dropped_items(world, victim.position());
        (!drops.is_empty()).then_some(drops)
    });

    let drops = drops.unwrap_or_else(|| panic!("some cat dropped something"));
    assert!(drops.iter().all(|drop| {
        drop.downcast_ref::<ItemEntity>()
            .is_some_and(|item| item.get_item().is(&vanilla_items::STRING))
    }));
}
