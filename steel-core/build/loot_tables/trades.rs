//! Compiles the vanilla `villager_trade` and `trade_set` registries into typed statics.
//!
//! A trade's item modifier and merchant predicate are ordinary loot functions and
//! conditions, so they compile through the loot-table [`Compiler`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use proc_macro2::TokenStream;
use quote::quote;
use serde::Deserialize;

use super::model::{Condition, ContextFloatProvider, ContextIntProvider, Holder, Modifier};
use super::{Compiler, INPUT_ROOT, collect, ident, identifier};

/// Vanilla `VillagerTrade.CODEC`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VillagerTrade {
    wants: TradeCost,
    additional_wants: Option<TradeCost>,
    gives: ItemStackTemplate,
    max_uses: Option<ContextIntProvider>,
    xp: Option<ContextIntProvider>,
    reputation_discount: Option<ContextFloatProvider>,
    merchant_predicate: Option<Holder<Condition>>,
    given_item_modifier: Option<Modifier>,
    double_trade_price_enchantments: Option<String>,
}

/// Vanilla `TradeCost.CODEC`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TradeCost {
    id: String,
    count: Option<ContextIntProvider>,
    components: Option<BTreeMap<String, serde_json::Value>>,
}

/// Vanilla `ItemStackTemplate.CODEC`, without components: no vanilla trade gives any.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemStackTemplate {
    id: String,
    count: Option<i32>,
}

/// Vanilla `TradeSet.CODEC`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TradeSet {
    trades: String,
    amount: ContextIntProvider,
    #[serde(default)]
    allow_duplicates: bool,
    random_sequence: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TagFile {
    values: Vec<String>,
}

/// Vanilla `VillagerTrade` defaults for absent fields.
const DEFAULT_MAX_USES: i32 = 4;
const DEFAULT_XP: i32 = 1;
const DEFAULT_COST_COUNT: i32 = 1;
const DEFAULT_GIVES_COUNT: i32 = 1;

fn registry_entries(registry: &str) -> Vec<(String, PathBuf)> {
    let root = Path::new(INPUT_ROOT).join(registry);
    let mut paths = Vec::new();
    collect(&root, &mut paths);
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let key = path
                .strip_prefix(&root)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            (key, path)
        })
        .collect()
}

/// Resolves a `villager_trade` tag like vanilla `TagLoader`: entries in order, nested
/// tags expanded in place, later duplicates dropped.
fn resolve_tag(
    tag: &str,
    tags: &BTreeMap<String, TagFile>,
    resolving: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) {
    let tag = tag.strip_prefix("minecraft:").unwrap_or(tag);
    assert!(
        resolving.insert(tag.to_owned()),
        "recursive villager_trade tag {tag}"
    );
    let file = tags
        .get(tag)
        .unwrap_or_else(|| panic!("missing villager_trade tag {tag}"));
    for value in &file.values {
        if let Some(nested) = value.strip_prefix('#') {
            resolve_tag(nested, tags, resolving, out);
        } else {
            let key = value.strip_prefix("minecraft:").unwrap_or(value).to_owned();
            if !out.contains(&key) {
                out.push(key);
            }
        }
    }
    resolving.remove(tag);
}

/// Providers whose compiled value never reads the context are `const fn`s.
fn constness(value: &TokenStream) -> TokenStream {
    if value.to_string().contains("ctx") {
        TokenStream::new()
    } else {
        quote! { const }
    }
}

impl Compiler {
    fn trade_int(&mut self, provider: Option<&ContextIntProvider>, default: i32) -> TokenStream {
        let value = provider.map_or_else(|| quote! { #default }, |p| self.int_provider(p));
        let name = self.name("trade_int");
        let constness = constness(&value);
        self.definitions.extend(quote! {
            #constness fn #name(ctx: &mut LootContext<'_>) -> i32 {
                let _ = &ctx;
                #value
            }
        });
        quote! { super::#name }
    }

    fn trade_float(&mut self, provider: Option<&ContextFloatProvider>) -> TokenStream {
        let value = provider.map_or_else(|| quote! { 0.0_f32 }, |p| self.float_provider(p));
        let name = self.name("trade_float");
        let constness = constness(&value);
        self.definitions.extend(quote! {
            #constness fn #name(ctx: &mut LootContext<'_>) -> f32 {
                let _ = &ctx;
                #value
            }
        });
        quote! { super::#name }
    }

    fn trade_cost(&mut self, cost: &TradeCost) -> TokenStream {
        let item = ident(&cost.id);
        let count = self.trade_int(cost.count.as_ref(), DEFAULT_COST_COUNT);
        let components = cost.components.as_ref().map_or_else(
            || quote! { None },
            |components| {
                let builder = Self::exact_components(components);
                let name = self.name("trade_components");
                self.definitions.extend(quote! {
                    fn #name() -> steel_registry::data_component_predicate::DataComponentExactPredicate {
                        #builder
                    }
                });
                quote! { Some(super::#name) }
            },
        );
        quote! {
            crate::trading::TradeCost {
                item: &vanilla_items::#item,
                count: #count,
                components: #components,
            }
        }
    }

    /// Exact component predicates of trade costs. Only the payloads vanilla trades
    /// use are supported, so new data fails the build instead of matching loosely.
    fn exact_components(components: &BTreeMap<String, serde_json::Value>) -> TokenStream {
        let values = components.iter().map(|(key, value)| match key.as_str() {
            "minecraft:potion_contents" => {
                let potion = value
                    .as_object()
                    .filter(|fields| fields.len() == 1)
                    .and_then(|fields| fields.get("potion"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_else(|| panic!("unsupported trade potion_contents {value}"));
                let potion = ident(potion);
                quote! {
                    crate::trading::exact_component(
                        steel_registry::data_components::vanilla_components::POTION_CONTENTS,
                        steel_registry::data_components::vanilla_components::PotionContents::empty()
                            .with_potion(&steel_registry::vanilla_potions::#potion),
                    )
                }
            }
            other => panic!("unsupported trade cost component {other}"),
        });
        quote! { crate::trading::exact_components(vec![#(#values),*]) }
    }

    fn trade_predicate(&mut self, condition: &Holder<Condition>) -> TokenStream {
        let condition = self.condition(Some(condition));
        let name = self.name("trade_predicate");
        self.definitions.extend(quote! {
            fn #name(ctx: &mut LootContext<'_>) -> LootResult<bool> {
                let _ = &ctx;
                Ok(#condition)
            }
        });
        quote! { super::#name }
    }

    fn enchantment_set(&mut self, set: &str) -> TokenStream {
        let check = if let Some(tag) = set.strip_prefix('#') {
            let tag = identifier(tag);
            quote! {
                REGISTRY.enchantments.by_key(key).is_some_and(|enchantment| {
                    REGISTRY.enchantments.is_in_tag(enchantment, &#tag)
                })
            }
        } else {
            let key = identifier(set);
            quote! { *key == #key }
        };
        let name = self.name("trade_enchantments");
        self.definitions.extend(quote! {
            fn #name(key: &steel_utils::Identifier) -> bool {
                #check
            }
        });
        quote! { super::#name }
    }

    fn villager_trade(&mut self, key: &str, trade: &VillagerTrade) -> TokenStream {
        let name = ident(key);
        let id = identifier(key);
        let wants = self.trade_cost(&trade.wants);
        let additional_wants = trade.additional_wants.as_ref().map_or_else(
            || quote! { None },
            |cost| {
                let cost = self.trade_cost(cost);
                quote! { Some(#cost) }
            },
        );
        let gives_item = ident(&trade.gives.id);
        let gives_count = trade.gives.count.unwrap_or(DEFAULT_GIVES_COUNT);
        let max_uses = self.trade_int(trade.max_uses.as_ref(), DEFAULT_MAX_USES);
        let xp = self.trade_int(trade.xp.as_ref(), DEFAULT_XP);
        let reputation_discount = self.trade_float(trade.reputation_discount.as_ref());
        let merchant_predicate = trade.merchant_predicate.as_ref().map_or_else(
            || quote! { None },
            |condition| {
                let predicate = self.trade_predicate(condition);
                quote! { Some(#predicate) }
            },
        );
        let given_item_modifier = trade.given_item_modifier.as_ref().map_or_else(
            || quote! { None },
            |modifier| {
                let modifier = self.modifier(Some(modifier));
                quote! { Some(super::#modifier) }
            },
        );
        let double_trade_price_enchantments =
            trade.double_trade_price_enchantments.as_ref().map_or_else(
                || quote! { None },
                |set| {
                    let set = self.enchantment_set(set);
                    quote! { Some(#set) }
                },
            );
        let doc = format!("`{key}`");
        quote! {
            #[doc = #doc]
            pub static #name: crate::trading::VillagerTrade = crate::trading::VillagerTrade {
                key: #id,
                wants: #wants,
                additional_wants: #additional_wants,
                gives: crate::trading::TradeResult {
                    item: &vanilla_items::#gives_item,
                    count: #gives_count,
                },
                max_uses: #max_uses,
                xp: #xp,
                reputation_discount: #reputation_discount,
                merchant_predicate: #merchant_predicate,
                given_item_modifier: #given_item_modifier,
                double_trade_price_enchantments: #double_trade_price_enchantments,
            };
        }
    }
}

pub(super) fn build(compiler: &mut Compiler) -> TokenStream {
    let mut trade_statics = Vec::new();
    let mut trade_keys = BTreeSet::new();
    for (key, path) in registry_entries("villager_trade") {
        let trade = Compiler::read_input::<VillagerTrade>(&path);
        trade_statics.push(compiler.villager_trade(&key, &trade));
        trade_keys.insert(key);
    }

    let tags = registry_entries("tags/villager_trade")
        .into_iter()
        .map(|(key, path)| (key, Compiler::read_input::<TagFile>(&path)))
        .collect::<BTreeMap<_, _>>();

    let mut set_statics = Vec::new();
    let mut set_arms = Vec::new();
    for (key, path) in registry_entries("trade_set") {
        let set = Compiler::read_input::<TradeSet>(&path);
        let mut trades = Vec::new();
        if let Some(tag) = set.trades.strip_prefix('#') {
            resolve_tag(tag, &tags, &mut BTreeSet::new(), &mut trades);
        } else {
            trades.push(
                set.trades
                    .strip_prefix("minecraft:")
                    .unwrap_or(&set.trades)
                    .to_owned(),
            );
        }
        let trades = trades.iter().map(|trade| {
            assert!(
                trade_keys.contains(trade),
                "trade set {key} references missing trade {trade}"
            );
            let trade = ident(trade);
            quote! { &super::vanilla_villager_trades::#trade }
        });
        let name = ident(&key);
        let id = identifier(&key);
        let amount = compiler.trade_int(Some(&set.amount), 0);
        let allow_duplicates = set.allow_duplicates;
        let random_sequence = set.random_sequence.as_deref().map_or_else(
            || quote! { None },
            |sequence| {
                let sequence = identifier(sequence);
                quote! { Some(#sequence) }
            },
        );
        let doc = format!("`{key}`");
        set_statics.push(quote! {
            #[doc = #doc]
            pub static #name: crate::trading::TradeSet = crate::trading::TradeSet {
                key: #id,
                trades: &[#(#trades),*],
                amount: #amount,
                allow_duplicates: #allow_duplicates,
                random_sequence: #random_sequence,
            };
        });
        let path = key.as_str();
        set_arms.push(quote! { #path => Some(&#name) });
    }

    quote! {
        /// Vanilla `villager_trade` registry entries.
        pub mod vanilla_villager_trades {
            use super::vanilla_items;
            #(#trade_statics)*
        }

        /// Vanilla `trade_set` registry entries.
        pub mod vanilla_trade_sets {
            /// The vanilla trade set registered under `key`.
            #[must_use]
            pub fn by_key(key: &steel_utils::Identifier) -> Option<&'static crate::trading::TradeSet> {
                if key.namespace != "minecraft" {
                    return None;
                }
                match key.path.as_ref() {
                    #(#set_arms,)*
                    _ => None,
                }
            }
            #(#set_statics)*
        }
    }
}
