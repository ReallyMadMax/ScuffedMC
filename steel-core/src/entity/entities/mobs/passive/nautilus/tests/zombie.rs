//! Zombie nautiluses: the nautilus's undead kin with its own brain and variants.

use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::zombie_nautilus_variant::ZombieNautilusVariant;
use steel_registry::{
    REGISTRY, RegistryExt as _, vanilla_biomes, vanilla_damage_types, vanilla_entities,
};
use steel_utils::Identifier;
use steel_utils::random::legacy_random::LegacyRandom;

use super::super::ZombieNautilusEntity;
use super::{IN_WATER, MAX_AI_TICKS, load, sea, spawn_player, tick_until};
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::entities::AbstractNautilus as _;
use crate::entity::{
    AgeableMob, ENTITIES, Entity as _, EntitySpawnReason, LivingEntity as _, Mob as _,
    SharedEntity, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::World;

fn zombie_nautilus(world: &Arc<World>, position: DVec3) -> Arc<ZombieNautilusEntity> {
    let zombie_nautilus = Arc::new(ZombieNautilusEntity::new(
        &vanilla_entities::ZOMBIE_NAUTILUS,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ZombieNautilusEntity>::clone(&zombie_nautilus))
        .expect("the zombie nautilus attaches to the loaded chunk");
    zombie_nautilus.refresh_fluid_contact();
    zombie_nautilus
}

fn variant(key: &'static str) -> &'static ZombieNautilusVariant {
    REGISTRY
        .zombie_nautilus_variants
        .by_key(&Identifier::vanilla_static(key))
        .expect("a vanilla zombie nautilus variant")
}

#[test]
fn a_wild_zombie_nautilus_charges_the_player_who_hurt_it() {
    let fixture = sea("zombie_nautilus_charges_attacker");
    let world = &fixture.world;
    let zombie_nautilus = zombie_nautilus(world, IN_WATER);
    let player = spawn_player(world, "Attacker", IN_WATER + DVec3::new(5.0, 0.0, 0.0));
    player.refresh_fluid_contact();
    let attacker: SharedEntity = Arc::<Player>::clone(&player);
    assert!(zombie_nautilus.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker),
        1.0
    ));
    let health = player.get_health();
    let entity: SharedEntity = Arc::<ZombieNautilusEntity>::clone(&zombie_nautilus);

    let hit = tick_until(world, &[&entity], MAX_AI_TICKS, || {
        player.refresh_fluid_contact();
        player.get_health() < health
    });

    assert!(hit, "the charge hit the player");
    assert!(
        zombie_nautilus
            .living_base()
            .brain()
            .has_memory_value(&memory::CHARGE_COOLDOWN_TICKS),
        "it waits before charging again"
    );
}

#[test]
fn zombie_nautiluses_shade_from_the_sun_with_their_armor() {
    let fixture = sea("zombie_nautilus_sun");
    let zombie_nautilus = zombie_nautilus(&fixture.world, IN_WATER);

    assert_eq!(zombie_nautilus.sun_protection_slot(), EquipmentSlot::Body);
}

#[test]
fn zombie_nautiluses_are_never_babies_or_parents() {
    let fixture = sea("zombie_nautilus_ageless");
    let world = &fixture.world;
    let partner = zombie_nautilus(world, IN_WATER + DVec3::X);
    let zombie_nautilus = zombie_nautilus(world, IN_WATER);

    zombie_nautilus.set_age(-24_000);

    assert!(
        !AgeableMob::is_baby(zombie_nautilus.as_ref()),
        "vanilla `canBeABaby` is false"
    );
    assert!(
        zombie_nautilus
            .get_breed_offspring(world, partner.as_ref())
            .is_none(),
        "vanilla `getBreedOffspring` is null"
    );
}

#[test]
fn a_mob_rider_keeps_a_zombie_nautilus_off_leads() {
    let fixture = sea("zombie_nautilus_mob_rider");
    let world = &fixture.world;
    let zombie_nautilus = zombie_nautilus(world, IN_WATER);
    assert!(zombie_nautilus.mob_can_be_leashed());

    let drowned = ENTITIES
        .create(&vanilla_entities::DROWNED, IN_WATER, Arc::downgrade(world))
        .expect("drowned have a factory");
    world
        .try_add_entity(Arc::clone(&drowned))
        .expect("the drowned attaches to the loaded chunk");
    let vehicle: SharedEntity = Arc::<ZombieNautilusEntity>::clone(&zombie_nautilus);
    assert!(drowned.start_riding(&vehicle));

    assert!(zombie_nautilus.is_mob_controlled());
    assert!(!zombie_nautilus.mob_can_be_leashed());
}

#[test]
fn the_zombie_nautilus_variant_survives_a_save() {
    let fixture = sea("zombie_nautilus_variant_saving");
    let world = &fixture.world;
    let original = zombie_nautilus(world, IN_WATER);
    original.set_variant(variant("warm"));
    let mut saved = NbtCompound::new();
    original.save_additional(&mut saved);

    let loaded = Arc::new(ZombieNautilusEntity::new(
        &vanilla_entities::ZOMBIE_NAUTILUS,
        next_entity_id(),
        IN_WATER,
        Arc::downgrade(world),
    ));
    assert_eq!(loaded.variant().key, variant("temperate").key);
    load(loaded.as_ref(), &saved);

    assert_eq!(loaded.variant().key, variant("warm").key);
}

#[test]
fn warm_oceans_spawn_coral_zombie_nautiluses() {
    let mut random = LegacyRandom::from_seed(0);
    let warm = REGISTRY
        .zombie_nautilus_variants
        .select_spawn_variant(&vanilla_biomes::WARM_OCEAN, &mut random);
    let elsewhere = REGISTRY
        .zombie_nautilus_variants
        .select_spawn_variant(&vanilla_biomes::PLAINS, &mut random);

    assert_eq!(warm.map(|variant| &variant.key), Some(&variant("warm").key));
    assert_eq!(
        elsewhere.map(|variant| &variant.key),
        Some(&variant("temperate").key)
    );
}

#[test]
fn a_spawning_zombie_nautilus_takes_its_biome_variant() {
    let fixture = sea("zombie_nautilus_spawn_variant");
    let world = &fixture.world;
    let zombie_nautilus = zombie_nautilus(world, IN_WATER);
    zombie_nautilus.set_variant(variant("warm"));
    let difficulty = world.get_current_difficulty_at(zombie_nautilus.block_position());

    let _ = zombie_nautilus.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    let expected = world
        .biome_at(zombie_nautilus.block_position())
        .and_then(|biome| {
            REGISTRY
                .zombie_nautilus_variants
                .select_spawn_variant(biome, &mut LegacyRandom::from_seed(0))
        })
        .map(|variant| &variant.key);
    assert!(
        expected.is_some(),
        "every biome has a zombie nautilus variant"
    );
    assert_eq!(Some(&zombie_nautilus.variant().key), expected);
}
