//! Generates the vanilla sulfur cube archetypes from their data pack JSON.

use std::fs;

use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;
use serde::Deserialize;
use steel_utils::Identifier;
use steel_utils::value_providers::FloatProvider;

use crate::generator_functions::{generate_identifier, generate_option, generate_sound_event_ref};

const DIR: &str = "../steel-utils/build_assets/builtin_datapacks/minecraft/sulfur_cube_archetype";

#[derive(Deserialize, Debug)]
struct AttributeEntryJson {
    attribute: Identifier,
    id: Identifier,
    amount: f64,
    operation: String,
}

#[derive(Deserialize, Debug)]
struct ExplosionJson {
    power: i32,
    causes_fire: bool,
    fuse: i32,
}

#[derive(Deserialize, Debug)]
struct ContactDamageJson {
    damage_type: Identifier,
    amount: FloatProvider,
    attribute_to_source: bool,
}

#[derive(Deserialize, Debug)]
struct KnockbackJson {
    horizontal_power: f32,
    vertical_power: f32,
}

#[derive(Deserialize, Debug)]
struct SoundSettingsJson {
    hit_sound: Identifier,
    push_sound: Identifier,
    push_sound_impulse_threshold: f32,
    push_sound_cooldown: f32,
}

#[derive(Deserialize, Debug)]
struct SulfurCubeArchetypeJson {
    items: String,
    attribute_modifiers: Vec<AttributeEntryJson>,
    #[serde(default)]
    buoyant: bool,
    #[serde(default)]
    explosion: Option<ExplosionJson>,
    #[serde(default)]
    contact_damage: Option<ContactDamageJson>,
    knockback_modifiers: KnockbackJson,
    sound_settings: SoundSettingsJson,
}

/// Reads the archetypes in key order, the order vanilla lists data pack resources in.
fn read_archetypes() -> Vec<(String, SulfurCubeArchetypeJson)> {
    println!("cargo:rerun-if-changed={DIR}/");
    let mut archetypes: Vec<(String, SulfurCubeArchetypeJson)> = fs::read_dir(DIR)
        .unwrap_or_else(|e| panic!("Failed to read {DIR}: {e}"))
        .filter_map(|entry| {
            let path = entry
                .unwrap_or_else(|e| panic!("Failed to read entry in {DIR}: {e}"))
                .path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("Invalid archetype file name: {}", path.display()))
                .to_string();
            let content = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("Failed to read {}: {e}", path.display()));
            let archetype = serde_json::from_str(&content)
                .unwrap_or_else(|e| panic!("Failed to parse sulfur cube archetype {name}: {e}"));
            Some((name, archetype))
        })
        .collect();
    archetypes.sort_by(|(a, _), (b, _)| a.cmp(b));
    archetypes
}

fn generate_float_provider(provider: &FloatProvider) -> TokenStream {
    match *provider {
        FloatProvider::Constant(v) => quote! { FloatProvider::Constant(#v) },
        FloatProvider::Uniform {
            min_inclusive,
            max_exclusive,
        } => quote! {
            FloatProvider::Uniform { min_inclusive: #min_inclusive, max_exclusive: #max_exclusive }
        },
        FloatProvider::Trapezoid { min, max, plateau } => quote! {
            FloatProvider::Trapezoid { min: #min, max: #max, plateau: #plateau }
        },
        FloatProvider::ClampedNormal {
            mean,
            deviation,
            min,
            max,
        } => quote! {
            FloatProvider::ClampedNormal { mean: #mean, deviation: #deviation, min: #min, max: #max }
        },
    }
}

fn vanilla_ident(id: &Identifier, what: &str) -> Ident {
    assert_eq!(
        id.namespace.as_ref(),
        "minecraft",
        "vanilla sulfur cube archetypes reference vanilla {what}s: {id}"
    );
    Ident::new(&id.path.to_shouty_snake_case(), Span::call_site())
}

fn generate_operation(operation: &str) -> TokenStream {
    match operation {
        "add_value" => quote! { AttributeModifierOperation::AddValue },
        "add_multiplied_base" => quote! { AttributeModifierOperation::AddMultipliedBase },
        "add_multiplied_total" => quote! { AttributeModifierOperation::AddMultipliedTotal },
        other => panic!("Unknown attribute modifier operation {other}"),
    }
}

pub(crate) fn build() -> TokenStream {
    let mut stream = TokenStream::new();
    stream.extend(quote! {
        use crate::attribute::AttributeModifierOperation;
        use crate::sulfur_cube_archetype::{
            SulfurCubeArchetype, SulfurCubeArchetypeRegistry, SulfurCubeAttributeEntry,
            SulfurCubeContactDamage, SulfurCubeExplosionData, SulfurCubeKnockbackModifiers,
            SulfurCubeSoundSettings,
        };
        use crate::{vanilla_attributes, vanilla_damage_types};
        use std::borrow::Cow;
        use steel_utils::Identifier;
        use steel_utils::value_providers::FloatProvider;
    });

    let mut register_stream = TokenStream::new();
    for (name, archetype) in read_archetypes() {
        let ident = Ident::new(&name.to_shouty_snake_case(), Span::call_site());
        let key = quote! { Identifier::vanilla_static(#name) };
        let items_tag = archetype.items.strip_prefix('#').unwrap_or_else(|| {
            panic!("vanilla sulfur cube archetype {name} lists its items by tag")
        });
        let items_tag: Identifier = items_tag
            .parse()
            .unwrap_or_else(|_| panic!("Invalid item tag in sulfur cube archetype {name}"));
        let items = generate_identifier(&items_tag);
        let modifiers = archetype.attribute_modifiers.iter().map(|entry| {
            let attribute = vanilla_ident(&entry.attribute, "attribute");
            let id = generate_identifier(&entry.id);
            let amount = entry.amount;
            let operation = generate_operation(&entry.operation);
            quote! {
                SulfurCubeAttributeEntry {
                    attribute: vanilla_attributes::#attribute,
                    id: #id,
                    amount: #amount,
                    operation: #operation,
                }
            }
        });
        let buoyant = archetype.buoyant;
        let explosion = generate_option(&archetype.explosion, |explosion| {
            let power = explosion.power;
            let causes_fire = explosion.causes_fire;
            let fuse = explosion.fuse;
            quote! { SulfurCubeExplosionData { power: #power, causes_fire: #causes_fire, fuse: #fuse } }
        });
        let contact_damage = generate_option(&archetype.contact_damage, |damage| {
            let damage_type = vanilla_ident(&damage.damage_type, "damage type");
            let amount = generate_float_provider(&damage.amount);
            let attribute_to_source = damage.attribute_to_source;
            quote! {
                SulfurCubeContactDamage {
                    damage_type: &vanilla_damage_types::#damage_type,
                    amount: #amount,
                    attribute_to_source: #attribute_to_source,
                }
            }
        });
        let horizontal_power = archetype.knockback_modifiers.horizontal_power;
        let vertical_power = archetype.knockback_modifiers.vertical_power;
        let sounds = &archetype.sound_settings;
        let hit_sound = generate_sound_event_ref(&sounds.hit_sound);
        let push_sound = generate_sound_event_ref(&sounds.push_sound);
        let push_sound_impulse_threshold = sounds.push_sound_impulse_threshold;
        let push_sound_cooldown = sounds.push_sound_cooldown;

        stream.extend(quote! {
            pub static #ident: SulfurCubeArchetype = SulfurCubeArchetype {
                key: #key,
                items: #items,
                attribute_modifiers: &[#(#modifiers),*],
                buoyant: #buoyant,
                explosion: #explosion,
                contact_damage: #contact_damage,
                knockback_modifiers: SulfurCubeKnockbackModifiers {
                    horizontal_power: #horizontal_power,
                    vertical_power: #vertical_power,
                },
                sound_settings: SulfurCubeSoundSettings {
                    hit_sound: #hit_sound,
                    push_sound: #push_sound,
                    push_sound_impulse_threshold: #push_sound_impulse_threshold,
                    push_sound_cooldown: #push_sound_cooldown,
                },
            };
        });
        register_stream.extend(quote! {
            registry.register(&#ident);
        });
    }

    stream.extend(quote! {
        pub fn register_sulfur_cube_archetypes(registry: &mut SulfurCubeArchetypeRegistry) {
            #register_stream
        }
    });
    stream
}
