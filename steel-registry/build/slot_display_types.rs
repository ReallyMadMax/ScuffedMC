use crate::generator_functions::{read_json_asset, sort_contiguous_registry_entries};
use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;
use serde::Deserialize;
use steel_utils::Identifier;

#[derive(Deserialize)]
struct SlotDisplayTypeEntry {
    id: usize,
    key: Identifier,
}

/// Generates network ids for vanilla's built-in `slot_display` registry.
///
/// Steel only writes slot displays, so the registry is mirrored as its protocol ids.
pub(crate) fn build() -> TokenStream {
    const ASSET: &str = "build_assets/slot_display_types.json";

    let mut types: Vec<SlotDisplayTypeEntry> = read_json_asset(ASSET);
    sort_contiguous_registry_entries(&mut types, ASSET, |entry| entry.id);

    let constants: TokenStream = types
        .iter()
        .map(|entry| {
            let ident = Ident::new(&entry.key.path.to_shouty_snake_case(), Span::call_site());
            let id = i32::try_from(entry.id).expect("slot display type id fits in a VarInt");
            let doc = format!("Network id of `{}`.", entry.key);
            quote! {
                #[doc = #doc]
                pub const #ident: i32 = #id;
            }
        })
        .collect();

    quote! {
        //! Vanilla `slot_display` built-in registry network ids.

        #constants
    }
}
