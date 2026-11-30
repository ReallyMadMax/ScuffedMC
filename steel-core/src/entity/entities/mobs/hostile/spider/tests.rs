use std::sync::Arc;

use glam::DVec3;
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_mob_effects,
    vanilla_world_clocks,
};
use steel_utils::types::{Difficulty, GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::{CaveSpiderEntity, SpiderEntity, spider_effect};
use crate::behavior::init_behaviors;
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::entities::CowEntity;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, MobEffectInstance, PathfinderMob, SharedEntity,
    SpawnGroupData, SpiderEffectsGroupData, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const SPIDER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const MIDNIGHT: i64 = 18_000;

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

fn new_spider(world: &Arc<World>) -> Arc<SpiderEntity> {
    Arc::new(SpiderEntity::new(
        &vanilla_entities::SPIDER,
        next_entity_id(),
        SPIDER_POS,
        Arc::downgrade(world),
    ))
}

fn spider(world: &Arc<World>) -> Arc<SpiderEntity> {
    let spider = new_spider(world);
    world
        .try_add_entity(Arc::<SpiderEntity>::clone(&spider))
        .expect("the spider attaches to the loaded chunk");
    spider
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Prey", next_entity_id()).build();
    player.set_client_loaded(true);
    player.set_game_mode(GameType::Survival);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

#[test]
fn climbing_follows_bumping_into_a_wall() {
    let fixture = world("spider_climbing");
    let spider = spider(&fixture.world);
    assert!(!spider.on_climbable());

    spider.set_climbing(true);
    assert!(spider.is_climbing());
    assert!(spider.on_climbable(), "a climbing spider is on a climbable");

    spider.update_climbing();
    assert!(!spider.is_climbing(), "no wall, no climbing");
}

#[test]
fn cobwebs_do_not_slow_spiders() {
    let fixture = world("spider_cobweb");
    let spider = spider(&fixture.world);

    spider.make_stuck_in_block(
        vanilla_blocks::COBWEB.default_state(),
        DVec3::new(0.25, 0.05, 0.25),
    );
    assert_eq!(
        spider
            .base()
            .consume_stuck_speed_multiplier(DVec3::ONE, true),
        DVec3::ONE
    );

    spider.make_stuck_in_block(
        vanilla_blocks::SWEET_BERRY_BUSH.default_state(),
        DVec3::new(0.8, 0.75, 0.8),
    );
    assert_ne!(
        spider
            .base()
            .consume_stuck_speed_multiplier(DVec3::ONE, true),
        DVec3::ONE,
        "other sticky blocks still slow it"
    );
}

#[test]
fn spiders_shrug_off_poison() {
    let fixture = world("spider_poison");
    let spider = spider(&fixture.world);

    assert!(!spider.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::POISON,
        200,
        0
    )));
    assert!(spider.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::SPEED,
        200,
        0
    )));
}

#[test]
fn spawn_effects_come_from_a_five_way_roll() {
    assert_eq!(spider_effect(0).key, vanilla_mob_effects::SPEED.key);
    assert_eq!(spider_effect(1).key, vanilla_mob_effects::SPEED.key);
    assert_eq!(spider_effect(2).key, vanilla_mob_effects::STRENGTH.key);
    assert_eq!(spider_effect(3).key, vanilla_mob_effects::REGENERATION.key);
    assert_eq!(spider_effect(4).key, vanilla_mob_effects::INVISIBILITY.key);
}

#[test]
fn a_group_effect_lasts_forever() {
    let fixture = world("spider_group_effect");
    let world = &fixture.world;
    let spider = spider(world);
    let difficulty = world.get_current_difficulty_at(spider.block_position());

    let group = spider.finalize_spawn(
        world,
        difficulty,
        EntitySpawnReason::Natural,
        Some(SpawnGroupData::SpiderEffects(SpiderEffectsGroupData {
            effect: Some(vanilla_mob_effects::STRENGTH),
        })),
    );

    assert!(matches!(group, Some(SpawnGroupData::SpiderEffects(_))));
    let effect = spider
        .mob_effect(vanilla_mob_effects::STRENGTH)
        .expect("the group's effect");
    assert!(effect.is_infinite_duration());
}

#[test]
fn a_skeleton_jockey_mounts_once_the_spider_is_added() {
    let fixture = world("spider_jockey");
    let world = &fixture.world;
    let spider = new_spider(world);
    let difficulty = world.get_current_difficulty_at(spider.block_position());

    spider.spawn_skeleton_jockey(world, difficulty, EntitySpawnReason::Natural);
    let spider_entity: SharedEntity = Arc::<SpiderEntity>::clone(&spider);
    world
        .try_add_fresh_entity_with_passengers(spider_entity)
        .expect("the spider and its rider are added");

    let passengers = spider.passengers();
    let [rider] = passengers.as_slice() else {
        panic!("one rider, found {}", passengers.len());
    };
    assert_eq!(rider.entity_type(), &vanilla_entities::SKELETON);
    assert!(
        world.get_entity_by_id(rider.id()).is_some(),
        "the rider is in the world"
    );
}

#[test]
fn a_wall_climber_heads_straight_for_its_target_once_the_path_ends() {
    let fixture = world("spider_climber_navigation");
    let world = &fixture.world;
    let spider = spider(world);
    assert!(spider.mob_base().navigation().lock().is_wall_climber());
    // A pillar the spider cannot walk up.
    for y in 64..68 {
        assert!(world.set_block(
            BlockPos::new(12, y, 8),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_CLIENTS
        ));
    }
    let target = DVec3::new(12.5, 68.0, 8.5);

    let _ = spider.move_to_pos(target, 1.0);
    spider.mob_base().navigation().lock().stop();
    spider.tick_path_navigation();

    let controls = spider.mob_base().controls().lock();
    assert_eq!(
        controls.move_control.operation(),
        MoveControlOperation::MoveTo
    );
    assert_eq!(
        controls.move_control.wanted_position(),
        DVec3::new(12.0, 68.0, 8.0),
        "straight at the target block"
    );
}

#[test]
fn spiders_only_pick_targets_in_the_dark() {
    let fixture = world("spider_targets");
    let world = &fixture.world;
    let spider = spider(world);
    let entity: SharedEntity = Arc::<SpiderEntity>::clone(&spider);
    let _player = spawn_player(world, SPIDER_POS + DVec3::new(3.0, 0.0, 0.0));
    let tick_targets = || {
        for _ in 0..100 {
            spider
                .mob_base()
                .target_selector()
                .lock()
                .tick(spider.as_ref(), &entity);
        }
    };

    assert!(spider.get_light_level_dependent_magic_value() >= 0.5);
    tick_targets();
    assert!(spider.target().is_none(), "daylight keeps a spider calm");

    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, MIDNIGHT);
    assert!(spider.get_light_level_dependent_magic_value() < 0.5);
    tick_targets();
    assert!(
        spider
            .target()
            .is_some_and(|target| target.as_player().is_some())
    );
}

fn cave_spider(world: &Arc<World>) -> Arc<CaveSpiderEntity> {
    let cave_spider = Arc::new(CaveSpiderEntity::new(
        &vanilla_entities::CAVE_SPIDER,
        next_entity_id(),
        SPIDER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CaveSpiderEntity>::clone(&cave_spider))
        .expect("the cave spider attaches to the loaded chunk");
    cave_spider
}

#[test]
fn cave_spider_bites_poison_longer_on_harder_difficulties() {
    for (difficulty, poison_ticks) in [
        (Difficulty::Easy, None),
        (Difficulty::Normal, Some(140)),
        (Difficulty::Hard, Some(300)),
    ] {
        let fixture = world("cave_spider_bite");
        let world = &fixture.world;
        world.set_difficulty(difficulty);
        let cave_spider = cave_spider(world);
        let entity: SharedEntity = Arc::<CaveSpiderEntity>::clone(&cave_spider);
        let victim = CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            SPIDER_POS + DVec3::X,
            Arc::downgrade(world),
        );
        let victim: SharedEntity = Arc::new(victim);
        world
            .try_add_entity(Arc::clone(&victim))
            .expect("the cow attaches");
        assert!(cave_spider.do_hurt_target(&entity, world, &victim));
        let poison = victim
            .as_living_entity()
            .expect("cows are living")
            .mob_effect(vanilla_mob_effects::POISON)
            .map(|effect| effect.duration());
        assert_eq!(poison, poison_ticks, "{difficulty:?}");
    }
}

#[test]
fn cave_spiders_spawn_plain_and_climb() {
    let fixture = world("cave_spider_spawn");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Hard);
    let cave_spider = cave_spider(world);
    let difficulty = world.get_current_difficulty_at(cave_spider.block_position());

    for _ in 0..200 {
        let group = cave_spider.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
        assert!(group.is_none(), "no spider effects group");
    }

    assert!(cave_spider.active_mob_effects().is_empty());
    assert!(
        cave_spider.base().take_spawn_passengers().is_empty(),
        "no jockey"
    );
    assert!(cave_spider.mob_base().navigation().lock().is_wall_climber());
    cave_spider.set_climbing(true);
    assert!(cave_spider.on_climbable());
}
