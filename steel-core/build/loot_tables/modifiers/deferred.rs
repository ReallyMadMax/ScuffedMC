use super::super::{
    Compiler, TokenStream,
    model::{CompileModifier, Condition, Holder},
};
use serde::Deserialize;
use serde::de::IgnoredAny;

/// Decodes a modifier whose gameplay is not implemented and compiles it to an
/// explicit unsupported-operation error.
macro_rules! deferred {
    ($name:ident, $operation:literal { $($(#[$attr:meta])* $field:ident: $ty:ty),* $(,)? }) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        #[expect(dead_code, reason = "payload is validated but not yet applied")]
        pub struct $name {
            $($(#[$attr])* $field: $ty,)*
            pub condition: Option<Holder<Condition>>,
        }

        impl CompileModifier for $name {
            fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
                Compiler::unsupported_modifier($operation)
            }
        }
    };
}

// TODO: Decode typed component patches and apply them with item validation.
deferred!(SetComponents, "minecraft:set_components" { components: Option<IgnoredAny> });

// TODO: Decode destination holder sets and search_radius; locate and claim
// structures from the loot origin, create saved map data, render its biome
// preview, and add the configured target decoration and zoom.
deferred!(ExplorationMap, "minecraft:exploration_map" {
    destination: Option<String>,
    decoration: Option<String>,
    zoom: Option<i32>,
    search_radius: Option<i32>,
    skip_existing_chunks: Option<bool>,
});

// TODO: Decode and resolve text against the selected context entity, then
// apply it to the configured item-name or custom-name component.
deferred!(SetName, "minecraft:set_name" {
    name: Option<IgnoredAny>,
    target: Option<String>,
});
