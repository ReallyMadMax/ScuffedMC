use super::super::{
    Compiler, TokenStream, ident, identifier,
    model::{
        CompileModifier, Condition, ContextFloatProvider, ContextIntProvider, Holder, HolderSet,
        StewEffect,
    },
    quote,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetInstrument {
    pub options: HolderSet,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetInstrument {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let Self { options, .. } = self;
        let options = match options {
            HolderSet::Single(key) if key.starts_with('#') => {
                let tag = identifier(&key[1..]);
                quote! {{
                    let Some(instruments) = REGISTRY.instruments.get_tag(&#tag) else {
                        return ctx.unsupported("missing instrument tag");
                    };
                    instruments
                }}
            }
            HolderSet::Single(key) => {
                let key = ident(key);
                quote! { vec![&steel_registry::vanilla_instruments::#key] }
            }
            HolderSet::List(keys) => {
                let instruments = keys.iter().map(|key| {
                    let key = ident(key);
                    quote! { &steel_registry::vanilla_instruments::#key }
                });
                quote! { vec![#(#instruments),*] }
            }
        };
        quote! { let options = #options;
            if !options.is_empty() { let index = ctx.rng.next_i32_bounded(options.len() as i32) as usize;
                item.set(steel_registry::data_components::vanilla_components::INSTRUMENT,
                    steel_registry::data_components::InstrumentComponent::new(steel_registry::RegistryHolder::reference(options[index])));
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetPotion {
    pub id: String,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetPotion {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let potion = ident(&self.id);
        quote! { crate::loot::modifiers::set_potion(item, &steel_registry::vanilla_potions::#potion); }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDamage {
    pub damage: ContextFloatProvider,
    #[serde(default)]
    pub add: bool,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetDamage {
    fn compile(&self, compiler: &mut Compiler) -> TokenStream {
        let Self { damage, add, .. } = self;
        let damage = compiler.float_provider(damage);
        // Vanilla only evaluates the provider for damageable items, so others
        // must not consume loot RNG.
        quote! {
            if item.is_damageable_item() {
                let damage = #damage;
                crate::loot::modifiers::set_damage(item, damage, #add);
            } else {
                log::warn!("Couldn't set damage of loot item {} {}", item.count(), item.item().key);
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetEnchantments {
    // TODO: Default an omitted enchantments map to an empty map, as vanilla does.
    pub enchantments: BTreeMap<String, ContextIntProvider>,
    #[serde(default)]
    pub add: bool,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetEnchantments {
    fn compile(&self, compiler: &mut Compiler) -> TokenStream {
        let Self {
            enchantments, add, ..
        } = self;
        let enchantments = enchantments.iter().map(|(key, value)| {
                    let key = identifier(key);
                    let level = compiler.int_provider(value);
                    quote! { let level = #level; crate::loot::modifiers::set_enchantment(item, #key, level, #add); }
                }).collect::<Vec<_>>();
        quote! {
            if item.is(&vanilla_items::BOOK) { item.set_item(&vanilla_items::ENCHANTED_BOOK.key); }
            if item.get_enchantments_for_crafting().is_some() { #(#enchantments)* }
        }
    }
}

/// Vanilla `CopyBlockState`: copies the named properties of the context block state
/// into the item's `block_state` component.
///
/// Vanilla resolves the names against `block`'s state definition; vanilla data only
/// names properties every block using the table shares, so Steel matches by name.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyState {
    #[expect(
        dead_code,
        reason = "properties are matched by name on the context state"
    )]
    pub block: String,
    pub properties: Vec<String>,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for CopyState {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let properties = &self.properties;
        quote! { crate::loot::modifiers::copy_block_state(ctx, item, &[#(#properties),*]); }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyComponents {
    pub source: String,
    pub include: Option<Vec<String>>,
    pub exclude: Option<Vec<String>>,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for CopyComponents {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        const CUSTOM_NAME: &str = "minecraft:custom_name";
        let Self {
            source,
            include,
            exclude,
            ..
        } = self;
        if source != "block_entity" {
            // TODO: Copy from entity sources (`this`, `attacking_entity`, ...) once loot
            // contexts carry their collected components.
            return Compiler::unsupported_modifier("minecraft:copy_components");
        }
        let exclude = exclude.as_deref().unwrap_or_default();
        let copies_name = include
            .as_ref()
            .is_none_or(|values| values.iter().any(|value| value == CUSTOM_NAME))
            && !exclude.iter().any(|value| value == CUSTOM_NAME);
        let name = if copies_name {
            quote! { crate::loot::modifiers::copy_block_entity_name(ctx, item); }
        } else {
            quote! {}
        };
        let others: Option<Vec<&String>> = include.as_ref().map(|values| {
            values
                .iter()
                .filter(|value| *value != CUSTOM_NAME)
                .collect()
        });
        if others.as_ref().is_some_and(Vec::is_empty) {
            return name;
        }
        let identifiers = |values: &[&String]| {
            values
                .iter()
                .map(|value| identifier(value))
                .collect::<Vec<_>>()
        };
        let include = others.map_or_else(
            || quote! { None },
            |values| {
                let values = identifiers(&values);
                quote! { Some(&[#(#values),*]) }
            },
        );
        let exclude = identifiers(&exclude.iter().collect::<Vec<_>>());
        quote! {
            #name
            crate::loot::modifiers::copy_block_entity_components(ctx, item, #include, &[#(#exclude),*]);
        }
    }
}

/// Vanilla `minecraft:set_random_dyes`: blends this many random dye colors into the item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetRandomDyes {
    pub number_of_dyes: ContextIntProvider,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetRandomDyes {
    fn compile(&self, compiler: &mut Compiler) -> TokenStream {
        let rolls = compiler.int_provider(&self.number_of_dyes);
        quote! {
            let rolls = #rolls;
            crate::loot::modifiers::set_random_dyes(item, ctx.rng, rolls);
        }
    }
}

/// Vanilla `minecraft:set_random_potion`: a random potion from `options`, or from every
/// registered potion.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetRandomPotion {
    pub options: Option<HolderSet>,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetRandomPotion {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let options = match &self.options {
            None => {
                quote! { REGISTRY.potions.iter().map(|(_, potion)| potion).collect::<Vec<_>>() }
            }
            Some(HolderSet::Single(key)) if key.starts_with('#') => {
                let tag = identifier(&key[1..]);
                quote! { REGISTRY.potions.get_tag(&#tag).unwrap_or_default() }
            }
            Some(HolderSet::Single(key)) => {
                let key = ident(key);
                quote! { vec![&steel_registry::vanilla_potions::#key] }
            }
            Some(HolderSet::List(keys)) => {
                let keys = keys.iter().map(|key| {
                    let key = ident(key);
                    quote! { &steel_registry::vanilla_potions::#key }
                });
                quote! { vec![#(#keys),*] }
            }
        };
        quote! {
            let options = #options;
            crate::loot::modifiers::set_random_potion(item, ctx.rng, &options);
        }
    }
}

/// Vanilla `minecraft:set_stew_effect`: adds one of the effects to a suspicious stew.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetStewEffect {
    #[serde(default)]
    pub effects: Vec<StewEffect>,
    pub condition: Option<Holder<Condition>>,
}

impl CompileModifier for SetStewEffect {
    fn compile(&self, compiler: &mut Compiler) -> TokenStream {
        if self.effects.is_empty() {
            return TokenStream::new();
        }
        let count = self.effects.len() as i32;
        let last = self.effects.len() - 1;
        let arms = self
            .effects
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let effect = ident(&entry.effect);
                let duration = compiler.int_provider(&entry.duration);
                // Only the picked entry's duration is evaluated, as in vanilla.
                let pattern = if index == last {
                    quote! { _ }
                } else {
                    let index = index as i32;
                    quote! { #index }
                };
                quote! { #pattern => (&steel_registry::vanilla_mob_effects::#effect, #duration) }
            })
            .collect::<Vec<_>>();
        quote! {
            if item.is(&vanilla_items::SUSPICIOUS_STEW) {
                let index = ctx.rng.next_i32_bounded(#count);
                let (effect, duration) = match index {
                    #(#arms,)*
                };
                crate::loot::modifiers::add_stew_effect(item, effect, duration);
            }
        }
    }
}
