//! Vanilla `SculkSensorBlock`.

use std::sync::{Arc, LazyLock, Weak};

use steel_macros::block_behavior;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, EnumProperty, IntProperty, SculkSensorPhase,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{
    sound_events, vanilla_block_entity_types, vanilla_entities, vanilla_game_events,
};
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::UpdateFlags;
use steel_utils::value_providers::IntProvider;
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _};

use crate::behavior::block::schedule_water_tick_if_waterlogged;
use crate::behavior::blocks::{MIN_REDSTONE_SIGNAL, NoteBlock};
use crate::behavior::{BlockBehavior, BlockEntityCreation, BlockPlaceContext, try_drop_experience};
use crate::block_entity::entities::SculkSensorBlockEntity;
use crate::block_entity::{BLOCK_ENTITIES, BlockEntityTicker};
use crate::entity::Entity;
use crate::entity::ai::path::PathComputationType;
use crate::world::game_event::GameEventContext;
use crate::world::game_event::vibrations::{VibrationUser as _, get_resonance_event_by_frequency};
use crate::world::{LevelReader, ScheduledTickAccess, SignalQueryContext, World};

const PHASE: &EnumProperty<SculkSensorPhase> = &BlockStateProperties::SCULK_SENSOR_PHASE;
const POWER: &IntProperty = &BlockStateProperties::POWER;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;

/// The note block note each vibration frequency resonates amethyst at.
const RESONANCE_TONE_MAP: [u8; 16] = [0, 0, 2, 4, 6, 7, 9, 10, 12, 14, 15, 18, 19, 21, 22, 24];
/// The amethyst resonance pitch of each vibration frequency.
static RESONANCE_PITCH_BEND: LazyLock<[f32; 16]> =
    LazyLock::new(|| RESONANCE_TONE_MAP.map(NoteBlock::pitch_from_note));

/// Vanilla `ConstantInt.of(5)` mining experience.
const EXPERIENCE: IntProvider = IntProvider::Constant(5);
const CLICKING_VOLUME: f32 = 1.0;
const CLICKING_MIN_PITCH: f32 = 0.8;
const CLICKING_PITCH_RANGE: f32 = 0.2;
const RESONATE_VOLUME: f32 = 1.0;

/// Vanilla `SculkSensorBlock`: hears vibrations and emits redstone power and their frequency.
#[block_behavior]
pub struct SculkSensorBlock {
    block: BlockRef,
    block_entity_type: BlockEntityTypeRef,
    active_ticks: i32,
}

impl SculkSensorBlock {
    /// Ticks a sculk sensor stays active after hearing a vibration.
    pub const ACTIVE_TICKS: i32 = 30;
    /// Ticks a sensor cools down before it can hear again.
    pub const COOLDOWN_TICKS: i32 = 10;

    /// Creates the sculk sensor behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self::with_block_entity_type(
            block,
            &vanilla_block_entity_types::SCULK_SENSOR,
            Self::ACTIVE_TICKS,
        )
    }

    /// Creates a sensor variant with its own block entity and active duration.
    #[must_use]
    pub(super) const fn with_block_entity_type(
        block: BlockRef,
        block_entity_type: BlockEntityTypeRef,
        active_ticks: i32,
    ) -> Self {
        Self {
            block,
            block_entity_type,
            active_ticks,
        }
    }

    /// The phase of a sensor state.
    #[must_use]
    pub fn get_phase(state: BlockStateId) -> SculkSensorPhase {
        state.get_value(PHASE)
    }

    /// Whether a sensor in `state` can hear a vibration.
    #[must_use]
    pub fn can_activate(state: BlockStateId) -> bool {
        Self::get_phase(state) == SculkSensorPhase::Inactive
    }

    /// Ticks this sensor stays active.
    #[must_use]
    pub const fn get_active_ticks(&self) -> i32 {
        self.active_ticks
    }

    /// Ends the active phase and starts the cooldown.
    pub fn deactivate(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        world.set_block(
            pos,
            state
                .set_value(PHASE, SculkSensorPhase::Cooldown)
                .set_value(POWER, 0),
            UpdateFlags::UPDATE_ALL,
        );
        world.schedule_block_tick_default(pos, state.get_block(), Self::COOLDOWN_TICKS);
        Self::update_neighbours(world, pos, state);
    }

    /// Activates the sensor with the signal of a received vibration.
    pub fn activate(
        &self,
        source_entity: Option<&dyn Entity>,
        world: &Arc<World>,
        pos: BlockPos,
        state: BlockStateId,
        calculated_power: i32,
        vibration_frequency: i32,
    ) {
        world.set_block(
            pos,
            state
                .set_value(PHASE, SculkSensorPhase::Active)
                .set_value(POWER, calculated_power as u8),
            UpdateFlags::UPDATE_ALL,
        );
        world.schedule_block_tick_default(pos, state.get_block(), self.get_active_ticks());
        Self::update_neighbours(world, pos, state);
        Self::try_resonate_vibration(source_entity, world, pos, vibration_frequency);
        world.game_event(
            &vanilla_game_events::SCULK_SENSOR_TENDRILS_CLICKING,
            pos,
            &GameEventContext::new(source_entity, None),
        );
        if !state.get_value(WATERLOGGED) {
            let mut random = LegacyRandom::from_seed(rand::random());
            world.play_block_sound(
                &sound_events::BLOCK_SCULK_SENSOR_CLICKING,
                pos,
                CLICKING_VOLUME,
                random.next_f32() * CLICKING_PITCH_RANGE + CLICKING_MIN_PITCH,
                None,
            );
        }
    }

    /// Makes the vibration resonators next to `pos` resonate at `vibration_frequency`.
    pub fn try_resonate_vibration(
        source_entity: Option<&dyn Entity>,
        world: &Arc<World>,
        pos: BlockPos,
        vibration_frequency: i32,
    ) {
        let Some(resonance_event) = get_resonance_event_by_frequency(vibration_frequency) else {
            return;
        };
        let Some(&pitch) = usize::try_from(vibration_frequency)
            .ok()
            .and_then(|frequency| RESONANCE_PITCH_BEND.get(frequency))
        else {
            return;
        };

        for direction in Direction::ALL {
            let relative_pos = pos.relative(direction);
            let block_state = world.get_block_state(relative_pos);
            if block_state
                .get_block()
                .has_tag(&BlockTag::VIBRATION_RESONATORS)
            {
                world.game_event(
                    resonance_event,
                    relative_pos,
                    &GameEventContext::new(source_entity, Some(block_state)),
                );
                world.play_block_sound(
                    &sound_events::BLOCK_AMETHYST_BLOCK_RESONATE,
                    relative_pos,
                    RESONATE_VOLUME,
                    pitch,
                    None,
                );
            }
        }
    }

    fn update_neighbours(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        let block = state.get_block();
        world.update_neighbors_at(pos, block);
        world.update_neighbors_at(pos.below(), block);
    }

    /// The upward direct signal shared by every sensor; `signal` is the sensor's
    /// `getSignal` toward `direction`.
    pub(super) fn direct_signal(direction: Direction, signal: impl FnOnce() -> i32) -> i32 {
        if direction == Direction::Up {
            signal()
        } else {
            MIN_REDSTONE_SIGNAL
        }
    }
}

impl BlockBehavior for SculkSensorBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(WATERLOGGED, context.is_water_source()),
        )
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        match Self::get_phase(state) {
            SculkSensorPhase::Active => Self::deactivate(world, pos, state),
            SculkSensorPhase::Cooldown => {
                world.set_block(
                    pos,
                    state.set_value(PHASE, SculkSensorPhase::Inactive),
                    UpdateFlags::UPDATE_ALL,
                );
                if !state.get_value(WATERLOGGED) {
                    let mut random = LegacyRandom::from_seed(rand::random());
                    world.play_block_sound(
                        &sound_events::BLOCK_SCULK_SENSOR_CLICKING_STOP,
                        pos,
                        CLICKING_VOLUME,
                        random.next_f32() * CLICKING_PITCH_RANGE + CLICKING_MIN_PITCH,
                        None,
                    );
                }
            }
            SculkSensorPhase::Inactive => {}
        }
    }

    fn step_on(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos, entity: &dyn Entity) {
        if Self::can_activate(state)
            && entity.entity_type() != &vanilla_entities::WARDEN
            && let Some(block_entity) = world.get_block_entity(pos)
            && let Some(sculk_sensor) = block_entity.downcast_ref::<SculkSensorBlockEntity>()
            && sculk_sensor.can_receive_vibration(
                world,
                pos,
                &vanilla_game_events::STEP,
                &GameEventContext::new(None, Some(state)),
            )
        {
            sculk_sensor.listener().force_schedule_vibration(
                world,
                &vanilla_game_events::STEP,
                &GameEventContext::new(Some(entity), None),
                entity.position(),
            );
        }

        self.default_step_on(state, world, pos, entity);
    }

    fn on_place(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        old_state: BlockStateId,
        _moved_by_piston: bool,
    ) {
        if state.get_block() != old_state.get_block()
            && state.get_value(POWER) > 0
            && !world.has_scheduled_block_tick(pos, self.block)
        {
            world.set_block(
                pos,
                state.set_value(POWER, 0),
                UpdateFlags::UPDATE_CLIENTS | UpdateFlags::UPDATE_KNOWN_SHAPE,
            );
        }
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved_by_piston: bool,
    ) {
        if Self::get_phase(state) == SculkSensorPhase::Active {
            Self::update_neighbours(world, pos, state);
        }
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        _direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        schedule_water_tick_if_waterlogged(state, world, pos);
        state
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            self.block_entity_type,
            level,
            pos,
            state,
        ))
    }

    fn get_block_entity_ticker(
        &self,
        _world: &Arc<World>,
        _state: BlockStateId,
        block_entity_type: BlockEntityTypeRef,
    ) -> Option<BlockEntityTicker> {
        BlockEntityTicker::for_matching_entity_tick(block_entity_type, self.block_entity_type)
    }

    fn is_signal_source(&self, _state: BlockStateId, _context: SignalQueryContext) -> bool {
        true
    }

    fn get_own_signal(
        &self,
        state: BlockStateId,
        _world: &dyn LevelReader,
        _pos: BlockPos,
        _context: SignalQueryContext,
    ) -> i32 {
        i32::from(state.get_value(POWER))
    }

    fn get_direct_signal(
        &self,
        state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
        direction: Direction,
        context: SignalQueryContext,
    ) -> i32 {
        Self::direct_signal(direction, || {
            self.get_signal(state, world, pos, direction, context)
        })
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
        _direction: Direction,
    ) -> i32 {
        let Some(block_entity) = world.get_block_entity(pos) else {
            return MIN_REDSTONE_SIGNAL;
        };
        let Some(sculk_sensor) = block_entity.downcast_ref::<SculkSensorBlockEntity>() else {
            return MIN_REDSTONE_SIGNAL;
        };
        if Self::get_phase(state) == SculkSensorPhase::Active {
            sculk_sensor.get_last_vibration_frequency()
        } else {
            MIN_REDSTONE_SIGNAL
        }
    }

    fn is_pathfindable(
        &self,
        _state: BlockStateId,
        _computation_type: PathComputationType,
    ) -> bool {
        false
    }

    fn spawn_after_break(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        tool: &ItemStack,
        drop_experience: bool,
    ) {
        if drop_experience {
            try_drop_experience(world, pos, tool, &EXPERIENCE);
        }
    }

    fn as_sculk_sensor_block(&self) -> Option<&SculkSensorBlock> {
        Some(self)
    }

    // `animateTick` spawns client-local dust particles only.
}
