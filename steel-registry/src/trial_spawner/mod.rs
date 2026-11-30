//! Vanilla `trial_spawner` registry of `TrialSpawnerConfig` values, which trial
//! spawner block entities reference by key or embed inline.

use rustc_hash::FxHashMap;
use simdnbt::borrow::{NbtCompound as NbtCompoundView, NbtTag as BorrowedNbtTag};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::Identifier;
use steel_utils::nbt::NbtNumeric as _;

use crate::REGISTRY;
use crate::RegistryExt as _;
use crate::spawn_data::{SpawnData, WeightedSpawnData};

const SPAWN_RANGE_KEY: &str = "spawn_range";
const TOTAL_MOBS_KEY: &str = "total_mobs";
const SIMULTANEOUS_MOBS_KEY: &str = "simultaneous_mobs";
const TOTAL_MOBS_ADDED_PER_PLAYER_KEY: &str = "total_mobs_added_per_player";
const SIMULTANEOUS_MOBS_ADDED_PER_PLAYER_KEY: &str = "simultaneous_mobs_added_per_player";
const TICKS_BETWEEN_SPAWN_KEY: &str = "ticks_between_spawn";
const SPAWN_POTENTIALS_KEY: &str = "spawn_potentials";
const LOOT_TABLES_TO_EJECT_KEY: &str = "loot_tables_to_eject";
const ITEMS_TO_DROP_WHEN_OMINOUS_KEY: &str = "items_to_drop_when_ominous";

/// Vanilla `TrialSpawnerConfig.Builder` default spawn radius.
const DEFAULT_SPAWN_RANGE: i32 = 4;
/// Vanilla `TrialSpawnerConfig.Builder` default mobs per trial for one player.
const DEFAULT_TOTAL_MOBS: f32 = 6.0;
/// Vanilla `TrialSpawnerConfig.Builder` default mobs alive at once for one player.
const DEFAULT_SIMULTANEOUS_MOBS: f32 = 2.0;
/// Vanilla `TrialSpawnerConfig.Builder` default extra mobs per trial for each extra player.
const DEFAULT_TOTAL_MOBS_ADDED_PER_PLAYER: f32 = 2.0;
/// Vanilla `TrialSpawnerConfig.Builder` default extra live mobs for each extra player.
const DEFAULT_SIMULTANEOUS_MOBS_ADDED_PER_PLAYER: f32 = 1.0;
/// Vanilla `TrialSpawnerConfig.Builder` default ticks between two spawns.
const DEFAULT_TICKS_BETWEEN_SPAWN: i32 = 40;
/// Vanilla `BuiltInLootTables.SPAWNER_TRIAL_CHAMBER_CONSUMABLES`.
const SPAWNER_TRIAL_CHAMBER_CONSUMABLES: Identifier =
    Identifier::vanilla_static("spawners/trial_chamber/consumables");
/// Vanilla `BuiltInLootTables.SPAWNER_TRIAL_CHAMBER_KEY`.
const SPAWNER_TRIAL_CHAMBER_KEY: Identifier =
    Identifier::vanilla_static("spawners/trial_chamber/key");
/// Vanilla `BuiltInLootTables.SPAWNER_TRIAL_ITEMS_TO_DROP_WHEN_OMINOUS`.
const SPAWNER_TRIAL_ITEMS_TO_DROP_WHEN_OMINOUS: Identifier =
    Identifier::vanilla_static("spawners/trial_chamber/items_to_drop_when_ominous");
/// Weight the vanilla `WeightedList.Builder.add(item)` overload gives an entry.
const DEFAULT_ENTRY_WEIGHT: i32 = 1;
/// Smallest `spawn_range` vanilla's `Codec.intRange(1, 128)` accepts.
const MIN_SPAWN_RANGE: i32 = 1;
/// Largest `spawn_range` vanilla's `Codec.intRange(1, 128)` accepts.
const MAX_SPAWN_RANGE: i32 = 128;
/// Vanilla `TrialSpawnerConfig.ticksBetweenItemSpawners`, the same for every config.
const TICKS_BETWEEN_ITEM_SPAWNERS: i64 = 160;

/// One weighted `loot_tables_to_eject` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightedLootTable {
    /// Loot table rolled once per detected player.
    pub data: Identifier,
    /// Relative selection weight of this entry.
    pub weight: i32,
}

impl WeightedLootTable {
    /// Vanilla `Weighted.codec(LootTable.KEY_CODEC)` decoding; `None` for entries a vanilla
    /// list decode drops.
    fn from_nbt(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let weight = nbt.get("weight")?.codec_i32()?;
        if weight < 0 {
            return None;
        }
        Some(Self {
            data: nbt.string("data")?.to_str().parse().ok()?,
            weight,
        })
    }

    fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert("data", self.data.to_string());
        nbt.insert("weight", self.weight);
        nbt
    }
}

/// Vanilla `TrialSpawnerConfig`: how many mobs a trial spawns, how fast, and its rewards.
#[derive(Debug, Clone)]
pub struct TrialSpawnerConfigValue {
    /// Horizontal radius around the spawner where mobs appear.
    pub spawn_range: i32,
    /// Mobs spawned per trial for one player.
    pub total_mobs: f32,
    /// Mobs alive at once for one player.
    pub simultaneous_mobs: f32,
    /// Extra mobs per trial for each additional player.
    pub total_mobs_added_per_player: f32,
    /// Extra mobs alive at once for each additional player.
    pub simultaneous_mobs_added_per_player: f32,
    /// Ticks between two spawns.
    pub ticks_between_spawn: i32,
    /// Weighted entities to spawn.
    pub spawn_potentials: Vec<WeightedSpawnData>,
    /// Weighted reward loot tables; one is picked per trial.
    pub loot_tables_to_eject: Vec<WeightedLootTable>,
    /// Loot table of the items an ominous trial drops on players.
    pub items_to_drop_when_ominous: Identifier,
}

impl Default for TrialSpawnerConfigValue {
    /// Vanilla `TrialSpawnerConfig.DEFAULT`.
    fn default() -> Self {
        Self {
            spawn_range: DEFAULT_SPAWN_RANGE,
            total_mobs: DEFAULT_TOTAL_MOBS,
            simultaneous_mobs: DEFAULT_SIMULTANEOUS_MOBS,
            total_mobs_added_per_player: DEFAULT_TOTAL_MOBS_ADDED_PER_PLAYER,
            simultaneous_mobs_added_per_player: DEFAULT_SIMULTANEOUS_MOBS_ADDED_PER_PLAYER,
            ticks_between_spawn: DEFAULT_TICKS_BETWEEN_SPAWN,
            spawn_potentials: Vec::new(),
            loot_tables_to_eject: vec![
                WeightedLootTable {
                    data: SPAWNER_TRIAL_CHAMBER_CONSUMABLES,
                    weight: DEFAULT_ENTRY_WEIGHT,
                },
                WeightedLootTable {
                    data: SPAWNER_TRIAL_CHAMBER_KEY,
                    weight: DEFAULT_ENTRY_WEIGHT,
                },
            ],
            items_to_drop_when_ominous: SPAWNER_TRIAL_ITEMS_TO_DROP_WHEN_OMINOUS,
        }
    }
}

/// Java `Float.equals`, which the record's generated `equals` uses.
const fn same_float(left: f32, right: f32) -> bool {
    left.to_bits() == right.to_bits()
}

impl PartialEq for TrialSpawnerConfigValue {
    fn eq(&self, other: &Self) -> bool {
        self.spawn_range == other.spawn_range
            && same_float(self.total_mobs, other.total_mobs)
            && same_float(self.simultaneous_mobs, other.simultaneous_mobs)
            && same_float(
                self.total_mobs_added_per_player,
                other.total_mobs_added_per_player,
            )
            && same_float(
                self.simultaneous_mobs_added_per_player,
                other.simultaneous_mobs_added_per_player,
            )
            && self.ticks_between_spawn == other.ticks_between_spawn
            && self.spawn_potentials == other.spawn_potentials
            && self.loot_tables_to_eject == other.loot_tables_to_eject
            && self.items_to_drop_when_ominous == other.items_to_drop_when_ominous
    }
}

/// Vanilla `Codec.floatRange(0, Float.MAX_VALUE)`, ordered as Java's `Float.compareTo`.
fn non_negative_float(value: f32) -> Option<f32> {
    (value.total_cmp(&0.0).is_ge() && value.total_cmp(&f32::MAX).is_le()).then_some(value)
}

impl TrialSpawnerConfigValue {
    /// Mobs to spawn this trial with `additional_players` beyond the first.
    #[must_use]
    pub fn calculate_target_total_mobs(&self, additional_players: i32) -> i32 {
        Self::scaled_mob_count(
            self.total_mobs,
            self.total_mobs_added_per_player,
            additional_players,
        )
    }

    /// Mobs allowed alive at once with `additional_players` beyond the first.
    #[must_use]
    pub fn calculate_target_simultaneous_mobs(&self, additional_players: i32) -> i32 {
        Self::scaled_mob_count(
            self.simultaneous_mobs,
            self.simultaneous_mobs_added_per_player,
            additional_players,
        )
    }

    /// `(int)Math.floor(base + perPlayer * additionalPlayers)` in float arithmetic.
    fn scaled_mob_count(base: f32, per_player: f32, additional_players: i32) -> i32 {
        f64::from(base + per_player * additional_players as f32).floor() as i32
    }

    /// Ticks between two ominous item spawners.
    #[must_use]
    pub const fn ticks_between_item_spawners(&self) -> i64 {
        TICKS_BETWEEN_ITEM_SPAWNERS
    }

    /// Vanilla `withSpawning`: this config spawning only `spawn_data`.
    #[must_use]
    pub fn with_spawning(&self, spawn_data: SpawnData) -> Self {
        Self {
            spawn_potentials: vec![WeightedSpawnData {
                weight: DEFAULT_ENTRY_WEIGHT,
                data: spawn_data,
            }],
            ..self.clone()
        }
    }

    /// Vanilla `TrialSpawnerConfig.DIRECT_CODEC` decoding as a block entity reads it, keeping
    /// the partial result: each malformed field takes its default and malformed list entries
    /// are dropped.
    #[must_use]
    pub fn from_nbt(nbt: &NbtCompoundView<'_, '_>) -> Self {
        let defaults = Self::default();
        let int = |key| nbt.get(key).and_then(|tag| tag.codec_i32());
        let float = |key| {
            nbt.get(key)
                .and_then(|tag| tag.codec_f32())
                .and_then(non_negative_float)
        };
        let list = |key| {
            nbt.get(key)
                .and_then(|tag| tag.list())
                .map(|list| list.compounds().unwrap_or_default())
        };
        Self {
            spawn_range: int(SPAWN_RANGE_KEY)
                .filter(|range| (MIN_SPAWN_RANGE..=MAX_SPAWN_RANGE).contains(range))
                .unwrap_or(defaults.spawn_range),
            total_mobs: float(TOTAL_MOBS_KEY).unwrap_or(defaults.total_mobs),
            simultaneous_mobs: float(SIMULTANEOUS_MOBS_KEY).unwrap_or(defaults.simultaneous_mobs),
            total_mobs_added_per_player: float(TOTAL_MOBS_ADDED_PER_PLAYER_KEY)
                .unwrap_or(defaults.total_mobs_added_per_player),
            simultaneous_mobs_added_per_player: float(SIMULTANEOUS_MOBS_ADDED_PER_PLAYER_KEY)
                .unwrap_or(defaults.simultaneous_mobs_added_per_player),
            ticks_between_spawn: int(TICKS_BETWEEN_SPAWN_KEY)
                .filter(|ticks| *ticks >= 0)
                .unwrap_or(defaults.ticks_between_spawn),
            spawn_potentials: list(SPAWN_POTENTIALS_KEY).map_or(
                defaults.spawn_potentials,
                |entries| {
                    entries
                        .into_iter()
                        .filter_map(|entry| WeightedSpawnData::from_nbt(&entry))
                        .collect()
                },
            ),
            loot_tables_to_eject: list(LOOT_TABLES_TO_EJECT_KEY).map_or(
                defaults.loot_tables_to_eject,
                |entries| {
                    entries
                        .into_iter()
                        .filter_map(|entry| WeightedLootTable::from_nbt(&entry))
                        .collect()
                },
            ),
            items_to_drop_when_ominous: nbt
                .string(ITEMS_TO_DROP_WHEN_OMINOUS_KEY)
                .and_then(|key| key.to_str().parse().ok())
                .unwrap_or(defaults.items_to_drop_when_ominous),
        }
    }

    /// Vanilla `TrialSpawnerConfig.DIRECT_CODEC` encoding: fields equal to the default are
    /// omitted.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let defaults = Self::default();
        let mut nbt = NbtCompound::new();
        if self.spawn_range != defaults.spawn_range {
            nbt.insert(SPAWN_RANGE_KEY, self.spawn_range);
        }
        for (key, value, default) in [
            (TOTAL_MOBS_KEY, self.total_mobs, defaults.total_mobs),
            (
                SIMULTANEOUS_MOBS_KEY,
                self.simultaneous_mobs,
                defaults.simultaneous_mobs,
            ),
            (
                TOTAL_MOBS_ADDED_PER_PLAYER_KEY,
                self.total_mobs_added_per_player,
                defaults.total_mobs_added_per_player,
            ),
            (
                SIMULTANEOUS_MOBS_ADDED_PER_PLAYER_KEY,
                self.simultaneous_mobs_added_per_player,
                defaults.simultaneous_mobs_added_per_player,
            ),
        ] {
            if !same_float(value, default) {
                nbt.insert(key, value);
            }
        }
        if self.ticks_between_spawn != defaults.ticks_between_spawn {
            nbt.insert(TICKS_BETWEEN_SPAWN_KEY, self.ticks_between_spawn);
        }
        if self.spawn_potentials != defaults.spawn_potentials {
            nbt.insert(
                SPAWN_POTENTIALS_KEY,
                NbtList::Compound(
                    self.spawn_potentials
                        .iter()
                        .map(WeightedSpawnData::to_nbt)
                        .collect(),
                ),
            );
        }
        if self.loot_tables_to_eject != defaults.loot_tables_to_eject {
            nbt.insert(
                LOOT_TABLES_TO_EJECT_KEY,
                NbtList::Compound(
                    self.loot_tables_to_eject
                        .iter()
                        .map(WeightedLootTable::to_nbt)
                        .collect(),
                ),
            );
        }
        if self.items_to_drop_when_ominous != defaults.items_to_drop_when_ominous {
            nbt.insert(
                ITEMS_TO_DROP_WHEN_OMINOUS_KEY,
                self.items_to_drop_when_ominous.to_string(),
            );
        }
        nbt
    }
}

/// A `trial_spawner` registry entry.
#[derive(Debug)]
pub struct TrialSpawnerConfig {
    pub key: Identifier,
    value: TrialSpawnerConfigValue,
}

impl TrialSpawnerConfig {
    #[must_use]
    pub const fn new(key: Identifier, value: TrialSpawnerConfigValue) -> Self {
        Self { key, value }
    }

    #[must_use]
    pub const fn value(&self) -> &TrialSpawnerConfigValue {
        &self.value
    }
}

pub type TrialSpawnerConfigRef = &'static TrialSpawnerConfig;

/// Vanilla `Holder<TrialSpawnerConfig>` as `TrialSpawnerConfig.CODEC` reads it: a registry
/// entry, or a config embedded in the block entity.
#[derive(Debug, Clone, PartialEq)]
pub enum TrialSpawnerConfigHolder {
    /// A `trial_spawner` registry entry, saved as its key.
    Reference(TrialSpawnerConfigRef),
    /// An inline config, saved in full.
    Direct(TrialSpawnerConfigValue),
}

impl Default for TrialSpawnerConfigHolder {
    /// Vanilla `Holder.direct(TrialSpawnerConfig.DEFAULT)`.
    fn default() -> Self {
        Self::Direct(TrialSpawnerConfigValue::default())
    }
}

impl TrialSpawnerConfigHolder {
    /// The held config.
    #[must_use]
    pub const fn value(&self) -> &TrialSpawnerConfigValue {
        match self {
            Self::Reference(entry) => entry.value(),
            Self::Direct(value) => value,
        }
    }

    /// Vanilla `RegistryFileCodec` decoding: a key must name a registered config, and any
    /// other compound is an inline config. `None` when neither applies.
    #[must_use]
    pub fn from_nbt_tag(tag: BorrowedNbtTag<'_, '_>) -> Option<Self> {
        if let Some(key) = tag.string() {
            let key: Identifier = key.to_str().parse().ok()?;
            return REGISTRY
                .trial_spawner_configs
                .by_key(&key)
                .map(Self::Reference);
        }
        tag.compound()
            .map(|nbt| Self::Direct(TrialSpawnerConfigValue::from_nbt(&nbt)))
    }

    /// Vanilla `RegistryFileCodec` encoding: a reference saves its key.
    #[must_use]
    pub fn to_nbt_tag(&self) -> NbtTag {
        match self {
            Self::Reference(entry) => NbtTag::String(entry.key.to_string().into()),
            Self::Direct(value) => NbtTag::Compound(value.to_nbt()),
        }
    }

    /// Whether this is the codec's default, `Holder.direct(TrialSpawnerConfig.DEFAULT)`,
    /// which saving omits.
    #[must_use]
    pub fn is_default(&self) -> bool {
        matches!(self, Self::Direct(value) if *value == TrialSpawnerConfigValue::default())
    }
}

pub struct TrialSpawnerConfigRegistry {
    trial_spawner_configs_by_id: Vec<TrialSpawnerConfigRef>,
    trial_spawner_configs_by_key: FxHashMap<Identifier, usize>,
    allows_registering: bool,
}

impl TrialSpawnerConfigRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            trial_spawner_configs_by_id: Vec::new(),
            trial_spawner_configs_by_key: FxHashMap::default(),
            allows_registering: true,
        }
    }
}

crate::impl_standard_methods!(
    TrialSpawnerConfigRegistry,
    TrialSpawnerConfigRef,
    trial_spawner_configs_by_id,
    trial_spawner_configs_by_key,
    allows_registering
);

crate::impl_registry!(
    TrialSpawnerConfigRegistry,
    TrialSpawnerConfig,
    trial_spawner_configs_by_id,
    trial_spawner_configs_by_key,
    trial_spawner_configs
);

#[cfg(test)]
mod tests;
