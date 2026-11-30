#![expect(
    clippy::unwrap_used,
    reason = "build script must fail immediately on invalid extracted enchantment provider data"
)]

use std::fs;
use std::path::Path;

use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;
use serde::Deserialize;

const PROVIDER_DIR: &str =
    "../steel-utils/build_assets/builtin_datapacks/minecraft/enchantment_provider";

#[derive(Deserialize)]
#[serde(tag = "type")]
enum EnchantmentProviderJson {
    #[serde(rename = "minecraft:by_cost_with_difficulty")]
    ByCostWithDifficulty {
        enchantments: String,
        min_cost: i32,
        max_cost_span: i32,
    },
    #[serde(rename = "minecraft:single")]
    Single { enchantment: String, level: i32 },
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, EnchantmentProviderJson)>) {
    let mut entries = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    entries.sort();
    for path in entries {
        let name = path.file_stem().unwrap().to_str().unwrap();
        if path.is_dir() {
            collect(&path, &format!("{prefix}{name}/"), out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let content = fs::read_to_string(&path).unwrap();
            let provider = serde_json::from_str(&content)
                .unwrap_or_else(|e| panic!("Failed to parse enchantment provider {name}: {e}"));
            out.push((format!("{prefix}{name}"), provider));
        }
    }
}

fn path_of(identifier: &str) -> &str {
    identifier.strip_prefix("minecraft:").unwrap_or_else(|| {
        panic!("enchantment provider reference {identifier} is not a vanilla id")
    })
}

pub(crate) fn build() -> TokenStream {
    println!("cargo:rerun-if-changed={PROVIDER_DIR}");
    let mut providers = Vec::new();
    collect(Path::new(PROVIDER_DIR), "", &mut providers);

    let statics = providers.iter().map(|(name, provider)| {
        let ident = Ident::new(
            &name.replace('/', "_").to_shouty_snake_case(),
            Span::call_site(),
        );
        let value = match provider {
            EnchantmentProviderJson::ByCostWithDifficulty {
                enchantments,
                min_cost,
                max_cost_span,
            } => {
                let tag = enchantments.strip_prefix('#').unwrap_or_else(|| {
                    panic!("enchantment provider {name}: only tag enchantment sets are supported")
                });
                let tag = path_of(tag);
                quote! {
                    EnchantmentProvider::ByCostWithDifficulty {
                        enchantments: Identifier::vanilla_static(#tag),
                        min_cost: #min_cost,
                        max_cost_span: #max_cost_span,
                    }
                }
            }
            EnchantmentProviderJson::Single { enchantment, level } => {
                let enchantment = Ident::new(
                    &path_of(enchantment).to_shouty_snake_case(),
                    Span::call_site(),
                );
                quote! {
                    EnchantmentProvider::Single {
                        enchantment: &vanilla_enchantments::#enchantment,
                        level: #level,
                    }
                }
            }
        };
        quote! { pub static #ident: EnchantmentProvider = #value; }
    });

    quote! {
        use crate::enchantment_provider::EnchantmentProvider;
        use crate::vanilla_enchantments;
        use steel_utils::Identifier;

        #(#statics)*
    }
}
