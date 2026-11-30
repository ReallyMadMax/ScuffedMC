//! Vanilla `TrialSpawner.FullConfig`: the normal and ominous configs and trial timing.

use std::ops::RangeInclusive;

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::spawn_data::SpawnData;
use steel_registry::trial_spawner::{TrialSpawnerConfigHolder, TrialSpawnerConfigValue};
use steel_utils::nbt::NbtNumeric as _;

const NORMAL_CONFIG_KEY: &str = "normal_config";
const OMINOUS_CONFIG_KEY: &str = "ominous_config";
const TARGET_COOLDOWN_LENGTH_KEY: &str = "target_cooldown_length";
const REQUIRED_PLAYER_RANGE_KEY: &str = "required_player_range";

/// Vanilla `TrialSpawner.DEFAULT_TARGET_COOLDOWN_LENGTH`: ticks a finished trial waits
/// before it can run again (30 minutes).
const DEFAULT_TARGET_COOLDOWN_LENGTH: i32 = 36_000;
/// Vanilla `TrialSpawner.DEFAULT_PLAYER_SCAN_RANGE`, in blocks.
const DEFAULT_REQUIRED_PLAYER_RANGE: i32 = 14;
/// Vanilla `Codec.intRange(1, 128)` bounds of `required_player_range`.
const REQUIRED_PLAYER_RANGE_BOUNDS: RangeInclusive<i32> = 1..=128;

/// Vanilla `TrialSpawner.FullConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct TrialSpawnerFullConfig {
    /// Config used while the spawner is not ominous.
    pub normal: TrialSpawnerConfigHolder,
    /// Config used while the spawner is ominous.
    pub ominous: TrialSpawnerConfigHolder,
    /// Ticks between a trial's end and the next possible trial.
    pub target_cooldown_length: i32,
    /// Distance in blocks within which players join a trial.
    pub required_player_range: i32,
}

impl Default for TrialSpawnerFullConfig {
    /// Vanilla `FullConfig.DEFAULT`.
    fn default() -> Self {
        Self {
            normal: TrialSpawnerConfigHolder::default(),
            ominous: TrialSpawnerConfigHolder::default(),
            target_cooldown_length: DEFAULT_TARGET_COOLDOWN_LENGTH,
            required_player_range: DEFAULT_REQUIRED_PLAYER_RANGE,
        }
    }
}

impl TrialSpawnerFullConfig {
    /// The normal or ominous config.
    #[must_use]
    pub const fn config(&self, ominous: bool) -> &TrialSpawnerConfigValue {
        if ominous {
            self.ominous.value()
        } else {
            self.normal.value()
        }
    }

    /// Vanilla `FullConfig.MAP_CODEC` decoding as `TrialSpawner.load` reads it, keeping the
    /// partial result: each malformed field takes its default.
    pub(super) fn load(nbt: &NbtCompoundView<'_, '_>) -> Self {
        let defaults = Self::default();
        let holder = |key| {
            nbt.get(key)
                .and_then(TrialSpawnerConfigHolder::from_nbt_tag)
                .unwrap_or_default()
        };
        let int = |key| nbt.get(key).and_then(|tag| tag.codec_i32());
        Self {
            normal: holder(NORMAL_CONFIG_KEY),
            ominous: holder(OMINOUS_CONFIG_KEY),
            target_cooldown_length: int(TARGET_COOLDOWN_LENGTH_KEY)
                .filter(|length| *length >= 0)
                .unwrap_or(defaults.target_cooldown_length),
            required_player_range: int(REQUIRED_PLAYER_RANGE_KEY)
                .filter(|range| REQUIRED_PLAYER_RANGE_BOUNDS.contains(range))
                .unwrap_or(defaults.required_player_range),
        }
    }

    /// Vanilla `FullConfig.MAP_CODEC` encoding: fields equal to their defaults are omitted.
    pub(super) fn save(&self, nbt: &mut NbtCompound) {
        let defaults = Self::default();
        for (key, holder) in [
            (NORMAL_CONFIG_KEY, &self.normal),
            (OMINOUS_CONFIG_KEY, &self.ominous),
        ] {
            if !holder.is_default() {
                nbt.insert(key, holder.to_nbt_tag());
            }
        }
        if self.target_cooldown_length != defaults.target_cooldown_length {
            nbt.insert(TARGET_COOLDOWN_LENGTH_KEY, self.target_cooldown_length);
        }
        if self.required_player_range != defaults.required_player_range {
            nbt.insert(REQUIRED_PLAYER_RANGE_KEY, self.required_player_range);
        }
    }

    /// Vanilla `overrideEntity`/`overrideEntityData`: both configs inline, spawning only
    /// `spawn_data`.
    pub(super) fn override_entity(&self, spawn_data: &SpawnData) -> Self {
        Self {
            normal: TrialSpawnerConfigHolder::Direct(
                self.normal.value().with_spawning(spawn_data.clone()),
            ),
            ominous: TrialSpawnerConfigHolder::Direct(
                self.ominous.value().with_spawning(spawn_data.clone()),
            ),
            target_cooldown_length: self.target_cooldown_length,
            required_player_range: self.required_player_range,
        }
    }
}
