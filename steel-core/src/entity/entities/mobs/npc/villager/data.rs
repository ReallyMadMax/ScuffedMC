//! Vanilla `VillagerData`: a villager's biome type, profession and trading level, and
//! vanilla `VillagerType.byBiome`.

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::biome::BiomeRef;
use steel_registry::entity_data::VillagerData as SyncedVillagerData;
use steel_registry::villager_profession::VillagerProfessionRef;
use steel_registry::villager_type::VillagerTypeRef;
use steel_registry::{
    REGISTRY, RegistryEntry as _, RegistryExt as _, vanilla_villager_professions,
    vanilla_villager_types,
};
use steel_utils::Identifier;
use steel_utils::nbt::NbtValueInput as _;

const TYPE_TAG: &str = "type";
const PROFESSION_TAG: &str = "profession";
const LEVEL_TAG: &str = "level";
/// Vanilla `VillagerData.MIN_VILLAGER_LEVEL` and `MAX_VILLAGER_LEVEL`.
pub const MIN_VILLAGER_LEVEL: i32 = 1;
pub const MAX_VILLAGER_LEVEL: i32 = 5;
/// Vanilla `NEXT_LEVEL_XP_THRESHOLDS`: the experience each level starts at.
const NEXT_LEVEL_XP_THRESHOLDS: [i32; 5] = [0, 10, 70, 150, 250];

/// A villager's type, profession and level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VillagerData {
    villager_type: VillagerTypeRef,
    profession: VillagerProfessionRef,
    level: i32,
}

impl Default for VillagerData {
    /// Vanilla `Villager.createDefaultVillagerData`: a jobless plains villager.
    fn default() -> Self {
        Self::new(
            &vanilla_villager_types::PLAINS,
            &vanilla_villager_professions::NONE,
            MIN_VILLAGER_LEVEL,
        )
    }
}

impl VillagerData {
    /// Vanilla raises a level below one to one.
    #[must_use]
    pub fn new(
        villager_type: VillagerTypeRef,
        profession: VillagerProfessionRef,
        level: i32,
    ) -> Self {
        Self {
            villager_type,
            profession,
            level: level.max(MIN_VILLAGER_LEVEL),
        }
    }

    /// The biome type, which picks the outfit and some trades.
    #[must_use]
    pub const fn villager_type(&self) -> VillagerTypeRef {
        self.villager_type
    }

    /// The profession.
    #[must_use]
    pub const fn profession(&self) -> VillagerProfessionRef {
        self.profession
    }

    /// The trading level, one to five.
    #[must_use]
    pub const fn level(&self) -> i32 {
        self.level
    }

    /// This data with another type.
    #[must_use]
    pub fn with_type(self, villager_type: VillagerTypeRef) -> Self {
        Self::new(villager_type, self.profession, self.level)
    }

    /// This data with another profession.
    #[must_use]
    pub fn with_profession(self, profession: VillagerProfessionRef) -> Self {
        Self::new(self.villager_type, profession, self.level)
    }

    /// This data at another level.
    #[must_use]
    pub fn with_level(self, level: i32) -> Self {
        Self::new(self.villager_type, self.profession, level)
    }

    /// Vanilla `canLevelUp`.
    #[must_use]
    pub const fn can_level_up(level: i32) -> bool {
        level >= MIN_VILLAGER_LEVEL && level < MAX_VILLAGER_LEVEL
    }

    /// Vanilla `getMinXpPerLevel`: the experience `level` starts at.
    #[must_use]
    pub const fn min_xp_per_level(level: i32) -> i32 {
        if Self::can_level_up(level) {
            NEXT_LEVEL_XP_THRESHOLDS[(level - 1) as usize]
        } else {
            0
        }
    }

    /// Vanilla `getMaxXpPerLevel`: the experience that completes `level`.
    #[must_use]
    pub const fn max_xp_per_level(level: i32) -> i32 {
        if Self::can_level_up(level) {
            NEXT_LEVEL_XP_THRESHOLDS[level as usize]
        } else {
            0
        }
    }

    /// The registry ids the entity data carries.
    #[must_use]
    pub fn to_synced(self) -> SyncedVillagerData {
        SyncedVillagerData::new(
            self.villager_type.id() as i32,
            self.profession.id() as i32,
            self.level,
        )
    }

    /// Reads synced registry ids; unknown ids fall back to the defaults.
    #[must_use]
    pub fn from_synced(data: SyncedVillagerData) -> Self {
        let default = Self::default();
        let villager_type = usize::try_from(data.villager_type)
            .ok()
            .and_then(|id| REGISTRY.villager_types.by_id(id))
            .unwrap_or(default.villager_type);
        let profession = usize::try_from(data.profession)
            .ok()
            .and_then(|id| REGISTRY.villager_professions.by_id(id))
            .unwrap_or(default.profession);
        Self::new(villager_type, profession, data.level)
    }

    /// Vanilla `VillagerData.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert(TYPE_TAG, self.villager_type.key.to_string());
        nbt.insert(PROFESSION_TAG, self.profession.key.to_string());
        nbt.insert(LEVEL_TAG, self.level);
        nbt
    }

    /// Vanilla `VillagerData.CODEC` decoding: an unknown type or profession falls
    /// back to the default, a missing level to one.
    #[must_use]
    pub fn from_nbt(nbt: &BorrowedNbtCompoundView<'_, '_>) -> Self {
        let default = Self::default();
        let key = |tag: &str| {
            nbt.string(tag)
                .and_then(|value| value.to_str().parse::<Identifier>().ok())
        };
        let villager_type = key(TYPE_TAG)
            .and_then(|key| REGISTRY.villager_types.by_key(&key))
            .unwrap_or(default.villager_type);
        let profession = key(PROFESSION_TAG)
            .and_then(|key| REGISTRY.villager_professions.by_key(&key))
            .unwrap_or(default.profession);
        let level = nbt.int_value(LEVEL_TAG).unwrap_or(MIN_VILLAGER_LEVEL);
        Self::new(villager_type, profession, level)
    }

    /// Vanilla `VillagerType.byBiome`: the type a villager born in `biome` takes, plains
    /// for biomes vanilla does not list.
    #[must_use]
    pub fn type_by_biome(biome: Option<BiomeRef>) -> VillagerTypeRef {
        let Some(biome) = biome else {
            return &vanilla_villager_types::PLAINS;
        };
        if biome.key.namespace != "minecraft" {
            return &vanilla_villager_types::PLAINS;
        }
        match biome.key.path.as_ref() {
            "badlands" | "desert" | "eroded_badlands" | "wooded_badlands" => {
                &vanilla_villager_types::DESERT
            }
            "bamboo_jungle" | "jungle" | "sparse_jungle" => &vanilla_villager_types::JUNGLE,
            "savanna_plateau" | "savanna" | "windswept_savanna" => &vanilla_villager_types::SAVANNA,
            "deep_frozen_ocean" | "frozen_ocean" | "frozen_river" | "ice_spikes"
            | "snowy_beach" | "snowy_taiga" | "snowy_plains" | "grove" | "snowy_slopes"
            | "frozen_peaks" | "jagged_peaks" => &vanilla_villager_types::SNOW,
            "swamp" | "mangrove_swamp" => &vanilla_villager_types::SWAMP,
            "old_growth_spruce_taiga"
            | "old_growth_pine_taiga"
            | "windswept_gravelly_hills"
            | "windswept_hills"
            | "taiga"
            | "windswept_forest" => &vanilla_villager_types::TAIGA,
            _ => &vanilla_villager_types::PLAINS,
        }
    }
}
