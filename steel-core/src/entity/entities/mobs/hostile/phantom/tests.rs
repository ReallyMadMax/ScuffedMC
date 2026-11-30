use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{
    init_vanilla_registry, vanilla_attributes, vanilla_custom_stats, vanilla_entities,
    vanilla_world_clocks,
};
use steel_utils::ChunkPos;
use steel_utils::types::{Difficulty, GameType};

use super::goals::PhantomSweepAttackGoal;
use super::{AttackPhase, PhantomEntity};
use crate::behavior::init_behaviors;
use crate::entity::ai::goal::Goal as _;
use crate::entity::entities::{CatEntity, CowEntity};
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity, init_entities, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;
use crate::world::custom_spawner::PhantomSpawner;

const PHANTOM_POS: DVec3 = DVec3::new(8.5, 90.0, 8.5);
const MIDNIGHT: i64 = 18_000;

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    for x in -2..=2 {
        for z in -2..=2 {
            insert_ready_full_chunk(&fixture.world, ChunkPos::new(x, z));
        }
    }
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

fn phantom(world: &Arc<World>) -> Arc<PhantomEntity> {
    let phantom = Arc::new(PhantomEntity::new(
        &vanilla_entities::PHANTOM,
        next_entity_id(),
        PHANTOM_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PhantomEntity>::clone(&phantom))
        .expect("the phantom attaches to the loaded chunk");
    phantom
}

fn player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Insomniac", next_entity_id()).build();
    player.set_client_loaded(true);
    let _ = player.set_game_mode(GameType::Survival);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

#[test]
fn bigger_phantoms_are_wider_and_bite_harder() {
    let fixture = world("phantom_size");
    let phantom = phantom(&fixture.world);
    let small_width = phantom.base().dimensions().width;

    phantom.set_phantom_size(4);

    assert_eq!(phantom.phantom_size(), 4);
    assert!((phantom.base().dimensions().width - small_width * 1.6).abs() < 1.0e-4);
    let damage = phantom
        .attributes()
        .lock()
        .get_base_value(vanilla_attributes::ATTACK_DAMAGE);
    assert_eq!(damage, Some(10.0));

    phantom.set_phantom_size(100);
    assert_eq!(phantom.phantom_size(), 64, "sizes cap at 64");
}

#[test]
fn spawning_anchors_five_blocks_up_and_saving_keeps_it() {
    let fixture = world("phantom_anchor");
    let world = &fixture.world;
    let phantom = phantom(world);
    phantom.set_phantom_size(2);
    let difficulty = world.get_current_difficulty_at(phantom.block_position());

    let _ = phantom.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    assert_eq!(phantom.phantom_size(), 0);
    assert_eq!(
        phantom.anchor_point(),
        Some(phantom.block_position().above_n(5))
    );

    phantom.set_phantom_size(3);
    let mut nbt = NbtCompound::new();
    phantom.save_additional(&mut nbt);
    let loaded = PhantomEntity::new(
        &vanilla_entities::PHANTOM,
        next_entity_id(),
        PHANTOM_POS,
        Arc::downgrade(world),
    );
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());
    assert_eq!(loaded.phantom_size(), 3);
    assert_eq!(loaded.anchor_point(), phantom.anchor_point());
}

#[test]
fn the_move_control_flies_towards_the_move_target() {
    let fixture = world("phantom_move");
    let phantom = phantom(&fixture.world);
    phantom.set_move_target_point(PHANTOM_POS + DVec3::new(10.0, 0.0, 0.0));

    for _ in 0..20 {
        phantom.tick_move_control();
    }

    assert!(phantom.velocity().x > 0.0, "it heads for the target");
}

#[test]
fn a_swooping_phantom_bites_and_circles_again() {
    let fixture = world("phantom_swoop");
    let world = &fixture.world;
    let phantom = phantom(world);
    let cow: SharedEntity = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        PHANTOM_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&cow))
        .expect("the cow attaches");
    assert!(phantom.set_target(Some(&cow)));
    phantom.set_attack_phase(AttackPhase::Swoop);
    let entity: SharedEntity = Arc::<PhantomEntity>::clone(&phantom);

    let mut sweep = PhantomSweepAttackGoal::new();
    assert!(sweep.can_use(phantom.as_ref()));
    sweep.start(phantom.as_ref());
    sweep.tick(phantom.as_ref(), &entity);

    let cow = cow.as_living_entity().expect("cows are living");
    assert!(cow.get_health() < cow.get_max_health(), "the bite lands");
    assert_eq!(phantom.attack_phase(), AttackPhase::Circle);
}

#[test]
fn cats_scare_off_a_swooping_phantom() {
    let fixture = world("phantom_cat");
    let world = &fixture.world;
    let phantom = phantom(world);
    let player = player(world, PHANTOM_POS + DVec3::new(0.0, -20.0, 0.0));
    let player: SharedEntity = player;
    assert!(phantom.set_target(Some(&player)));
    phantom.set_attack_phase(AttackPhase::Swoop);
    let mut goal = PhantomSweepAttackGoal::new();
    assert!(goal.can_continue_to_use(phantom.as_ref()));

    let cat = Arc::new(CatEntity::new(
        &vanilla_entities::CAT,
        next_entity_id(),
        PHANTOM_POS + DVec3::new(0.0, -10.0, 0.0),
        Arc::downgrade(world),
    ));
    world.try_add_entity(cat).expect("the cat attaches");
    // The cat search runs once the phantom has lived past its last search tick.
    phantom.base().set_tick_count(1);

    assert!(
        !goal.can_continue_to_use(phantom.as_ref()),
        "a cat nearby ends the swoop"
    );
}

#[test]
fn sleepless_players_draw_phantoms_at_night() {
    let fixture = world("phantom_spawner");
    let world = &fixture.world;
    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, MIDNIGHT);
    let player = player(world, DVec3::new(8.5, 64.0, 8.5));
    player.award_custom_stat_with_count(&vanilla_custom_stats::TIME_SINCE_REST, 1_000_000_000);
    let mut spawner = PhantomSpawner::new();

    let mut found = false;
    for _ in 0..200 {
        spawner.reset_delay();
        spawner.tick_spawner(world, true);
        found = world
            .get_entities_in_aabb_matching(
                &steel_utils::WorldAabb::new(-32.0, 60.0, -32.0, 48.0, 120.0, 48.0),
                |entity| entity.entity_type() == &vanilla_entities::PHANTOM,
            )
            .iter()
            .any(|phantom| phantom.position().y >= 84.0);
        if found {
            break;
        }
    }

    assert!(found, "phantoms appear 20 to 34 blocks above the player");
}

#[test]
fn rested_players_draw_no_phantoms() {
    let fixture = world("phantom_spawner_rested");
    let world = &fixture.world;
    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, MIDNIGHT);
    let _player = player(world, DVec3::new(8.5, 64.0, 8.5));
    let mut spawner = PhantomSpawner::new();

    for _ in 0..200 {
        spawner.reset_delay();
        spawner.tick_spawner(world, true);
    }

    let phantoms = world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(-32.0, 60.0, -32.0, 48.0, 120.0, 48.0),
        |entity| entity.entity_type() == &vanilla_entities::PHANTOM,
    );
    assert!(phantoms.is_empty());
}
