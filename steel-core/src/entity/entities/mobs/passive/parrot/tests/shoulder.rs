//! Shoulder riding: landing on the owner's shoulders, jumping off, and saving with the
//! player.

use std::sync::Arc;

use simdnbt::owned::NbtCompound;
use steel_registry::{ParrotVariant, vanilla_biomes, vanilla_damage_types, vanilla_entities};
use steel_utils::WorldAabb;

use super::{meadow, on_floor, shared, spawn_player, tamed_parrot, tick_until};
use crate::entity::damage::DamageSource;
use crate::entity::entities::ParrotEntity;
use crate::entity::{
    Entity, LivingEntity as _, SharedEntity, ShoulderRidingEntity, TamableAnimal as _,
};
use crate::player::Player;
use crate::player::player_data::PersistentPlayerData;
use crate::test_support::advance_test_game_time_to;
use crate::world::World;

/// Vanilla `RIDE_COOLDOWN` plus one: a parrot this many ticks old may land on a shoulder.
const RIDE_READY_TICKS: usize = 101;
const LANDING_TICKS: usize = 400;
/// Vanilla `removeEntitiesOnShoulder` keeps a rider on for this many ticks.
const MIN_TICKS_ON_SHOULDER: i64 = 20;

fn parrots(world: &World) -> Vec<SharedEntity> {
    let area = WorldAabb::single(glam::IVec3::new(0, 64, 0)).inflate(40.0);
    world.get_entities_in_aabb_matching(&area, |entity| {
        entity.entity_type() == &vanilla_entities::PARROT && !entity.is_removed()
    })
}

/// An owner standing on the ground with a tamed `variant` parrot that may land on them.
fn owner_with_ready_parrot(
    world: &Arc<World>,
    variant: ParrotVariant,
) -> (Arc<Player>, Arc<ParrotEntity>) {
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    owner.set_on_ground(true);
    let pet = tamed_parrot(world, on_floor(0, 0), &owner);
    pet.set_variant(variant);
    for _ in 0..RIDE_READY_TICKS {
        pet.tick_ride_cooldown();
    }
    assert!(pet.can_sit_on_shoulder());
    (owner, pet)
}

fn land(world: &Arc<World>, pet: &Arc<ParrotEntity>) {
    assert!(
        tick_until(world, &[shared(pet)], LANDING_TICKS, || pet.is_removed()),
        "the parrot landed on the shoulder, ending at {}",
        pet.position()
    );
}

#[test]
fn a_ready_parrot_lands_on_its_owners_left_shoulder_and_leaves_the_world() {
    let fixture = meadow("parrot_lands_on_shoulder", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let (owner, pet) = owner_with_ready_parrot(world, ParrotVariant::Blue);

    land(world, &pet);

    assert!(!owner.shoulder_entity_left().is_empty());
    assert!(owner.shoulder_entity_right().is_empty());
    assert_eq!(
        owner.shoulder_parrots(),
        (Some(ParrotVariant::Blue.id() as u32), None)
    );
    assert!(parrots(world).is_empty());
}

#[test]
fn a_sitting_or_fresh_parrot_does_not_land() {
    let fixture = meadow("parrot_stays_off_shoulder", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let (owner, sitting) = owner_with_ready_parrot(world, ParrotVariant::Green);
    sitting.set_ordered_to_sit(true);
    let fresh = tamed_parrot(world, on_floor(0, 0), &owner);

    assert!(!tick_until(
        world,
        &[shared(&sitting)],
        LANDING_TICKS,
        || { sitting.is_removed() }
    ));
    assert!(!fresh.can_sit_on_shoulder());
    assert!(owner.shoulder_entity_left().is_empty());
}

#[test]
fn a_second_parrot_takes_the_right_shoulder_and_a_third_finds_no_room() {
    let fixture = meadow("parrot_both_shoulders", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let (owner, first) = owner_with_ready_parrot(world, ParrotVariant::Blue);
    let entity_tag = |parrot: &ParrotEntity| {
        let mut tag = parrot.nbt_for_data_compare();
        tag.insert("id", parrot.entity_type().key.to_string());
        tag
    };

    assert!(first.set_entity_on_shoulder(&owner));
    let second = tamed_parrot(world, on_floor(0, 0), &owner);
    second.set_variant(ParrotVariant::Gray);
    assert!(second.set_entity_on_shoulder(&owner));
    assert_eq!(
        owner.shoulder_parrots(),
        (
            Some(ParrotVariant::Blue.id() as u32),
            Some(ParrotVariant::Gray.id() as u32)
        )
    );
    let third = tamed_parrot(world, on_floor(0, 0), &owner);
    assert!(!owner.set_entity_on_shoulder(entity_tag(&third)));
    assert!(!third.set_entity_on_shoulder(&owner));
    assert!(
        !third.is_removed(),
        "a parrot without room stays in the world"
    );
}

#[test]
fn a_hurt_owner_shakes_off_parrots_that_rode_a_second_but_not_newer_ones() {
    let fixture = meadow("parrot_hurt_off_shoulder", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let (owner, pet) = owner_with_ready_parrot(world, ParrotVariant::YellowBlue);
    assert!(pet.set_entity_on_shoulder(&owner));
    let hurt = || {
        owner.set_invulnerable_time(0);
        assert!(owner.hurt(
            world,
            &DamageSource::environment(&vanilla_damage_types::GENERIC),
            1.0
        ));
    };

    hurt();
    assert!(!owner.shoulder_entity_left().is_empty(), "it just landed");

    advance_test_game_time_to(world, world.game_time() + MIN_TICKS_ON_SHOULDER + 1);
    hurt();
    assert!(owner.shoulder_entity_left().is_empty());
    assert_eq!(owner.shoulder_parrots(), (None, None));
    let respawned = parrots(world);
    assert_eq!(respawned.len(), 1);
    let parrot = respawned[0]
        .as_tamable_animal()
        .unwrap_or_else(|| panic!("the parrot is tamable"));
    assert!(parrot.is_owned_by(owner.as_ref()));
    assert!(respawned[0].position().y > owner.position().y);
}

#[test]
fn falling_knocks_off_the_parrots() {
    let fixture = meadow("parrot_falls_off_shoulder", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let (owner, pet) = owner_with_ready_parrot(world, ParrotVariant::RedBlue);
    assert!(pet.set_entity_on_shoulder(&owner));
    advance_test_game_time_to(world, world.game_time() + MIN_TICKS_ON_SHOULDER + 1);

    owner.handle_shoulder_entities();
    assert!(!owner.shoulder_entity_left().is_empty(), "standing still");
    owner.set_fall_distance(1.0);
    owner.handle_shoulder_entities();
    assert!(owner.shoulder_entity_left().is_empty());
    assert_eq!(parrots(world).len(), 1);
}

#[test]
fn shoulder_parrots_save_with_the_player() {
    let fixture = meadow("parrot_shoulder_saved", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let (owner, pet) = owner_with_ready_parrot(world, ParrotVariant::Green);
    assert!(pet.set_entity_on_shoulder(&owner));
    let saved = PersistentPlayerData::from_player(&owner);

    owner.set_shoulder_entity_left(NbtCompound::new());
    assert_eq!(owner.shoulder_parrots(), (None, None));
    saved.apply_to_player_without_location(&owner);

    assert_eq!(
        owner.shoulder_parrots(),
        (Some(ParrotVariant::Green.id() as u32), None)
    );
    assert_eq!(
        owner
            .shoulder_entity_left()
            .string("id")
            .map(ToString::to_string),
        Some("minecraft:parrot".to_owned())
    );
}
