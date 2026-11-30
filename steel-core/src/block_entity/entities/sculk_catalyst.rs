//! Vanilla `SculkCatalystBlockEntity`: turns the experience of nearby deaths into sculk.

#[cfg(test)]
mod tests;

use std::ptr;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::game_events::GameEventRef;
use steel_registry::particle_type::ParticleData;
use steel_registry::{
    sound_events, vanilla_block_entity_types, vanilla_game_events, vanilla_particle_types,
};
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex};

use crate::behavior::blocks::SculkSpreader;
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::world::World;
use crate::world::game_event::{
    GameEventContext, GameEventDeliveryMode, GameEventListener, SharedGameEventListener,
};

/// Vanilla `SculkCatalystBlockEntity`.
pub struct SculkCatalystBlockEntity {
    base: BlockEntityBase,
    catalyst_listener: Arc<CatalystListener>,
}

// SAFETY: This Steel-owned key uniquely identifies `SculkCatalystBlockEntity`.
unsafe impl DowncastType for SculkCatalystBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/sculk_catalyst");
}

impl SculkCatalystBlockEntity {
    /// Creates a catalyst with no charge.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(
                &vanilla_block_entity_types::SCULK_CATALYST,
                level,
                pos,
                state,
            ),
            catalyst_listener: Arc::new(CatalystListener::new(state, pos)),
        }
    }

    /// The death listener that feeds this catalyst's spreader.
    #[must_use]
    pub fn listener(&self) -> &CatalystListener {
        &self.catalyst_listener
    }

    /// Vanilla `SculkCatalystBlockEntity.serverTick`: moves every charge cursor once.
    fn server_tick(&self, world: &Arc<World>, pos: BlockPos) {
        let mut random = LegacyRandom::from_seed(rand::random());
        self.catalyst_listener
            .sculk_spreader
            .lock()
            .update_cursors(world, pos, &mut random, true);
    }
}

impl BlockEntity for SculkCatalystBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        self.catalyst_listener.sculk_spreader.lock().load(&nbt);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.catalyst_listener.sculk_spreader.lock().save(nbt);
    }

    fn tick(&self, world: &Arc<World>) {
        self.server_tick(world, self.get_block_pos());
    }

    fn game_event_listener(&self) -> Option<SharedGameEventListener> {
        Some(Arc::clone(&self.catalyst_listener) as SharedGameEventListener)
    }
}

/// Vanilla `SculkCatalystBlockEntity.CatalystListener`: hears mob deaths and charges
/// the catalyst's spreader with their experience.
pub struct CatalystListener {
    sculk_spreader: SyncMutex<SculkSpreader>,
    block_state: BlockStateId,
    /// The catalyst's block, vanilla's `BlockPositionSource`.
    position_source: BlockPos,
}

impl CatalystListener {
    /// Ticks the catalyst stays in bloom after a death.
    pub const PULSE_TICKS: i32 = 8;
    /// Block distance from which the catalyst hears deaths.
    const LISTENER_RADIUS: i32 = 8;
    /// Height above the dying mob's position where its charge starts.
    const CHARGE_START_HEIGHT: f64 = 0.5;
    const SOUL_PARTICLE_HEIGHT: f64 = 1.15;
    const SOUL_PARTICLE_COUNT: i32 = 2;
    const SOUL_PARTICLE_SPREAD: DVec3 = DVec3::new(0.2, 0.0, 0.2);
    const SOUL_PARTICLE_SPEED: f64 = 0.0;
    const BLOOM_SOUND_VOLUME: f32 = 2.0;
    const BLOOM_SOUND_MIN_PITCH: f32 = 0.6;
    const BLOOM_SOUND_PITCH_RANGE: f32 = 0.4;

    const fn new(block_state: BlockStateId, position_source: BlockPos) -> Self {
        Self {
            sculk_spreader: SyncMutex::new(SculkSpreader::create_level_spreader()),
            block_state,
            position_source,
        }
    }

    /// The spreader this listener charges.
    #[must_use]
    pub const fn sculk_spreader(&self) -> &SyncMutex<SculkSpreader> {
        &self.sculk_spreader
    }

    fn bloom(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        world.set_block(
            pos,
            state.set_value(&BlockStateProperties::BLOOM, true),
            UpdateFlags::UPDATE_ALL,
        );
        world.schedule_block_tick_default(pos, state.get_block(), Self::PULSE_TICKS);
        world.send_particles(
            ParticleData::simple(&vanilla_particle_types::SCULK_SOUL),
            DVec3::new(
                f64::from(pos.x()) + 0.5,
                f64::from(pos.y()) + Self::SOUL_PARTICLE_HEIGHT,
                f64::from(pos.z()) + 0.5,
            ),
            Self::SOUL_PARTICLE_COUNT,
            Self::SOUL_PARTICLE_SPREAD,
            Self::SOUL_PARTICLE_SPEED,
        );
        let mut random = LegacyRandom::from_seed(rand::random());
        world.play_block_sound(
            &sound_events::BLOCK_SCULK_CATALYST_BLOOM,
            pos,
            Self::BLOOM_SOUND_VOLUME,
            Self::BLOOM_SOUND_MIN_PITCH + random.next_f32() * Self::BLOOM_SOUND_PITCH_RANGE,
            None,
        );
    }
}

impl GameEventListener for CatalystListener {
    fn listener_pos(&self) -> Option<DVec3> {
        Some(self.position_source.get_center())
    }

    fn listener_radius(&self) -> i32 {
        Self::LISTENER_RADIUS
    }

    fn delivery_mode(&self) -> GameEventDeliveryMode {
        GameEventDeliveryMode::ByDistance
    }

    fn handle_game_event(
        &self,
        world: &Arc<World>,
        event: GameEventRef,
        context: &GameEventContext<'_>,
        source_pos: DVec3,
    ) -> bool {
        if !ptr::eq(event, &raw const vanilla_game_events::ENTITY_DIE) {
            return false;
        }
        let Some(mob) = context
            .source_entity()
            .and_then(|entity| entity.as_living_entity())
        else {
            return false;
        };

        if !mob.was_experience_consumed() {
            let killer = mob
                .last_damage_source()
                .and_then(|source| source.causing_entity().cloned());
            let experience_would_drop =
                mob.experience_reward(world, killer.as_ref().map(AsRef::as_ref));
            if mob.should_drop_experience() && experience_would_drop > 0 {
                let start = source_pos + DVec3::Y * Self::CHARGE_START_HEIGHT;
                self.sculk_spreader
                    .lock()
                    .add_cursors(BlockPos::from(start), experience_would_drop);
                // TODO: trigger `kill_mob_near_sculk_catalyst` for the player that last
                // hurt the mob once advancement criteria triggers exist.
            }

            mob.skip_drop_experience();
            Self::bloom(world, self.position_source, self.block_state);
        }
        true
    }
}
