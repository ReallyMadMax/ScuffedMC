use super::{
    Compiler, TokenStream, ident, identifier,
    model::{Bounds, HolderSet, IntRange, yes},
    quote,
};
use heck::ToUpperCamelCase;
use quote::format_ident;
use serde::{Deserialize, de::IgnoredAny};
use std::collections::BTreeMap;

impl Compiler {
    pub(super) fn item_predicate(predicate: &ItemPredicate) -> TokenStream {
        let mut checks = Vec::new();
        if let Some(items) = &predicate.items {
            if let Some(tag) = items.strip_prefix('#') {
                let tag = identifier(tag);
                checks.push(quote! { REGISTRY.items.is_in_tag(item.item, &#tag) });
            } else {
                let item = ident(items);
                checks.push(quote! { item.is(&vanilla_items::#item) });
            }
        }
        if let Some(count) = &predicate.count {
            match count {
                IntRange::Exact(count) => checks.push(quote! { item.count() == #count }),
                IntRange::Bounds(bounds) => {
                    if let Some(min) = bounds.min {
                        checks.push(quote! {item.count() >= #min});
                    }
                    if let Some(max) = bounds.max {
                        checks.push(quote! {item.count() <= #max});
                    }
                }
            }
        }
        if let Some(predicates) = &predicate.predicates {
            let mut components = BTreeMap::new();
            if let Some(enchantments) = &predicates.enchantments {
                components.insert(
                    "minecraft:enchantments",
                    vec![Self::enchantments_predicate(
                        quote! { ENCHANTMENTS },
                        enchantments,
                    )],
                );
            }
            if let Some(enchantments) = &predicates.stored_enchantments {
                components.insert(
                    "minecraft:stored_enchantments",
                    vec![Self::enchantments_predicate(
                        quote! { STORED_ENCHANTMENTS },
                        enchantments,
                    )],
                );
            }
            for key in predicates.presence.keys() {
                // TODO: Distinguish registered typed component predicates from
                // component-presence predicates and validate their component keys.
                let id = identifier(key);
                components.insert(key.as_str(), vec![quote! { item.has_component(&#id) }]);
            }
            checks.extend(components.into_values().flatten());
        }
        Self::all(&checks)
    }

    /// Vanilla `EnchantmentsPredicate`: the component must be present and every
    /// listed `EnchantmentPredicate.containedIn` it.
    fn enchantments_predicate(
        component: TokenStream,
        predicates: &[EnchantmentPredicate],
    ) -> TokenStream {
        let checks = predicates.iter().map(|predicate| {
            let levels = predicate.levels.as_ref();
            let min = levels.and_then(|levels| levels.min).unwrap_or(i32::MIN);
            let max = levels.and_then(|levels| levels.max).unwrap_or(i32::MAX);
            let any_level = levels.is_none_or(|levels| levels.min.is_none() && levels.max.is_none());
            match &predicate.enchantments {
                Some(set) => {
                    let tag = set.starts_with('#');
                    let key = identifier(set.trim_start_matches('#'));
                    quote! { crate::loot::predicates::enchantments_contain(enchantments, &#key, #tag, #min, #max) }
                }
                None if any_level => quote! { !enchantments.is_empty() },
                None => quote! { enchantments.iter().any(|(_, level)| (#min..=#max).contains(&(*level as i32))) },
            }
        }).collect::<Vec<_>>();
        let checks = Self::all(&checks);
        quote! {
            item.get(steel_registry::data_components::vanilla_components::#component)
                .is_some_and(|enchantments| { let _ = &enchantments; #checks })
        }
    }

    pub(super) fn entity_predicate(predicate: &EntityPredicate) -> TokenStream {
        let mut checks = Vec::new();
        if let Some(kind) = &predicate.entity_type {
            if let Some(tag) = kind.strip_prefix('#') {
                let tag = identifier(tag);
                checks.push(quote! { entity.entity_type.and_then(|key| REGISTRY.entity_types.by_key(key)).is_some_and(|kind| REGISTRY.entity_types.is_in_tag(kind, &#tag)) });
            } else {
                let kind = identifier(kind);
                checks.push(quote! { entity.entity_type == Some(&#kind) });
            }
        }
        // Keep short-circuit order stable across the typed input representation.
        if let Some(components) = &predicate.components {
            let mut component_checks = BTreeMap::new();
            if let Some(color) = &components.sheep_color {
                component_checks.insert("minecraft:sheep/color", quote! { entity.sheep_color.is_some_and(|color| color.serialized_name() == #color) });
            }
            if let Some(variant) = &components.chicken_variant {
                let variant = identifier(variant);
                component_checks.insert(
                    "minecraft:chicken/variant",
                    quote! { entity.chicken_variant == Some(&#variant) },
                );
            }
            if let Some(variant) = &components.frog_variant {
                let variant = identifier(variant);
                component_checks.insert(
                    "minecraft:frog/variant",
                    quote! { entity.frog_variant == Some(&#variant) },
                );
            }
            if let Some(variant) = &components.mooshroom_variant {
                component_checks.insert(
                    "minecraft:mooshroom/variant",
                    quote! { entity.mooshroom_variant.is_some_and(|variant| variant.serialized_name() == #variant) },
                );
            }
            for name in components.unsupported.keys() {
                // TODO: Match other typed entity components through their entity
                // capabilities.
                let operation = format!("entity component {name}");
                component_checks.insert(
                    name.as_str(),
                    quote! { ctx.unsupported::<bool>(#operation)? },
                );
            }
            checks.extend(component_checks.into_values());
        }
        if let Some(predicates) = &predicate.predicates
            && let Some(variants) = &predicates.villager_variant
        {
            let variants = match variants {
                HolderSet::Single(variant) => vec![variant],
                HolderSet::List(variants) => variants.iter().collect(),
            };
            let variants = variants.into_iter().map(|variant| {
                assert!(
                    !variant.starts_with('#'),
                    "villager type tags are not supported: {variant}"
                );
                identifier(variant)
            });
            checks.push(quote! {
                entity.villager_variant.is_some_and(|variant| [#(#variants),*].contains(variant))
            });
        }
        if let Some(equipment) = &predicate.equipment {
            for (slot, predicate) in equipment {
                let slot = format_ident!("{}", slot.replace("hand", "_hand").to_upper_camel_case());
                let predicate = Self::item_predicate(predicate);
                checks.push(quote! { crate::loot::predicates::equipment_matches(entity, steel_registry::equipment::EquipmentSlot::#slot, |item| #predicate) });
            }
        }
        if let Some(flags) = &predicate.flags {
            for (flag, value) in flags {
                let flag = format_ident!("{flag}");
                checks.push(Self::expected(*value, quote! { entity.flags.#flag }));
            }
        }
        if let Some(cube_mob) = &predicate.cube_mob {
            let (min, max) = Self::int_range_bounds(cube_mob.size.as_ref());
            checks.push(
                quote! { crate::loot::predicates::cube_mob_size_matches(entity, #min, #max) },
            );
        }
        if let Some(hook) = &predicate.fishing_hook
            && let Some(open_water) = hook.in_open_water
        {
            checks.push(quote! { entity.fishing_hook_open_water == Some(#open_water) });
        }
        if let Some(raider) = &predicate.raider {
            checks.push(raider_check(raider));
        }
        if let Some(sheep) = &predicate.sheep {
            checks.push(sheep.sheared.map_or_else(
                || quote! { entity.sheep_sheared.is_some() },
                |sheared| quote! { entity.sheep_sheared == Some(#sheared) },
            ));
        }
        if let Some(vehicle) = &predicate.vehicle {
            // VehiclePredicate.matches evaluates the nested predicate on the direct mount.
            let nested = Self::entity_predicate(vehicle);
            checks.push(quote! {
                match entity.entity.and_then(|rider| rider.vehicle()) {
                    Some(mount) => {
                        let equipment = crate::entity::loot_equipment(mount.as_ref());
                        let entity = crate::entity::entity_loot_ref(mount.as_ref(), equipment.as_ref());
                        let _ = &entity;
                        #nested
                    }
                    None => false,
                }
            });
        }
        Self::all(&checks)
    }

    pub(super) fn damage_source_predicate(predicate: &DamageSourcePredicate) -> TokenStream {
        // TODO: Match vanilla's evaluation order: tags, direct entity, source
        // entity, then is_direct.
        let mut checks = Vec::new();
        for tag in &predicate.tags {
            let key = identifier(tag.id.strip_prefix('#').unwrap_or(&tag.id));
            checks.push(Self::expected(
                tag.expected,
                quote! { crate::loot::predicates::damage_has_tag(source, &#key) },
            ));
        }
        if let Some(value) = predicate.is_direct {
            checks.push(Self::expected(value, quote! { source.is_direct }));
        }
        for (predicate, entity) in [
            (predicate.source_entity.as_ref(), quote! {ctx.killer_entity}),
            (
                predicate.direct_entity.as_ref(),
                quote! {ctx.direct_killer_entity},
            ),
        ] {
            if let Some(predicate) = predicate {
                let check = Self::entity_predicate(predicate);
                checks.push(quote! { match #entity { Some(entity) => { let _ = &entity; #check }, None => false } });
            }
        }
        let checks = Self::all(&checks);
        quote! { match ctx.damage_source { Some(source) => { let _ = &source; #checks }, None => false } }
    }

    /// Vanilla `MinMaxBounds.Ints` as optional inclusive `min` and `max` tokens; an absent
    /// range is `ANY`.
    fn int_range_bounds(range: Option<&IntRange>) -> (TokenStream, TokenStream) {
        let bound = |value: Option<i32>| {
            value.map_or_else(|| quote! { None }, |value| quote! { Some(#value) })
        };
        match range {
            None => (bound(None), bound(None)),
            Some(IntRange::Exact(value)) => (bound(Some(*value)), bound(Some(*value))),
            Some(IntRange::Bounds(bounds)) => (bound(bounds.min), bound(bounds.max)),
        }
    }

    pub(super) fn all(terms: &[TokenStream]) -> TokenStream {
        Self::join(terms, &quote! { && }, &quote! { true })
    }
    pub(super) fn any(terms: &[TokenStream]) -> TokenStream {
        Self::join(terms, &quote! { || }, &quote! { false })
    }
    fn join(terms: &[TokenStream], op: &TokenStream, empty: &TokenStream) -> TokenStream {
        match terms {
            [] => empty.clone(),
            [term] => term.clone(),
            [first, rest @ ..] => quote! { (#first) #(#op (#rest))* },
        }
    }

    fn expected(expected: bool, check: TokenStream) -> TokenStream {
        if expected {
            check
        } else {
            quote! { !#check }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemPredicate {
    // TODO: Support vanilla holder-set lists and exact component predicates.
    pub items: Option<String>,
    pub count: Option<IntRange>,
    pub predicates: Option<ItemComponentPredicates>,
}

#[derive(Deserialize)]
pub struct ItemComponentPredicates {
    #[serde(rename = "minecraft:enchantments")]
    pub enchantments: Option<Vec<EnchantmentPredicate>>,
    #[serde(rename = "minecraft:stored_enchantments")]
    pub stored_enchantments: Option<Vec<EnchantmentPredicate>>,
    // The currently supported non-enchantment predicates require an empty
    // payload. Unknown nonempty codecs fail decoding instead of becoming presence checks.
    #[expect(
        clippy::zero_sized_map_values,
        reason = "JSON objects map component keys to validated empty predicate payloads"
    )]
    #[serde(flatten)]
    pub presence: BTreeMap<String, EmptyPredicate>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyPredicate {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnchantmentPredicate {
    // TODO: Support enchantment holder-set lists and exact levels.
    pub enchantments: Option<String>,
    pub levels: Option<Bounds<i32>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityPredicate {
    // TODO: Add vanilla entity subpredicates: distance, effects, entity_tags,
    // location, movement, movement_affected_by, nbt, passenger, periodic_tick,
    // predicates, slots, stepping_on, targeted_entity, team,
    // type_specific/lightning, and type_specific/player.
    #[serde(rename = "minecraft:entity_type")]
    pub entity_type: Option<String>,
    #[serde(rename = "minecraft:flags")]
    pub flags: Option<BTreeMap<String, bool>>,
    #[serde(rename = "minecraft:equipment")]
    pub equipment: Option<BTreeMap<String, ItemPredicate>>,
    #[serde(rename = "minecraft:components")]
    pub components: Option<EntityComponents>,
    #[serde(rename = "minecraft:predicates")]
    pub predicates: Option<EntityComponentPredicates>,
    #[serde(rename = "minecraft:type_specific/sheep")]
    pub sheep: Option<SheepPredicate>,
    #[serde(rename = "minecraft:vehicle")]
    pub vehicle: Option<Box<EntityPredicate>>,
    #[serde(rename = "minecraft:type_specific/cube_mob")]
    pub cube_mob: Option<CubeMobPredicate>,
    #[serde(rename = "minecraft:type_specific/fishing_hook")]
    pub fishing_hook: Option<FishingHookPredicate>,
    #[serde(rename = "minecraft:type_specific/raider")]
    pub raider: Option<RaiderPredicate>,
}

#[derive(Deserialize)]
pub struct EntityComponents {
    #[serde(rename = "minecraft:sheep/color")]
    pub sheep_color: Option<String>,
    #[serde(rename = "minecraft:chicken/variant")]
    pub chicken_variant: Option<String>,
    #[serde(rename = "minecraft:frog/variant")]
    pub frog_variant: Option<String>,
    #[serde(rename = "minecraft:mooshroom/variant")]
    pub mooshroom_variant: Option<String>,
    // Component payloads without a supported entity capability remain explicit
    // runtime errors, including dynamically named component types.
    #[expect(
        clippy::zero_sized_map_values,
        reason = "deferred component payloads are discarded but their object keys must be retained for errors"
    )]
    #[serde(flatten)]
    pub unsupported: BTreeMap<String, IgnoredAny>,
}

/// Vanilla `EntityPartialComponentsPredicate`: partial data component predicates.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityComponentPredicates {
    /// Vanilla `VillagerTypePredicate`: the villager type is one of these.
    #[serde(rename = "minecraft:villager/variant")]
    pub villager_variant: Option<HolderSet>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CubeMobPredicate {
    pub size: Option<IntRange>,
}

/// Vanilla `RaiderPredicate.matches`, as generated code.
fn raider_check(raider: &RaiderPredicate) -> TokenStream {
    let (has_raid, is_captain) = (raider.has_raid, raider.is_captain);
    quote! { crate::loot::predicates::raider_matches(entity, #has_raid, #is_captain) }
}

/// Vanilla `RaiderPredicate`: both flags default to false.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaiderPredicate {
    #[serde(default)]
    pub has_raid: bool,
    #[serde(default)]
    pub is_captain: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheepPredicate {
    pub sheared: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FishingHookPredicate {
    pub in_open_water: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageSourcePredicate {
    #[serde(default)]
    pub tags: Vec<TagPredicate>,
    pub source_entity: Option<EntityPredicate>,
    pub direct_entity: Option<EntityPredicate>,
    pub is_direct: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagPredicate {
    pub id: String,
    #[serde(default = "yes")]
    pub expected: bool,
}
