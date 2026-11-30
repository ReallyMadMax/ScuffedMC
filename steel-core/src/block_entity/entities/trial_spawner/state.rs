//! Vanilla `TrialSpawner.tickServer` and `TrialSpawnerState.tickAndGetNext`.
//!
//! VANILLA CLIENT-LOCAL: `tickClient` (state particles, spinning mob, ambient sounds)
//! and `TrialSpawnerState`'s particle emission and spin speeds only run on clients.

use std::sync::Arc;

use steel_registry::blocks::properties::TrialSpawnerState;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_game_rules};
use steel_utils::BlockPos;
use steel_utils::types::Difficulty;
use uuid::Uuid;

use super::TrialSpawnerBlockEntity;
use crate::block_entity::entities::{choose_weighted, level_random};
use crate::world::World;

/// Vanilla `TrialSpawnerState.DELAY_BEFORE_EJECT_AFTER_KILLING_LAST_MOB`, in ticks.
const DELAY_BEFORE_EJECT_AFTER_KILLING_LAST_MOB: f32 = 40.0;
/// Vanilla `TrialSpawnerState.TIME_BETWEEN_EACH_EJECTION`, in ticks.
const TIME_BETWEEN_EACH_EJECTION: f32 = 30.0;
/// Vanilla `TrialSpawner.MAX_MOB_TRACKING_DISTANCE`: mobs farther than this many blocks
/// from the spawner stop counting toward the trial.
const MAX_MOB_TRACKING_DISTANCE: i64 = 47;
const SHUTTER_SOUND_VOLUME: f32 = 1.0;
const SHUTTER_SOUND_PITCH: f32 = 1.0;

/// Vanilla `TrialSpawner.canSpawnInLevel`, without the test-only override.
fn can_spawn_in_level(world: &World) -> bool {
    world.get_game_rule(&vanilla_game_rules::SPAWNER_BLOCKS_WORK)
        && world.difficulty() != Difficulty::Peaceful
        && world.get_game_rule(&vanilla_game_rules::SPAWN_MOBS)
}

/// Vanilla `Vec3i.distSqr`, in exact integer arithmetic.
fn block_distance_sqr(left: BlockPos, right: BlockPos) -> i64 {
    let dx = i64::from(left.x()) - i64::from(right.x());
    let dy = i64::from(left.y()) - i64::from(right.y());
    let dz = i64::from(left.z()) - i64::from(right.z());
    dx * dx + dy * dy + dz * dz
}

/// Vanilla `shouldMobBeUntracked`.
fn should_mob_be_untracked(world: &Arc<World>, spawner_pos: BlockPos, id: Uuid) -> bool {
    let Some(entity) = world.get_entity_by_uuid(&id) else {
        return true;
    };
    !entity.is_alive()
        || !entity
            .level()
            .is_some_and(|level| Arc::ptr_eq(&level, world))
        || block_distance_sqr(entity.block_position(), spawner_pos)
            > MAX_MOB_TRACKING_DISTANCE * MAX_MOB_TRACKING_DISTANCE
}

fn play_shutter_sound(world: &World, pos: BlockPos, sound: SoundEventRef) {
    world.play_block_sound(sound, pos, SHUTTER_SOUND_VOLUME, SHUTTER_SOUND_PITCH, None);
}

impl TrialSpawnerBlockEntity {
    /// Vanilla `TrialSpawner.tickServer`.
    pub(super) fn tick_server(&self, world: &Arc<World>, pos: BlockPos, is_ominous: bool) {
        let current_mobs = {
            let mut spawner = self.spawner.lock();
            spawner.is_ominous = is_ominous;
            spawner.data.current_mobs.clone()
        };
        let current_state = self.trial_state();
        let untracked: Vec<Uuid> = current_mobs
            .into_iter()
            .filter(|id| should_mob_be_untracked(world, pos, *id))
            .collect();
        if !untracked.is_empty() {
            let mut spawner = self.spawner.lock();
            spawner
                .data
                .current_mobs
                .retain(|id| !untracked.contains(id));
            spawner.data.next_mob_spawns_at =
                world.game_time() + i64::from(spawner.active_config().ticks_between_spawn);
        }

        let next_state = self.tick_and_get_next(current_state, world, pos);
        if next_state != current_state {
            self.set_state(world, next_state);
        }
    }

    /// Vanilla `TrialSpawnerState.tickAndGetNext`.
    ///
    /// Vanilla reads `activeConfig()` once up front, so a spawner that turns ominous
    /// during this tick's player detection finishes the tick with its normal config.
    fn tick_and_get_next(
        &self,
        state: TrialSpawnerState,
        world: &Arc<World>,
        pos: BlockPos,
    ) -> TrialSpawnerState {
        let config_is_ominous = self.spawner.lock().is_ominous;
        match state {
            // Vanilla asks for the display entity of `WAITING_FOR_PLAYERS`, which always
            // has a spinning mob.
            TrialSpawnerState::Inactive => {
                if self.get_or_create_display_entity(world) {
                    TrialSpawnerState::WaitingForPlayers
                } else {
                    state
                }
            }
            TrialSpawnerState::WaitingForPlayers => self.tick_waiting_for_players(world, pos),
            TrialSpawnerState::Active => self.tick_active(world, pos, config_is_ominous),
            TrialSpawnerState::WaitingForRewardEjection => {
                self.tick_waiting_for_reward_ejection(world, pos)
            }
            TrialSpawnerState::EjectingReward => {
                self.tick_ejecting_reward(world, pos, config_is_ominous)
            }
            TrialSpawnerState::Cooldown => self.tick_cooldown(world, pos),
        }
    }

    fn tick_waiting_for_players(&self, world: &Arc<World>, pos: BlockPos) -> TrialSpawnerState {
        let state = TrialSpawnerState::WaitingForPlayers;
        if !can_spawn_in_level(world) {
            self.spawner.lock().data.reset_statistics();
            return state;
        }
        if !self.has_mob_to_spawn(world, &mut level_random()) {
            return TrialSpawnerState::Inactive;
        }
        self.try_detect_players(world, pos);
        if self.spawner.lock().data.detected_players.is_empty() {
            state
        } else {
            TrialSpawnerState::Active
        }
    }

    fn tick_active(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        config_is_ominous: bool,
    ) -> TrialSpawnerState {
        let state = TrialSpawnerState::Active;
        let mut random = level_random();
        if !can_spawn_in_level(world) {
            self.spawner.lock().data.reset_statistics();
            return TrialSpawnerState::WaitingForPlayers;
        }
        if !self.has_mob_to_spawn(world, &mut random) {
            return TrialSpawnerState::Inactive;
        }
        let additional_players = self.spawner.lock().data.count_additional_players(pos);
        self.try_detect_players(world, pos);
        if self.is_ominous() {
            self.spawn_ominous_item_spawner(world, pos, &mut random);
        }

        let game_time = world.game_time();
        let (finished, all_died, ready) = {
            let spawner = self.spawner.lock();
            let config = spawner.config.config(config_is_ominous);
            (
                spawner
                    .data
                    .has_finished_spawning_all_mobs(config, additional_players),
                spawner.data.have_all_current_mobs_died(),
                spawner
                    .data
                    .is_ready_to_spawn_next_mob(game_time, config, additional_players),
            )
        };
        if finished {
            if all_died {
                let mut spawner = self.spawner.lock();
                spawner.data.cooldown_ends_at =
                    game_time + i64::from(spawner.config.target_cooldown_length);
                spawner.data.total_mobs_spawned = 0;
                spawner.data.next_mob_spawns_at = 0;
                return TrialSpawnerState::WaitingForRewardEjection;
            }
        } else if ready && let Some(id) = self.spawn_mob(world, pos, &mut random) {
            let picked_next_spawn_data = {
                let mut spawner = self.spawner.lock();
                let spawner = &mut *spawner;
                if !spawner.data.current_mobs.contains(&id) {
                    spawner.data.current_mobs.push(id);
                }
                spawner.data.total_mobs_spawned = spawner.data.total_mobs_spawned.wrapping_add(1);
                let config = spawner.config.config(config_is_ominous);
                spawner.data.next_mob_spawns_at = game_time + i64::from(config.ticks_between_spawn);
                let picked =
                    choose_weighted(&config.spawn_potentials, |entry| entry.weight, &mut random)
                        .map(|index| config.spawn_potentials[index].data.clone());
                let picked_any = picked.is_some();
                if picked_any {
                    spawner.data.next_spawn_data = picked;
                }
                picked_any
            };
            if picked_next_spawn_data {
                self.mark_updated(world);
            }
        }
        state
    }

    fn tick_waiting_for_reward_ejection(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
    ) -> TrialSpawnerState {
        let ready = {
            let spawner = self.spawner.lock();
            spawner.data.is_ready_to_open_shutter(
                world.game_time(),
                DELAY_BEFORE_EJECT_AFTER_KILLING_LAST_MOB,
                spawner.config.target_cooldown_length,
            )
        };
        if !ready {
            return TrialSpawnerState::WaitingForRewardEjection;
        }
        play_shutter_sound(world, pos, &sound_events::BLOCK_TRIAL_SPAWNER_OPEN_SHUTTER);
        TrialSpawnerState::EjectingReward
    }

    fn tick_ejecting_reward(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        config_is_ominous: bool,
    ) -> TrialSpawnerState {
        let state = TrialSpawnerState::EjectingReward;
        let (ready, no_players) = {
            let spawner = self.spawner.lock();
            (
                spawner.data.is_ready_to_eject_items(
                    world.game_time(),
                    TIME_BETWEEN_EACH_EJECTION,
                    spawner.config.target_cooldown_length,
                ),
                spawner.data.detected_players.is_empty(),
            )
        };
        if !ready {
            return state;
        }
        if no_players {
            play_shutter_sound(world, pos, &sound_events::BLOCK_TRIAL_SPAWNER_CLOSE_SHUTTER);
            self.spawner.lock().data.ejecting_loot_table = None;
            return TrialSpawnerState::Cooldown;
        }

        let table = {
            let mut spawner = self.spawner.lock();
            let spawner = &mut *spawner;
            if spawner.data.ejecting_loot_table.is_none() {
                let tables = &spawner
                    .config
                    .config(config_is_ominous)
                    .loot_tables_to_eject;
                spawner.data.ejecting_loot_table =
                    choose_weighted(tables, |entry| entry.weight, &mut level_random())
                        .map(|index| tables[index].data.clone());
            }
            spawner.data.ejecting_loot_table.clone()
        };
        if let Some(table) = table {
            Self::eject_reward(world, pos, &table);
        }
        let mut spawner = self.spawner.lock();
        if !spawner.data.detected_players.is_empty() {
            spawner.data.detected_players.remove(0);
        }
        state
    }

    fn tick_cooldown(&self, world: &Arc<World>, pos: BlockPos) -> TrialSpawnerState {
        self.try_detect_players(world, pos);
        if !self.spawner.lock().data.detected_players.is_empty() {
            let mut spawner = self.spawner.lock();
            spawner.data.total_mobs_spawned = 0;
            spawner.data.next_mob_spawns_at = 0;
            return TrialSpawnerState::Active;
        }
        if self
            .spawner
            .lock()
            .data
            .is_cooldown_finished(world.game_time())
        {
            self.remove_ominous(world, pos);
            self.spawner.lock().data.reset();
            return TrialSpawnerState::WaitingForPlayers;
        }
        TrialSpawnerState::Cooldown
    }
}
