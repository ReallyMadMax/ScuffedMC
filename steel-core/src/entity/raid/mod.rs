//! Vanilla `net.minecraft.world.entity.raid` with `PatrollingMonster`: the raids that a
//! bad omen brings on a village, and the raiders who patrol, join raids and celebrate.
//!
//! `PatrollingMonster` is folded into [`Raider`], since `Raider` is its only subclass.

mod banner;
mod glue;
pub(crate) mod goals;
#[expect(
    clippy::module_inception,
    reason = "vanilla's raid package holds its Raid class"
)]
mod raid;
mod raids;
#[cfg(test)]
mod tests;

pub use banner::{is_ominous_banner, ominous_banner};
pub(crate) use glue::raider_entity;
pub use raid::{Raid, RaidStatus, num_groups};
pub use raids::Raids;
pub(crate) use raids::SavedRaids;

use std::sync::Arc;

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_protocol::packets::game::CTakeItemEntity;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entities;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::RandomSource;
use steel_utils::{BlockPos, ChunkPos};

use crate::chunk::light::LightLayer;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::mob::REPLACED_EQUIPMENT_DROP_BIAS;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Monster, RemovalReason, SharedEntity, SpawnGroupData,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

/// Vanilla `PatrollingMonster.finalizeSpawn`: the chance a mob spawned some other way
/// becomes a patrol leader.
const PATROL_LEADER_CHANCE: f32 = 0.06;
/// Vanilla `setDropChance(HEAD, 2.0F)`: the leader's banner always drops.
pub(crate) const BANNER_DROP_CHANCE: f32 = 2.0;
/// Vanilla `removeWhenFarAway`: a patrolling mob despawns only beyond 128 blocks.
const PATROL_DESPAWN_DISTANCE_SQR: f64 = 16_384.0;
/// Vanilla `findPatrolTarget`: a target up to 500 blocks away on each axis.
const PATROL_TARGET_SPREAD: i32 = 1000;
const PATROL_TARGET_OFFSET: i32 = 500;
/// Vanilla `checkPatrollingMonsterSpawnRules`: no patrols where block light is above 8.
const MAX_PATROL_BLOCK_LIGHT: u8 = 8;
/// Vanilla `aiStep`: a raider out of a raid looks for one every second.
const RAID_SEARCH_INTERVAL: i64 = 20;
/// Vanilla `updateNoActionTime`: raiders idle twice as fast.
const NO_ACTION_TIME_INCREMENT: i32 = 2;

/// NBT keys of vanilla `PatrollingMonster` and `Raider`.
const TAG_PATROL_TARGET: &str = "patrol_target";
const TAG_PATROL_LEADER: &str = "PatrolLeader";
const TAG_PATROLLING: &str = "Patrolling";
const TAG_WAVE: &str = "Wave";
const TAG_CAN_JOIN_RAID: &str = "CanJoinRaid";
const TAG_RAID_ID: &str = "RaidId";

#[derive(Default)]
struct RaiderState {
    patrol_target: Option<BlockPos>,
    patrol_leader: bool,
    patrolling: bool,
    raid: Option<Arc<Raid>>,
    /// A saved `RaidId` not yet matched to its raid; resolved on the next AI step,
    /// where the raider has its shared handle.
    pending_raid_id: Option<i32>,
    wave: i32,
    can_join_raid: bool,
    ticks_outside_raid: i32,
}

/// The patrol and raid state every raider keeps.
#[derive(Default)]
pub struct RaiderBase {
    state: SyncMutex<RaiderState>,
}

impl RaiderBase {
    /// A raider out of any patrol or raid.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// Vanilla `Raider` (with `PatrollingMonster`): a monster that patrols, joins raids and
/// celebrates when the village falls.
pub trait Raider: Monster {
    /// The shared patrol and raid state.
    fn raider_base(&self) -> &RaiderBase;

    /// Vanilla `isCelebrating` (synced).
    fn is_celebrating(&self) -> bool;

    /// Vanilla `setCelebrating`.
    fn set_celebrating(&self, celebrating: bool);

    /// Vanilla `applyRaidBuffs`: gear a raider joining wave `wave` gets.
    fn apply_raid_buffs(&self, world: &Arc<World>, wave: i32, is_captain: bool);

    /// Vanilla `getCelebrateSound`.
    fn celebrate_sound(&self) -> SoundEventRef;

    /// Vanilla `canBeLeader`: whether it can lead a patrol or raid wave.
    fn can_be_leader(&self) -> bool {
        true
    }

    // --- Per-kind hooks the glue calls ---

    /// Runs before the raider part of the AI step (the witch's potions).
    fn raider_pre_ai_step(&self, _entity: &SharedEntity) {}

    /// Runs after the monster's AI step (the ravager's roar and stun).
    fn raider_post_ai_step(&self, _entity: &SharedEntity) {}

    /// The kind's `finalizeSpawn` work before the raider rules (gear, enchantments).
    fn raider_finalize_spawn_extra(
        &self,
        _level: &dyn ServerLevelAccessor,
        _difficulty: DifficultyInstance,
        _spawn_reason: EntitySpawnReason,
    ) {
    }

    /// Saves the kind's own state after the raider's.
    fn save_raider_extra(&self, _nbt: &mut NbtCompound) {}

    /// Loads the kind's own state after the raider's.
    fn load_raider_extra(&self, _nbt: BorrowedNbtCompoundView<'_, '_>) {}

    /// Picks up an item the raider banner rule left (vanilla `super.pickUpItem`).
    fn raider_pick_up_other(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        self.mob_pick_up_item(world, item_entity);
    }

    /// Vanilla `getWalkTargetValue`.
    fn raider_walk_target_value(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        self.get_walk_target_value_monster(pos, level)
    }

    // --- PatrollingMonster ---

    /// Vanilla `getPatrolTarget`.
    fn patrol_target(&self) -> Option<BlockPos> {
        self.raider_base().state.lock().patrol_target
    }

    /// Vanilla `setPatrolTarget`: also starts patrolling.
    fn set_patrol_target(&self, target: BlockPos) {
        let mut state = self.raider_base().state.lock();
        state.patrol_target = Some(target);
        state.patrolling = true;
    }

    /// Vanilla `hasPatrolTarget`.
    fn has_patrol_target(&self) -> bool {
        self.patrol_target().is_some()
    }

    /// Vanilla `isPatrolLeader`.
    fn is_patrol_leader(&self) -> bool {
        self.raider_base().state.lock().patrol_leader
    }

    /// Vanilla `setPatrolLeader`: also starts patrolling.
    fn set_patrol_leader(&self, leader: bool) {
        let mut state = self.raider_base().state.lock();
        state.patrol_leader = leader;
        state.patrolling = true;
    }

    /// Vanilla `isPatrolling`.
    fn is_patrolling(&self) -> bool {
        self.raider_base().state.lock().patrolling
    }

    /// Vanilla `setPatrolling`.
    fn set_patrolling(&self, patrolling: bool) {
        self.raider_base().state.lock().patrolling = patrolling;
    }

    /// Vanilla `Raider.canJoinPatrol`: not while in an active raid.
    fn can_join_patrol(&self) -> bool {
        !self.has_active_raid()
    }

    /// Vanilla `findPatrolTarget`: somewhere up to 500 blocks away.
    fn find_patrol_target(&self) {
        let x = -PATROL_TARGET_OFFSET + rand::random_range(0..PATROL_TARGET_SPREAD);
        let z = -PATROL_TARGET_OFFSET + rand::random_range(0..PATROL_TARGET_SPREAD);
        let target = self.block_position().offset(x, 0, z);
        let mut state = self.raider_base().state.lock();
        state.patrol_target = Some(target);
        state.patrolling = true;
    }

    // --- Raider ---

    /// Vanilla `canJoinRaid`.
    fn can_join_raid(&self) -> bool {
        self.raider_base().state.lock().can_join_raid
    }

    /// Vanilla `setCanJoinRaid`.
    fn set_can_join_raid(&self, can_join_raid: bool) {
        self.raider_base().state.lock().can_join_raid = can_join_raid;
    }

    /// Vanilla `getCurrentRaid`.
    fn current_raid(&self) -> Option<Arc<Raid>> {
        self.raider_base().state.lock().raid.clone()
    }

    /// Vanilla `setCurrentRaid`.
    fn set_current_raid(&self, raid: Option<Arc<Raid>>) {
        let mut state = self.raider_base().state.lock();
        state.raid = raid;
        state.pending_raid_id = None;
    }

    /// Vanilla `getWave`.
    fn wave(&self) -> i32 {
        self.raider_base().state.lock().wave
    }

    /// Vanilla `setWave`.
    fn set_wave(&self, wave: i32) {
        self.raider_base().state.lock().wave = wave;
    }

    /// Vanilla `getTicksOutsideRaid`.
    fn ticks_outside_raid(&self) -> i32 {
        self.raider_base().state.lock().ticks_outside_raid
    }

    /// Vanilla `setTicksOutsideRaid`.
    fn set_ticks_outside_raid(&self, ticks: i32) {
        self.raider_base().state.lock().ticks_outside_raid = ticks;
    }

    /// Vanilla `isCaptain`: a patrol leader wearing the ominous banner.
    fn is_captain(&self) -> bool {
        let banner = self.equipment_in_slot(EquipmentSlot::Head);
        !banner.is_empty() && is_ominous_banner(&banner) && self.is_patrol_leader()
    }

    /// Vanilla `hasRaid`: in a raid, or standing in one.
    fn has_raid(&self) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        self.current_raid().is_some() || world.raids.raid_at(self.block_position()).is_some()
    }

    /// Vanilla `hasActiveRaid`.
    fn has_active_raid(&self) -> bool {
        self.current_raid().is_some_and(|raid| raid.is_active())
    }

    /// The raider part of vanilla `aiStep`, before the monster's: joins a raid it stands
    /// in, and stays restless while it fights players or golems in one.
    fn raider_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.resolve_saved_raid(&world, entity);
        if !LivingEntity::is_alive(self) || !self.can_join_raid() {
            return;
        }
        match self.current_raid() {
            None => {
                if world.game_time() % RAID_SEARCH_INTERVAL == 0
                    && let Some(raid) = world.raids.raid_at(self.block_position())
                    && Raids::can_join_raid(self)
                {
                    raid.join_raid(&world, raid.groups_spawned(), entity, None, true);
                }
            }
            Some(_) => {
                if self.target().is_some_and(|target| {
                    target.entity_type() == &vanilla_entities::PLAYER
                        || target.entity_type() == &vanilla_entities::IRON_GOLEM
                }) {
                    self.set_no_action_time(0);
                }
            }
        }
    }

    /// The load half of vanilla `readAdditionalSaveData`'s `RaidId`: rejoins the saved
    /// raid's wave and leadership once the raider has its shared handle.
    fn resolve_saved_raid(&self, world: &Arc<World>, entity: &SharedEntity) {
        let Some(raid_id) = self.raider_base().state.lock().pending_raid_id.take() else {
            return;
        };
        let Some(raid) = world.raids.get(raid_id) else {
            return;
        };
        self.raider_base().state.lock().raid = Some(Arc::clone(&raid));
        let wave = self.wave();
        raid.add_wave_mob(world, wave, entity, false);
        if self.is_patrol_leader() {
            raid.set_leader(wave, entity);
        }
    }

    /// Vanilla `Raider.updateNoActionTime`: raiders idle twice as fast, in any light.
    fn raider_update_no_action_time(&self) {
        self.set_no_action_time(self.no_action_time() + NO_ACTION_TIME_INCREMENT);
    }

    /// The raider part of vanilla `die`: leaves the raid, losing its leader and crediting
    /// a player killer as a hero.
    fn raider_die(&self, source: &DamageSource) {
        let Some(world) = self.level() else {
            return;
        };
        let Some(raid) = self.current_raid() else {
            return;
        };
        if self.is_patrol_leader() {
            raid.remove_leader(self.wave());
        }
        if let Some(killer) = source.causing_entity()
            && killer.entity_type() == &vanilla_entities::PLAYER
        {
            raid.add_hero_of_the_village(killer.uuid());
        }
        raid.remove_from_raid(&world, self, false);
    }

    /// Vanilla `Raider.hurtServer`'s boss bar refresh, before the damage.
    fn raider_before_hurt(&self) {
        if let Some(raid) = self.current_raid()
            && raid.is_active()
        {
            raid.update_bossbar();
        }
    }

    /// Vanilla `Raider.pickUpItem`: in an active raid with no leader, a raider takes up
    /// an ominous banner and leads the wave. Returns whether it did.
    fn raider_pick_up_banner(&self, world: &Arc<World>, item_entity: &ItemEntity) -> bool {
        let item = item_entity.get_item();
        let Some(raid) = self.current_raid().filter(|raid| raid.is_active()) else {
            return false;
        };
        if raid.leader(self.wave()).is_some() || !is_ominous_banner(&item) {
            return false;
        }
        let Some(entity) = world.get_entity_by_id(self.id()) else {
            return false;
        };
        let slot = EquipmentSlot::Head;
        let current = self.equipment_in_slot(slot);
        let drop_chance = self.equipment_drop_chance(slot);
        if !current.is_empty()
            && (rand::random::<f32>() - REPLACED_EQUIPMENT_DROP_BIAS).max(0.0) < drop_chance
        {
            self.spawn_at_location(current, 0.0);
        }
        // TODO(advancements): vanilla `onItemPickup`.
        self.living_base()
            .equipment()
            .lock()
            .set(slot, item.clone());
        // Vanilla `take(entity, count)` then `discard()`.
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), item.count()),
            None,
        );
        item_entity.set_removed(RemovalReason::Discarded);
        raid.set_leader(self.wave(), &entity);
        self.set_patrol_leader(true);
        true
    }

    /// Vanilla `Raider.removeWhenFarAway` over `PatrollingMonster`'s: never while in a
    /// raid, and a patrol only far away.
    fn raider_remove_when_far_away(&self, dist_sqr: f64) -> bool {
        if self.current_raid().is_some() {
            return false;
        }
        !self.is_patrolling() || dist_sqr > PATROL_DESPAWN_DISTANCE_SQR
    }

    /// Vanilla `Raider.requiresCustomPersistence`'s raid half.
    fn raider_requires_custom_persistence(&self) -> bool {
        self.current_raid().is_some()
    }

    /// Vanilla `Raider.finalizeSpawn` and `PatrollingMonster.finalizeSpawn`, before the
    /// mob's own: who may join raids, patrol leaders and their banners.
    fn raider_finalize_spawn(&self, spawn_reason: EntitySpawnReason) {
        self.set_can_join_raid(
            self.entity_type() != &vanilla_entities::WITCH
                || spawn_reason != EntitySpawnReason::Natural,
        );
        if !matches!(
            spawn_reason,
            EntitySpawnReason::Patrol | EntitySpawnReason::Event | EntitySpawnReason::Structure
        ) && rand::random::<f32>() < PATROL_LEADER_CHANCE
            && self.can_be_leader()
        {
            self.raider_base().state.lock().patrol_leader = true;
        }
        if self.is_patrol_leader() {
            self.living_base()
                .equipment()
                .lock()
                .set(EquipmentSlot::Head, ominous_banner());
            self.set_equipment_drop_chance(EquipmentSlot::Head, BANNER_DROP_CHANCE);
        }
        if spawn_reason == EntitySpawnReason::Patrol {
            self.raider_base().state.lock().patrolling = true;
        }
    }

    /// Vanilla `PatrollingMonster` and `Raider` `addAdditionalSaveData`.
    fn save_raider(&self, nbt: &mut NbtCompound) {
        let (target, leader, patrolling, wave, can_join, raid) = {
            let state = self.raider_base().state.lock();
            (
                state.patrol_target,
                state.patrol_leader,
                state.patrolling,
                state.wave,
                state.can_join_raid,
                state.raid.clone(),
            )
        };
        if let Some(target) = target {
            nbt.insert(
                TAG_PATROL_TARGET,
                NbtTag::IntArray(vec![target.x(), target.y(), target.z()]),
            );
        }
        nbt.insert(TAG_PATROL_LEADER, leader);
        nbt.insert(TAG_PATROLLING, patrolling);
        nbt.insert(TAG_WAVE, wave);
        nbt.insert(TAG_CAN_JOIN_RAID, can_join);
        if let (Some(raid), Some(world)) = (raid, self.level())
            && let Some(id) = world.raids.id_of(&raid)
        {
            nbt.insert(TAG_RAID_ID, id);
        }
    }

    /// Vanilla `PatrollingMonster` and `Raider` `readAdditionalSaveData`. The raid itself is
    /// looked up on the next AI step.
    fn load_raider(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let mut state = self.raider_base().state.lock();
        state.patrol_target = nbt
            .int_array(TAG_PATROL_TARGET)
            .filter(|coords| coords.len() == 3)
            .map(|coords| BlockPos::new(coords[0], coords[1], coords[2]));
        state.patrol_leader = nbt
            .byte_value(TAG_PATROL_LEADER)
            .is_some_and(|value| value != 0);
        state.patrolling = nbt
            .byte_value(TAG_PATROLLING)
            .is_some_and(|value| value != 0);
        state.wave = nbt.int_value(TAG_WAVE).unwrap_or(0);
        state.can_join_raid = nbt
            .byte_value(TAG_CAN_JOIN_RAID)
            .is_some_and(|value| value != 0);
        state.pending_raid_id = nbt.int_value(TAG_RAID_ID);
    }
}

/// Vanilla `PatrollingMonster.checkPatrollingMonsterSpawnRules`: dark enough by block
/// light, then the any-light monster rule.
pub(crate) fn check_patrolling_monster_spawn_rules<T: Monster>(
    entity_type: EntityTypeRef,
    level: &dyn ServerLevelAccessor,
    spawn_reason: EntitySpawnReason,
    pos: BlockPos,
    random: &mut RandomSource,
) -> bool {
    level.brightness(LightLayer::Block, pos) <= MAX_PATROL_BLOCK_LIGHT
        && T::check_any_light_monster_spawn_rules(entity_type, level, spawn_reason, pos, random)
}

/// The finalize part of every raider's [`Mob::finalize_spawn`]: the raider rules, then
/// the mob's.
pub(crate) fn finalize_raider_spawn<T: Raider + ?Sized>(
    raider: &T,
    level: &dyn ServerLevelAccessor,
    difficulty: DifficultyInstance,
    spawn_reason: EntitySpawnReason,
    group_data: Option<SpawnGroupData>,
) -> Option<SpawnGroupData> {
    raider.raider_finalize_spawn(spawn_reason);
    raider.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
}

/// Vanilla `instanceof Raider`.
#[must_use]
pub fn raider_of(entity: &dyn Entity) -> Option<&dyn Raider> {
    entity.as_raider()
}
