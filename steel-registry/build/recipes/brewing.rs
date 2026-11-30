//! Generator for the vanilla brewing serializer.

use proc_macro2::TokenStream;
use quote::quote;
use serde_json::Value;

use super::shared::{field, ingredient_tokens, result_tokens, string_field, vanilla_ident};

/// Vanilla `PotionIngredient`: an `item` ingredient and an optional `PotionsPredicate`.
fn potion_ingredient_tokens(value: &Value) -> TokenStream {
    let ingredient = ingredient_tokens(field(value, "item"));
    let potions = match value.get("potion_contents") {
        None => quote! { None },
        Some(predicate) => {
            let predicate = predicate
                .as_object()
                .unwrap_or_else(|| panic!("Potion predicate is not an object: {predicate}"));
            assert!(
                predicate.len() == 1 && predicate.contains_key("potions"),
                "Unsupported extracted potions predicate {predicate:?}"
            );
            let potion = vanilla_ident(string_field(&Value::Object(predicate.clone()), "potions"));
            quote! { Some(const { &[RegistryReference::new(&vanilla_potions::#potion)] }) }
        }
    };
    quote! { PotionIngredient { ingredient: #ingredient, potions: #potions } }
}

pub(super) fn generate(value: &Value) -> TokenStream {
    let input = potion_ingredient_tokens(field(value, "input"));
    let reagent = potion_ingredient_tokens(field(value, "reagent"));
    let output = result_tokens(field(value, "output"));
    quote! {
        BrewingRecipe {
            properties: RecipeProperties::special(),
            input: #input,
            reagent: #reagent,
            output: #output,
        }
    }
}
