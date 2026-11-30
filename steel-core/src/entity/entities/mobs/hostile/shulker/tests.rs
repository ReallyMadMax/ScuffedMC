use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::DyeColor;
use steel_registry::data_components::vanilla_components::SHULKER_COLOR;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    vanilla_attributes, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items,
    vanilla_mob_effects,
};
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Direction, Downcast as _, WorldAabb};

use super::{ATTACK_INTERVAL, ShulkerAttackGoal, ShulkerEntity};
use crate::bootstrap::init_globals;
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ArrowEntity, PigEntity, ShulkerBulletEntity};
use crate::entity::{Entity, LivingEntity, Mob as _, Projectile, SharedEntity, next_entity_id};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const FLOOR_Y: i32 = 63;
const SHULKER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const PIG_POS: DVec3 = DVec3::new(13.5, 64.0, 8.5);
const COVERED_ARMOR: f64 = 20.0;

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

fn shulker_at(world: &Arc<World>, position: DVec3) -> Arc<ShulkerEntity> {
    let shulker = Arc::new(ShulkerEntity::new(
        &vanilla_entities::SHULKER,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ShulkerEntity>::clone(&shulker))
        .expect("shulker should attach to the loaded chunk");
    shulker
}

fn pig(world: &Arc<World>) -> SharedEntity {
    let pig: SharedEntity = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        PIG_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&pig))
        .expect("pig should attach to the loaded chunk");
    pig
}

fn armor(shulker: &ShulkerEntity) -> f64 {
    shulker
        .attributes()
        .lock()
        .get_value(vanilla_attributes::ARMOR)
        .unwrap_or_default()
}

fn count_bullets(world: &World) -> usize {
    let area = WorldAabb::new(0.0, 60.0, 0.0, 16.0, 80.0, 16.0);
    world
        .get_entities_of_class_matching(&area, |entity| {
            entity.downcast_ref::<ShulkerBulletEntity>().is_some()
        })
        .len()
}

#[test]
fn positions_snap_to_block_centres() {
    let fixture = world("shulker_snap");
    let shulker = shulker_at(&fixture.world, DVec3::new(8.2, 64.4, 8.9));

    assert_eq!(shulker.position(), SHULKER_POS);
    shulker
        .try_set_position(DVec3::new(3.9, 64.6, 2.1))
        .expect("the shulker should move");
    assert_eq!(shulker.position(), DVec3::new(3.5, 65.0, 2.5));
}

#[test]
fn a_closed_shulker_is_armored_and_ignores_arrows() {
    let fixture = world("shulker_closed");
    let world = &fixture.world;
    let shulker = shulker_at(world, SHULKER_POS);
    shulker.set_raw_peek_amount(0);
    assert!((armor(&shulker) - COVERED_ARMOR).abs() < f64::EPSILON);

    let arrow: SharedEntity = Arc::new(ArrowEntity::new(
        &vanilla_entities::ARROW,
        next_entity_id(),
        SHULKER_POS,
        Arc::downgrade(world),
    ));
    let source = DamageSource::environment(&vanilla_damage_types::ARROW).with_direct_entity(arrow);
    let health = shulker.get_health();
    assert!(!shulker.hurt_server(world, &source, 4.0));
    assert!((shulker.get_health() - health).abs() < f32::EPSILON);

    shulker.set_raw_peek_amount(100);
    assert!(armor(&shulker).abs() < f64::EPSILON);
}

#[test]
fn peeking_grows_the_bounding_box_away_from_the_attach_face() {
    let fixture = world("shulker_peek_box");
    let shulker = shulker_at(&fixture.world, SHULKER_POS);
    shulker.set_no_ai(true);
    assert!((shulker.bounding_box().max_y() - 65.0).abs() < 1.0e-6);

    shulker.set_raw_peek_amount(100);
    for _ in 0..20 {
        Arc::<ShulkerEntity>::clone(&shulker).tick();
    }

    let bounds = shulker.bounding_box();
    assert!((bounds.min_y() - 64.0).abs() < 1.0e-6, "{bounds:?}");
    assert!((bounds.max_y() - 66.0).abs() < 1.0e-6, "{bounds:?}");
}

#[test]
fn a_shulker_that_loses_its_floor_reattaches_to_a_wall() {
    let fixture = world("shulker_reattach");
    let world = &fixture.world;
    assert!(world.set_block(
        BlockPos::new(9, 64, 8),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let shulker = shulker_at(world, SHULKER_POS);
    assert_eq!(shulker.attach_face(), Direction::Down);

    assert!(world.set_block(
        BlockPos::new(8, FLOOR_Y, 8),
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    Arc::<ShulkerEntity>::clone(&shulker).tick();

    assert_eq!(shulker.attach_face(), Direction::East);
    assert_eq!(shulker.position(), SHULKER_POS);
}

#[test]
fn the_attack_goal_opens_up_and_fires_bullets_at_its_target() {
    let fixture = world("shulker_attack");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let shulker = shulker_at(world, SHULKER_POS);
    let target = pig(world);
    let _ = shulker.set_target(Some(&target));
    let entity: SharedEntity = Arc::<ShulkerEntity>::clone(&shulker);

    let mut goal = ShulkerAttackGoal::new();
    assert!(goal.can_use(shulker.as_ref()));
    goal.start(shulker.as_ref());
    assert_eq!(shulker.raw_peek_amount(), 100);
    for _ in 0..ATTACK_INTERVAL {
        goal.tick(shulker.as_ref(), &entity);
    }

    assert_eq!(count_bullets(world), 1);
    goal.stop(shulker.as_ref());
    assert_eq!(shulker.raw_peek_amount(), 0);
}

#[test]
fn attach_face_peek_and_colour_survive_a_save() {
    let fixture = world("shulker_save");
    let world = &fixture.world;
    let shulker = shulker_at(world, SHULKER_POS);
    shulker.set_attach_face(Direction::East);
    shulker.set_raw_peek_amount(30);
    shulker.set_color(Some(DyeColor::Red));

    let mut nbt = NbtCompound::new();
    shulker.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice())).expect("valid nbt");

    let loaded = shulker_at(world, DVec3::new(4.5, 64.0, 4.5));
    loaded.load_additional((&borrowed).into());
    assert_eq!(loaded.attach_face(), Direction::East);
    assert_eq!(loaded.raw_peek_amount(), 30);
    assert_eq!(loaded.color(), Some(DyeColor::Red));
}

#[test]
fn a_coloured_spawn_egg_colours_the_shulker() {
    let fixture = world("shulker_egg");
    let shulker = shulker_at(&fixture.world, SHULKER_POS);
    assert_eq!(shulker.color(), None);

    let mut egg = ItemStack::new(&vanilla_items::SHULKER_SPAWN_EGG);
    egg.set(SHULKER_COLOR, DyeColor::Lime);
    shulker.apply_implicit_item_components(&egg);
    assert_eq!(shulker.color(), Some(DyeColor::Lime));
}

#[test]
fn a_bullet_heads_along_the_axis_towards_its_target() {
    let fixture = world("shulker_bullet_dir");
    let world = &fixture.world;
    let shulker = shulker_at(world, SHULKER_POS);
    let owner: SharedEntity = Arc::<ShulkerEntity>::clone(&shulker);
    let target = pig(world);

    let bullet =
        ShulkerBulletEntity::from_shooter(world, &owner, &target, Some(Direction::Down.axis()));
    assert_eq!(bullet.move_direction(), Some(Direction::East));
    assert!(bullet.no_physics());
}

#[test]
fn a_bullet_hurts_and_levitates_what_it_hits() {
    let fixture = world("shulker_bullet_hit");
    let world = &fixture.world;
    let shulker = shulker_at(world, SHULKER_POS);
    let owner: SharedEntity = Arc::<ShulkerEntity>::clone(&shulker);
    let target = pig(world);
    let bullet = Arc::new(ShulkerBulletEntity::from_shooter(
        world, &owner, &target, None,
    ));

    Projectile::on_hit_entity(Arc::clone(&bullet), &target, PIG_POS);

    let living = target.as_living_entity().expect("pigs are living");
    assert!(living.has_mob_effect(vanilla_mob_effects::LEVITATION));
    assert!((living.get_health() - 6.0).abs() < f32::EPSILON);
}

#[test]
fn hurting_a_bullet_destroys_it() {
    let fixture = world("shulker_bullet_hurt");
    let world = &fixture.world;
    let shulker = shulker_at(world, SHULKER_POS);
    let owner: SharedEntity = Arc::<ShulkerEntity>::clone(&shulker);
    let target = pig(world);
    let bullet = Arc::new(ShulkerBulletEntity::from_shooter(
        world, &owner, &target, None,
    ));
    world
        .try_add_entity(Arc::<ShulkerBulletEntity>::clone(&bullet))
        .expect("bullet should attach");

    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);
    assert!(Entity::hurt(bullet.as_ref(), world, &source, 1.0));
    assert!(bullet.is_removed());
}
