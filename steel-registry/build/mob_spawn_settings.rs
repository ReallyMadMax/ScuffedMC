//! Build-time generation of vanilla `MobSpawnSettings` data shared by biomes and structures.

use std::fs;
use std::sync::OnceLock;

use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;
use rustc_hash::FxHashMap;
use serde::Deserialize;
use steel_utils::value_providers::IntProvider;

use crate::structure::processors::generate_int_provider;

/// The vanilla type `MobSpawnSettings.SpawnerData` substitutes for `MISC` types.
const MISC_SUBSTITUTE_TYPE: &str = "pig";
const MISC_CATEGORY: &str = "MISC";

/// One `SpawnerData` codec entry with its weight.
#[derive(Deserialize, Debug)]
pub(crate) struct SpawnerJson {
    #[serde(rename = "type")]
    entity_type: String,
    weight: i32,
    count: IntProvider,
}

/// A `MobSpawnCost` codec entry.
#[derive(Deserialize, Debug)]
struct MobSpawnCostJson {
    energy_budget: f64,
    charge: f64,
}

/// The `MobSpawnSettings` codec.
#[derive(Deserialize, Debug)]
struct MobSpawnSettingsJson {
    spawns_by_category: FxHashMap<String, Vec<SpawnerJson>>,
    spawn_costs: FxHashMap<String, MobSpawnCostJson>,
}

#[derive(Deserialize)]
struct EntityCategoryEntry {
    name: String,
    mob_category: String,
}

/// Mob categories of every entity type, from the extracted entity data.
fn entity_categories() -> &'static FxHashMap<String, String> {
    static CATEGORIES: OnceLock<FxHashMap<String, String>> = OnceLock::new();
    CATEGORIES.get_or_init(|| {
        let content = fs::read_to_string("build_assets/entities.json").unwrap();
        let entries: Vec<EntityCategoryEntry> = serde_json::from_str(&content).unwrap();
        entries
            .into_iter()
            .map(|entry| (entry.name, entry.mob_category))
            .collect()
    })
}

/// The generated reference to a vanilla entity type. `spawner_data` applies vanilla's
/// `SpawnerData` constructor, which turns MISC types into pigs.
fn vanilla_entity_ref(entity_type: &str, spawner_data: bool, context: &str) -> TokenStream {
    let Some(name) = entity_type.strip_prefix("minecraft:") else {
        panic!("{context}: spawn entry type {entity_type} is not a vanilla entity type");
    };
    let Some(category) = entity_categories().get(name) else {
        panic!("{context}: spawn entry type {entity_type} is not a known entity type");
    };
    let name = if spawner_data && category == MISC_CATEGORY {
        MISC_SUBSTITUTE_TYPE
    } else {
        name
    };
    let ident = Ident::new(&name.to_shouty_snake_case(), Span::call_site());
    quote! { &crate::vanilla_entities::#ident }
}

fn mob_category_variant(name: &str, context: &str) -> TokenStream {
    let variant = match name {
        "monster" => "Monster",
        "creature" => "Creature",
        "ambient" => "Ambient",
        "axolotls" => "Axolotls",
        "underground_water_creature" => "UndergroundWaterCreature",
        "water_creature" => "WaterCreature",
        "water_ambient" => "WaterAmbient",
        "misc" => "Misc",
        other => panic!("{context}: unknown mob category {other}"),
    };
    let variant = Ident::new(variant, Span::call_site());
    quote! { crate::entity_type::MobCategory::#variant }
}

/// Generates a `SpawnerList` from `WeightedList<SpawnerData>` codec entries.
pub(crate) fn generate_spawner_list(spawns: &[SpawnerJson], context: &str) -> TokenStream {
    let entries = spawns.iter().map(|spawn| {
        let entity_type = vanilla_entity_ref(&spawn.entity_type, true, context);
        let count = generate_int_provider(&spawn.count);
        let weight = spawn.weight;
        quote! {
            crate::mob_spawn_settings::WeightedSpawnerData {
                data: crate::mob_spawn_settings::SpawnerData {
                    entity_type: #entity_type,
                    count: #count,
                },
                weight: #weight,
            }
        }
    });
    quote! { crate::mob_spawn_settings::SpawnerList::new(vec![#(#entries),*]) }
}

/// Generates the mob category of a codec key.
pub(crate) fn generate_mob_category(name: &str, context: &str) -> TokenStream {
    mob_category_variant(name, context)
}

/// Generates `MobSpawnSettings` from its codec JSON, keeping vanilla's category order.
pub(crate) fn generate_mob_spawn_settings(value: &serde_json::Value, context: &str) -> TokenStream {
    let settings: MobSpawnSettingsJson = serde_json::from_value(value.clone())
        .unwrap_or_else(|error| panic!("{context}: invalid mob spawn settings: {error}"));

    let mut categories: Vec<(&String, &Vec<SpawnerJson>)> =
        settings.spawns_by_category.iter().collect();
    categories.sort_by_key(|(name, _)| name.as_str());
    let categories = categories.into_iter().map(|(name, spawns)| {
        let category = mob_category_variant(name, context);
        let spawns = generate_spawner_list(spawns, context);
        quote! { (#category, #spawns) }
    });

    let mut costs: Vec<(&String, &MobSpawnCostJson)> = settings.spawn_costs.iter().collect();
    costs.sort_by_key(|(name, _)| name.as_str());
    let costs = costs.into_iter().map(|(entity_type, cost)| {
        let entity_type = vanilla_entity_ref(entity_type, false, context);
        let energy_budget = cost.energy_budget;
        let charge = cost.charge;
        quote! {
            (
                #entity_type,
                crate::mob_spawn_settings::MobSpawnCost {
                    energy_budget: #energy_budget,
                    charge: #charge,
                },
            )
        }
    });

    quote! {
        crate::mob_spawn_settings::MobSpawnSettings::new(
            vec![#(#categories),*],
            vec![#(#costs),*],
        )
    }
}
