//! Vanilla `CreakingHeartBlockEntity`: spawns a creaking to protect the heart at night.

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ptr;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::{BaseNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, CreakingHeartState};
use steel_registry::particle_type::{ParticleData, TrailParticleOption};
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{
    sound_events, vanilla_block_entity_types, vanilla_blocks, vanilla_entities,
    vanilla_game_events, vanilla_particle_types,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::{Difficulty, TraversalNodeStatus, UpdateFlags};
use steel_utils::{
    BlockPos, BlockStateId, Direction, Downcast as _, DowncastType, DowncastTypeKey, UuidExt as _,
};
use uuid::Uuid;

use crate::behavior::blocks::{
    CreakingHeartBlock, MAX_REDSTONE_SIGNAL, MultifaceBlock, multiface_face_property,
};
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::entity::damage::DamageSource;
use crate::entity::entities::CreakingEntity;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity as _, Mob as _, SharedEntity, SpawnStrategy, SpawnUtil,
};
use crate::world::World;
use crate::world::game_event::GameEventContext;

const CREAKING_NBT_KEY: &str = "creaking";
/// Blocks within which a player wakes the heart into spawning its creaking.
const PLAYER_DETECTION_RANGE: f64 = 32.0;
/// Distance over which the comparator output falls from full to none.
const CREAKING_ROAMING_RADIUS: f64 = 32.0;
/// Distance past which the heart tears its creaking down.
const DISTANCE_CREAKING_TOO_FAR: f64 = 34.0;
const SPAWN_RANGE_XZ: i32 = 16;
const SPAWN_RANGE_Y: i32 = 8;
const ATTEMPTS_PER_SPAWN: i32 = 5;
/// Minimum ticks between state updates.
const UPDATE_TICKS: i32 = 20;
/// Random extra ticks added to [`UPDATE_TICKS`].
const UPDATE_TICKS_VARIANCE: i32 = 5;
/// Ticks the hurt trail and sounds last after the creaking is hurt.
const HURT_CALL_TOTAL_TICKS: i32 = 100;
/// Ticks between hurt sounds.
const HURT_CALL_INTERVAL: i32 = 10;
/// Remaining hurt ticks above which the trail keeps emitting particles.
const HURT_CALL_PARTICLE_TICKS: i32 = 50;
/// Fraction of the way from the creaking to the heart the first hurt sound plays at.
const HURT_SOUND_START_PROGRESS: f32 = 0.2;
/// Fraction of the way the hurt sounds travel over the whole call.
const HURT_SOUND_PROGRESS_RANGE: f32 = 0.8;
const HURT_SOUND_MIN_VOLUME: f32 = 0.5;
/// Divisor turning remaining hurt ticks into extra hurt sound volume.
const HURT_SOUND_VOLUME_DIVISOR: f32 = 2.0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
/// Trail particles a fresh hurt sends from the creaking to the heart.
const HURT_PARTICLE_COUNT: i32 = 20;
const MIN_TRAIL_DURATION: i32 = 10;
/// Random extra ticks added to [`MIN_TRAIL_DURATION`].
const TRAIL_DURATION_VARIANCE: i32 = 40;
/// Log depth the resin search crawls from the heart.
const MAX_DEPTH: i32 = 2;
/// Blocks the resin search visits at most.
const MAX_COUNT: i32 = 64;
const MIN_RESIN_CLUMPS: i32 = 2;
const MAX_RESIN_CLUMPS: i32 = 3;
/// Ticks an unresolved creaking link survives before the heart forgets it.
const TICKS_GRACE_PERIOD: i64 = 30;

/// The linked creaking once resolved, or only its UUID until it loads.
#[derive(Clone)]
enum CreakingInfo {
    Creaking {
        entity: Weak<dyn Entity>,
        uuid: Uuid,
    },
    Uuid(Uuid),
}

impl CreakingInfo {
    const fn uuid(&self) -> Uuid {
        match self {
            Self::Creaking { uuid, .. } | Self::Uuid(uuid) => *uuid,
        }
    }
}

struct HeartData {
    creaking_info: Option<CreakingInfo>,
    ticks_existed: i64,
    ticker: i32,
    emitter: i32,
    emitter_target: Option<DVec3>,
    output_signal: i32,
}

/// Vanilla `CreakingHeartBlockEntity`.
pub struct CreakingHeartBlockEntity {
    base: BlockEntityBase,
    data: SyncMutex<HeartData>,
}

// SAFETY: This Steel-owned key uniquely identifies `CreakingHeartBlockEntity`.
unsafe impl DowncastType for CreakingHeartBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/creaking_heart");
}

impl CreakingHeartBlockEntity {
    /// Creates a heart without a creaking.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(
                &vanilla_block_entity_types::CREAKING_HEART,
                level,
                pos,
                state,
            ),
            data: SyncMutex::new(HeartData {
                creaking_info: None,
                ticks_existed: 0,
                ticker: 0,
                emitter: 0,
                emitter_target: None,
                output_signal: 0,
            }),
        }
    }

    /// Updates the comparator output and the hurt trail, and every 20 to 24 ticks the heart's
    /// state and its creaking: spawning one near a player at night, or tearing it down.
    pub fn server_tick(&self, world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        self.data.lock().ticks_existed += 1;
        let computed_output_signal = self.compute_analog_output_signal(world);
        let output_changed = {
            let mut data = self.data.lock();
            let changed = data.output_signal != computed_output_signal;
            data.output_signal = computed_output_signal;
            changed
        };
        if output_changed {
            world.update_neighbor_for_output_signal(pos, &vanilla_blocks::CREAKING_HEART);
        }

        self.tick_hurt_emitter(world, pos);

        let update_due = {
            let mut data = self.data.lock();
            let due = data.ticker < 0;
            data.ticker -= 1;
            if due {
                data.ticker = UPDATE_TICKS + rand::random_range(0..UPDATE_TICKS_VARIANCE);
            }
            due
        };
        if !update_due {
            return;
        }

        let updated_state = self.update_creaking_state(world, state, pos);
        if updated_state != state {
            world.set_block(pos, updated_state, UpdateFlags::UPDATE_ALL);
            if updated_state.get_value(CreakingHeartBlock::STATE) == CreakingHeartState::Uprooted {
                return;
            }
        }

        let linked = self.data.lock().creaking_info.is_some();
        if !linked {
            if updated_state.get_value(CreakingHeartBlock::STATE) == CreakingHeartState::Awake {
                self.try_spawn_protector(world, pos);
            }
        } else if let Some(entity) = self.creaking_protector(world)
            && let Some(creaking) = entity.downcast_ref::<CreakingEntity>()
            && ((!world.creaking_active() && !creaking.is_persistence_required())
                || self.distance_to_creaking(world) > DISTANCE_CREAKING_TOO_FAR
                || creaking.player_is_stuck_in_you())
        {
            self.remove_protector(None);
        }
    }

    /// A heart keeps its root while it has logs or a creaking, waking at night.
    fn update_creaking_state(
        &self,
        world: &World,
        state: BlockStateId,
        pos: BlockPos,
    ) -> BlockStateId {
        let linked = self.data.lock().creaking_info.is_some();
        if !CreakingHeartBlock::has_required_logs(state, world, pos) && !linked {
            return state.set_value(CreakingHeartBlock::STATE, CreakingHeartState::Uprooted);
        }

        let heart_state = if world.creaking_active() {
            CreakingHeartState::Awake
        } else {
            CreakingHeartState::Dormant
        };
        state.set_value(CreakingHeartBlock::STATE, heart_state)
    }

    /// Spawns a creaking when monsters may spawn and a player is near.
    fn try_spawn_protector(&self, world: &Arc<World>, pos: BlockPos) {
        if !world.is_spawning_monsters() || world.difficulty() == Difficulty::Peaceful {
            return;
        }
        if world
            .nearest_player(pos.0.as_dvec3(), PLAYER_DETECTION_RANGE, |player| {
                !player.is_spectator()
            })
            .is_none()
        {
            return;
        }
        let Some(entity) = Self::spawn_protector(world, pos) else {
            return;
        };
        self.set_creaking_info(&entity);
        if let Some(creaking) = entity.downcast_ref::<CreakingEntity>() {
            creaking.make_sound(Some(&sound_events::ENTITY_CREAKING_SPAWN));
        }
        world.play_block_sound(
            &sound_events::BLOCK_CREAKING_HEART_SPAWN,
            pos,
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
    }

    /// Spawns a creaking bound to the heart at `pos`.
    fn spawn_protector(world: &Arc<World>, pos: BlockPos) -> Option<SharedEntity> {
        let entity = SpawnUtil::try_spawn_mob(
            &vanilla_entities::CREAKING,
            EntitySpawnReason::Spawner,
            world,
            pos,
            ATTEMPTS_PER_SPAWN,
            SPAWN_RANGE_XZ,
            SPAWN_RANGE_Y,
            SpawnStrategy::ON_TOP_OF_COLLIDER_NO_LEAVES,
            true,
        )?;
        let creaking = entity.downcast_ref::<CreakingEntity>()?;
        world.game_event_at(
            &vanilla_game_events::ENTITY_PLACE,
            entity.position(),
            &GameEventContext::new(Some(entity.as_ref()), None),
        );
        entity.broadcast_entity_event(EntityStatus::Poof);
        creaking.set_transient(pos);
        Some(entity)
    }

    /// Plays the hurt trail's particles and its sound, moving from the creaking to the heart.
    fn tick_hurt_emitter(&self, world: &Arc<World>, pos: BlockPos) {
        let (emitter, has_target) = {
            let data = self.data.lock();
            (data.emitter, data.emitter_target.is_some())
        };
        if emitter <= 0 {
            return;
        }

        if emitter > HURT_CALL_PARTICLE_TICKS {
            self.emit_particles(world, 1, true);
            self.emit_particles(world, 1, false);
        }

        if emitter % HURT_CALL_INTERVAL == 0 && has_target {
            let creaking_center = self
                .creaking_protector(world)
                .map(|creaking| creaking.bounding_box().center());
            let target = {
                let mut data = self.data.lock();
                if creaking_center.is_some() {
                    data.emitter_target = creaking_center;
                }
                data.emitter_target
            };
            if let Some(target) = target {
                let progress = HURT_SOUND_START_PROGRESS
                    + HURT_SOUND_PROGRESS_RANGE * (HURT_CALL_TOTAL_TICKS - emitter) as f32
                        / HURT_CALL_TOTAL_TICKS as f32;
                let sound_location = (pos.get_center() - target) * f64::from(progress) + target;
                let volume =
                    emitter as f32 / HURT_SOUND_VOLUME_DIVISOR / HURT_CALL_TOTAL_TICKS as f32
                        + HURT_SOUND_MIN_VOLUME;
                world.play_block_sound(
                    &sound_events::BLOCK_CREAKING_HEART_HURT,
                    BlockPos::from(sound_location),
                    volume,
                    SOUND_PITCH,
                    None,
                );
            }
        }

        self.data.lock().emitter -= 1;
    }

    fn distance_to_creaking(&self, world: &World) -> f64 {
        let bottom_center = self.get_block_pos().get_bottom_center();
        self.creaking_protector(world).map_or(0.0, |creaking| {
            creaking.position().distance_squared(bottom_center).sqrt()
        })
    }

    fn clear_creaking_info(&self) {
        self.data.lock().creaking_info = None;
        self.set_changed();
    }

    /// Links `creaking` as this heart's protector.
    ///
    /// Vanilla types the parameter as a `Creaking`; other entities are ignored.
    pub fn set_creaking_info(&self, creaking: &SharedEntity) {
        if !creaking.is::<CreakingEntity>() {
            return;
        }
        self.data.lock().creaking_info = Some(CreakingInfo::Creaking {
            entity: Arc::downgrade(creaking),
            uuid: creaking.uuid(),
        });
        self.set_changed();
    }

    /// Links the creaking with `uuid`, resolved once it is in the world.
    fn set_creaking_uuid(&self, uuid: Uuid) {
        {
            let mut data = self.data.lock();
            data.creaking_info = Some(CreakingInfo::Uuid(uuid));
            data.ticks_existed = 0;
        }
        self.set_changed();
    }

    /// The linked creaking, resolving its UUID through the world and forgetting it once
    /// unresolved past the grace period.
    fn creaking_protector(&self, world: &World) -> Option<SharedEntity> {
        let info = self.data.lock().creaking_info.clone()?;
        if let CreakingInfo::Creaking { entity, uuid } = &info {
            if let Some(entity) = entity.upgrade()
                && !entity.is_removed()
            {
                return Some(entity);
            }
            self.set_creaking_uuid(*uuid);
        }

        let uuid = info.uuid();
        if let Some(entity) = world.get_entity_by_uuid(&uuid)
            && entity.is::<CreakingEntity>()
        {
            self.set_creaking_info(&entity);
            return Some(entity);
        }
        let ticks_existed = self.data.lock().ticks_existed;
        if ticks_existed >= TICKS_GRACE_PERIOD {
            self.clear_creaking_info();
        }
        None
    }

    /// Sends the hurt trail and, while awake, grows resin on the logs.
    pub fn creaking_hurt(&self) {
        let Some(world) = self.get_level() else {
            return;
        };
        let Some(creaking) = self.creaking_protector(&world) else {
            return;
        };
        let emitter = self.data.lock().emitter;
        if emitter > 0 {
            return;
        }

        self.emit_particles(&world, HURT_PARTICLE_COUNT, false);
        let heart_state = self.get_block_state();
        if heart_state.get_value(CreakingHeartBlock::STATE) == CreakingHeartState::Awake {
            let mut random = LegacyRandom::from_seed(rand::random());
            let clumps = random.next_i32_between(MIN_RESIN_CLUMPS, MAX_RESIN_CLUMPS);
            for _ in 0..clumps {
                let Some(resin_pos) = self.spread_resin(&world, &mut random) else {
                    continue;
                };
                world.play_block_sound(
                    &sound_events::BLOCK_RESIN_PLACE,
                    resin_pos,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                    None,
                );
                world.game_event(
                    &vanilla_game_events::BLOCK_PLACE,
                    resin_pos,
                    &GameEventContext::new(None, Some(heart_state)),
                );
            }
        }

        let mut data = self.data.lock();
        data.emitter = HURT_CALL_TOTAL_TICKS;
        data.emitter_target = Some(creaking.bounding_box().center());
    }

    /// Crawls the pale oak logs around the heart and adds one resin face to the first free
    /// side of a log.
    fn spread_resin(&self, world: &Arc<World>, random: &mut LegacyRandom) -> Option<BlockPos> {
        let random = RefCell::new(random);
        let shuffled_directions = || {
            let mut directions = Direction::ALL;
            random.borrow_mut().shuffle(&mut directions);
            directions
        };
        let is_pale_oak_log = |pos: BlockPos| {
            world
                .get_block_state(pos)
                .get_block()
                .has_tag(&BlockTag::PALE_OAK_LOGS)
        };
        let mut placed_resin = None;
        let _ = BlockPos::breadth_first_traversal(
            self.get_block_pos(),
            MAX_DEPTH,
            MAX_COUNT,
            |pos, acceptor| {
                for direction in shuffled_directions() {
                    let neighbor_pos = pos.relative(direction);
                    if is_pale_oak_log(neighbor_pos) {
                        acceptor(neighbor_pos);
                    }
                }
            },
            |pos| {
                if !is_pale_oak_log(pos) {
                    return TraversalNodeStatus::Accept;
                }
                for direction in shuffled_directions() {
                    let neighbor_pos = pos.relative(direction);
                    let opposite = direction.opposite();
                    let Some(resin) = Self::resin_for(world.get_block_state(neighbor_pos)) else {
                        continue;
                    };
                    if MultifaceBlock::has_face(resin, opposite) {
                        continue;
                    }
                    world.set_block(
                        neighbor_pos,
                        resin.set_value(multiface_face_property(opposite), true),
                        UpdateFlags::UPDATE_ALL,
                    );
                    placed_resin = Some(neighbor_pos);
                    return TraversalNodeStatus::Stop;
                }
                TraversalNodeStatus::Accept
            },
        );
        placed_resin
    }

    /// The resin clump `state` can take a face as: itself, or a fresh clump in air or
    /// still water.
    fn resin_for(state: BlockStateId) -> Option<BlockStateId> {
        if state.is_air() {
            return Some(vanilla_blocks::RESIN_CLUMP.default_state());
        }
        if state.get_block() == &vanilla_blocks::WATER && state.get_fluid_state().is_source() {
            return Some(
                vanilla_blocks::RESIN_CLUMP
                    .default_state()
                    .set_value(&BlockStateProperties::WATERLOGGED, true),
            );
        }
        (state.get_block() == &vanilla_blocks::RESIN_CLUMP).then_some(state)
    }

    /// Sends `count` trail particles between the creaking and the heart.
    fn emit_particles(&self, world: &World, count: i32, towards_creaking: bool) {
        let Some(creaking) = self.creaking_protector(world) else {
            return;
        };
        let color = if towards_creaking {
            CreakingEntity::CREAKING_ORANGE
        } else {
            CreakingEntity::CREAKING_GRAY
        };
        let mut random = LegacyRandom::from_seed(rand::random());
        let heart_corner = self.get_block_pos().0.as_dvec3();
        for _ in 0..count {
            let bounding_box = creaking.bounding_box();
            let mut source = bounding_box.min_corner()
                + DVec3::new(
                    random.next_f64() * bounding_box.width(),
                    random.next_f64() * bounding_box.height(),
                    random.next_f64() * bounding_box.depth(),
                );
            let mut destination =
                heart_corner + DVec3::new(random.next_f64(), random.next_f64(), random.next_f64());
            if towards_creaking {
                (source, destination) = (destination, source);
            }

            let duration = random.next_i32_bounded(TRAIL_DURATION_VARIANCE) + MIN_TRAIL_DURATION;
            world.send_particles_with_options(
                ParticleData::new(
                    &vanilla_particle_types::TRAIL,
                    TrailParticleOption::new(destination, color, duration),
                ),
                true,
                true,
                source,
                1,
                DVec3::ZERO,
                0.0,
            );
        }
    }

    /// Unlinks the creaking: tears it down, or with a `damage_source` kills it so it
    /// twitches before crumbling.
    pub fn remove_protector(&self, damage_source: Option<&DamageSource>) {
        let Some(world) = self.get_level() else {
            return;
        };
        let Some(entity) = self.creaking_protector(&world) else {
            return;
        };
        let Some(creaking) = entity.downcast_ref::<CreakingEntity>() else {
            return;
        };
        match damage_source {
            None => creaking.tear_down(),
            Some(source) => {
                creaking.creaking_death_effects(source);
                creaking.set_tearing_down();
                creaking.set_health(0.0);
            }
        }
        self.clear_creaking_info();
    }

    /// Whether `creaking` is this heart's protector.
    #[must_use]
    pub fn is_protector(&self, creaking: &CreakingEntity) -> bool {
        let Some(world) = self.get_level() else {
            return false;
        };
        self.creaking_protector(&world)
            .is_some_and(|entity| ptr::addr_eq(Arc::as_ptr(&entity), ptr::from_ref(creaking)))
    }

    /// The comparator output as of the last tick.
    #[must_use]
    pub fn analog_output_signal(&self) -> i32 {
        self.data.lock().output_signal
    }

    /// Full while the creaking is home, falling to none as it roams away.
    fn compute_analog_output_signal(&self, world: &World) -> i32 {
        let linked = self.data.lock().creaking_info.is_some();
        if !linked || self.creaking_protector(world).is_none() {
            return 0;
        }
        let distance = self.distance_to_creaking(world);
        let scaled_distance =
            distance.clamp(0.0, CREAKING_ROAMING_RADIUS) / CREAKING_ROAMING_RADIUS;
        MAX_REDSTONE_SIGNAL - (scaled_distance * f64::from(MAX_REDSTONE_SIGNAL)).floor() as i32
    }
}

impl BlockEntity for CreakingHeartBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn pre_remove_side_effects(&self, _pos: BlockPos, _state: BlockStateId) {
        self.remove_protector(None);
    }

    /// Vanilla also marks the heart changed here; loading happens before the heart joins
    /// its chunk, where Steel must not notify neighbors.
    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        let uuid = nbt
            .int_array(CREAKING_NBT_KEY)
            .and_then(|ints| Uuid::from_int_array(&ints));
        let mut data = self.data.lock();
        data.creaking_info = uuid.map(CreakingInfo::Uuid);
        if uuid.is_some() {
            data.ticks_existed = 0;
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let uuid = self
            .data
            .lock()
            .creaking_info
            .as_ref()
            .map(CreakingInfo::uuid);
        if let Some(uuid) = uuid {
            nbt.insert(
                CREAKING_NBT_KEY,
                NbtTag::IntArray(uuid.to_int_array().to_vec()),
            );
        }
    }

    fn get_update_tag(&self) -> Option<NbtCompound> {
        Some(self.save_custom_only())
    }

    fn tick(&self, world: &Arc<World>) {
        self.server_tick(world, self.get_block_pos(), self.get_block_state());
    }
}
