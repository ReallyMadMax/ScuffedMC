use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{
    vanilla_attributes, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_mob_effects,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::HoglinEntity;
use crate::bootstrap::init_globals;
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{CowEntity, ZoglinEntity};
use crate::entity::{Entity, LivingEntity, Mob, PathfinderMob as _, SharedEntity, next_entity_id};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const HOGLIN_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const FLOOR_Y: i32 = 63;
/// Long enough for every brain sensor to have scanned once.
const SENSOR_WARMUP_TICKS: i64 = 25;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    fixture
}

fn hoglin(world: &Arc<World>) -> Arc<HoglinEntity> {
    let hoglin = Arc::new(HoglinEntity::new(
        &vanilla_entities::HOGLIN,
        next_entity_id(),
        HOGLIN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<HoglinEntity>::clone(&hoglin))
        .expect("hoglin should attach to the loaded chunk");
    hoglin
}

fn zoglin(world: &Arc<World>) -> Arc<ZoglinEntity> {
    let zoglin = Arc::new(ZoglinEntity::new(
        &vanilla_entities::ZOGLIN,
        next_entity_id(),
        HOGLIN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ZoglinEntity>::clone(&zoglin))
        .expect("zoglin should attach to the loaded chunk");
    zoglin
}

fn cow(world: &Arc<World>, position: DVec3) -> SharedEntity {
    let cow: SharedEntity = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&cow))
        .expect("cow should attach to the loaded chunk");
    cow
}

#[test]
fn an_adult_hoglin_hits_for_three_to_eight() {
    let fixture = world("hoglin_hit");
    let world = &fixture.world;
    let hoglin = hoglin(world);
    let entity: SharedEntity = Arc::<HoglinEntity>::clone(&hoglin);
    let target = cow(world, HOGLIN_POS + DVec3::new(1.0, 0.0, 0.0));
    let living = target.as_living_entity().expect("living");
    let health = living.get_health();

    assert!(hoglin.do_hurt_target(&entity, world, &target));

    let dealt = health - living.get_health();
    assert!((3.0..9.0).contains(&dealt), "dealt {dealt}");
    assert_eq!(hoglin.attack_animation_remaining_ticks(), 10);
}

#[test]
fn a_hoglin_outside_the_nether_becomes_a_nauseous_zoglin() {
    let fixture = world("hoglin_zombify");
    let world = &fixture.world;
    let hoglin = hoglin(world);
    let entity: SharedEntity = Arc::<HoglinEntity>::clone(&hoglin);
    assert!(hoglin.is_converting());
    hoglin.set_time_in_overworld(super::CONVERSION_TIME);

    hoglin.custom_server_ai_step(&entity);

    assert!(hoglin.removal_reason().is_some());
    let area = WorldAabb::new(0.0, 60.0, 0.0, 16.0, 70.0, 16.0);
    let zoglins = world.get_entities_of_class_matching(&area, |entity| {
        entity.downcast_ref::<ZoglinEntity>().is_some()
    });
    let [zoglin] = zoglins.as_slice() else {
        panic!("one zoglin, found {}", zoglins.len());
    };
    let living = zoglin.as_living_entity().expect("living");
    assert!(living.has_mob_effect(vanilla_mob_effects::NAUSEA));
}

#[test]
fn an_immune_hoglin_never_zombifies_and_saves_it() {
    let fixture = world("hoglin_immune");
    let world = &fixture.world;
    let hoglin = hoglin(world);
    hoglin.set_immune_to_zombification(true);
    assert!(!hoglin.is_converting());

    let mut saved = NbtCompound::new();
    hoglin.save_additional(&mut saved);
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved nbt parses");
    let loaded = self::hoglin(world);
    loaded.load_additional((&borrowed).into());
    assert!(loaded.is_immune_to_zombification());
}

#[test]
fn warped_fungus_repels_hoglins() {
    let fixture = world("hoglin_repellent");
    let world = &fixture.world;
    let hoglin = hoglin(world);
    let entity: SharedEntity = Arc::<HoglinEntity>::clone(&hoglin);
    let fungus = BlockPos::new(11, 64, 8);
    assert!(world.set_block(
        fungus,
        vanilla_blocks::WARPED_FUNGUS.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));

    for _ in 0..SENSOR_WARMUP_TICKS {
        hoglin.living_base().brain().tick(world, &entity);
    }

    let brain = hoglin.living_base().brain();
    assert_eq!(brain.get_memory(&memory::NEAREST_REPELLENT), Some(fungus));
    assert!(hoglin.get_walk_target_value_in(fungus.below(), world.as_ref()) < 0.0);
}

#[test]
fn babies_grow_into_full_damage() {
    let fixture = world("hoglin_baby");
    let world = &fixture.world;
    let hoglin = hoglin(world);
    hoglin.set_baby(true);
    let damage = || {
        hoglin
            .attributes()
            .lock()
            .get_base_value(vanilla_attributes::ATTACK_DAMAGE)
    };
    assert_eq!(damage(), Some(0.5));
    hoglin.set_baby(false);
    assert_eq!(damage(), Some(6.0));
}

#[test]
fn a_hurt_zoglin_turns_on_its_attacker() {
    let fixture = world("zoglin_retaliate");
    let world = &fixture.world;
    let zoglin = zoglin(world);
    let attacker = cow(world, HOGLIN_POS + DVec3::new(2.0, 0.0, 0.0));
    let source = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(&attacker));

    assert!(zoglin.hurt_server(world, &source, 1.0));

    assert_eq!(
        zoglin.target().map(|target| target.id()),
        Some(attacker.id())
    );
}

#[test]
fn a_baby_zoglin_keeps_its_age_and_weak_bite_through_saving() {
    let fixture = world("zoglin_baby");
    let world = &fixture.world;
    let zoglin = zoglin(world);
    zoglin.set_baby(true);

    let mut saved = NbtCompound::new();
    zoglin.save_additional(&mut saved);
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved nbt parses");
    let loaded = self::zoglin(world);
    loaded.load_additional((&borrowed).into());

    assert!(loaded.is_baby());
    let damage = loaded
        .attributes()
        .lock()
        .get_base_value(vanilla_attributes::ATTACK_DAMAGE);
    assert_eq!(damage, Some(0.5));
}
