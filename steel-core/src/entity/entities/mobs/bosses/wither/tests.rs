use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{
    vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::WitherBossEntity;
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{
    ArrowEntity, ItemEntity, PigEntity, SkeletonEntity, WitherSkullEntity,
};
use crate::entity::{
    Entity, LivingEntity, Mob as _, MobEffectInstance, Projectile as _, RangedAttackMob as _,
    SharedEntity, next_entity_id, reserve_entity_ids,
};
use crate::player::ResetReason;
use crate::test_support::{
    TestPlayerBuilder, TestWorld, dropped_items, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const WITHER_POS: DVec3 = DVec3::new(8.5, 70.0, 8.5);
const PIG_POS: DVec3 = DVec3::new(14.5, 70.0, 8.5);
const MAX_HEALTH: f32 = 300.0;
const CHARGE_TICKS: i32 = 220;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn wither(world: &Arc<World>) -> Arc<WitherBossEntity> {
    let wither = Arc::new(WitherBossEntity::new(
        &vanilla_entities::WITHER,
        reserve_entity_ids(1).first(),
        WITHER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WitherBossEntity>::clone(&wither))
        .expect("wither should attach to the loaded chunk");
    wither
}

fn shared(wither: &Arc<WitherBossEntity>) -> SharedEntity {
    Arc::<WitherBossEntity>::clone(wither)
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

fn place(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

fn generic() -> DamageSource {
    DamageSource::environment(&vanilla_damage_types::GENERIC)
}

#[test]
fn a_built_wither_charges_up_from_a_third_of_its_health() {
    let fixture = world("wither_make_invulnerable");
    let wither = wither(&fixture.world);

    wither.make_invulnerable();

    assert_eq!(wither.invulnerable_ticks(), CHARGE_TICKS);
    assert!((wither.get_health() - MAX_HEALTH / 3.0).abs() < f32::EPSILON);
    assert!(wither.boss_bar_progress().abs() < f32::EPSILON);
}

#[test]
fn the_charge_heals_and_fills_the_bar() {
    let fixture = world("wither_charge_heals");
    let wither = wither(&fixture.world);
    wither.make_invulnerable();

    wither.custom_server_ai_step(&shared(&wither));

    assert_eq!(wither.invulnerable_ticks(), CHARGE_TICKS - 1);
    assert!((wither.get_health() - (MAX_HEALTH / 3.0 + 10.0)).abs() < f32::EPSILON);
    let progress = 1.0 - (CHARGE_TICKS - 1) as f32 / CHARGE_TICKS as f32;
    assert!((wither.boss_bar_progress() - progress).abs() < f32::EPSILON);
}

#[test]
fn the_charge_ends_in_an_explosion() {
    let fixture = world("wither_charge_explodes");
    let world = &fixture.world;
    let wither = wither(world);
    let eyes = BlockPos::containing(WITHER_POS.x, wither.get_eye_y(), WITHER_POS.z);
    place(world, eyes, &vanilla_blocks::STONE);
    wither.set_invulnerable_ticks(1);

    wither.custom_server_ai_step(&shared(&wither));

    assert_eq!(wither.invulnerable_ticks(), 0);
    assert!(world.get_block_state(eyes).is_air());
}

#[test]
fn a_charging_wither_only_takes_damage_that_bypasses_invulnerability() {
    let fixture = world("wither_charge_invulnerable");
    let world = &fixture.world;
    let wither = wither(world);
    wither.make_invulnerable();

    assert!(!Entity::hurt(wither.as_ref(), world, &generic(), 10.0));
    let void = DamageSource::environment(&vanilla_damage_types::OUT_OF_WORLD);
    assert!(Entity::hurt(wither.as_ref(), world, &void, 10.0));
}

#[test]
fn drowning_does_not_hurt_a_wither() {
    let fixture = world("wither_drown");
    let world = &fixture.world;
    let wither = wither(world);
    let drown = DamageSource::environment(&vanilla_damage_types::DROWN);

    assert!(!Entity::hurt(wither.as_ref(), world, &drown, 10.0));
    assert!((wither.get_health() - MAX_HEALTH).abs() < f32::EPSILON);
}

fn arrow_hit(world: &Arc<World>) -> DamageSource {
    let arrow: SharedEntity = Arc::new(ArrowEntity::new(
        &vanilla_entities::ARROW,
        next_entity_id(),
        PIG_POS,
        Arc::downgrade(world),
    ));
    DamageSource::environment(&vanilla_damage_types::ARROW).with_direct_entity(arrow)
}

#[test]
fn a_powered_wither_deflects_arrows() {
    let fixture = world("wither_powered_arrows");
    let world = &fixture.world;
    let unpowered = wither(world);
    unpowered.set_health(MAX_HEALTH / 2.0 + 1.0);
    let powered = self::wither(world);
    powered.set_health(MAX_HEALTH / 2.0);

    assert!(!unpowered.is_powered());
    assert!(powered.is_powered());
    assert!(Entity::hurt(
        unpowered.as_ref(),
        world,
        &arrow_hit(world),
        5.0
    ));
    assert!(!Entity::hurt(
        powered.as_ref(),
        world,
        &arrow_hit(world),
        5.0
    ));
}

#[test]
fn wither_friends_cannot_hurt_it() {
    let fixture = world("wither_friends");
    let world = &fixture.world;
    let wither = wither(world);
    let skeleton: SharedEntity = Arc::new(SkeletonEntity::new(
        &vanilla_entities::SKELETON,
        next_entity_id(),
        PIG_POS,
        Arc::downgrade(world),
    ));
    let source =
        DamageSource::environment(&vanilla_damage_types::MOB_ATTACK).with_causing_entity(skeleton);

    assert!(!Entity::hurt(wither.as_ref(), world, &source, 5.0));
}

#[test]
fn getting_hurt_breaks_the_blocks_around_it_a_second_later() {
    let fixture = world("wither_breaks_blocks");
    let world = &fixture.world;
    let wither = wither(world);
    let stone = BlockPos::new(8, 71, 8);
    let bedrock = BlockPos::new(9, 71, 8);
    place(world, stone, &vanilla_blocks::STONE);
    place(world, bedrock, &vanilla_blocks::BEDROCK);
    assert!(Entity::hurt(wither.as_ref(), world, &generic(), 1.0));
    let entity = shared(&wither);

    for _ in 0..19 {
        wither.custom_server_ai_step(&entity);
    }
    assert!(!world.get_block_state(stone).is_air());
    wither.custom_server_ai_step(&entity);

    assert!(world.get_block_state(stone).is_air());
    assert_eq!(
        world.get_block_state(bedrock).get_block(),
        &vanilla_blocks::BEDROCK
    );
}

#[test]
fn after_the_charge_the_bar_shows_its_health() {
    let fixture = world("wither_bar_health");
    let wither = wither(&fixture.world);
    wither.set_health(MAX_HEALTH / 2.0);

    wither.custom_server_ai_step(&shared(&wither));

    assert!((wither.boss_bar_progress() - 0.5).abs() < 0.01);
}

#[test]
fn a_wither_takes_no_effects() {
    let fixture = world("wither_no_effects");
    let wither = wither(&fixture.world);

    let added = wither.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::REGENERATION,
        100,
        0,
    ));

    assert!(!added);
    assert!(!wither.has_mob_effect(vanilla_mob_effects::REGENERATION));
}

#[test]
fn a_dead_wither_leaves_a_lasting_nether_star() {
    let fixture = world("wither_nether_star");
    let world = &fixture.world;
    let wither = wither(world);

    wither.drop_custom_death_loot(&generic(), false);

    let star = dropped_items(world, WITHER_POS)
        .into_iter()
        .find_map(|item| {
            item.downcast_ref::<ItemEntity>()
                .filter(|item| item.get_item().is(&vanilla_items::NETHER_STAR))
                .map(ItemEntity::get_age)
        });
    assert_eq!(star, Some(-6000));
}

#[test]
fn the_middle_head_fires_a_skull_at_its_target() {
    let fixture = world("wither_fires_skull");
    let world = &fixture.world;
    let wither = wither(world);
    let target = pig(world, PIG_POS);

    wither.perform_ranged_attack(&shared(&wither), &target, 1.0);

    let skulls = world
        .get_entities_in_aabb_matching(&WorldAabb::of_size(WITHER_POS, 8.0, 8.0, 8.0), |entity| {
            entity.entity_type() == &vanilla_entities::WITHER_SKULL
        });
    let skull = skulls
        .first()
        .and_then(|skull| skull.downcast_ref::<WitherSkullEntity>())
        .expect("a skull was fired");
    assert_eq!(skull.position(), WITHER_POS + DVec3::new(0.0, 3.0, 0.0));
    assert_eq!(skull.get_owner().map(|owner| owner.id()), Some(wither.id()));
    assert!(skull.velocity().x > 0.0);
}

#[test]
fn the_side_heads_pick_targets_nearby() {
    let fixture = world("wither_side_heads");
    let world = &fixture.world;
    let wither = wither(world);
    let target = pig(world, PIG_POS);

    wither.custom_server_ai_step(&shared(&wither));

    assert_eq!(wither.alternative_target(1), target.id());
    assert_eq!(wither.alternative_target(2), target.id());
}

#[test]
fn what_a_wither_kills_leaves_a_wither_rose() {
    let fixture = world("wither_rose_drop");
    let world = &fixture.world;
    let wither = wither(world);
    let rose_pos = BlockPos::new(12, 65, 12);
    place(world, rose_pos.below(), &vanilla_blocks::GRASS_BLOCK);
    let victim = pig(world, rose_pos.get_bottom_center());
    let source = DamageSource::environment(&vanilla_damage_types::MOB_ATTACK)
        .with_causing_entity(shared(&wither));

    assert!(victim.hurt(world, &source, 100.0));

    assert_eq!(
        world.get_block_state(rose_pos).get_block(),
        &vanilla_blocks::WITHER_ROSE
    );
}

#[test]
fn the_charge_survives_a_save() {
    let fixture = world("wither_save");
    let wither = wither(&fixture.world);
    wither.set_invulnerable_ticks(120);

    let mut nbt = NbtCompound::new();
    wither.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice())).expect("valid nbt");

    let loaded = self::wither(&fixture.world);
    loaded.load_additional((&borrowed).into());
    assert_eq!(loaded.invulnerable_ticks(), 120);
}

#[test]
fn players_who_see_the_wither_see_its_bar() {
    let fixture = world("wither_bar_viewers");
    let world = &fixture.world;
    let wither = wither(world);
    let player = TestPlayerBuilder::new(Arc::clone(world), "Witness", next_entity_id()).build();
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));

    wither.start_seen_by_player(&player);
    assert_eq!(wither.boss_bar_viewers(), 1);

    wither.stop_seen_by_player(&player);
    assert_eq!(wither.boss_bar_viewers(), 0);
}
