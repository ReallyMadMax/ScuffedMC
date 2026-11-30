//! Vanilla `TrialSpawnerStateData`: the progress of the current trial.

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::blocks::properties::TrialSpawnerState;
use steel_registry::item_stack::ItemStack;
use steel_registry::spawn_data::SpawnData;
use steel_registry::trial_spawner::TrialSpawnerConfigValue;
use steel_utils::nbt::{NbtNumeric, nbt_collection_values, nbt_list_values};
use steel_utils::{BlockPos, Identifier, UuidExt as _};
use uuid::Uuid;

use crate::entity::SharedEntity;

const REGISTERED_PLAYERS_KEY: &str = "registered_players";
const CURRENT_MOBS_KEY: &str = "current_mobs";
const COOLDOWN_ENDS_AT_KEY: &str = "cooldown_ends_at";
const NEXT_MOB_SPAWNS_AT_KEY: &str = "next_mob_spawns_at";
const TOTAL_MOBS_SPAWNED_KEY: &str = "total_mobs_spawned";
const SPAWN_DATA_KEY: &str = "spawn_data";
const EJECTING_LOOT_TABLE_KEY: &str = "ejecting_loot_table";

/// One weighted entry of the items an ominous trial drops on players.
#[derive(Debug, Clone)]
pub(super) struct DispensingItem {
    /// The item, with a count of one.
    pub(super) item: ItemStack,
    /// The rolled stack size, used as the entry's weight.
    pub(super) weight: i32,
}

/// Vanilla `TrialSpawnerStateData`.
///
/// Vanilla keeps the detected-player and mob sets as hash sets; Steel keeps them in
/// insertion order without duplicates, which only fixes the otherwise unspecified order.
#[derive(Default)]
pub(super) struct TrialSpawnerStateData {
    pub(super) detected_players: Vec<Uuid>,
    pub(super) current_mobs: Vec<Uuid>,
    pub(super) cooldown_ends_at: i64,
    pub(super) next_mob_spawns_at: i64,
    pub(super) total_mobs_spawned: i32,
    pub(super) next_spawn_data: Option<SpawnData>,
    pub(super) ejecting_loot_table: Option<Identifier>,
    /// The entity the client spins inside the spawner. The server only checks that the
    /// next spawn data can create one; it is kept for the block entity's lifetime.
    pub(super) display_entity: Option<SharedEntity>,
    /// Cached `items_to_drop_when_ominous` roll, kept for the block entity's lifetime.
    pub(super) dispensing: Option<Vec<DispensingItem>>,
}

/// Vanilla `UUIDUtil.CODEC_SET` under `lenientOptionalFieldOf`: any malformed UUID
/// discards the whole set.
fn read_uuid_set(nbt: &NbtCompoundView<'_, '_>, key: &str) -> Vec<Uuid> {
    let Some(NbtTag::List(list)) = nbt.get(key).map(|tag| tag.to_owned()) else {
        return Vec::new();
    };
    let mut uuids = Vec::new();
    for element in nbt_list_values(&list) {
        let uuid = nbt_collection_values(&element)
            .and_then(|values| {
                values
                    .iter()
                    .map(NbtNumeric::codec_i32)
                    .collect::<Option<Vec<_>>>()
            })
            .and_then(|values| Uuid::from_int_array(&values));
        let Some(uuid) = uuid else {
            return Vec::new();
        };
        if !uuids.contains(&uuid) {
            uuids.push(uuid);
        }
    }
    uuids
}

fn uuid_set_tag(uuids: &[Uuid]) -> NbtTag {
    NbtTag::List(NbtList::IntArray(
        uuids
            .iter()
            .map(|uuid| uuid.to_int_array().to_vec())
            .collect(),
    ))
}

impl TrialSpawnerStateData {
    /// Vanilla `Packed.MAP_CODEC` decoding followed by `apply`. Every field is lenient, so
    /// a malformed one takes its default.
    pub(super) fn load(&mut self, nbt: &NbtCompoundView<'_, '_>) {
        let long = |key| nbt.get(key).and_then(|tag| tag.codec_i64()).unwrap_or(0);
        self.detected_players = read_uuid_set(nbt, REGISTERED_PLAYERS_KEY);
        self.current_mobs = read_uuid_set(nbt, CURRENT_MOBS_KEY);
        self.cooldown_ends_at = long(COOLDOWN_ENDS_AT_KEY);
        self.next_mob_spawns_at = long(NEXT_MOB_SPAWNS_AT_KEY);
        self.total_mobs_spawned = nbt
            .get(TOTAL_MOBS_SPAWNED_KEY)
            .and_then(|tag| tag.codec_i32())
            .filter(|total| *total >= 0)
            .unwrap_or(0);
        self.next_spawn_data = nbt
            .compound(SPAWN_DATA_KEY)
            .and_then(|data| SpawnData::from_nbt_strict(&data));
        self.ejecting_loot_table = nbt
            .string(EJECTING_LOOT_TABLE_KEY)
            .and_then(|key| key.to_str().parse().ok());
    }

    /// Vanilla `pack` followed by `Packed.MAP_CODEC` encoding, which omits defaults.
    pub(super) fn save(&self, nbt: &mut NbtCompound) {
        if !self.detected_players.is_empty() {
            nbt.insert(REGISTERED_PLAYERS_KEY, uuid_set_tag(&self.detected_players));
        }
        if !self.current_mobs.is_empty() {
            nbt.insert(CURRENT_MOBS_KEY, uuid_set_tag(&self.current_mobs));
        }
        if self.cooldown_ends_at != 0 {
            nbt.insert(COOLDOWN_ENDS_AT_KEY, self.cooldown_ends_at);
        }
        if self.next_mob_spawns_at != 0 {
            nbt.insert(NEXT_MOB_SPAWNS_AT_KEY, self.next_mob_spawns_at);
        }
        if self.total_mobs_spawned != 0 {
            nbt.insert(TOTAL_MOBS_SPAWNED_KEY, self.total_mobs_spawned);
        }
        if let Some(spawn_data) = &self.next_spawn_data {
            nbt.insert(SPAWN_DATA_KEY, spawn_data.to_nbt());
        }
        if let Some(table) = &self.ejecting_loot_table {
            nbt.insert(EJECTING_LOOT_TABLE_KEY, table.to_string());
        }
    }

    /// Vanilla `getUpdateTag`: what the client needs to render the spinning mob.
    pub(super) fn update_tag(&self, state: TrialSpawnerState) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if state == TrialSpawnerState::Active {
            nbt.insert(NEXT_MOB_SPAWNS_AT_KEY, self.next_mob_spawns_at);
        }
        if let Some(spawn_data) = &self.next_spawn_data {
            nbt.insert(SPAWN_DATA_KEY, spawn_data.to_nbt());
        }
        nbt
    }

    pub(super) fn reset(&mut self) {
        self.current_mobs.clear();
        self.next_spawn_data = None;
        self.reset_statistics();
    }

    pub(super) fn reset_statistics(&mut self) {
        self.detected_players.clear();
        self.total_mobs_spawned = 0;
        self.next_mob_spawns_at = 0;
        self.cooldown_ends_at = 0;
    }

    pub(super) fn has_finished_spawning_all_mobs(
        &self,
        config: &TrialSpawnerConfigValue,
        additional_players: i32,
    ) -> bool {
        self.total_mobs_spawned >= config.calculate_target_total_mobs(additional_players)
    }

    pub(super) const fn have_all_current_mobs_died(&self) -> bool {
        self.current_mobs.is_empty()
    }

    pub(super) fn is_ready_to_spawn_next_mob(
        &self,
        game_time: i64,
        config: &TrialSpawnerConfigValue,
        additional_players: i32,
    ) -> bool {
        game_time >= self.next_mob_spawns_at
            && (self.current_mobs.len() as i32)
                < config.calculate_target_simultaneous_mobs(additional_players)
    }

    pub(super) fn count_additional_players(&self, pos: BlockPos) -> i32 {
        if self.detected_players.is_empty() {
            log::error!("Trial Spawner at {pos:?} has no detected players");
        }
        (self.detected_players.len() as i32 - 1).max(0)
    }

    /// Vanilla `detectedPlayers.addAll`: whether any player was new.
    pub(super) fn add_detected_players(&mut self, players: Vec<Uuid>) -> bool {
        let before = self.detected_players.len();
        for player in players {
            if !self.detected_players.contains(&player) {
                self.detected_players.push(player);
            }
        }
        self.detected_players.len() != before
    }

    /// Vanilla compares in `float`, which loses precision on long-running worlds.
    pub(super) fn is_ready_to_open_shutter(
        &self,
        game_time: i64,
        delay_before_open: f32,
        target_cooldown_length: i32,
    ) -> bool {
        let cooldown_started_at = self
            .cooldown_ends_at
            .wrapping_sub(i64::from(target_cooldown_length));
        game_time as f32 >= cooldown_started_at as f32 + delay_before_open
    }

    /// Vanilla compares in `float`, which loses precision on long-running worlds.
    pub(super) fn is_ready_to_eject_items(
        &self,
        game_time: i64,
        time_between_ejections: f32,
        target_cooldown_length: i32,
    ) -> bool {
        let cooldown_started_at = self
            .cooldown_ends_at
            .wrapping_sub(i64::from(target_cooldown_length));
        game_time.wrapping_sub(cooldown_started_at) as f32 % time_between_ejections == 0.0
    }

    pub(super) const fn is_cooldown_finished(&self, game_time: i64) -> bool {
        game_time >= self.cooldown_ends_at
    }
}
