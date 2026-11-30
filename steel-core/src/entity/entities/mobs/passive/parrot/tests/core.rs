//! Taming, cookies, sitting, saving, spawning, imitations and flight.

use std::sync::Arc;

use steel_registry::{
    ParrotVariant, sound_events, vanilla_biomes, vanilla_blocks, vanilla_damage_types,
    vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::{Difficulty, InteractionHand};
use steel_utils::{BlockPos, Downcast as _};

use super::{
    FLOOR_Y, held, hold, meadow, on_floor, parrot, save_and_load, set, shared, spawn_player,
    tamed_parrot, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ItemEntity, ParrotEntity, SilverfishEntity};
use crate::entity::{
    AgeableMob, Animal, Entity, EntitySpawnReason, LivingEntity, Mob, OwnableEntity as _,
    SharedEntity, TamableAnimal, next_entity_id,
};
use crate::player::Player;
use crate::test_support::{dropped_items, legacy_random, legacy_random_where};
use crate::world::World;

/// Wandering competes with following, so a parrot may take a while to come back.
const FLIGHT_TICKS: usize = 2400;

fn interact(parrot: &ParrotEntity, player: &Player) -> InteractionResult {
    Mob::mob_interact(parrot, player, InteractionHand::MainHand)
}

/// A parrot standing on the meadow, as the ground check after a tick reports it.
fn landed_parrot(world: &Arc<World>, x: i32, z: i32) -> Arc<ParrotEntity> {
    let parrot = parrot(world, on_floor(x, z));
    parrot.set_on_ground(true);
    parrot
}

#[test]
fn seeds_tame_a_parrot_one_time_in_ten_without_sitting_it_down() {
    let fixture = meadow("parrot_tame_roll", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, "Tamer", on_floor(0, 0));
    let lucky = parrot(world, on_floor(2, 0));
    let unlucky = parrot(world, on_floor(-2, 0));

    assert!(lucky.try_to_tame(
        &player,
        &mut legacy_random_where(|random| random.next_i32_bounded(10) == 0)
    ));
    assert!(lucky.is_owned_by(player.as_ref()));
    assert!(!lucky.is_ordered_to_sit());

    assert!(!unlucky.try_to_tame(
        &player,
        &mut legacy_random_where(|random| random.next_i32_bounded(10) != 0)
    ));
    assert!(!unlucky.is_tame());
}

#[test]
fn a_wild_parrot_eats_seeds_but_is_never_bred_with_them() {
    let fixture = meadow("parrot_seed_feeding", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let player = spawn_player(world, "Feeder", on_floor(0, 0));
    let wild = landed_parrot(world, 2, 0);
    hold(&player, &vanilla_items::WHEAT_SEEDS, 3);

    assert_eq!(interact(&wild, &player), InteractionResult::Success);
    assert_eq!(held(&player).count(), 2);
    assert!(!wild.is_in_love());
    assert!(!wild.can_mate(wild.as_ref()));
}

#[test]
fn a_cookie_poisons_and_kills_any_parrot() {
    let fixture = meadow("parrot_cookie", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let pet = tamed_parrot(world, on_floor(2, 0), &owner);
    hold(&owner, &vanilla_items::COOKIE, 2);

    assert_eq!(interact(&pet, &owner), InteractionResult::Success);
    assert_eq!(held(&owner).count(), 1);
    assert!(pet.has_mob_effect(vanilla_mob_effects::POISON));
    assert!(pet.is_dead_or_dying());
}

#[test]
fn the_owner_sits_a_landed_parrot_down_but_not_a_flying_one() {
    let fixture = meadow("parrot_sit_order", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 2));
    let pet = landed_parrot(world, 2, 0);
    pet.tame(&owner);

    assert_eq!(interact(&pet, &stranger), InteractionResult::Pass);
    assert!(!pet.is_ordered_to_sit());
    assert_eq!(interact(&pet, &owner), InteractionResult::Success);
    assert!(pet.is_ordered_to_sit());

    pet.set_on_ground(false);
    assert_eq!(interact(&pet, &owner), InteractionResult::Pass);
    assert!(pet.is_ordered_to_sit(), "a flying parrot ignores the order");
}

#[test]
fn saving_keeps_the_feathers_owner_and_sitting_order() {
    let fixture = meadow("parrot_nbt", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let pet = tamed_parrot(world, on_floor(2, 0), &owner);
    pet.set_variant(ParrotVariant::Gray);
    pet.set_ordered_to_sit(true);

    let loaded = ParrotEntity::new(
        &vanilla_entities::PARROT,
        next_entity_id(),
        on_floor(4, 0),
        Arc::downgrade(world),
    );
    let nbt = save_and_load(pet.as_ref(), &loaded);

    assert_eq!(nbt.int("Variant"), Some(ParrotVariant::Gray.id()));
    assert_eq!(loaded.variant(), ParrotVariant::Gray);
    assert_eq!(
        loaded.owner_reference().map(|owner| owner.uuid()),
        Some(owner.uuid())
    );
    assert!(loaded.is_ordered_to_sit());
}

#[test]
fn parrots_spawn_grown_in_any_feathers_on_parrot_ground() {
    let fixture = meadow("parrot_spawning", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    set(world, BlockPos::new(1, FLOOR_Y, 0), &vanilla_blocks::STONE);
    set(
        world,
        BlockPos::new(2, FLOOR_Y, 0),
        &vanilla_blocks::JUNGLE_LEAVES,
    );
    let check = |x: i32| {
        (ParrotEntity::SPAWN_RULE)(
            &vanilla_entities::PARROT,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(x, FLOOR_Y + 1, 0),
            &mut legacy_random(0),
        )
    };
    assert!(check(0), "grass");
    assert!(!check(1), "stone");
    assert!(check(2), "leaves");

    let difficulty = world.get_current_difficulty_at(BlockPos::new(0, FLOOR_Y + 1, 0));
    let mut variants = Vec::new();
    for _ in 0..32 {
        let parrot = parrot(world, on_floor(0, 0));
        let _ = parrot.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
        assert!(!AgeableMob::is_baby(parrot.as_ref()));
        variants.push(parrot.variant());
    }
    assert!(variants.iter().any(|variant| *variant != variants[0]));
}

#[test]
fn a_parrot_imitates_a_nearby_monster_half_the_time_it_tries() {
    let fixture = meadow("parrot_imitates", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let mimic = parrot(world, on_floor(0, 0));
    let tries = |random: fn(&mut RandomSource) -> bool| legacy_random_where(random);

    assert!(
        !ParrotEntity::imitate_nearby_mobs(
            world,
            mimic.as_ref(),
            &mut tries(|r| r.next_i32_bounded(2) == 0)
        ),
        "nothing to imitate"
    );
    let silverfish = Arc::new(SilverfishEntity::new(
        &vanilla_entities::SILVERFISH,
        next_entity_id(),
        on_floor(5, 0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SilverfishEntity>::clone(&silverfish))
        .expect("the silverfish attaches to the loaded chunk");
    assert!(ParrotEntity::imitate_nearby_mobs(
        world,
        mimic.as_ref(),
        &mut tries(|r| r.next_i32_bounded(2) == 0)
    ));
    assert!(!ParrotEntity::imitate_nearby_mobs(
        world,
        mimic.as_ref(),
        &mut tries(|r| r.next_i32_bounded(2) != 0)
    ));
    silverfish.set_silent(true);
    assert!(!ParrotEntity::imitate_nearby_mobs(
        world,
        mimic.as_ref(),
        &mut tries(|r| r.next_i32_bounded(2) == 0)
    ));
}

#[test]
fn a_parrots_call_now_and_then_imitates_a_monster_except_in_peaceful() {
    let fixture = meadow("parrot_ambient", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let rare = || legacy_random_where(|random| random.next_i32_bounded(1000) == 0);

    assert_ne!(
        ParrotEntity::ambient_sound_for(world, &mut rare()),
        &sound_events::ENTITY_PARROT_AMBIENT
    );
    assert_eq!(
        ParrotEntity::ambient_sound_for(
            world,
            &mut legacy_random_where(|r| r.next_i32_bounded(1000) != 0)
        ),
        &sound_events::ENTITY_PARROT_AMBIENT
    );
    world.set_difficulty(Difficulty::Peaceful);
    assert_eq!(
        ParrotEntity::ambient_sound_for(world, &mut rare()),
        &sound_events::ENTITY_PARROT_AMBIENT
    );
}

#[test]
fn a_wild_parrot_takes_to_the_air() {
    let fixture = meadow("parrot_flies", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let _watcher = spawn_player(world, "Watcher", on_floor(-10, -10));
    let bird = parrot(world, on_floor(0, 0));

    assert!(
        tick_until(world, &[shared(&bird)], FLIGHT_TICKS, || {
            bird.position().y > f64::from(FLOOR_Y + 2)
        }),
        "the parrot flew, ending at {}",
        bird.position()
    );
}

#[test]
fn a_tame_parrot_flies_back_to_its_owner() {
    let fixture = meadow("parrot_follows", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let pet = tamed_parrot(world, on_floor(9, 0), &owner);

    assert!(
        tick_until(world, &[shared(&pet)], FLIGHT_TICKS, || {
            pet.position().distance(owner.position()) < 3.0
        }),
        "the parrot came back, ending at {}",
        pet.position()
    );
}

#[test]
fn hurting_a_parrot_stands_it_up() {
    let fixture = meadow("parrot_hurt", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let pet = tamed_parrot(world, on_floor(2, 0), &owner);
    pet.set_ordered_to_sit(true);

    assert!(pet.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC),
        1.0
    ));
    assert!(!pet.is_ordered_to_sit());
}

#[test]
fn a_parrot_killed_by_a_player_drops_feathers() {
    let fixture = meadow("parrot_loot", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let hunter = spawn_player(world, "Hunter", on_floor(-3, 0));
    let attacker: SharedEntity = Arc::<Player>::clone(&hunter);
    let bird = parrot(world, on_floor(0, 0));
    bird.set_death_loot_table_seed(1);

    bird.die(&DamageSource::direct(
        &vanilla_damage_types::PLAYER_ATTACK,
        attacker,
    ));

    let drops = dropped_items(world, bird.position());
    assert!(drops.iter().any(|drop| {
        drop.downcast_ref::<ItemEntity>()
            .is_some_and(|item| item.get_item().is(&vanilla_items::FEATHER))
    }));
}
