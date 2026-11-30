//! Random enchantment item modifiers.

use super::super::{
    Compiler, TokenStream, ident, identifier,
    model::{CompileModifier, Condition, ContextIntProvider, Holder, HolderSet},
    quote,
};
use serde::Deserialize;

const fn default_true() -> bool {
    true
}

/// The enchantment candidates a modifier draws from: its `options`, or every
/// registered enchantment in registry order.
fn enchantment_options(options: Option<&HolderSet>) -> TokenStream {
    match options {
        None => quote! { REGISTRY.enchantments.iter().map(|(_, enchantment)| enchantment) },
        Some(HolderSet::Single(key)) if key.starts_with('#') => {
            let tag = identifier(&key[1..]);
            quote! { REGISTRY.enchantments.iter_tag(&#tag) }
        }
        Some(HolderSet::Single(key)) => {
            let key = ident(key);
            quote! { [&steel_registry::vanilla_enchantments::#key].into_iter() }
        }
        Some(HolderSet::List(keys)) => {
            let keys = keys.iter().map(|key| {
                let key = ident(key);
                quote! { &steel_registry::vanilla_enchantments::#key }
            });
            quote! { [#(#keys),*].into_iter() }
        }
    }
}

/// Whether the result carries its trade cost: never when the modifier leaves the flag
/// off, otherwise only where the loot context allows it.
fn include_cost_tokens(include_additional_cost_component: bool) -> TokenStream {
    if include_additional_cost_component {
        quote! { ctx.additional_cost_component_allowed }
    } else {
        quote! { false }
    }
}

/// Vanilla `minecraft:enchant_randomly`.
///
/// `include_additional_cost_component` prices the result in villager-trade contexts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnchantRandomly {
    pub options: Option<HolderSet>,
    #[serde(default = "default_true")]
    pub only_compatible: bool,
    #[serde(default)]
    pub include_additional_cost_component: bool,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for EnchantRandomly {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let options = enchantment_options(self.options.as_ref());
        let only_compatible = self.only_compatible;
        let include_cost = include_cost_tokens(self.include_additional_cost_component);
        quote! {
            let include_cost = #include_cost;
            crate::loot::modifiers::enchant_randomly(item, ctx.rng, #options, #only_compatible, include_cost);
        }
    }
}

/// Vanilla `minecraft:enchant_with_levels`; see [`EnchantRandomly`] for the cost flag.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnchantWithLevels {
    pub levels: ContextIntProvider,
    pub options: Option<HolderSet>,
    #[serde(default)]
    pub include_additional_cost_component: bool,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for EnchantWithLevels {
    fn compile(&self, compiler: &mut Compiler) -> TokenStream {
        let levels = compiler.int_provider(&self.levels);
        let options = enchantment_options(self.options.as_ref());
        let include_cost = include_cost_tokens(self.include_additional_cost_component);
        quote! {
            let enchantment_cost = #levels;
            let include_cost = #include_cost;
            crate::loot::modifiers::enchant_with_levels(item, ctx.rng, enchantment_cost, #options, include_cost);
        }
    }
}
