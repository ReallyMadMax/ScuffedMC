use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{vanilla_damage_types, vanilla_entities};
use steel_utils::ChunkPos;

use super::{DragonPartKind, DragonPhase, EnderDragonEntity};
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::EndCrystalEntity;
use crate::entity::{Entity, LivingEntity, SharedEntity, next_entity_id, reserve_entity_ids};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const DRAGON_POS: DVec3 = DVec3::new(8.0, 100.0, 8.0);
const MAX_HEALTH: f32 = 200.0;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn dragon(world: &Arc<World>) -> Arc<EnderDragonEntity> {
    let ids = reserve_entity_ids(9);
    let dragon = Arc::new(EnderDragonEntity::new(
        &vanilla_entities::ENDER_DRAGON,
        ids.first(),
        DRAGON_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<EnderDragonEntity>::clone(&dragon))
        .expect("dragon should attach to the loaded chunk");
    dragon
}

fn explosion() -> DamageSource {
    DamageSource::environment(&vanilla_damage_types::EXPLOSION)
}

#[test]
fn the_parts_take_the_ids_after_the_dragon() {
    let fixture = world("dragon_part_ids");
    let dragon = dragon(&fixture.world);

    assert_eq!(dragon.parts().len(), 8);
    for (index, part) in dragon.parts().iter().enumerate() {
        assert_eq!(part.id(), dragon.id() + index as i32 + 1);
    }
    assert_eq!(dragon.phase(), DragonPhase::Hovering);
}

#[test]
fn body_hits_are_cut_to_a_quarter_plus_one() {
    let fixture = world("dragon_body_hit");
    let dragon = dragon(&fixture.world);
    dragon.set_phase(DragonPhase::HoldingPattern);

    assert!(dragon.hurt_part(&fixture.world, DragonPartKind::Body, &explosion(), 20.0));
    assert!((dragon.get_health() - (MAX_HEALTH - 6.0)).abs() < 1.0e-4);
}

#[test]
fn head_hits_land_in_full() {
    let fixture = world("dragon_head_hit");
    let dragon = dragon(&fixture.world);
    dragon.set_phase(DragonPhase::HoldingPattern);

    assert!(dragon.hurt_part(&fixture.world, DragonPartKind::Head, &explosion(), 20.0));
    assert!((dragon.get_health() - (MAX_HEALTH - 20.0)).abs() < 1.0e-4);
}

#[test]
fn only_players_and_dragon_hurting_damage_get_through() {
    let fixture = world("dragon_generic_hit");
    let dragon = dragon(&fixture.world);
    let generic = DamageSource::environment(&vanilla_damage_types::GENERIC);

    assert!(dragon.hurt_part(&fixture.world, DragonPartKind::Head, &generic, 20.0));
    assert!((dragon.get_health() - MAX_HEALTH).abs() < f32::EPSILON);
}

#[test]
fn a_perched_dragon_takes_off_after_a_quarter_of_its_health() {
    let fixture = world("dragon_sitting_takeoff");
    let dragon = dragon(&fixture.world);
    dragon.set_phase(DragonPhase::SittingScanning);

    let _ = dragon.hurt_part(&fixture.world, DragonPartKind::Head, &explosion(), 60.0);

    assert_eq!(dragon.phase(), DragonPhase::Takeoff);
}

#[test]
fn a_killing_blow_in_flight_starts_the_death_flight() {
    let fixture = world("dragon_killing_blow");
    let dragon = dragon(&fixture.world);
    dragon.set_phase(DragonPhase::HoldingPattern);

    let _ = dragon.hurt_part(&fixture.world, DragonPartKind::Head, &explosion(), 1000.0);

    assert_eq!(dragon.phase(), DragonPhase::Dying);
    assert!((dragon.get_health() - 1.0).abs() < f32::EPSILON);
    assert!(!dragon.hurt_part(&fixture.world, DragonPartKind::Head, &explosion(), 5.0));
}

#[test]
fn hits_on_a_part_reach_the_dragon() {
    let fixture = world("dragon_part_hit");
    let dragon = dragon(&fixture.world);
    dragon.set_phase(DragonPhase::HoldingPattern);
    let head: SharedEntity = Arc::clone(&dragon.parts()[0]) as SharedEntity;

    assert!(head.hurt(&fixture.world, &explosion(), 10.0));
    assert!((dragon.get_health() - (MAX_HEALTH - 10.0)).abs() < 1.0e-4);
}

#[test]
fn the_nearest_crystal_heals_the_dragon() {
    let fixture = world("dragon_crystal_heal");
    let world = &fixture.world;
    let dragon = dragon(world);
    let crystal: SharedEntity = Arc::new(EndCrystalEntity::new(
        &vanilla_entities::END_CRYSTAL,
        next_entity_id(),
        DRAGON_POS + DVec3::new(2.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&crystal))
        .expect("crystal should attach");
    dragon.set_health(100.0);
    dragon.state.lock().nearest_crystal = Some(crystal);

    dragon.check_crystals(world);

    assert!((dragon.get_health() - 101.0).abs() < f32::EPSILON);
}

#[test]
fn a_hovering_dragon_holds_its_head_ahead_and_below() {
    let fixture = world("dragon_parts_follow");
    let dragon = dragon(&fixture.world);

    dragon.dragon_ai_step();

    let offset = dragon.part(DragonPartKind::Head).position() - dragon.position();
    assert!(offset.x.abs() < 1.0e-3, "{offset:?}");
    assert!((offset.y + 1.0).abs() < 1.0e-3, "{offset:?}");
    assert!((offset.z + 6.5).abs() < 1.0e-3, "{offset:?}");
}

#[test]
fn the_phase_and_death_time_survive_a_save() {
    let fixture = world("dragon_save");
    let dragon = dragon(&fixture.world);
    dragon.set_phase(DragonPhase::SittingFlaming);
    dragon.state.lock().dragon_death_time = 42;

    let mut nbt = NbtCompound::new();
    dragon.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice())).expect("valid nbt");

    let loaded = self::dragon(&fixture.world);
    loaded.load_additional((&borrowed).into());
    assert_eq!(loaded.phase(), DragonPhase::SittingFlaming);
    assert_eq!(loaded.dragon_death_time(), 42);
}
