//! Taming, sitting, collars, feeding, breeding, saving, variants and spawn rules.

use std::sync::Arc;

use simdnbt::owned::NbtCompound;

use steel_registry::dye_color::DyeColor;
use steel_registry::packets::play::C_SYSTEM_CHAT;
use steel_registry::vanilla_game_rules::{PVP, SHOW_DEATH_MESSAGES};
use steel_registry::{
    vanilla_attributes, vanilla_biomes, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items, vanilla_wolf_sound_variants, vanilla_wolf_variants,
};
use steel_utils::BlockPos;
use steel_utils::random::Random;
use steel_utils::types::InteractionHand;

use super::{
    FLOOR_Y, count_packets, held, hold, load, meadow, on_floor, recorded_player, save_and_load,
    set, spawn_player, tamed_wolf, wolf,
};
use crate::behavior::InteractionResult;
use crate::entity::AbstractHorse as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{HorseEntity, SheepEntity, WolfEntity};
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, Animal, Entity, EntityReference, EntitySpawnReason, LivingEntity, Mob, NeutralMob,
    OwnableEntity as _, SpawnGroupData, TamableAnimal, next_entity_id,
};
use crate::player::Player;
use crate::test_support::{legacy_random, legacy_random_where};

fn interact(wolf: &WolfEntity, player: &Player) -> InteractionResult {
    Mob::mob_interact(wolf, player, InteractionHand::MainHand)
}

fn max_health(wolf: &WolfEntity) -> f64 {
    wolf.attributes()
        .lock()
        .required_value(vanilla_attributes::MAX_HEALTH)
}

#[test]
fn a_bone_tames_a_wolf_one_time_in_three_and_sits_it_down_at_full_tame_health() {
    let fixture = meadow("wolf_tame_roll", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let player = spawn_player(world, "Tamer", on_floor(0, 0));
    let lucky = wolf(world, on_floor(2, 0));
    let unlucky = wolf(world, on_floor(-2, 0));

    let mut taming_roll = legacy_random_where(|random| random.next_i32_bounded(3) == 0);
    assert!(lucky.try_to_tame(&player, &mut taming_roll));
    assert!(lucky.is_tame());
    assert!(lucky.is_owned_by(player.as_ref()));
    assert!(lucky.is_ordered_to_sit());
    assert_eq!(max_health(&lucky), 40.0);
    assert_eq!(lucky.get_health(), 40.0);

    let mut failing_roll = legacy_random_where(|random| random.next_i32_bounded(3) != 0);
    assert!(!unlucky.try_to_tame(&player, &mut failing_roll));
    assert!(!unlucky.is_tame());
    assert!(unlucky.owner_reference().is_none());
    assert_eq!(max_health(&unlucky), 8.0);
}

#[test]
fn feeding_a_bone_uses_it_up_but_an_angry_wolf_refuses_it() {
    let fixture = meadow("wolf_bone_feeding", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let player = spawn_player(world, "Feeder", on_floor(0, 0));
    let calm = wolf(world, on_floor(2, 0));
    hold(&player, &vanilla_items::BONE, 2);

    assert_eq!(interact(&calm, &player), InteractionResult::SuccessServer);
    assert_eq!(held(&player).count(), 1);

    let angry = wolf(world, on_floor(-2, 0));
    angry.set_time_to_remain_angry(100);
    assert!(angry.is_angry());
    assert_eq!(interact(&angry, &player), InteractionResult::Pass);
    assert_eq!(held(&player).count(), 1, "the angry wolf took no bone");
}

#[test]
fn only_the_owner_dyes_the_collar_and_only_a_new_color_uses_the_dye() {
    let fixture = meadow("wolf_collar", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 2));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    assert_eq!(wolf.collar_color(), DyeColor::Red);

    hold(&owner, &vanilla_items::BLUE_DYE, 2);
    assert_eq!(interact(&wolf, &owner), InteractionResult::Success);
    assert_eq!(wolf.collar_color(), DyeColor::Blue);
    assert_eq!(held(&owner).count(), 1);
    let _ = interact(&wolf, &owner);
    assert_eq!(held(&owner).count(), 1, "the same color takes no dye");

    hold(&stranger, &vanilla_items::LIME_DYE, 1);
    let _ = interact(&wolf, &stranger);
    assert_eq!(wolf.collar_color(), DyeColor::Blue);
    assert_eq!(held(&stranger).count(), 1);
}

#[test]
fn a_hurt_tame_wolf_heals_twice_the_meat_nutrition_and_a_healthy_one_falls_in_love() {
    let fixture = meadow("wolf_feeding", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wolf.set_health(10.0);
    hold(&owner, &vanilla_items::BEEF, 2);

    assert_eq!(interact(&wolf, &owner), InteractionResult::Success);
    assert_eq!(wolf.get_health(), 16.0, "raw beef has three nutrition");
    assert_eq!(held(&owner).count(), 1);

    wolf.set_health(wolf.get_max_health());
    let _ = interact(&wolf, &owner);
    assert!(wolf.is_in_love());
    assert_eq!(held(&owner).count(), 0);
}

#[test]
fn the_owner_toggles_sitting_with_an_empty_hand_and_a_stranger_cannot() {
    let fixture = meadow("wolf_sit_order", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 2));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    assert!(!wolf.is_ordered_to_sit());

    assert_eq!(
        interact(&wolf, &owner),
        InteractionResult::SuccessWithoutItem
    );
    assert!(wolf.is_ordered_to_sit());
    assert_eq!(interact(&wolf, &stranger), InteractionResult::Pass);
    assert!(wolf.is_ordered_to_sit());
    let _ = interact(&wolf, &owner);
    assert!(!wolf.is_ordered_to_sit());
}

#[test]
fn hurting_a_wolf_makes_it_stand_up() {
    let fixture = meadow("wolf_hurt_stands", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wolf.set_ordered_to_sit(true);

    assert!(wolf.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC),
        1.0
    ));
    assert!(!wolf.is_ordered_to_sit());
}

#[test]
fn saving_keeps_the_owner_sitting_order_collar_coat_voice_and_anger() {
    let fixture = meadow("wolf_nbt", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wolf.set_ordered_to_sit(true);
    wolf.set_collar_color(DyeColor::Lime);
    wolf.set_variant(&vanilla_wolf_variants::SNOWY);
    wolf.set_sound_variant(&vanilla_wolf_sound_variants::ANGRY);
    wolf.set_persistent_anger_end_time(1234);
    let target = EntityReference::from_uuid(uuid::Uuid::from_u128(7));
    wolf.set_persistent_anger_target(Some(target));

    let loaded = WolfEntity::new(
        &vanilla_entities::WOLF,
        next_entity_id(),
        on_floor(4, 0),
        Arc::downgrade(world),
    );
    let nbt = save_and_load(wolf.as_ref(), &loaded);

    assert!(nbt.int_array("Owner").is_some());
    assert_eq!(
        loaded.owner_reference().map(|owner| owner.uuid()),
        Some(owner.uuid())
    );
    assert!(loaded.is_tame());
    assert!(loaded.is_ordered_to_sit());
    assert!(loaded.is_in_sitting_pose());
    assert_eq!(loaded.collar_color(), DyeColor::Lime);
    assert_eq!(loaded.variant().key, vanilla_wolf_variants::SNOWY.key);
    assert_eq!(
        loaded.sound_variant().key,
        vanilla_wolf_sound_variants::ANGRY.key
    );
    assert_eq!(loaded.persistent_anger_end_time(), 1234);
    assert_eq!(
        loaded.persistent_anger_target().map(|target| target.uuid()),
        Some(uuid::Uuid::from_u128(7))
    );
}

#[test]
fn loading_a_wolf_without_an_owner_untames_it_back_to_wild_health() {
    let fixture = meadow("wolf_nbt_untame", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    assert_eq!(max_health(&wolf), 40.0);

    load(wolf.as_ref(), &NbtCompound::new());

    assert!(!wolf.is_tame());
    assert!(wolf.owner_reference().is_none());
    assert_eq!(max_health(&wolf), 8.0);
}

#[test]
fn only_two_tame_wolves_in_love_mate_and_never_with_a_sitting_one() {
    let fixture = meadow("wolf_can_mate", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let first = wolf(world, on_floor(2, 0));
    let second = wolf(world, on_floor(3, 0));
    first.set_in_love(None);
    second.set_in_love(None);
    assert!(!first.can_mate(second.as_ref()), "wild wolves never mate");

    first.tame(&owner);
    second.tame(&owner);
    assert!(first.can_mate(second.as_ref()));
    second.set_in_sitting_pose(true);
    assert!(!first.can_mate(second.as_ref()));
    assert!(!first.can_mate(first.as_ref()));
}

#[test]
fn pups_take_a_parent_coat_and_of_tame_parents_the_owner_and_a_mixed_collar() {
    let fixture = meadow("wolf_offspring", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let mother = tamed_wolf(world, on_floor(2, 0), &owner);
    let father = tamed_wolf(world, on_floor(3, 0), &owner);
    mother.set_variant(&vanilla_wolf_variants::ASHEN);
    father.set_variant(&vanilla_wolf_variants::RUSTY);
    father.set_collar_color(DyeColor::Yellow);

    let pup = wolf(world, on_floor(4, 0));
    mother.initialize_offspring(&father, &pup, &mut legacy_random_where(Random::next_bool));
    assert_eq!(pup.variant().key, vanilla_wolf_variants::ASHEN.key);
    assert!(pup.is_tame());
    assert!(pup.is_owned_by(owner.as_ref()));
    assert_eq!(max_health(&pup), 40.0);
    assert_eq!(
        pup.collar_color(),
        DyeColor::Orange,
        "red and yellow dyes craft orange"
    );

    let other_pup = wolf(world, on_floor(5, 0));
    mother.initialize_offspring(
        &father,
        &other_pup,
        &mut legacy_random_where(|r| !r.next_bool()),
    );
    assert_eq!(other_pup.variant().key, vanilla_wolf_variants::RUSTY.key);

    let wild = wolf(world, on_floor(6, 0));
    let wild_pup = wolf(world, on_floor(7, 0));
    wild.initialize_offspring(&mother, &wild_pup, &mut legacy_random(0));
    assert!(!wild_pup.is_tame());
    assert!(wild_pup.owner_reference().is_none());
}

#[test]
fn wolves_spawn_in_their_biome_coat_and_a_pack_shares_it() {
    let fixture = meadow("wolf_variant_spawn", &vanilla_biomes::SNOWY_TAIGA);
    let world = &fixture.world;
    let leader = wolf(world, on_floor(0, 0));
    let difficulty = world.get_current_difficulty_at(BlockPos::new(0, FLOOR_Y + 1, 0));

    let pack = leader.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(
        leader.variant().key == vanilla_wolf_variants::ASHEN.key,
        "snowy taigas have ashen wolves"
    );
    let Some(SpawnGroupData::Wolf(pack)) = pack else {
        panic!("the first wolf starts a pack: {pack:?}");
    };
    assert_eq!(pack.variant().key, vanilla_wolf_variants::ASHEN.key);

    let member = wolf(world, on_floor(2, 0));
    member.set_variant(&vanilla_wolf_variants::PALE);
    let _ = member.finalize_spawn(
        world,
        difficulty,
        EntitySpawnReason::Natural,
        Some(SpawnGroupData::Wolf(pack)),
    );
    assert_eq!(member.variant().key, vanilla_wolf_variants::ASHEN.key);
    assert!(!AgeableMob::is_baby(member.as_ref()), "packs have no pups");
}

#[test]
fn wolves_spawn_on_wolf_ground() {
    let fixture = meadow("wolf_spawn_rule", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    set(world, BlockPos::new(1, FLOOR_Y, 0), &vanilla_blocks::STONE);
    set(world, BlockPos::new(2, FLOOR_Y, 0), &vanilla_blocks::PODZOL);
    let check = |x: i32| {
        (WolfEntity::SPAWN_RULE)(
            &vanilla_entities::WOLF,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(x, FLOOR_Y + 1, 0),
            &mut legacy_random(0),
        )
    };

    assert!(check(0), "grass");
    assert!(!check(1), "stone");
    assert!(check(2), "podzol");
}

#[test]
fn a_tame_wolf_will_not_fight_its_owners_tame_animals_or_a_player_it_may_not_harm() {
    let fixture = meadow("wolf_wants_to_attack", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let rival = spawn_player(world, "Rival", on_floor(0, 3));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    let packmate = tamed_wolf(world, on_floor(3, 0), &owner);
    let rivals_wolf = tamed_wolf(world, on_floor(4, 0), &rival);
    let wild_wolf = super::wolf(world, on_floor(5, 0));
    let sheep = Arc::new(SheepEntity::new(
        &vanilla_entities::SHEEP,
        next_entity_id(),
        on_floor(6, 0),
        Arc::downgrade(world),
    ));

    assert!(!wolf.wants_to_attack(packmate.as_ref(), owner.as_ref()));
    assert!(wolf.wants_to_attack(rivals_wolf.as_ref(), owner.as_ref()));
    assert!(wolf.wants_to_attack(wild_wolf.as_ref(), owner.as_ref()));
    assert!(wolf.wants_to_attack(sheep.as_ref(), owner.as_ref()));
    assert!(wolf.wants_to_attack(rival.as_ref(), owner.as_ref()));
    assert!(world.set_game_rule(&PVP, false));
    assert!(!wolf.wants_to_attack(rival.as_ref(), owner.as_ref()));
    assert!(!Mob::can_attack(wolf.as_ref(), owner.as_ref()));
    assert!(wolf.is_allied_to(owner.as_ref()));
    assert!(owner.is_allied_to(wolf.as_ref()));
}

#[test]
fn an_angry_wolf_cannot_be_leashed() {
    let fixture = meadow("wolf_leash", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let wolf = wolf(world, on_floor(2, 0));

    assert!(wolf.can_be_leashed());
    wolf.set_time_to_remain_angry(100);
    assert!(!wolf.can_be_leashed());
}

#[test]
fn a_dying_tame_wolf_tells_its_owner_when_death_messages_show() {
    let fixture = meadow("wolf_death_message", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let (owner, packets) = recorded_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    let quiet = tamed_wolf(world, on_floor(3, 0), &owner);
    let kill = |wolf: &WolfEntity| {
        assert!(wolf.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::GENERIC),
            100.0
        ));
        assert!(wolf.is_dead_or_dying());
    };

    kill(&wolf);
    assert_eq!(count_packets(&packets, C_SYSTEM_CHAT), 1);

    assert!(world.set_game_rule(&SHOW_DEATH_MESSAGES, false));
    packets.lock().clear();
    kill(&quiet);
    assert_eq!(count_packets(&packets, C_SYSTEM_CHAT), 0);
}

#[test]
fn only_a_tame_wolf_counts_as_owned_for_its_owners_attacks() {
    let fixture = meadow("wolf_tame_owned_by", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = wolf(world, on_floor(2, 0));
    wolf.set_owner_reference(Some(EntityReference::from_uuid(owner.uuid())));

    assert!(
        !wolf.is_tame_owned_by(owner.as_ref()),
        "an owner but not tame"
    );
    wolf.set_tame(true, false);
    assert!(wolf.is_tame_owned_by(owner.as_ref()));
}

#[test]
fn a_tame_wolf_will_not_fight_a_tamed_horse() {
    let fixture = meadow("wolf_spares_tamed_horses", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    let horse = |x| {
        Arc::new(HorseEntity::new(
            &vanilla_entities::HORSE,
            next_entity_id(),
            on_floor(x, 0),
            Arc::downgrade(world),
        ))
    };
    let wild = horse(4);
    let tamed = horse(6);
    tamed.set_tamed(true);

    assert!(wolf.wants_to_attack(wild.as_ref(), owner.as_ref()));
    assert!(!wolf.wants_to_attack(tamed.as_ref(), owner.as_ref()));
}
