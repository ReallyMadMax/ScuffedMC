//! Vanilla `MobSpawnSettings`: the mobs a biome or structure offers to natural spawning.

use steel_utils::random::Random;
use steel_utils::value_providers::IntProvider;

use crate::entity_type::{EntityTypeRef, MobCategory};

/// Vanilla `MobSpawnSettings.SpawnerData`: a mob type and the size of the pack it spawns in.
///
/// Equality compares the type and the count provider, like the vanilla record, so the
/// same entry offered at two positions compares equal.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnerData {
    /// The spawned type. Vanilla's constructor turns [`MobCategory::Misc`] types into pigs;
    /// the build script applies that to the generated data.
    pub entity_type: EntityTypeRef,
    /// The pack size.
    pub count: IntProvider,
}

/// A [`SpawnerData`] with its selection weight.
#[derive(Debug, Clone)]
pub struct WeightedSpawnerData {
    /// The entry.
    pub data: SpawnerData,
    /// Its weight in the list.
    pub weight: i32,
}

/// Vanilla `WeightedList<SpawnerData>`.
#[derive(Debug, Clone, Default)]
pub struct SpawnerList {
    entries: Vec<WeightedSpawnerData>,
    total_weight: i32,
}

/// The list vanilla returns for a category without spawns (`EMPTY_MOB_LIST`).
static EMPTY_SPAWNER_LIST: SpawnerList = SpawnerList {
    entries: Vec::new(),
    total_weight: 0,
};

impl SpawnerList {
    /// Builds a list from weighted entries.
    ///
    /// # Panics
    /// Panics if the weights sum past `i32::MAX`, which vanilla rejects too.
    #[must_use]
    pub fn new(entries: Vec<WeightedSpawnerData>) -> Self {
        let total_weight: i64 = entries.iter().map(|entry| i64::from(entry.weight)).sum();
        let Ok(total_weight) = i32::try_from(total_weight) else {
            panic!("Sum of weights must be <= 2147483647");
        };
        Self {
            entries,
            total_weight,
        }
    }

    /// The entries in data order.
    #[must_use]
    pub fn entries(&self) -> &[WeightedSpawnerData] {
        &self.entries
    }

    /// Whether no entry can be picked: vanilla `isEmpty`, true for a zero total weight.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.total_weight == 0
    }

    /// Vanilla `getRandom`: one weighted entry, drawing nothing from `random` when empty.
    pub fn get_random<R: Random + ?Sized>(&self, random: &mut R) -> Option<&SpawnerData> {
        if self.is_empty() {
            return None;
        }
        let mut selection = random.next_i32_bounded(self.total_weight);
        self.entries
            .iter()
            .find(|entry| {
                selection -= entry.weight;
                selection < 0
            })
            .map(|entry| &entry.data)
    }

    /// Vanilla `contains`: whether an equal entry is in the list, whatever its weight.
    #[must_use]
    pub fn contains(&self, data: &SpawnerData) -> bool {
        self.entries.iter().any(|entry| entry.data == *data)
    }
}

/// Vanilla `MobSpawnSettings.MobSpawnCost`: how much a mob type charges the spawn potential.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MobSpawnCost {
    /// The largest potential change a new spawn may cause.
    pub energy_budget: f64,
    /// The charge each mob of the type carries.
    pub charge: f64,
}

/// Static storage for [`MobSpawnSettings::empty`].
static EMPTY_MOB_SPAWN_SETTINGS: MobSpawnSettings = MobSpawnSettings::EMPTY;

/// Vanilla `MobSpawnSettings`.
#[derive(Debug, Default)]
pub struct MobSpawnSettings {
    /// The spawns of each category the settings define, by [`MobCategory::index`].
    spawns_by_category: [Option<SpawnerList>; MobCategory::COUNT],
    /// Spawn costs by type, in data order.
    spawn_costs: Vec<(EntityTypeRef, MobSpawnCost)>,
}

impl MobSpawnSettings {
    /// Vanilla `MobSpawnSettings.EMPTY`.
    pub const EMPTY: Self = Self {
        spawns_by_category: [const { None }; MobCategory::COUNT],
        spawn_costs: Vec::new(),
    };

    /// A shared [`Self::EMPTY`].
    #[must_use]
    pub fn empty() -> &'static Self {
        &EMPTY_MOB_SPAWN_SETTINGS
    }

    /// Builds settings from the categories they define and their spawn costs.
    #[must_use]
    pub fn new(
        spawns_by_category: Vec<(MobCategory, SpawnerList)>,
        spawn_costs: Vec<(EntityTypeRef, MobSpawnCost)>,
    ) -> Self {
        let mut by_category = [const { None }; MobCategory::COUNT];
        for (category, spawns) in spawns_by_category {
            by_category[category.index()] = Some(spawns);
        }
        Self {
            spawns_by_category: by_category,
            spawn_costs,
        }
    }

    /// Vanilla `getMobsToSpawn`: the category's spawns, or an empty list.
    #[must_use]
    pub fn get_mobs_to_spawn(&self, category: MobCategory) -> &SpawnerList {
        self.spawns_by_category[category.index()]
            .as_ref()
            .unwrap_or(&EMPTY_SPAWNER_LIST)
    }

    /// The types these settings give a spawn cost.
    pub fn spawn_cost_types(&self) -> impl Iterator<Item = EntityTypeRef> + '_ {
        self.spawn_costs.iter().map(|(entity_type, _)| *entity_type)
    }

    /// Vanilla `getMobSpawnCost`.
    #[must_use]
    pub fn get_mob_spawn_cost(&self, entity_type: EntityTypeRef) -> Option<MobSpawnCost> {
        self.spawn_costs
            .iter()
            .find(|(cost_type, _)| *cost_type == entity_type)
            .map(|(_, cost)| *cost)
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::random::Random as _;
    use steel_utils::random::legacy_random::LegacyRandom;
    use steel_utils::value_providers::IntProvider;

    use super::{SpawnerData, SpawnerList, WeightedSpawnerData};
    use crate::vanilla_entities;

    fn entry(
        entity_type: crate::entity_type::EntityTypeRef,
        count: i32,
        weight: i32,
    ) -> WeightedSpawnerData {
        WeightedSpawnerData {
            data: SpawnerData {
                entity_type,
                count: IntProvider::Constant(count),
            },
            weight,
        }
    }

    #[test]
    fn get_random_walks_cumulative_weights_like_vanilla() {
        let list = SpawnerList::new(vec![
            entry(&vanilla_entities::SHEEP, 4, 12),
            entry(&vanilla_entities::PIG, 4, 10),
        ]);
        // Whatever `nextInt(22)` draws, the pick must follow the cumulative ranges.
        for seed in 0..64 {
            let selection = LegacyRandom::from_seed(seed).next_i32_bounded(22);
            let picked = list.get_random(&mut LegacyRandom::from_seed(seed));
            let expected = if selection < 12 {
                &vanilla_entities::SHEEP
            } else {
                &vanilla_entities::PIG
            };
            assert_eq!(picked.map(|data| data.entity_type), Some(expected));
        }
    }

    #[test]
    fn contains_ignores_weight_but_not_count() {
        let list = SpawnerList::new(vec![entry(&vanilla_entities::COW, 4, 8)]);
        assert!(list.contains(&entry(&vanilla_entities::COW, 4, 1).data));
        assert!(!list.contains(&entry(&vanilla_entities::COW, 3, 8).data));
    }

    #[test]
    fn zero_weight_list_is_empty_and_draws_nothing() {
        let list = SpawnerList::new(vec![entry(&vanilla_entities::COW, 4, 0)]);
        let mut random = LegacyRandom::from_seed(7);
        assert!(list.is_empty());
        assert!(list.get_random(&mut random).is_none());
        let mut fresh = LegacyRandom::from_seed(7);
        assert_eq!(random.next_i32(), fresh.next_i32());
    }
}
