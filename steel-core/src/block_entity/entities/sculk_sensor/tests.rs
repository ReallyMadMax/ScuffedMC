use std::ptr;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, SculkSensorPhase};
use steel_registry::game_events::GameEventRef;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_game_events};
use steel_utils::locks::SyncMutex;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Direction, Downcast as _, SectionPos};

use super::SculkSensorBlockEntity;
use crate::behavior::BLOCK_BEHAVIORS;
use crate::block_entity::BlockEntity;
use crate::bootstrap::init_globals;
use crate::entity::entities::EndermiteEntity;
use crate::entity::next_entity_id;
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;
use crate::world::game_event::{GameEventContext, GameEventListener, SharedGameEventListener};

const SENSOR_POS: BlockPos = BlockPos::new(8, 64, 8);
/// Five blocks north of the sensor, so its vibrations travel five ticks.
const SOURCE_POS: BlockPos = BlockPos::new(8, 64, 3);
const SOURCE_DISTANCE_TICKS: i32 = 5;
/// `VibrationSystem.getGameEventFrequency(BLOCK_CHANGE)`.
const BLOCK_CHANGE_FREQUENCY: i32 = 11;
/// A step vibration's frequency.
const STEP_FREQUENCY: i32 = 1;
/// Ticks that are enough for any vibration in these tests to arrive.
const SETTLE_TICKS: i32 = 20;

/// A sensor in the middle of a 3x3 square of block-ticking chunks.
fn sensor_world(name: &'static str, sensor: BlockRef) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    let world = &fixture.world;
    for x in -1..=1 {
        for z in -1..=1 {
            insert_ready_full_chunk(world, ChunkPos::new(x, z));
        }
    }
    assert!(world.set_block(SENSOR_POS, sensor.default_state(), UpdateFlags::UPDATE_ALL));
    fixture
}

fn with_sensor<R>(world: &World, f: impl FnOnce(&SculkSensorBlockEntity) -> R) -> R {
    let Some(block_entity) = world.get_block_entity(SENSOR_POS) else {
        panic!("sculk sensor has its block entity");
    };
    let Some(sensor) = block_entity.downcast_ref::<SculkSensorBlockEntity>() else {
        panic!("sculk sensor block entity has the sensor type");
    };
    f(sensor)
}

/// Runs `ticks` game ticks of the sensor's vibration ticker.
fn tick_sensor(world: &Arc<World>, ticks: i32) {
    for _ in 0..ticks {
        advance_test_game_time_to(world, world.game_time() + 1);
        with_sensor(world, |sensor| sensor.tick(world));
    }
}

fn phase(world: &World) -> SculkSensorPhase {
    world
        .get_block_state(SENSOR_POS)
        .get_value(&BlockStateProperties::SCULK_SENSOR_PHASE)
}

fn power(world: &World) -> u8 {
    world
        .get_block_state(SENSOR_POS)
        .get_value(&BlockStateProperties::POWER)
}

fn comparator_output(world: &World) -> i32 {
    let state = world.get_block_state(SENSOR_POS);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .get_analog_output_signal(state, world, SENSOR_POS, Direction::North)
}

fn emit(world: &Arc<World>, event: GameEventRef, pos: BlockPos) {
    world.game_event(event, pos, &GameEventContext::default());
}

/// Records the game events that reach one position.
struct RecordingListener {
    pos: DVec3,
    events: Arc<SyncMutex<Vec<GameEventRef>>>,
}

impl GameEventListener for RecordingListener {
    fn listener_pos(&self) -> Option<DVec3> {
        Some(self.pos)
    }

    fn listener_radius(&self) -> i32 {
        1
    }

    fn handle_game_event(
        &self,
        _world: &Arc<World>,
        event: GameEventRef,
        _context: &GameEventContext<'_>,
        _source_pos: DVec3,
    ) -> bool {
        self.events.lock().push(event);
        true
    }
}

#[test]
fn a_heard_event_arrives_after_its_travel_time_with_a_distance_based_signal() {
    let fixture = sensor_world("sculk_sensor_travel", &vanilla_blocks::SCULK_SENSOR);
    let world = &fixture.world;

    emit(world, &vanilla_game_events::BLOCK_CHANGE, SOURCE_POS);
    tick_sensor(world, SOURCE_DISTANCE_TICKS - 1);
    assert_eq!(phase(world), SculkSensorPhase::Inactive);
    assert_eq!(power(world), 0);

    tick_sensor(world, 1);
    assert_eq!(phase(world), SculkSensorPhase::Active);
    // 15 - floor(15 / 8 * 5)
    assert_eq!(power(world), 6);
    assert_eq!(comparator_output(world), BLOCK_CHANGE_FREQUENCY);
    assert!(world.has_scheduled_block_tick(SENSOR_POS, &vanilla_blocks::SCULK_SENSOR));
}

#[test]
fn wool_between_the_event_and_the_sensor_occludes_it() {
    let fixture = sensor_world("sculk_sensor_occlusion", &vanilla_blocks::SCULK_SENSOR);
    let world = &fixture.world;
    assert!(world.set_block(
        BlockPos::new(8, 64, 5),
        vanilla_blocks::WHITE_WOOL.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));

    emit(world, &vanilla_game_events::BLOCK_CHANGE, SOURCE_POS);
    tick_sensor(world, SETTLE_TICKS);

    assert_eq!(phase(world), SculkSensorPhase::Inactive);
}

#[test]
fn a_calibrated_sensor_only_hears_the_frequency_signaled_at_its_back() {
    let fixture = sensor_world(
        "calibrated_sculk_sensor_filter",
        &vanilla_blocks::CALIBRATED_SCULK_SENSOR,
    );
    let world = &fixture.world;
    // The default calibrated sensor faces north, so its back is the block to the south.
    assert!(world.set_block(
        SENSOR_POS.south(),
        vanilla_blocks::REDSTONE_BLOCK.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    // Twelve blocks away: past a sculk sensor's reach but within a calibrated one's.
    let far_source = BlockPos::new(8, 64, -4);

    emit(world, &vanilla_game_events::BLOCK_CHANGE, far_source);
    tick_sensor(world, SETTLE_TICKS);
    assert_eq!(phase(world), SculkSensorPhase::Inactive);

    // A redstone block signals 15, the frequency of explosions.
    emit(world, &vanilla_game_events::EXPLODE, far_source);
    tick_sensor(world, SETTLE_TICKS);
    assert_eq!(phase(world), SculkSensorPhase::Active);
    // 15 - floor(15 / 16 * 12)
    assert_eq!(power(world), 4);
}

#[test]
fn stepping_on_a_sensor_activates_it_and_it_cools_down_before_hearing_again() {
    let fixture = sensor_world("sculk_sensor_step", &vanilla_blocks::SCULK_SENSOR);
    let world = &fixture.world;
    let endermite = EndermiteEntity::new(
        &vanilla_entities::ENDERMITE,
        next_entity_id(),
        DVec3::new(8.5, 64.5, 8.5),
        Arc::downgrade(world),
    );
    let state = world.get_block_state(SENSOR_POS);
    let behavior = BLOCK_BEHAVIORS.get_behavior(state.get_block());

    behavior.step_on(state, world, SENSOR_POS, &endermite);
    tick_sensor(world, 1);
    assert_eq!(phase(world), SculkSensorPhase::Active);
    assert_eq!(power(world), 15);
    assert_eq!(comparator_output(world), STEP_FREQUENCY);

    // The scheduled tick ends the active phase; a cooling sensor hears nothing.
    behavior.tick(world.get_block_state(SENSOR_POS), world, SENSOR_POS);
    assert_eq!(phase(world), SculkSensorPhase::Cooldown);
    assert_eq!(power(world), 0);
    assert_eq!(comparator_output(world), 0);
    emit(world, &vanilla_game_events::BLOCK_CHANGE, SOURCE_POS);
    tick_sensor(world, SETTLE_TICKS);
    assert_eq!(phase(world), SculkSensorPhase::Cooldown);

    behavior.tick(world.get_block_state(SENSOR_POS), world, SENSOR_POS);
    assert_eq!(phase(world), SculkSensorPhase::Inactive);
}

#[test]
fn activation_resonates_adjacent_amethyst_at_the_vibration_frequency() {
    let fixture = sensor_world("sculk_sensor_resonance", &vanilla_blocks::SCULK_SENSOR);
    let world = &fixture.world;
    let amethyst_pos = SENSOR_POS.east();
    assert!(world.set_block(
        amethyst_pos,
        vanilla_blocks::AMETHYST_BLOCK.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let events = Arc::new(SyncMutex::new(Vec::new()));
    let recorder: SharedGameEventListener = Arc::new(RecordingListener {
        pos: amethyst_pos.get_center(),
        events: Arc::clone(&events),
    });
    world.register_game_event_listener(SectionPos::from_block_pos(amethyst_pos), recorder);

    emit(world, &vanilla_game_events::BLOCK_CHANGE, SOURCE_POS);
    tick_sensor(world, SOURCE_DISTANCE_TICKS);

    let events = events.lock();
    assert!(
        events
            .iter()
            .any(|event| ptr::eq(*event, &raw const vanilla_game_events::RESONATE_11))
    );
    assert!(events.iter().any(|event| ptr::eq(
        *event,
        &raw const vanilla_game_events::SCULK_SENSOR_TENDRILS_CLICKING
    )));
}

#[test]
fn a_saved_sensor_delivers_its_traveling_vibration_after_loading() {
    let fixture = sensor_world("sculk_sensor_reload", &vanilla_blocks::SCULK_SENSOR);
    let world = &fixture.world;
    let traveled_ticks = 2;
    emit(world, &vanilla_game_events::BLOCK_CHANGE, SOURCE_POS);
    tick_sensor(world, traveled_ticks);
    let saved = with_sensor(world, BlockEntity::save_custom_only);

    let reloaded = SculkSensorBlockEntity::new(
        Arc::downgrade(world),
        SENSOR_POS,
        world.get_block_state(SENSOR_POS),
    );
    assert!(reloaded.load_with_owned_components(&saved).is_ok());
    let tick_reloaded = |ticks: i32| {
        for _ in 0..ticks {
            advance_test_game_time_to(world, world.game_time() + 1);
            reloaded.tick(world);
        }
    };

    tick_reloaded(SOURCE_DISTANCE_TICKS - traveled_ticks - 1);
    assert_eq!(phase(world), SculkSensorPhase::Inactive);
    tick_reloaded(1);
    assert_eq!(phase(world), SculkSensorPhase::Active);
    assert_eq!(power(world), 6);
}
