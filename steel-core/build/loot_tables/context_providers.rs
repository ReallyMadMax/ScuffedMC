//! Compiles vanilla `context_int_provider` / `context_float_provider` registry entries into
//! typed functions keyed by id, for `ResolvableInt` / `ResolvableFloat` references.

use std::path::{Path, PathBuf};

use proc_macro2::TokenStream;
use quote::quote;

use super::numbers::{ContextFloatProvider, ContextIntProvider};
use super::{Compiler, INPUT_ROOT, collect};

/// Provider subdirectories whose consumers Steel implements.
///
/// TODO: Add `cooking/` and `compostable/` with their consumers. They need the `div`,
/// `conditional`, `number_dispatcher`, and `weighted_list` providers plus vanilla's
/// `getInt` semantics, which turn an `ArithmeticException` into zero.
const PORTED_DIRECTORIES: &[&str] = &["brewing"];

fn provider_keys(registry: &str) -> Vec<(String, PathBuf)> {
    let mut entries = Vec::new();
    for directory in PORTED_DIRECTORIES {
        let root = Path::new(INPUT_ROOT).join(registry);
        let mut paths = Vec::new();
        collect(&root.join(directory), &mut paths);
        paths.sort();
        for path in paths {
            let key = path
                .strip_prefix(&root)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            entries.push((key, path));
        }
    }
    entries
}

/// Providers whose compiled value never reads the context are `const fn`s.
fn constness(value: &TokenStream) -> TokenStream {
    if value.to_string().contains("ctx") {
        TokenStream::new()
    } else {
        quote! { const }
    }
}

pub(super) fn build(compiler: &mut Compiler) -> TokenStream {
    let mut int_arms = Vec::new();
    for (key, path) in provider_keys("context_int_provider") {
        let provider = Compiler::read_input::<ContextIntProvider>(&path);
        let value = compiler.int_provider(&provider);
        let name = compiler.name("context_int");
        let constness = constness(&value);
        compiler.definitions.extend(quote! {
            #constness fn #name(ctx: &mut LootContext<'_>) -> i32 {
                let _ = &ctx;
                #value
            }
        });
        int_arms.push(quote! { #key => Some(#name) });
    }

    let mut float_arms = Vec::new();
    for (key, path) in provider_keys("context_float_provider") {
        let provider = Compiler::read_input::<ContextFloatProvider>(&path);
        let value = compiler.float_provider(&provider);
        let name = compiler.name("context_float");
        let constness = constness(&value);
        compiler.definitions.extend(quote! {
            #constness fn #name(ctx: &mut LootContext<'_>) -> f32 {
                let _ = &ctx;
                #value
            }
        });
        float_arms.push(quote! { #key => Some(#name) });
    }

    quote! {
        /// Compiled vanilla `context_int_provider` entry for `key`, if Steel provides it.
        pub(super) fn context_int_provider(
            key: &steel_utils::Identifier,
        ) -> Option<fn(&mut LootContext<'_>) -> i32> {
            if key.namespace != "minecraft" {
                return None;
            }
            match key.path.as_ref() {
                #(#int_arms,)*
                _ => None,
            }
        }

        /// Compiled vanilla `context_float_provider` entry for `key`, if Steel provides it.
        pub(super) fn context_float_provider(
            key: &steel_utils::Identifier,
        ) -> Option<fn(&mut LootContext<'_>) -> f32> {
            if key.namespace != "minecraft" {
                return None;
            }
            match key.path.as_ref() {
                #(#float_arms,)*
                _ => None,
            }
        }
    }
}
