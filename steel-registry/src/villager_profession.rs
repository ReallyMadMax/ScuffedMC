use rustc_hash::FxHashMap;
use steel_utils::Identifier;

use std::sync::LazyLock;

use crate::blocks::BlockRef;
use crate::items::Item;
use crate::poi::PoiTypeRef;
use crate::sound_event::SoundEventRef;

/// Vanilla `VillagerProfession`.
#[derive(Debug)]
pub struct VillagerProfession {
    pub key: Identifier,
    pub work_sound: Option<SoundEventRef>,
    /// The POI types vanilla's `heldJobSite` predicate accepts.
    pub held_job_sites: &'static [PoiTypeRef],
    /// The POI types vanilla's `acquirableJobSite` predicate accepts.
    pub acquirable_job_sites: &'static [PoiTypeRef],
    /// Vanilla `requestedItems`: what the villager also picks up.
    pub requested_items: &'static [&'static LazyLock<Item>],
    /// Vanilla `secondaryPoi`: blocks it also works at.
    pub secondary_pois: &'static [BlockRef],
    /// Vanilla `tradeSetsByLevel`: the `trade_set` key of each level.
    pub trade_sets: &'static [(i32, Identifier)],
}

pub type VillagerProfessionRef = &'static VillagerProfession;

pub struct VillagerProfessionRegistry {
    villager_professions_by_id: Vec<VillagerProfessionRef>,
    villager_professions_by_key: FxHashMap<Identifier, usize>,
    allows_registering: bool,
}

impl VillagerProfessionRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            villager_professions_by_id: Vec::new(),
            villager_professions_by_key: FxHashMap::default(),
            allows_registering: true,
        }
    }
}

crate::impl_standard_methods!(
    VillagerProfessionRegistry,
    VillagerProfessionRef,
    villager_professions_by_id,
    villager_professions_by_key,
    allows_registering
);

crate::impl_registry!(
    VillagerProfessionRegistry,
    VillagerProfession,
    villager_professions_by_id,
    villager_professions_by_key,
    villager_professions
);
