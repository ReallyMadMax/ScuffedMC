//! Generates the vanilla `trial_spawner` registry from the built-in datapack.

use std::fs;

use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Literal, Span, TokenStream};
use quote::quote;
use serde::Deserialize;
use steel_utils::Identifier;

use crate::features::{generate_identifier, resource_name, sorted_json_files};

/// Vanilla `Codec.intRange(1, 128)` bounds of `spawn_range`.
const SPAWN_RANGE_BOUNDS: std::ops::RangeInclusive<i32> = 1..=128;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrialSpawnerConfigJson {
    spawn_range: Option<i32>,
    total_mobs: Option<f32>,
    simultaneous_mobs: Option<f32>,
    total_mobs_added_per_player: Option<f32>,
    simultaneous_mobs_added_per_player: Option<f32>,
    ticks_between_spawn: Option<i32>,
    spawn_potentials: Option<Vec<WeightedJson<SpawnDataJson>>>,
    loot_tables_to_eject: Option<Vec<WeightedJson<Identifier>>>,
    items_to_drop_when_ominous: Option<Identifier>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeightedJson<T> {
    data: T,
    weight: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpawnDataJson {
    entity: serde_json::Map<String, serde_json::Value>,
    equipment: Option<EquipmentJson>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EquipmentJson {
    loot_table: Identifier,
    slot_drop_chances: Option<f32>,
}

/// Vanilla `JsonOps.convertTo(NbtOps)`: whole numbers take the narrowest integer tag,
/// other numbers a float tag when exact and a double otherwise.
fn json_number_nbt(number: &serde_json::Number, entry: &str) -> TokenStream {
    let whole = number.as_i64().or_else(|| {
        number
            .as_f64()
            .filter(|value| value.fract() == 0.0 && value.abs() < i64::MAX as f64)
            .map(|value| value as i64)
    });
    if let Some(value) = whole {
        return if let Ok(value) = i8::try_from(value) {
            quote! { NbtTag::Byte(#value) }
        } else if let Ok(value) = i16::try_from(value) {
            quote! { NbtTag::Short(#value) }
        } else if let Ok(value) = i32::try_from(value) {
            quote! { NbtTag::Int(#value) }
        } else {
            quote! { NbtTag::Long(#value) }
        };
    }
    let value = number
        .as_f64()
        .unwrap_or_else(|| panic!("trial spawner {entry} has an unrepresentable number"));
    let narrowed = value as f32;
    if f64::from(narrowed) == value {
        let literal = Literal::f32_suffixed(narrowed);
        quote! { NbtTag::Float(#literal) }
    } else {
        let literal = Literal::f64_suffixed(value);
        quote! { NbtTag::Double(#literal) }
    }
}

fn json_nbt(value: &serde_json::Value, entry: &str) -> TokenStream {
    match value {
        serde_json::Value::String(value) => quote! { NbtTag::String(#value.into()) },
        serde_json::Value::Bool(value) => {
            let value = i8::from(*value);
            quote! { NbtTag::Byte(#value) }
        }
        serde_json::Value::Number(number) => json_number_nbt(number, entry),
        serde_json::Value::Object(map) => {
            let compound = json_compound(map, entry);
            quote! { NbtTag::Compound(#compound) }
        }
        serde_json::Value::Null | serde_json::Value::Array(_) => {
            panic!("trial spawner {entry} entity data has an unsupported value: {value}")
        }
    }
}

fn json_compound(map: &serde_json::Map<String, serde_json::Value>, entry: &str) -> TokenStream {
    let inserts = map.iter().map(|(key, value)| {
        let value = json_nbt(value, entry);
        quote! { compound.insert(#key, #value); }
    });
    quote! {{
        let mut compound = NbtCompound::new();
        #(#inserts)*
        compound
    }}
}

/// Vanilla `SpawnData`'s constructor stores `id` normalized.
fn generate_spawn_data(spawn_data: &SpawnDataJson, entry: &str) -> TokenStream {
    let mut entity = spawn_data.entity.clone();
    if let Some(id) = entity.get("id") {
        let id = id
            .as_str()
            .and_then(|id| id.parse::<Identifier>().ok())
            .unwrap_or_else(|| panic!("trial spawner {entry} has an invalid entity id: {id}"));
        entity.insert("id".to_owned(), serde_json::Value::String(id.to_string()));
    }
    let entity = json_compound(&entity, entry);
    let equipment = spawn_data.equipment.as_ref().map_or_else(
        || quote! { None },
        |equipment| {
            let loot_table = generate_identifier(&equipment.loot_table);
            let Some(chance) = equipment.slot_drop_chances else {
                panic!("trial spawner {entry} equipment needs per-slot drop chances support");
            };
            quote! { Some(EquipmentTable::for_all_slots(#loot_table, #chance)) }
        },
    );
    quote! {
        SpawnData {
            entity_to_spawn: #entity,
            custom_spawn_rules: None,
            equipment: #equipment,
        }
    }
}

fn checked_weight(weight: i32, entry: &str) -> i32 {
    assert!(weight >= 0, "trial spawner {entry} has a negative weight");
    weight
}

fn checked_count(value: f32, entry: &str) -> f32 {
    assert!(
        (0.0..=f32::MAX).contains(&value),
        "trial spawner {entry} has a mob count out of range: {value}"
    );
    value
}

fn generate_value(config: &TrialSpawnerConfigJson, entry: &str) -> TokenStream {
    let mut fields = Vec::new();
    if let Some(range) = config.spawn_range {
        assert!(
            SPAWN_RANGE_BOUNDS.contains(&range),
            "trial spawner {entry} has spawn_range {range}"
        );
        fields.push(quote! { spawn_range: #range, });
    }
    for (name, value) in [
        ("total_mobs", config.total_mobs),
        ("simultaneous_mobs", config.simultaneous_mobs),
        (
            "total_mobs_added_per_player",
            config.total_mobs_added_per_player,
        ),
        (
            "simultaneous_mobs_added_per_player",
            config.simultaneous_mobs_added_per_player,
        ),
    ] {
        if let Some(value) = value {
            let field = Ident::new(name, Span::call_site());
            let value = checked_count(value, entry);
            fields.push(quote! { #field: #value, });
        }
    }
    if let Some(ticks) = config.ticks_between_spawn {
        assert!(
            ticks >= 0,
            "trial spawner {entry} has negative ticks_between_spawn"
        );
        fields.push(quote! { ticks_between_spawn: #ticks, });
    }
    if let Some(potentials) = &config.spawn_potentials {
        let potentials = potentials.iter().map(|potential| {
            let weight = checked_weight(potential.weight, entry);
            let data = generate_spawn_data(&potential.data, entry);
            quote! { WeightedSpawnData { weight: #weight, data: #data } }
        });
        fields.push(quote! { spawn_potentials: vec![#(#potentials),*], });
    }
    if let Some(tables) = &config.loot_tables_to_eject {
        let tables = tables.iter().map(|table| {
            let weight = checked_weight(table.weight, entry);
            let data = generate_identifier(&table.data);
            quote! { WeightedLootTable { data: #data, weight: #weight } }
        });
        fields.push(quote! { loot_tables_to_eject: vec![#(#tables),*], });
    }
    if let Some(table) = &config.items_to_drop_when_ominous {
        let table = generate_identifier(table);
        fields.push(quote! { items_to_drop_when_ominous: #table, });
    }
    quote! {
        TrialSpawnerConfigValue {
            #(#fields)*
            ..TrialSpawnerConfigValue::default()
        }
    }
}

pub(crate) fn build() -> TokenStream {
    let dir = "../steel-utils/build_assets/builtin_datapacks/minecraft/trial_spawner";
    println!("cargo:rerun-if-changed={dir}");

    let mut statics = TokenStream::new();
    let mut register = TokenStream::new();
    for path in sorted_json_files(dir) {
        let name = resource_name(dir, &path);
        let content = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("failed to read trial spawner {name}: {err}"));
        let config: TrialSpawnerConfigJson = serde_json::from_str(&content)
            .unwrap_or_else(|err| panic!("failed to parse trial spawner {name}: {err}"));
        let ident = Ident::new(&name.to_shouty_snake_case(), Span::call_site());
        let value = generate_value(&config, &name);
        statics.extend(quote! {
            pub static #ident: LazyLock<TrialSpawnerConfig> = LazyLock::new(|| {
                TrialSpawnerConfig::new(Identifier::vanilla_static(#name), #value)
            });
        });
        register.extend(quote! {
            registry.register(&#ident);
        });
    }

    quote! {
        use std::sync::LazyLock;

        use simdnbt::owned::{NbtCompound, NbtTag};
        use steel_utils::Identifier;

        use crate::spawn_data::{EquipmentTable, SpawnData, WeightedSpawnData};
        use crate::trial_spawner::{
            TrialSpawnerConfig, TrialSpawnerConfigRegistry, TrialSpawnerConfigValue,
            WeightedLootTable,
        };

        #statics

        pub fn register_trial_spawner_configs(registry: &mut TrialSpawnerConfigRegistry) {
            #register
        }
    }
}
