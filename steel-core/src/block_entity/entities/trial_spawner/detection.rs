//! Vanilla `TrialSpawnerStateData.tryDetectPlayers` and the ominous transition it drives.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::TrialSpawnerState;
use steel_registry::{level_events, vanilla_mob_effects};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, PackedBlockPos};
use uuid::Uuid;

use super::{FlameParticle, OMINOUS, TrialSpawnerBlockEntity};
use crate::block_entity::player_detector::{PlayerDetector, eye_position};
use crate::entity::{LivingEntity as _, MobEffectInstance, RemovalReason};
use crate::player::Player;
use crate::world::World;

/// The detector `TrialSpawnerBlockEntity.createDefaultSpawner` picks outside debug builds.
const PLAYER_DETECTOR: PlayerDetector = PlayerDetector::NoCreativePlayers;
/// Vanilla `TrialSpawnerStateData.DELAY_BETWEEN_PLAYER_SCANS`, in ticks.
const DELAY_BETWEEN_PLAYER_SCANS: i64 = 20;
/// Vanilla `TrialSpawner.DETECT_PLAYER_SPAWN_BUFFER`: ticks before the first mob of a
/// newly joined player.
const DETECT_PLAYER_SPAWN_BUFFER: i64 = 40;
/// Vanilla `TrialSpawnerStateData.TRIAL_OMEN_PER_BAD_OMEN_LEVEL`, in ticks.
const TRIAL_OMEN_PER_BAD_OMEN_LEVEL: i32 = 18_000;
/// Become-ominous event data at the omen holder; clients play the sound quieter.
const BECOME_OMINOUS_AT_PLAYER: i32 = 0;
/// Become-ominous event data at the spawner itself.
const BECOME_OMINOUS_AT_SPAWNER: i32 = 1;

/// The omen that turned a spawner ominous.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OminousEffect {
    TrialOmen,
    BadOmen,
}

/// Vanilla `findPlayerWithOminousEffect`: the first trial omen holder, else the last
/// bad omen holder.
fn find_player_with_ominous_effect(
    world: &World,
    players: &[Uuid],
) -> Option<(Arc<Player>, OminousEffect)> {
    let mut player_with_bad_omen = None;
    for uuid in players {
        let Some(player) = world.players.get_by_uuid(uuid) else {
            continue;
        };
        if player.has_mob_effect(vanilla_mob_effects::TRIAL_OMEN) {
            return Some((player, OminousEffect::TrialOmen));
        }
        if player.has_mob_effect(vanilla_mob_effects::BAD_OMEN) {
            player_with_bad_omen = Some(player);
        }
    }
    player_with_bad_omen.map(|player| (player, OminousEffect::BadOmen))
}

/// Vanilla `transformBadOmenIntoTrialOmen`: each bad omen level buys 15 minutes of
/// trial omen.
fn transform_bad_omen_into_trial_omen(player: &Player) {
    let Some(bad_omen) = player.mob_effect(vanilla_mob_effects::BAD_OMEN) else {
        return;
    };
    let amplifier = bad_omen.amplifier() + 1;
    let duration = TRIAL_OMEN_PER_BAD_OMEN_LEVEL.wrapping_mul(amplifier);
    player.remove_mob_effect(vanilla_mob_effects::BAD_OMEN);
    player.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::TRIAL_OMEN,
        duration,
        0,
    ));
}

impl TrialSpawnerBlockEntity {
    /// Vanilla `TrialSpawnerStateData.tryDetectPlayers`.
    pub(super) fn try_detect_players(&self, world: &Arc<World>, pos: BlockPos) {
        let game_time = world.game_time();
        let is_throttled = PackedBlockPos::from(pos).as_raw().wrapping_add(game_time)
            % DELAY_BETWEEN_PLAYER_SCANS
            != 0;
        if is_throttled {
            return;
        }
        let (is_ominous, range) = {
            let spawner = self.spawner.lock();
            (
                spawner.is_ominous,
                f64::from(spawner.config.required_player_range),
            )
        };
        if self.trial_state() == TrialSpawnerState::Cooldown && is_ominous {
            return;
        }

        let in_line_of_sight_players = PLAYER_DETECTOR.detect(world, pos, range, true);
        let mut became_ominous = false;
        if !is_ominous
            && !in_line_of_sight_players.is_empty()
            && let Some((player, effect)) =
                find_player_with_ominous_effect(world, &in_line_of_sight_players)
        {
            if effect == OminousEffect::BadOmen {
                transform_bad_omen_into_trial_omen(&player);
            }
            let eye = eye_position(&player);
            world.level_event(
                level_events::PARTICLES_TRIAL_SPAWNER_BECOME_OMINOUS,
                BlockPos::containing(eye.x, eye.y, eye.z),
                BECOME_OMINOUS_AT_PLAYER,
                None,
            );
            self.apply_ominous(world, pos);
            became_ominous = true;
        }

        if self.trial_state() == TrialSpawnerState::Cooldown && !became_ominous {
            return;
        }
        let searching_for_first_player = self.spawner.lock().data.detected_players.is_empty();
        let found_players = if searching_for_first_player {
            in_line_of_sight_players
        } else {
            PLAYER_DETECTOR.detect(world, pos, range, false)
        };
        let (added, detected_count, is_ominous) = {
            let mut spawner = self.spawner.lock();
            let added = spawner.data.add_detected_players(found_players);
            if added {
                spawner.data.next_mob_spawns_at =
                    (game_time + DETECT_PLAYER_SPAWN_BUFFER).max(spawner.data.next_mob_spawns_at);
            }
            (
                added,
                spawner.data.detected_players.len(),
                spawner.is_ominous,
            )
        };
        if added && !became_ominous {
            let event = if is_ominous {
                level_events::PARTICLES_TRIAL_SPAWNER_DETECT_PLAYER_OMINOUS
            } else {
                level_events::PARTICLES_TRIAL_SPAWNER_DETECT_PLAYER
            };
            world.level_event(event, pos, detected_count as i32, None);
        }
    }

    /// Vanilla `TrialSpawner.applyOminous`.
    fn apply_ominous(&self, world: &Arc<World>, pos: BlockPos) {
        world.set_block(
            pos,
            world.get_block_state(pos).set_value(OMINOUS, true),
            UpdateFlags::UPDATE_ALL,
        );
        world.level_event(
            level_events::PARTICLES_TRIAL_SPAWNER_BECOME_OMINOUS,
            pos,
            BECOME_OMINOUS_AT_SPAWNER,
            None,
        );
        self.spawner.lock().is_ominous = true;
        self.reset_after_becoming_ominous(world);
    }

    /// Vanilla `TrialSpawner.removeOminous`.
    pub(super) fn remove_ominous(&self, world: &Arc<World>, pos: BlockPos) {
        world.set_block(
            pos,
            world.get_block_state(pos).set_value(OMINOUS, false),
            UpdateFlags::UPDATE_ALL,
        );
        self.spawner.lock().is_ominous = false;
    }

    /// Vanilla `TrialSpawnerStateData.resetAfterBecomingOminous`: the normal trial's mobs
    /// vanish and the ominous trial starts over.
    fn reset_after_becoming_ominous(&self, world: &Arc<World>) {
        let current_mobs = self.spawner.lock().data.current_mobs.clone();
        for id in current_mobs {
            let Some(entity) = world.get_entity_by_uuid(&id) else {
                continue;
            };
            world.level_event(
                level_events::PARTICLES_TRIAL_SPAWNER_SPAWN_MOB_AT,
                entity.block_position(),
                FlameParticle::Normal.encode(),
                None,
            );
            if let Some(mob) = entity.as_mob() {
                mob.drop_preserved_equipment();
            }
            entity.set_removed(RemovalReason::Discarded);
        }

        let game_time = world.game_time();
        {
            let mut spawner = self.spawner.lock();
            let spawner = &mut *spawner;
            let ominous = spawner.config.ominous.value();
            if ominous
                .spawn_potentials
                .iter()
                .any(|potential| potential.weight > 0)
            {
                spawner.data.next_spawn_data = None;
            }
            spawner.data.total_mobs_spawned = 0;
            spawner.data.current_mobs.clear();
            spawner.data.next_mob_spawns_at = game_time + i64::from(ominous.ticks_between_spawn);
            spawner.data.cooldown_ends_at = game_time + ominous.ticks_between_item_spawners();
        }
        self.mark_updated(world);
    }
}
