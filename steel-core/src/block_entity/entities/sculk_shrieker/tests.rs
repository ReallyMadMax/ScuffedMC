use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_game_events, vanilla_mob_effects};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::SculkShriekerBlockEntity;
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::SculkShriekerBlock;
use crate::block_entity::BlockEntity as _;
use crate::block_entity::entities::SculkSensorBlockEntity;
use crate::bootstrap::init_globals;
use crate::entity::entities::SnowballEntity;
use crate::entity::projectile::Projectile as _;
use crate::entity::warden::WardenSpawnTracker;
use crate::entity::{Entity, LivingEntity as _, RemovalReason, SharedEntity, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;
use crate::world::game_event::GameEventContext;

const SHRIEKER_POS: BlockPos = BlockPos::new(8, 64, 12);
/// Four blocks from the shrieker, within its listener range.
const SENSOR_POS: BlockPos = BlockPos::new(8, 64, 8);
/// Vanilla `WardenSpawnTracker.WARNING_LEVEL_INCREASE_COOLDOWN`.
const WARNING_COOLDOWN_TICKS: i32 = 200;
/// Ticks that are enough for any vibration in these tests to arrive.
const SETTLE_TICKS: i32 = 20;

/// A shrieker in the middle of a 3x3 square of block-ticking chunks.
fn shrieker_world(name: &'static str, can_summon: bool) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            insert_ready_full_chunk(world, ChunkPos::new(x, z));
        }
    }
    let state = vanilla_blocks::SCULK_SHRIEKER
        .default_state()
        .set_value(SculkShriekerBlock::CAN_SUMMON, can_summon);
    assert!(world.set_block(SHRIEKER_POS, state, UpdateFlags::UPDATE_ALL));
    fixture
}

fn with_shrieker<R>(world: &World, f: impl FnOnce(&SculkShriekerBlockEntity) -> R) -> R {
    let Some(block_entity) = world.get_block_entity(SHRIEKER_POS) else {
        panic!("sculk shrieker has its block entity");
    };
    let Some(shrieker) = block_entity.downcast_ref::<SculkShriekerBlockEntity>() else {
        panic!("sculk shrieker block entity has the shrieker type");
    };
    f(shrieker)
}

fn shrieking(world: &World) -> bool {
    world
        .get_block_state(SHRIEKER_POS)
        .get_value(SculkShriekerBlock::SHRIEKING)
}

fn warning_level(player: &Player) -> i32 {
    player.warden_spawn_tracker().lock().get_warning_level()
}

/// A survival player standing at `pos`, in the world.
fn player_at(world: &Arc<World>, name: &str, pos: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    assert!(player.try_set_position(pos).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

/// Ends the current shriek the way its scheduled block tick does.
fn end_shriek(world: &Arc<World>) {
    let state = world.get_block_state(SHRIEKER_POS);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .tick(state, world, SHRIEKER_POS);
}

#[test]
fn shrieking_raises_the_warning_level_once_per_cooldown_and_darkens_on_response() {
    let fixture = shrieker_world("sculk_shrieker_warning", true);
    let world = &fixture.world;
    let player = player_at(world, "Warned", DVec3::new(8.5, 64.0, 10.5));

    with_shrieker(world, |shrieker| shrieker.try_shriek(world, Some(&player)));
    assert!(shrieking(world));
    assert_eq!(warning_level(&player), 1);
    assert_eq!(
        with_shrieker(world, SculkShriekerBlockEntity::warning_level),
        1
    );

    end_shriek(world);
    assert!(!shrieking(world));
    assert!(player.has_mob_effect(vanilla_mob_effects::DARKNESS));

    // Still on cooldown: the player is not warned, so the shrieker stays silent.
    with_shrieker(world, |shrieker| shrieker.try_shriek(world, Some(&player)));
    assert!(!shrieking(world));
    assert_eq!(warning_level(&player), 1);

    for _ in 0..WARNING_COOLDOWN_TICKS {
        player.warden_spawn_tracker().lock().tick();
    }
    with_shrieker(world, |shrieker| shrieker.try_shriek(world, Some(&player)));
    assert!(shrieking(world));
    assert_eq!(warning_level(&player), 2);
}

#[test]
fn a_shrieker_that_cannot_summon_shrieks_without_warning() {
    let fixture = shrieker_world("sculk_shrieker_no_summon", false);
    let world = &fixture.world;
    let player = player_at(world, "Unwarned", DVec3::new(8.5, 64.0, 10.5));

    with_shrieker(world, |shrieker| shrieker.try_shriek(world, Some(&player)));

    assert!(shrieking(world));
    assert_eq!(warning_level(&player), 0);
    end_shriek(world);
    assert!(!player.has_mob_effect(vanilla_mob_effects::DARKNESS));
}

/// Places a sculk sensor next to the shrieker.
fn place_sensor(world: &Arc<World>) {
    assert!(world.set_block(
        SENSOR_POS,
        vanilla_blocks::SCULK_SENSOR.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
}

/// Runs game ticks of the sensor's and then the shrieker's vibration tickers.
fn tick_sensor_and_shrieker(world: &Arc<World>, ticks: i32) {
    for _ in 0..ticks {
        advance_test_game_time_to(world, world.game_time() + 1);
        if let Some(block_entity) = world.get_block_entity(SENSOR_POS)
            && let Some(sensor) = block_entity.downcast_ref::<SculkSensorBlockEntity>()
        {
            sensor.tick(world);
        }
        with_shrieker(world, |shrieker| shrieker.tick(world));
    }
}

#[test]
fn a_player_setting_off_a_nearby_sensor_makes_the_shrieker_shriek() {
    let fixture = shrieker_world("sculk_shrieker_hears_sensor", true);
    let world = &fixture.world;
    place_sensor(world);
    let player = player_at(world, "Stepper", DVec3::new(8.5, 64.5, 8.5));
    let sensor_state = world.get_block_state(SENSOR_POS);
    BLOCK_BEHAVIORS
        .get_behavior(sensor_state.get_block())
        .step_on(sensor_state, world, SENSOR_POS, player.as_ref());

    tick_sensor_and_shrieker(world, SETTLE_TICKS);

    assert!(shrieking(world));
    assert_eq!(warning_level(&player), 1);
}

#[test]
fn a_projectile_gone_before_its_vibration_arrives_still_blames_its_owner() {
    let fixture = shrieker_world("sculk_shrieker_projectile_owner", true);
    let world = &fixture.world;
    place_sensor(world);
    let player = player_at(world, "Thrower", DVec3::new(8.5, 64.0, 16.5));
    let owner: SharedEntity = Arc::clone(&player) as SharedEntity;
    let snowball = Arc::new(SnowballEntity::new(
        &vanilla_entities::SNOWBALL,
        next_entity_id(),
        DVec3::new(8.5, 64.5, 5.5),
        Arc::downgrade(world),
    ));
    snowball.set_owner_entity(Some(&owner));
    assert!(
        world
            .try_add_entity(Arc::clone(&snowball) as SharedEntity)
            .is_ok()
    );

    world.game_event_at(
        &vanilla_game_events::PROJECTILE_LAND,
        snowball.position(),
        &GameEventContext::new(Some(snowball.as_ref()), None),
    );
    let snowball_uuid = snowball.uuid();
    snowball.set_removed(RemovalReason::Discarded);
    drop(snowball);
    assert!(world.get_entity_by_uuid(&snowball_uuid).is_none());

    tick_sensor_and_shrieker(world, SETTLE_TICKS);

    assert!(shrieking(world));
    assert_eq!(warning_level(&player), 1);
}

#[test]
fn the_fourth_warning_summons_an_emerging_warden() {
    let fixture = shrieker_world("sculk_shrieker_summon", true);
    let world = &fixture.world;
    for x in 2..15 {
        for z in 6..19 {
            assert!(world.set_block(
                BlockPos::new(x, SHRIEKER_POS.y() - 1, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    let player = player_at(world, "Doomed", DVec3::new(8.5, 64.0, 10.5));

    for _ in 0..WardenSpawnTracker::MAX_WARNING_LEVEL {
        for _ in 0..WARNING_COOLDOWN_TICKS {
            player.warden_spawn_tracker().lock().tick();
        }
        with_shrieker(world, |shrieker| shrieker.try_shriek(world, Some(&player)));
        end_shriek(world);
    }

    let area = player.bounding_box().inflate(16.0);
    let wardens = world.get_entities_of_class_matching(&area, |entity| {
        entity.entity_type() == &vanilla_entities::WARDEN
    });
    assert_eq!(wardens.len(), 1);
    assert_eq!(wardens[0].pose(), EntityPose::Emerging);
}
