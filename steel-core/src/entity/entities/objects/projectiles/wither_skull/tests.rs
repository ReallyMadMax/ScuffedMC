use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_mob_effects};
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Direction};

use super::WitherSkullEntity;
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::PigEntity;
use crate::entity::{
    AbstractHurtingProjectile as _, Entity, Projectile as _, ProjectileHit, SharedEntity,
    next_entity_id,
};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::{ClipHitResult, World};

const OWNER_POS: DVec3 = DVec3::new(4.5, 64.0, 4.5);
const TARGET_POS: DVec3 = DVec3::new(10.5, 64.0, 10.5);
const PIG_HEALTH: f32 = 10.0;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn pig(world: &Arc<World>, position: DVec3) -> SharedEntity {
    let pig: SharedEntity = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&pig))
        .expect("pig should attach to the loaded chunk");
    pig
}

fn owned_skull(world: &Arc<World>, owner: &SharedEntity) -> Arc<WitherSkullEntity> {
    Arc::new(WitherSkullEntity::from_owner(world, owner, DVec3::X))
}

fn unowned_skull(world: &Arc<World>, position: DVec3) -> Arc<WitherSkullEntity> {
    Arc::new(WitherSkullEntity::new(
        &vanilla_entities::WITHER_SKULL,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ))
}

fn health(entity: &SharedEntity) -> f32 {
    entity
        .as_living_entity()
        .expect("pigs are living")
        .get_health()
}

fn wither(entity: &SharedEntity) -> Option<(i32, i32)> {
    entity
        .as_living_entity()
        .expect("pigs are living")
        .mob_effect(vanilla_mob_effects::WITHER)
        .map(|effect| (effect.duration(), effect.amplifier()))
}

#[test]
fn an_owned_skull_hits_for_eight_and_withers_for_ten_seconds() {
    let fixture = world("wither_skull_owned_hit");
    let world = &fixture.world;
    let owner = pig(world, OWNER_POS);
    let target = pig(world, TARGET_POS);
    let skull = owned_skull(world, &owner);

    Arc::clone(&skull).on_hit_entity(&target, TARGET_POS);

    assert!((health(&target) - (PIG_HEALTH - 8.0)).abs() < f32::EPSILON);
    assert_eq!(wither(&target), Some((200, 1)));
}

#[test]
fn a_skull_that_kills_heals_its_owner_by_five() {
    let fixture = world("wither_skull_kill_heals");
    let world = &fixture.world;
    let owner = pig(world, OWNER_POS);
    let target = pig(world, TARGET_POS);
    let owner_living = owner.as_living_entity().expect("pigs are living");
    owner_living.set_health(2.0);
    target
        .as_living_entity()
        .expect("pigs are living")
        .set_health(5.0);

    Arc::clone(&owned_skull(world, &owner)).on_hit_entity(&target, TARGET_POS);

    assert!((owner_living.get_health() - 7.0).abs() < f32::EPSILON);
}

#[test]
fn an_unowned_skull_hits_for_five_magic() {
    let fixture = world("wither_skull_unowned_hit");
    let world = &fixture.world;
    let target = pig(world, TARGET_POS);

    unowned_skull(world, OWNER_POS).on_hit_entity(&target, TARGET_POS);

    assert!((health(&target) - (PIG_HEALTH - 5.0)).abs() < f32::EPSILON);
}

#[test]
fn hard_difficulty_withers_for_forty_seconds() {
    let fixture = world("wither_skull_hard");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Hard);
    let owner = pig(world, OWNER_POS);
    let target = pig(world, TARGET_POS);

    owned_skull(world, &owner).on_hit_entity(&target, TARGET_POS);

    assert_eq!(wither(&target), Some((800, 1)));
}

#[test]
fn a_dangerous_skull_keeps_less_of_its_speed() {
    let fixture = world("wither_skull_inertia");
    let skull = unowned_skull(&fixture.world, OWNER_POS);
    assert!((skull.get_inertia() - 0.95).abs() < f32::EPSILON);

    skull.set_dangerous(true);

    assert!((skull.get_inertia() - 0.73).abs() < f32::EPSILON);
}

fn hit_in_place(skull: &Arc<WitherSkullEntity>, pos: BlockPos) {
    let location = pos.get_center();
    Arc::clone(skull).on_hit(&ProjectileHit::Block {
        location,
        hit: ClipHitResult {
            location,
            direction: Direction::Up,
            block_pos: pos,
            miss: false,
            inside: true,
            world_border_hit: false,
        },
    });
}

#[test]
fn only_a_dangerous_skull_blows_up_obsidian() {
    let fixture = world("wither_skull_obsidian");
    let world = &fixture.world;
    let plain_pos = BlockPos::new(3, 70, 3);
    let dangerous_pos = BlockPos::new(12, 70, 12);
    for pos in [plain_pos, dangerous_pos] {
        assert!(world.set_block(
            pos,
            vanilla_blocks::OBSIDIAN.default_state(),
            UpdateFlags::UPDATE_ALL,
        ));
    }
    let plain = unowned_skull(world, plain_pos.get_center());
    let dangerous = unowned_skull(world, dangerous_pos.get_center());
    dangerous.set_dangerous(true);

    hit_in_place(&plain, plain_pos);
    hit_in_place(&dangerous, dangerous_pos);

    assert_eq!(
        world.get_block_state(plain_pos).get_block(),
        &vanilla_blocks::OBSIDIAN
    );
    assert!(world.get_block_state(dangerous_pos).is_air());
    assert!(plain.is_removed());
}

#[test]
fn the_danger_survives_a_save() {
    let fixture = world("wither_skull_save");
    let skull = unowned_skull(&fixture.world, OWNER_POS);
    skull.set_dangerous(true);

    let mut nbt = NbtCompound::new();
    skull.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice())).expect("valid nbt");

    let loaded = unowned_skull(&fixture.world, OWNER_POS);
    loaded.load_additional((&borrowed).into());
    assert!(loaded.is_dangerous());
}

#[test]
fn skulls_shrug_off_damage() {
    let fixture = world("wither_skull_hurt");
    let world = &fixture.world;
    let skull = unowned_skull(world, OWNER_POS);
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);

    assert!(!Entity::hurt(skull.as_ref(), world, &source, 1.0));
    assert!(!skull.hurt_marked());
}
