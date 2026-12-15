//! Vanilla `Raids`: a world's raids by id, saved as `data/raids.toml`.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::DVec3;
use serde::{Deserialize, Serialize};
use steel_registry::vanilla_game_rules;
use steel_utils::BlockPos;
use steel_utils::locks::SyncMutex;
use steel_utils::saved_data::{SavedDataManager, names as saved_data_names};

use super::Raider;
use super::raid::{MAX_NO_ACTION_TIME, Raid, SavedRaid, VALID_RAID_RADIUS_SQR};
use crate::entity::{Entity as _, LivingEntity};
use crate::player::Player;
use crate::poi::{OccupationStatus, is_village_poi};
use crate::world::World;

/// Vanilla `createOrExtendRaid`: village POIs this close set the raid's center.
const RAID_CENTER_POI_RADIUS: i32 = 64;
/// Vanilla's first `nextId`; `getUniqueId` pre-increments it.
const FIRST_NEXT_ID: i32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedRaidWithId {
    id: i32,
    #[serde(flatten)]
    raid: SavedRaid,
}

/// The saved form (vanilla `Raids.CODEC`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavedRaids {
    raids: Vec<SavedRaidWithId>,
    next_id: i32,
    tick: i32,
}

impl Default for SavedRaids {
    fn default() -> Self {
        Self {
            raids: Vec::new(),
            next_id: FIRST_NEXT_ID,
            tick: 0,
        }
    }
}

struct RaidsState {
    raids: BTreeMap<i32, Arc<Raid>>,
    next_id: i32,
    tick: i32,
}

/// Vanilla `Raids`.
pub struct Raids {
    state: SyncMutex<RaidsState>,
}

impl Default for Raids {
    fn default() -> Self {
        Self::from_saved(SavedRaids::default())
    }
}

impl Raids {
    fn from_saved(saved: SavedRaids) -> Self {
        Self {
            state: SyncMutex::new(RaidsState {
                raids: saved
                    .raids
                    .iter()
                    .map(|entry| (entry.id, Arc::new(Raid::from_saved(&entry.raid))))
                    .collect(),
                next_id: saved.next_id,
                tick: saved.tick,
            }),
        }
    }

    pub(crate) fn to_saved(&self) -> SavedRaids {
        let state = self.state.lock();
        SavedRaids {
            raids: state
                .raids
                .iter()
                .map(|(&id, raid)| SavedRaidWithId {
                    id,
                    raid: raid.to_saved(),
                })
                .collect(),
            next_id: state.next_id,
            tick: state.tick,
        }
    }

    /// Loads the world's raids, or none when there is no saved data.
    pub(crate) async fn load(saved_data: &SavedDataManager) -> Self {
        match saved_data
            .load_or_default::<SavedRaids>(saved_data_names::RAIDS)
            .await
        {
            Ok(saved) => Self::from_saved(saved),
            Err(error) => {
                log::error!("Failed to load raids: {error}");
                Self::default()
            }
        }
    }

    /// Writes raids snapshotted by [`Self::to_saved`], returning whether it succeeded.
    pub(crate) async fn write(saved_data: &SavedDataManager, saved: &SavedRaids) -> bool {
        let result = saved_data.save(saved_data_names::RAIDS, saved).await;
        if let Err(error) = &result {
            log::error!("Failed to save raids: {error}");
        }
        result.is_ok()
    }

    /// Vanilla `get`.
    #[must_use]
    pub fn get(&self, id: i32) -> Option<Arc<Raid>> {
        self.state.lock().raids.get(&id).cloned()
    }

    /// Vanilla `getId`.
    #[must_use]
    pub fn id_of(&self, raid: &Arc<Raid>) -> Option<i32> {
        self.state
            .lock()
            .raids
            .iter()
            .find(|(_, seen)| Arc::ptr_eq(seen, raid))
            .map(|(&id, _)| id)
    }

    /// Every raid, for tests and debug output.
    #[must_use]
    pub fn all(&self) -> Vec<Arc<Raid>> {
        self.state.lock().raids.values().cloned().collect()
    }

    /// Vanilla `tick`: stops raids when the game rule is off and drops stopped ones. The
    /// raids tick outside the lock, since raiders look raids up while they spawn.
    pub fn tick(&self, world: &Arc<World>) {
        let raids_allowed = world.get_game_rule(&vanilla_game_rules::RAIDS);
        let raids: Vec<(i32, Arc<Raid>)> = {
            let mut state = self.state.lock();
            // Vanilla also marks the data dirty every 200 ticks; Steel saves raids with
            // the world.
            state.tick += 1;
            state
                .raids
                .iter()
                .map(|(&id, raid)| (id, Arc::clone(raid)))
                .collect()
        };
        for (id, raid) in raids {
            if !raids_allowed {
                raid.stop();
            }
            if raid.is_stopped() {
                self.state.lock().raids.remove(&id);
            } else {
                raid.tick(world);
            }
        }
    }

    /// Vanilla `canJoinRaid`: alive, allowed and not idle too long.
    pub fn can_join_raid<R: Raider + ?Sized>(raider: &R) -> bool {
        LivingEntity::is_alive(raider)
            && raider.can_join_raid()
            && raider.no_action_time() <= MAX_NO_ACTION_TIME
    }

    /// Vanilla `createOrExtendRaid`: starts a raid centered on the village around
    /// `raid_position`, or raises the omen of the raid already there.
    pub fn create_or_extend_raid(
        &self,
        world: &World,
        player: &Player,
        raid_position: BlockPos,
    ) -> Option<Arc<Raid>> {
        if player.is_spectator() || !world.get_game_rule(&vanilla_game_rules::RAIDS) {
            return None;
        }
        // Vanilla reads the `can_start_raid` environment attribute at the position; no
        // vanilla biome overrides it, so the dimension's value is used, as the respawn
        // anchor does.
        if !world.dimension_type.can_start_raid {
            return None;
        }
        let pois = world.poi_storage.lock().get_in_range(
            &is_village_poi,
            raid_position,
            RAID_CENTER_POI_RADIUS,
            OccupationStatus::Occupied,
        );
        let center = if pois.is_empty() {
            raid_position
        } else {
            let total = pois.iter().fold(DVec3::ZERO, |sum, (pos, _)| {
                sum + DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()))
            });
            let average = total / pois.len() as f64;
            BlockPos::containing(average.x, average.y, average.z)
        };

        let raid = self
            .raid_at(center)
            .unwrap_or_else(|| Arc::new(Raid::new(center, world.difficulty())));
        if !raid.is_started() && self.id_of(&raid).is_none() {
            let mut state = self.state.lock();
            state.next_id += 1;
            let id = state.next_id;
            state.raids.insert(id, Arc::clone(&raid));
        }
        if !raid.is_started() || raid.raid_omen_level() < raid.max_raid_omen_level() {
            raid.absorb_raid_omen(player);
        }
        Some(raid)
    }

    /// Vanilla `ServerLevel.getRaidAt`: the closest active raid within 96 blocks.
    #[must_use]
    pub fn raid_at(&self, pos: BlockPos) -> Option<Arc<Raid>> {
        self.nearby_raid(pos, VALID_RAID_RADIUS_SQR)
    }

    /// Vanilla `getNearbyRaid`.
    #[must_use]
    pub fn nearby_raid(&self, pos: BlockPos, max_dist_sqr: i32) -> Option<Arc<Raid>> {
        let raids = self.all();
        let mut closest = None;
        let mut closest_distance = f64::from(max_dist_sqr);
        for raid in raids {
            let center = raid.center();
            let dx = f64::from(center.x() - pos.x());
            let dy = f64::from(center.y() - pos.y());
            let dz = f64::from(center.z() - pos.z());
            let distance = dx * dx + dy * dy + dz * dz;
            if raid.is_active() && distance < closest_distance {
                closest_distance = distance;
                closest = Some(raid);
            }
        }
        closest
    }

    /// Adds `raid` under the next id, for tests.
    #[cfg(test)]
    pub(crate) fn insert_for_test(&self, raid: Arc<Raid>) -> i32 {
        let mut state = self.state.lock();
        state.next_id += 1;
        let id = state.next_id;
        state.raids.insert(id, raid);
        id
    }

    /// The saved form, for tests.
    #[cfg(test)]
    pub(crate) fn round_trip_for_test(&self) -> Self {
        let text = toml::to_string_pretty(&self.to_saved()).unwrap_or_default();
        Self::from_saved(toml::from_str(&text).unwrap_or_default())
    }
}
