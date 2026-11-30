use rustc_hash::FxHashMap;
use simdnbt::ToNbtTag;
use simdnbt::owned::NbtTag;
use steel_utils::Identifier;
use steel_utils::random::Random;

/// Represents a full cat variant definition from a data pack JSON file.
#[derive(Debug)]
pub struct CatVariant {
    pub key: Identifier,
    pub asset_id: Identifier,
    pub baby_asset_id: Identifier,
    pub spawn_conditions: &'static [SpawnConditionEntry],
}

/// A single entry in the list of spawn conditions.
#[derive(Debug)]
pub struct SpawnConditionEntry {
    pub priority: i32,
    pub condition: Option<SpawnCondition>,
}

/// Defines various spawn conditions for cat variants.
#[derive(Debug)]
pub enum SpawnCondition {
    Structure { structures: &'static str },
    MoonBrightness { min: Option<f32>, max: Option<f32> },
    Biome { biomes: &'static str },
}

impl ToNbtTag for &CatVariant {
    fn to_nbt_tag(self) -> NbtTag {
        use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
        let mut compound = NbtCompound::new();
        compound.insert("asset_id", self.asset_id.clone());
        compound.insert("baby_asset_id", self.baby_asset_id.clone());
        let conditions: Vec<NbtCompound> = self
            .spawn_conditions
            .iter()
            .map(|entry| {
                let mut e = NbtCompound::new();
                e.insert("priority", entry.priority);
                if let Some(cond) = &entry.condition {
                    let mut c = NbtCompound::new();
                    match cond {
                        SpawnCondition::Structure { structures } => {
                            c.insert("type", "minecraft:in_structure");
                            c.insert("structures", *structures);
                        }
                        SpawnCondition::MoonBrightness { min, max } => {
                            c.insert("type", "minecraft:moon_brightness");
                            if let Some(min) = min {
                                c.insert("min", *min);
                            }
                            if let Some(max) = max {
                                c.insert("max", *max);
                            }
                        }
                        SpawnCondition::Biome { biomes } => {
                            c.insert("type", "minecraft:biome");
                            c.insert("biomes", *biomes);
                        }
                    }
                    e.insert("condition", NbtTag::Compound(c));
                }
                e
            })
            .collect();
        compound.insert(
            "spawn_conditions",
            NbtTag::List(NbtList::Compound(conditions)),
        );
        NbtTag::Compound(compound)
    }
}

pub type CatVariantRef = &'static CatVariant;

pub struct CatVariantRegistry {
    cat_variants_by_id: Vec<CatVariantRef>,
    cat_variants_by_key: FxHashMap<Identifier, usize>,
    allows_registering: bool,
}

impl CatVariantRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cat_variants_by_id: Vec::new(),
            cat_variants_by_key: FxHashMap::default(),
            allows_registering: true,
        }
    }

    /// The variant a cat spawning in some context takes (vanilla
    /// `VariantUtils.selectVariantToSpawn`): one of the variants with a selector of the
    /// highest priority whose condition `test` accepts in that context.
    #[must_use]
    pub fn select_spawn_variant(
        &self,
        test: impl Fn(&SpawnCondition) -> bool,
        random: &mut impl Random,
    ) -> Option<CatVariantRef> {
        let mut selected = Vec::new();
        let mut highest_priority = i32::MIN;
        for (_, variant) in self.iter() {
            for selector in variant.spawn_conditions {
                if selector.priority < highest_priority
                    || !selector.condition.as_ref().is_none_or(&test)
                {
                    continue;
                }
                if selector.priority > highest_priority {
                    selected.clear();
                    highest_priority = selector.priority;
                }
                selected.push(variant);
            }
        }
        let bound = i32::try_from(selected.len()).ok()?;
        if bound == 0 {
            return None;
        }
        selected
            .get(random.next_i32_bounded(bound) as usize)
            .copied()
    }
}

crate::impl_registry!(
    CatVariantRegistry,
    CatVariant,
    cat_variants_by_id,
    cat_variants_by_key,
    cat_variants
);

crate::impl_standard_methods!(
    CatVariantRegistry,
    CatVariantRef,
    cat_variants_by_id,
    cat_variants_by_key,
    allows_registering
);

#[cfg(test)]
mod tests {
    use steel_utils::random::legacy_random::LegacyRandom;

    use super::SpawnCondition;
    use crate::{REGISTRY, init_vanilla_registry, vanilla_cat_variants};

    const SEEDS: u64 = 200;

    fn picks(test: impl Fn(&SpawnCondition) -> bool + Copy) -> Vec<&'static str> {
        (0..SEEDS)
            .filter_map(|seed| {
                REGISTRY
                    .cat_variants
                    .select_spawn_variant(test, &mut LegacyRandom::from_seed(seed))
            })
            .map(|variant| variant.key.path.as_ref())
            .collect()
    }

    #[test]
    fn swamp_huts_have_black_cats_and_elsewhere_only_a_full_moon_brings_them() {
        init_vanilla_registry();
        let all_black = vanilla_cat_variants::ALL_BLACK.key.path.as_ref();

        let in_hut = picks(|condition| matches!(condition, SpawnCondition::Structure { .. }));
        assert!(in_hut.iter().all(|variant| *variant == all_black));

        let dark_night = picks(|_| false);
        assert!(dark_night.iter().all(|variant| *variant != all_black));
        assert_eq!(dark_night.len(), SEEDS as usize);

        let full_moon =
            picks(|condition| matches!(condition, SpawnCondition::MoonBrightness { .. }));
        assert!(full_moon.contains(&all_black));
        assert!(full_moon.iter().any(|variant| *variant != all_black));
    }
}
