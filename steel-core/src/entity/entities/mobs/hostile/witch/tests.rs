use std::sync::Arc;

use glam::DVec3;
use steel_registry::{
    init_vanilla_registry, vanilla_damage_types, vanilla_entities, vanilla_mob_effects,
    vanilla_potions,
};
use steel_utils::ChunkPos;
use steel_utils::types::Difficulty;

use super::WitchEntity;
use crate::behavior::init_behaviors;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{CowEntity, LightningBoltEntity, VillagerEntity};
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, MobEffectInstance, Raider, RangedAttackMob,
    SharedEntity, init_entities, next_entity_id,
};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const WITCH_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

fn witch(world: &Arc<World>) -> Arc<WitchEntity> {
    let witch = Arc::new(WitchEntity::new(
        &vanilla_entities::WITCH,
        next_entity_id(),
        WITCH_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WitchEntity>::clone(&witch))
        .expect("the witch attaches to the loaded chunk");
    witch
}

fn cow(world: &Arc<World>, offset: DVec3) -> Arc<CowEntity> {
    let cow = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        WITCH_POS + offset,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CowEntity>::clone(&cow))
        .expect("the cow attaches to the loaded chunk");
    cow
}

#[test]
fn witches_pick_the_potion_for_the_target() {
    let fixture = world("witch_potion_choice");
    let world = &fixture.world;
    let near = cow(world, DVec3::new(5.0, 0.0, 0.0));

    assert_eq!(
        WitchEntity::choose_thrown_potion(near.as_ref(), 9.0).key,
        vanilla_potions::SLOWNESS.key,
        "far targets are slowed first"
    );
    assert_eq!(
        WitchEntity::choose_thrown_potion(near.as_ref(), 5.0).key,
        vanilla_potions::POISON.key,
        "healthy targets are poisoned"
    );
    assert!(near.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::POISON,
        200,
        0
    )));
    assert_eq!(
        WitchEntity::choose_thrown_potion(near.as_ref(), 5.0).key,
        vanilla_potions::HARMING.key,
        "then harmed"
    );
}

#[test]
fn a_ranged_attack_throws_a_splash_potion() {
    let fixture = world("witch_throw");
    let world = &fixture.world;
    let witch = witch(world);
    let witch_entity: SharedEntity = Arc::<WitchEntity>::clone(&witch);
    let target: SharedEntity = cow(world, DVec3::new(5.0, 0.0, 0.0));

    RangedAttackMob::perform_ranged_attack(witch.as_ref(), &witch_entity, &target, 1.0);

    let potions = world
        .get_entities_in_aabb_matching(&witch.bounding_box().inflate(3.0), |entity| {
            entity.entity_type() == &vanilla_entities::SPLASH_POTION
        });
    let [potion] = potions.as_slice() else {
        panic!("one splash potion, found {}", potions.len());
    };
    assert_eq!(
        potion.projectile_owner().map(|owner| owner.id()),
        Some(witch.id())
    );
}

#[test]
fn a_burning_witch_drinks_fire_resistance() {
    let fixture = world("witch_drink");
    let world = &fixture.world;
    let witch = witch(world);
    witch.set_remaining_fire_ticks(200);
    let entity: SharedEntity = Arc::<WitchEntity>::clone(&witch);

    let mut drank = false;
    for _ in 0..400 {
        witch.tick_potion_drinking(&entity);
        drank |= witch.is_drinking_potion();
        if witch
            .mob_effect(vanilla_mob_effects::FIRE_RESISTANCE)
            .is_some()
        {
            break;
        }
    }

    assert!(drank, "the witch raised a potion");
    assert!(
        witch
            .mob_effect(vanilla_mob_effects::FIRE_RESISTANCE)
            .is_some()
    );
    assert!(!witch.is_drinking_potion(), "and finished it");
}

#[test]
fn witches_resist_magic_and_their_own_potions() {
    let fixture = world("witch_magic");
    let world = &fixture.world;
    let witch = witch(world);
    let witch_entity: SharedEntity = Arc::<WitchEntity>::clone(&witch);

    let magic = DamageSource::environment(&vanilla_damage_types::MAGIC);
    assert!((witch.get_damage_after_magic_absorb(&magic, 10.0) - 1.5).abs() < 1.0e-5);

    let own = DamageSource::direct(&vanilla_damage_types::INDIRECT_MAGIC, witch_entity);
    assert!(witch.get_damage_after_magic_absorb(&own, 10.0).abs() < f32::EPSILON);
}

fn strike_villager(key: &'static str, difficulty: Difficulty) -> (TestWorld, Arc<VillagerEntity>) {
    let fixture = world(key);
    let world = &fixture.world;
    world.set_difficulty(difficulty);
    let villager = Arc::new(VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        WITCH_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<VillagerEntity>::clone(&villager))
        .expect("the villager attaches to the loaded chunk");
    let bolt = LightningBoltEntity::new(
        &vanilla_entities::LIGHTNING_BOLT,
        next_entity_id(),
        WITCH_POS,
        Arc::downgrade(world),
    );
    villager.thunder_hit(world, &bolt);
    (fixture, villager)
}

fn witches_around(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(0.0, 60.0, 0.0, 16.0, 70.0, 16.0),
        |entity| entity.entity_type() == &vanilla_entities::WITCH,
    )
}

#[test]
fn lightning_turns_a_villager_into_a_persistent_witch() {
    let (fixture, villager) = strike_villager("villager_to_witch", Difficulty::Normal);

    assert!(villager.is_removed());
    let witches = witches_around(&fixture.world);
    let [witch] = witches.as_slice() else {
        panic!("one witch, found {}", witches.len());
    };
    assert!(witch.as_mob().is_some_and(Mob::is_persistence_required));
}

#[test]
fn peaceful_lightning_only_burns_a_villager() {
    let (fixture, villager) = strike_villager("villager_peaceful_lightning", Difficulty::Peaceful);

    assert!(!villager.is_removed());
    assert!(witches_around(&fixture.world).is_empty());
}

#[test]
fn witches_heal_raiders_instead_of_harming_them() {
    let fixture = world("witch_heals_raiders");
    let world = &fixture.world;
    let other = witch(world);

    assert_eq!(
        WitchEntity::choose_thrown_potion(other.as_ref(), 9.0).key,
        vanilla_potions::REGENERATION.key,
        "a healthy raider gets regeneration"
    );
    other.set_health(4.0);
    assert_eq!(
        WitchEntity::choose_thrown_potion(other.as_ref(), 9.0).key,
        vanilla_potions::HEALING.key,
        "a hurt raider gets healing"
    );
}

#[test]
fn a_witch_drops_the_raider_it_healed_as_its_target() {
    let fixture = world("witch_drops_healed_target");
    let world = &fixture.world;
    let healer = witch(world);
    let healer_entity: SharedEntity = Arc::<WitchEntity>::clone(&healer);
    let patient: SharedEntity = witch(world);
    let _ = healer.set_target(Some(&patient));

    RangedAttackMob::perform_ranged_attack(healer.as_ref(), &healer_entity, &patient, 1.0);

    assert!(healer.target().is_none());
}

#[test]
fn a_natural_witch_cannot_join_raids_but_others_can() {
    let fixture = world("witch_can_join_raid");
    let world = &fixture.world;
    let natural = witch(world);
    let difficulty = world.get_current_difficulty_at(natural.block_position());
    let _ = natural.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(!Raider::can_join_raid(natural.as_ref()));

    let spawned = witch(world);
    let _ = spawned.finalize_spawn(world, difficulty, EntitySpawnReason::SpawnItemUse, None);
    assert!(Raider::can_join_raid(spawned.as_ref()));
}
