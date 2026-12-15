use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, quote};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use steel_utils::Identifier;

#[derive(Deserialize)]
pub(crate) struct CriterionJson {
    trigger: Identifier,
    #[serde(default)]
    conditions: Value,
}

/// A vanilla `HolderSet` JSON value: one id, a `#tag`, or a list of ids.
#[derive(Deserialize)]
#[serde(untagged)]
enum HolderSetJson {
    One(String),
    Many(Vec<String>),
}

impl HolderSetJson {
    fn ids(&self) -> Vec<&str> {
        match self {
            Self::One(id) => vec![id.as_str()],
            Self::Many(ids) => ids.iter().map(String::as_str).collect(),
        }
    }
}

/// The subset of vanilla `ItemPredicate` that vanilla's recipe-unlock criteria use.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemPredicateJson {
    items: HolderSetJson,
}

/// Vanilla `MinMaxBounds.Ints`: a number or `{ min, max }`.
#[derive(Deserialize)]
#[serde(untagged)]
enum IntBoundsJson {
    Exactly(i32),
    Range {
        #[serde(default)]
        min: Option<i32>,
        #[serde(default)]
        max: Option<i32>,
    },
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct SlotsJson {
    occupied: Option<IntBoundsJson>,
    full: Option<IntBoundsJson>,
    empty: Option<IntBoundsJson>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventoryChangedJson {
    #[serde(default)]
    slots: SlotsJson,
    #[serde(default)]
    items: Vec<ItemPredicateJson>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeUnlockedJson {
    recipes: HolderSetJson,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeCraftedJson {
    recipes: HolderSetJson,
    #[serde(default)]
    ingredients: Vec<ItemPredicateJson>,
}

fn parse<T: for<'de> Deserialize<'de>>(trigger: &Identifier, conditions: &Value) -> T {
    let conditions = if conditions.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        conditions.clone()
    };
    serde_json::from_value(conditions).unwrap_or_else(|error| {
        panic!("unsupported conditions for criterion trigger {trigger}: {error}")
    })
}

fn bounds(bounds: Option<&IntBoundsJson>) -> TokenStream {
    let (min, max) = match bounds {
        None => return quote! { IntBounds::ANY },
        Some(IntBoundsJson::Exactly(value)) => (Some(*value), Some(*value)),
        Some(IntBoundsJson::Range { min, max }) => (*min, *max),
    };
    assert!(
        min.zip(max).is_none_or(|(min, max)| min <= max),
        "criterion bounds have min above max"
    );
    let option =
        |value: Option<i32>| value.map_or_else(|| quote! { None }, |value| quote! { Some(#value) });
    let (min, max) = (option(min), option(max));
    quote! { IntBounds::new(#min, #max).unwrap_or(IntBounds::ANY) }
}

fn item_predicate(predicate: &ItemPredicateJson) -> TokenStream {
    let ids = predicate.items.ids();
    let items = if let [tag] = ids.as_slice()
        && let Some(tag) = tag.strip_prefix('#')
    {
        let tag: Identifier = tag.parse().expect("criterion item tags are identifiers");
        let (namespace, path) = (tag.namespace.as_ref(), tag.path.as_ref());
        quote! { RegistryHolderSet::Tag(Identifier::new_static(#namespace, #path)) }
    } else {
        let items = ids.iter().map(|id| {
            let id: Identifier = id.parse().expect("criterion items are identifiers");
            let name = Ident::new(&id.path.to_shouty_snake_case(), Span::call_site());
            quote! { &*vanilla_items::#name }
        });
        quote! { RegistryHolderSet::Direct(vec![#(#items),*]) }
    };
    quote! { ItemPredicate::new(Some(#items), IntBounds::ANY, DataComponentMatchers::ANY) }
}

fn recipes(recipes: &HolderSetJson) -> TokenStream {
    let recipes = recipes.ids().into_iter().map(|id| {
        let id: Identifier = id.parse().expect("criterion recipes are identifiers");
        let name = Ident::new(&id.path.to_shouty_snake_case(), Span::call_site());
        quote! { UntypedRecipeRef { recipe: &*vanilla_recipes::#name } }
    });
    quote! { vec![#(#recipes),*] }
}

impl ToTokens for CriterionJson {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let trigger = &self.trigger;
        let instance = match (trigger.namespace.as_ref(), trigger.path.as_ref()) {
            ("minecraft", "impossible") => quote! { CriterionInstance::Impossible },
            ("minecraft", "inventory_changed") => {
                let json: InventoryChangedJson = parse(trigger, &self.conditions);
                let occupied = bounds(json.slots.occupied.as_ref());
                let full = bounds(json.slots.full.as_ref());
                let empty = bounds(json.slots.empty.as_ref());
                let items = json.items.iter().map(item_predicate);
                quote! {
                    CriterionInstance::InventoryChanged(InventoryChangeInstance {
                        slots: InventorySlotsPredicate { occupied: #occupied, full: #full, empty: #empty },
                        items: vec![#(#items),*],
                    })
                }
            }
            ("minecraft", "recipe_unlocked") => {
                let json: RecipeUnlockedJson = parse(trigger, &self.conditions);
                let recipes = recipes(&json.recipes);
                quote! {
                    CriterionInstance::RecipeUnlocked(RecipeUnlockedInstance { recipes: #recipes })
                }
            }
            ("minecraft", "recipe_crafted") => {
                let json: RecipeCraftedJson = parse(trigger, &self.conditions);
                let recipes = recipes(&json.recipes);
                let ingredients = json.ingredients.iter().map(item_predicate);
                quote! {
                    CriterionInstance::RecipeCrafted(RecipeCraftedInstance {
                        recipes: #recipes,
                        ingredients: vec![#(#ingredients),*],
                    })
                }
            }
            (namespace, path) => {
                quote! { CriterionInstance::Unsupported(Identifier::new_static(#namespace, #path)) }
            }
        };
        tokens.extend(instance);
    }
}

pub(crate) fn parse_criteria(list: &BTreeMap<String, CriterionJson>) -> TokenStream {
    let criteria = list.iter().map(|(k, v)| {
        quote! { (#k.to_owned(), #v) }
    });
    quote! {
        BTreeMap::from([#(#criteria),*])
    }
}
