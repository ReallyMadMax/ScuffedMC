use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_damage_types, vanilla_entities, vanilla_items,
    vanilla_mob_effects,
};
use steel_utils::ChunkPos;
use steel_utils::Downcast as _;
use steel_utils::types::{Difficulty, InteractionHand};

use super::CreeperEntity;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{
    AreaEffectCloudEntity, CowEntity, GoatEntity, ItemEntity, LightningBoltEntity, SkeletonEntity,
};
use crate::entity::{
    Entity, LivingEntity, Mob, MobEffectInstance, SharedEntity, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const CREEPER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

fn creeper(world: &Arc<World>) -> Arc<CreeperEntity> {
    let creeper = Arc::new(CreeperEntity::new(
        &vanilla_entities::CREEPER,
        next_entity_id(),
        CREEPER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CreeperEntity>::clone(&creeper))
        .expect("the creeper attaches to the loaded chunk");
    creeper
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
        .expect("the cow attaches to the loaded chunk");
    cow
}

fn spawn_player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Igniter", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(CREEPER_POS + DVec3::Z).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn tick_goals(creeper: &Arc<CreeperEntity>) {
    let entity: SharedEntity = Arc::<CreeperEntity>::clone(creeper);
    creeper
        .mob_base()
        .goal_selector()
        .lock()
        .tick(creeper.as_ref(), &entity);
}

#[test]
fn a_creeper_next_to_its_target_swells_for_thirty_ticks_then_explodes() {
    let fixture = world("creeper_explodes");
    let world = &fixture.world;
    let creeper = creeper(world);
    let target = cow(world, CREEPER_POS + DVec3::new(2.0, 0.0, 0.0));
    assert!(creeper.set_target(Some(&target)));

    for tick in 0..29 {
        tick_goals(&creeper);
        creeper.tick_swell();
        assert!(!creeper.is_removed(), "still swelling at tick {tick}");
    }
    assert_eq!(creeper.swell_dir(), 1);
    tick_goals(&creeper);
    creeper.tick_swell();

    assert!(creeper.is_removed(), "the creeper blew itself up");
    let cow = target.as_living_entity().expect("cows are living");
    assert!(
        cow.get_health() < cow.get_max_health(),
        "the blast hurt the cow"
    );
}

#[test]
fn a_target_out_of_reach_lets_the_creeper_calm_down() {
    let fixture = world("creeper_calms");
    let world = &fixture.world;
    let creeper = creeper(world);
    let target = cow(world, CREEPER_POS + DVec3::new(2.0, 0.0, 0.0));
    assert!(creeper.set_target(Some(&target)));
    for _ in 0..5 {
        tick_goals(&creeper);
        creeper.tick_swell();
    }
    assert_eq!(creeper.swell(), 5);

    assert!(
        target
            .try_set_position(CREEPER_POS + DVec3::new(7.0, 0.0, 7.0))
            .is_ok()
    );
    tick_goals(&creeper);
    creeper.tick_swell();

    assert_eq!(
        creeper.swell_dir(),
        -1,
        "beyond seven blocks the fuse backs off"
    );
    assert_eq!(creeper.swell(), 4);
}

#[test]
fn flint_and_steel_ignites_a_creeper_whose_fuse_then_runs_out() {
    let fixture = world("creeper_flint");
    let world = &fixture.world;
    let creeper = creeper(world);
    let player = spawn_player(world);
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::FLINT_AND_STEEL),
    );

    assert_eq!(
        creeper.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert!(creeper.is_ignited());
    assert_eq!(
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .get_damage_value(),
        1,
        "the flint and steel wears"
    );
    for _ in 0..30 {
        creeper.tick_swell();
    }
    assert!(creeper.is_removed());
}

#[test]
fn fire_charges_are_used_up_igniting_a_creeper() {
    let fixture = world("creeper_fire_charge");
    let world = &fixture.world;
    let creeper = creeper(world);
    let player = spawn_player(world);
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::with_count(&vanilla_items::FIRE_CHARGE, 2),
    );

    let _ = creeper.mob_interact(&player, InteractionHand::MainHand);

    assert!(creeper.is_ignited());
    assert_eq!(
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .count(),
        1
    );
}

#[test]
fn lightning_charges_a_creeper() {
    let fixture = world("creeper_lightning");
    let world = &fixture.world;
    let creeper = creeper(world);
    let bolt = LightningBoltEntity::new(
        &vanilla_entities::LIGHTNING_BOLT,
        next_entity_id(),
        CREEPER_POS,
        Arc::downgrade(world),
    );

    creeper.thunder_hit(world, &bolt);

    assert!(creeper.is_powered());
}

#[test]
fn creeper_state_survives_saving() {
    let fixture = world("creeper_save");
    let saved = creeper(&fixture.world);
    saved.set_powered(true);
    saved.ignite();
    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);
    assert_eq!(nbt.short("Fuse"), Some(30));
    assert_eq!(nbt.byte("ExplosionRadius"), Some(3));

    let loaded = creeper(&fixture.world);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());

    assert!(loaded.is_powered());
    assert!(loaded.is_ignited());
}

#[test]
fn creepers_never_target_goats() {
    let fixture = world("creeper_goat");
    let world = &fixture.world;
    let creeper = creeper(world);
    let goat: SharedEntity = Arc::new(GoatEntity::new(
        &vanilla_entities::GOAT,
        next_entity_id(),
        CREEPER_POS + DVec3::X,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&goat))
        .expect("the goat attaches");

    let _ = creeper.set_target(Some(&goat));

    assert!(creeper.target().is_none());
}

#[test]
fn a_fall_primes_the_fuse_but_never_sets_it_off() {
    let fixture = world("creeper_fall");
    let creeper = creeper(&fixture.world);

    let _ = Arc::clone(&creeper).cause_fall_damage(
        8.0,
        1.0,
        &DamageSource::environment(&vanilla_damage_types::FALL),
    );
    assert_eq!(creeper.swell(), 12);

    let _ = Arc::clone(&creeper).cause_fall_damage(
        10.0,
        1.0,
        &DamageSource::environment(&vanilla_damage_types::FALL),
    );
    assert_eq!(creeper.swell(), 25, "capped five short of the fuse");
}

#[test]
fn an_exploding_creeper_leaves_a_cloud_of_its_effects() {
    let fixture = world("creeper_cloud");
    let world = &fixture.world;
    let creeper = creeper(world);
    assert!(creeper.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::SPEED,
        600,
        0
    )));
    creeper.ignite();

    for _ in 0..30 {
        creeper.tick_swell();
    }

    let clouds = world
        .get_entities_in_aabb_matching(&creeper.bounding_box().inflate(4.0), |entity| {
            entity.entity_type() == &vanilla_entities::AREA_EFFECT_CLOUD
        });
    let [cloud] = clouds.as_slice() else {
        panic!("one cloud, found {}", clouds.len());
    };
    let cloud = cloud
        .downcast_ref::<AreaEffectCloudEntity>()
        .expect("an area effect cloud");
    assert!((cloud.radius() - 2.5).abs() < f32::EPSILON);
    assert_eq!(cloud.duration(), 300);
}

#[test]
fn creepers_hit_for_nothing() {
    let fixture = world("creeper_melee");
    let world = &fixture.world;
    let creeper = creeper(world);
    let creeper_entity: SharedEntity = Arc::<CreeperEntity>::clone(&creeper);
    let target = cow(world, CREEPER_POS + DVec3::X);

    assert!(creeper.do_hurt_target(&creeper_entity, world, &target));
    let cow = target.as_living_entity().expect("cows are living");
    assert!((cow.get_health() - cow.get_max_health()).abs() < f32::EPSILON);
}

#[test]
fn a_charged_creeper_takes_one_head_from_what_it_kills() {
    let fixture = world("creeper_heads");
    let world = &fixture.world;
    let creeper = creeper(world);
    creeper.set_powered(true);
    let creeper_entity: SharedEntity = Arc::<CreeperEntity>::clone(&creeper);
    let source = DamageSource::explosion(Some(Arc::clone(&creeper_entity)), Some(creeper_entity));
    let skeleton = || {
        let skeleton = Arc::new(SkeletonEntity::new(
            &vanilla_entities::SKELETON,
            next_entity_id(),
            CREEPER_POS + DVec3::X,
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<SkeletonEntity>::clone(&skeleton))
            .expect("the skeleton attaches");
        skeleton
    };
    let heads = || {
        world
            .get_entities_in_aabb_matching(&creeper.bounding_box().inflate(4.0), |entity| {
                entity
                    .downcast_ref::<ItemEntity>()
                    .is_some_and(|item| item.get_item().is(&vanilla_items::SKELETON_SKULL))
            })
            .len()
    };

    assert!(creeper.killed_entity(world, skeleton().as_ref(), &source));
    assert_eq!(heads(), 1, "the victim drops its head");
    assert!(creeper.killed_entity(world, skeleton().as_ref(), &source));
    assert_eq!(heads(), 1, "only the first victim");
}
