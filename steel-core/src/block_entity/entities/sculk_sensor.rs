//! Vanilla `SculkSensorBlockEntity` and its `CalibratedSculkSensorBlockEntity` subclass.

#[cfg(test)]
mod tests;

use std::ptr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::game_events::GameEventRef;
use steel_registry::position_source::{BlockPositionSource, PositionSource};
use steel_registry::{
    vanilla_block_entity_types, vanilla_game_events, vanilla_position_source_types,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::{CalibratedSculkSensorBlock, MIN_REDSTONE_SIGNAL, SculkSensorBlock};
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::entity::Entity;
use crate::world::game_event::vibrations::{
    NO_VIBRATION_FREQUENCY, VibrationData, VibrationListener, VibrationSystem, VibrationUser,
    get_game_event_frequency, get_redstone_strength_for_distance, ticker,
};
use crate::world::game_event::{GameEventContext, SharedGameEventListener};
use crate::world::{SignalGetter as _, World};

const LAST_VIBRATION_FREQUENCY_KEY: &str = "last_vibration_frequency";

/// Vanilla `SculkSensorBlockEntity`, which also implements the calibrated sensor subclass.
///
/// The entity is its own vibration user, like vanilla's inner `VibrationUser` classes.
pub struct SculkSensorBlockEntity {
    base: BlockEntityBase,
    calibrated: bool,
    position_source: PositionSource,
    vibration_data: SyncMutex<VibrationData>,
    vibration_listener: Arc<VibrationListener>,
    last_vibration_frequency: AtomicI32,
}

// SAFETY: This Steel-owned key uniquely identifies `SculkSensorBlockEntity`.
unsafe impl DowncastType for SculkSensorBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/sculk_sensor");
}

impl SculkSensorBlockEntity {
    /// Block distance a sculk sensor hears vibrations from.
    pub const LISTENER_RANGE: i32 = 8;
    /// Block distance a calibrated sculk sensor hears vibrations from.
    pub const CALIBRATED_LISTENER_RANGE: i32 = 16;

    /// Creates a sculk sensor that has not heard anything yet.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Arc<Self> {
        Self::create(
            &vanilla_block_entity_types::SCULK_SENSOR,
            false,
            level,
            pos,
            state,
        )
    }

    /// Creates a calibrated sculk sensor that has not heard anything yet.
    #[must_use]
    pub fn new_calibrated(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Arc<Self> {
        Self::create(
            &vanilla_block_entity_types::CALIBRATED_SCULK_SENSOR,
            true,
            level,
            pos,
            state,
        )
    }

    fn create(
        block_entity_type: BlockEntityTypeRef,
        calibrated: bool,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> Arc<Self> {
        Arc::new_cyclic(|this: &Weak<Self>| {
            let system: Weak<dyn VibrationSystem> = Weak::<Self>::clone(this);
            Self {
                base: BlockEntityBase::new(block_entity_type, Weak::clone(&level), pos, state),
                calibrated,
                position_source: PositionSource::new(
                    &vanilla_position_source_types::BLOCK,
                    BlockPositionSource::new(pos),
                ),
                vibration_data: SyncMutex::new(VibrationData::default()),
                vibration_listener: Arc::new(VibrationListener::new(system, level)),
                last_vibration_frequency: AtomicI32::new(NO_VIBRATION_FREQUENCY),
            }
        })
    }

    /// The listener that hears this sensor's vibrations.
    #[must_use]
    pub fn listener(&self) -> &VibrationListener {
        &self.vibration_listener
    }

    /// The frequency of the last vibration this sensor received.
    #[must_use]
    pub fn get_last_vibration_frequency(&self) -> i32 {
        self.last_vibration_frequency.load(Ordering::Relaxed)
    }

    /// Records the frequency of a received vibration.
    pub fn set_last_vibration_frequency(&self, last_vibration_frequency: i32) {
        self.last_vibration_frequency
            .store(last_vibration_frequency, Ordering::Relaxed);
    }

    /// The signal strength behind a calibrated sensor: the only frequency it hears, unless
    /// there is no signal.
    fn get_back_signal(&self, world: &World) -> i32 {
        let direction = self
            .get_block_state()
            .get_value(CalibratedSculkSensorBlock::FACING)
            .opposite();
        world.get_signal(self.get_block_pos().relative(direction), direction)
    }
}

impl VibrationSystem for SculkSensorBlockEntity {
    fn vibration_data(&self) -> &SyncMutex<VibrationData> {
        &self.vibration_data
    }

    fn vibration_user(&self) -> &dyn VibrationUser {
        self
    }
}

impl VibrationUser for SculkSensorBlockEntity {
    fn listener_radius(&self) -> i32 {
        if self.calibrated {
            Self::CALIBRATED_LISTENER_RANGE
        } else {
            Self::LISTENER_RANGE
        }
    }

    fn position_source(&self) -> &PositionSource {
        &self.position_source
    }

    fn can_trigger_avoid_vibration(&self) -> bool {
        true
    }

    fn can_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        event: GameEventRef,
        _context: &GameEventContext<'_>,
    ) -> bool {
        let frequency = get_game_event_frequency(event);
        if self.calibrated {
            let comparison_type = self.get_back_signal(world);
            if comparison_type != MIN_REDSTONE_SIGNAL && frequency != comparison_type {
                return false;
            }
        }

        if pos == self.get_block_pos()
            && (ptr::eq(event, &raw const vanilla_game_events::BLOCK_DESTROY)
                || ptr::eq(event, &raw const vanilla_game_events::BLOCK_PLACE))
        {
            return false;
        }
        frequency != NO_VIBRATION_FREQUENCY
            && SculkSensorBlock::can_activate(self.get_block_state())
    }

    fn on_receive_vibration(
        &self,
        world: &Arc<World>,
        _pos: BlockPos,
        event: GameEventRef,
        source_entity: Option<&dyn Entity>,
        _projectile_owner: Option<&dyn Entity>,
        receiving_distance: f32,
    ) {
        let state = self.get_block_state();
        if !SculkSensorBlock::can_activate(state) {
            return;
        }
        let event_frequency = get_game_event_frequency(event);
        self.set_last_vibration_frequency(event_frequency);
        let calculated_power =
            get_redstone_strength_for_distance(receiving_distance, self.listener_radius());
        if let Some(sculk_sensor_block) = BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_sculk_sensor_block()
        {
            sculk_sensor_block.activate(
                source_entity,
                world,
                self.get_block_pos(),
                state,
                calculated_power,
                event_frequency,
            );
        }
    }

    fn on_data_changed(&self) {
        self.set_changed();
    }

    fn requires_adjacent_chunks_to_be_ticking(&self) -> bool {
        true
    }
}

impl BlockEntity for SculkSensorBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        self.set_last_vibration_frequency(
            nbt.int_value(LAST_VIBRATION_FREQUENCY_KEY)
                .unwrap_or(NO_VIBRATION_FREQUENCY),
        );
        *self.vibration_data.lock() = nbt
            .compound(VibrationData::NBT_TAG_KEY)
            .and_then(|data| VibrationData::load(&data))
            .unwrap_or_default();
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        nbt.insert(
            LAST_VIBRATION_FREQUENCY_KEY,
            self.get_last_vibration_frequency(),
        );
        nbt.insert(
            VibrationData::NBT_TAG_KEY,
            NbtTag::Compound(self.vibration_data.lock().save()),
        );
    }

    fn tick(&self, world: &Arc<World>) {
        ticker::tick(world, &self.vibration_data, self);
    }

    fn game_event_listener(&self) -> Option<SharedGameEventListener> {
        Some(Arc::clone(&self.vibration_listener) as SharedGameEventListener)
    }
}
