//! Vanilla `SculkShriekerBlockEntity`.

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::game_events::GameEventRef;
use steel_registry::position_source::{BlockPositionSource, PositionSource};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_game_event_tags::GameEventTag;
use steel_registry::{
    level_events, sound_events, vanilla_block_entity_types, vanilla_entities, vanilla_game_events,
    vanilla_game_rules, vanilla_position_source_types,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, Identifier,
};

use crate::behavior::blocks::SculkShriekerBlock;
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::entity::Entity;
use crate::entity::EntitySpawnReason;
use crate::entity::entities::ItemEntity;
use crate::entity::warden::{WardenSpawnTracker, apply_darkness_around};
use crate::entity::{SpawnStrategy, SpawnUtil};
use crate::player::Player;
use crate::world::World;
use crate::world::game_event::vibrations::{
    VibrationData, VibrationListener, VibrationSystem, VibrationUser, ticker,
};
use crate::world::game_event::{GameEventContext, SharedGameEventListener};

const WARNING_LEVEL_KEY: &str = "warning_level";
const DEFAULT_WARNING_LEVEL: i32 = 0;
/// Blocks around the shrieker a warden's reply may sound from, on each axis.
const WARNING_SOUND_RADIUS: i32 = 10;
/// Blocks around the shrieker in which a response darkens players.
const DARKNESS_RADIUS: i32 = 40;
const SHRIEKING_TICKS: i32 = 90;
const WARDEN_REPLY_VOLUME: f32 = 5.0;
const WARDEN_REPLY_PITCH: f32 = 1.0;
/// `levelEvent` data of the shriek particles, which vanilla leaves unused.
const SHRIEK_EVENT_DATA: i32 = 0;
/// Block distance a shrieker hears sculk sensors from.
const LISTENER_RADIUS: i32 = 8;
/// Vanilla `trySummonWarden`: 20 tries within 5 blocks across and 6 up or down.
const WARDEN_SPAWN_ATTEMPTS: i32 = 20;
const WARDEN_SPAWN_RANGE_XZ: i32 = 5;
const WARDEN_SPAWN_RANGE_Y: i32 = 6;

/// Vanilla `SculkShriekerBlockEntity`: shrieks at players, warns them, and darkens them once
/// the shared warning level is high enough.
pub struct SculkShriekerBlockEntity {
    base: BlockEntityBase,
    position_source: PositionSource,
    warning_level: AtomicI32,
    vibration_data: SyncMutex<VibrationData>,
    vibration_listener: Arc<VibrationListener>,
}

// SAFETY: This Steel-owned key uniquely identifies `SculkShriekerBlockEntity`.
unsafe impl DowncastType for SculkShriekerBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/sculk_shrieker");
}

impl SculkShriekerBlockEntity {
    /// Creates a shrieker that has warned no one.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Arc<Self> {
        Arc::new_cyclic(|this: &Weak<Self>| {
            let system: Weak<dyn VibrationSystem> = Weak::<Self>::clone(this);
            Self {
                base: BlockEntityBase::new(
                    &vanilla_block_entity_types::SCULK_SHRIEKER,
                    Weak::clone(&level),
                    pos,
                    state,
                ),
                position_source: PositionSource::new(
                    &vanilla_position_source_types::BLOCK,
                    BlockPositionSource::new(pos),
                ),
                warning_level: AtomicI32::new(DEFAULT_WARNING_LEVEL),
                vibration_data: SyncMutex::new(VibrationData::default()),
                vibration_listener: Arc::new(VibrationListener::new(system, level)),
            }
        })
    }

    /// The listener that hears the sculk sensors around this shrieker.
    #[must_use]
    pub fn listener(&self) -> &VibrationListener {
        &self.vibration_listener
    }

    /// The warning level the last shriek raised its players to.
    #[must_use]
    pub fn warning_level(&self) -> i32 {
        self.warning_level.load(Ordering::Relaxed)
    }

    fn set_warning_level(&self, warning_level: i32) {
        self.warning_level.store(warning_level, Ordering::Relaxed);
    }

    /// Vanilla `tryGetPlayer`: calls `f` with the player behind `source_entity`: the entity
    /// itself, its controlling passenger, its projectile owner, or its item thrower.
    pub fn try_get_player<R>(
        source_entity: Option<&dyn Entity>,
        f: impl FnOnce(&Player) -> R,
    ) -> Option<R> {
        let source_entity = source_entity?;
        if let Some(player) = source_entity.as_player() {
            return Some(f(player));
        }
        if let Some(passenger) = source_entity.controlling_passenger()
            && let Some(player) = passenger.as_player()
        {
            return Some(f(player));
        }
        if let Some(owner) = source_entity.projectile_owner()
            && let Some(player) = owner.as_player()
        {
            return Some(f(player));
        }
        let thrower = source_entity
            .downcast_ref::<ItemEntity>()?
            .thrower_entity()?;
        thrower.as_player().map(f)
    }

    /// Shrieks at `player` unless already shrieking, warning them first if this shrieker can
    /// summon a warden.
    pub fn try_shriek(&self, world: &Arc<World>, player: Option<&Player>) {
        let Some(player) = player else {
            return;
        };
        if self
            .get_block_state()
            .get_value(SculkShriekerBlock::SHRIEKING)
        {
            return;
        }
        self.set_warning_level(DEFAULT_WARNING_LEVEL);
        if !self.can_respond(world) || self.try_to_warn(world, player) {
            self.shriek(world, Some(player));
        }
    }

    fn try_to_warn(&self, world: &World, player: &Player) -> bool {
        let warning_level = WardenSpawnTracker::try_warn(world, self.get_block_pos(), player);
        if let Some(warning_level) = warning_level {
            self.set_warning_level(warning_level);
        }
        warning_level.is_some()
    }

    fn shriek(&self, world: &Arc<World>, source_entity: Option<&dyn Entity>) {
        let pos = self.get_block_pos();
        let state = self.get_block_state();
        world.set_block(
            pos,
            state.set_value(SculkShriekerBlock::SHRIEKING, true),
            UpdateFlags::UPDATE_CLIENTS,
        );
        world.schedule_block_tick_default(pos, state.get_block(), SHRIEKING_TICKS);
        world.level_event(
            level_events::PARTICLES_SCULK_SHRIEK,
            pos,
            SHRIEK_EVENT_DATA,
            None,
        );
        world.game_event(
            &vanilla_game_events::SHRIEK,
            pos,
            &GameEventContext::new(source_entity, None),
        );
    }

    fn can_respond(&self, world: &World) -> bool {
        self.get_block_state()
            .get_value(SculkShriekerBlock::CAN_SUMMON)
            && world.difficulty() != Difficulty::Peaceful
            && world.get_game_rule(&vanilla_game_rules::SPAWN_WARDENS)
    }

    /// Answers the last shriek once it ends: summons a warden or plays its reply, and
    /// darkens the players around.
    pub fn try_respond(&self, world: &Arc<World>) {
        if !self.can_respond(world) || self.warning_level() <= DEFAULT_WARNING_LEVEL {
            return;
        }
        if !self.try_summon_warden(world) {
            self.play_warden_reply_sound(world);
        }
        apply_darkness_around(
            world,
            self.get_block_pos().get_center(),
            None,
            DARKNESS_RADIUS,
        );
    }

    fn play_warden_reply_sound(&self, world: &World) {
        let Some(sound) = Self::sound_by_level(self.warning_level()) else {
            return;
        };
        let pos = self.get_block_pos();
        let mut random = LegacyRandom::from_seed(rand::random());
        let x = pos.x() + random.next_i32_between(-WARNING_SOUND_RADIUS, WARNING_SOUND_RADIUS);
        let y = pos.y() + random.next_i32_between(-WARNING_SOUND_RADIUS, WARNING_SOUND_RADIUS);
        let z = pos.z() + random.next_i32_between(-WARNING_SOUND_RADIUS, WARNING_SOUND_RADIUS);
        world.play_sound_at(
            sound,
            SoundSource::Hostile,
            DVec3::new(f64::from(x), f64::from(y), f64::from(z)),
            WARDEN_REPLY_VOLUME,
            WARDEN_REPLY_PITCH,
            None,
        );
    }

    /// Vanilla `SOUND_BY_LEVEL`: the warden's reply at each warning level.
    fn sound_by_level(warning_level: i32) -> Option<SoundEventRef> {
        match warning_level {
            1 => Some(&sound_events::ENTITY_WARDEN_NEARBY_CLOSE),
            2 => Some(&sound_events::ENTITY_WARDEN_NEARBY_CLOSER),
            3 => Some(&sound_events::ENTITY_WARDEN_NEARBY_CLOSEST),
            4 => Some(&sound_events::ENTITY_WARDEN_LISTENING_ANGRY),
            _ => None,
        }
    }

    /// Vanilla `trySummonWarden`: at the top warning level, a warden rises nearby.
    fn try_summon_warden(&self, world: &Arc<World>) -> bool {
        if self.warning_level() < WardenSpawnTracker::MAX_WARNING_LEVEL {
            return false;
        }
        SpawnUtil::try_spawn_mob(
            &vanilla_entities::WARDEN,
            EntitySpawnReason::Triggered,
            world,
            self.get_block_pos(),
            WARDEN_SPAWN_ATTEMPTS,
            WARDEN_SPAWN_RANGE_XZ,
            WARDEN_SPAWN_RANGE_Y,
            SpawnStrategy::ON_TOP_OF_COLLIDER,
            false,
        )
        .is_some()
    }
}

impl VibrationSystem for SculkShriekerBlockEntity {
    fn vibration_data(&self) -> &SyncMutex<VibrationData> {
        &self.vibration_data
    }

    fn vibration_user(&self) -> &dyn VibrationUser {
        self
    }
}

impl VibrationUser for SculkShriekerBlockEntity {
    fn listener_radius(&self) -> i32 {
        LISTENER_RADIUS
    }

    fn position_source(&self) -> &PositionSource {
        &self.position_source
    }

    fn listenable_events(&self) -> Identifier {
        GameEventTag::SHRIEKER_CAN_LISTEN
    }

    fn can_receive_vibration(
        &self,
        _world: &Arc<World>,
        _pos: BlockPos,
        _event: GameEventRef,
        context: &GameEventContext<'_>,
    ) -> bool {
        !self
            .get_block_state()
            .get_value(SculkShriekerBlock::SHRIEKING)
            && Self::try_get_player(context.source_entity(), |_| ()).is_some()
    }

    fn on_receive_vibration(
        &self,
        world: &Arc<World>,
        _pos: BlockPos,
        _event: GameEventRef,
        source_entity: Option<&dyn Entity>,
        projectile_owner: Option<&dyn Entity>,
        _receiving_distance: f32,
    ) {
        Self::try_get_player(projectile_owner.or(source_entity), |player| {
            self.try_shriek(world, Some(player));
        });
    }

    fn on_data_changed(&self) {
        self.set_changed();
    }

    fn requires_adjacent_chunks_to_be_ticking(&self) -> bool {
        true
    }
}

impl BlockEntity for SculkShriekerBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn pre_remove_side_effects(&self, _pos: BlockPos, state: BlockStateId) {
        if state.get_value(SculkShriekerBlock::SHRIEKING)
            && let Some(world) = self.get_level()
        {
            self.try_respond(&world);
        }
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        self.set_warning_level(
            nbt.int_value(WARNING_LEVEL_KEY)
                .unwrap_or(DEFAULT_WARNING_LEVEL),
        );
        *self.vibration_data.lock() = nbt
            .compound(VibrationData::NBT_TAG_KEY)
            .and_then(|data| VibrationData::load(&data))
            .unwrap_or_default();
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        nbt.insert(WARNING_LEVEL_KEY, self.warning_level());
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
