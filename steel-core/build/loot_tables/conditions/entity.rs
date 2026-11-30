use super::super::{
    Compiler, TokenStream, identifier,
    model::{
        CompileCondition, DamageSourcePredicate, EntityPredicate, EntityTarget, HolderSet,
        StateProperties,
    },
    quote,
};
use serde::Deserialize;
use serde::de::IgnoredAny;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KilledByPlayer {}

impl CompileCondition for KilledByPlayer {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        quote! { ctx.killed_by_player }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityProperties {
    // TODO: Accept an absent predicate with vanilla's unconditional success.
    pub entity: EntityTarget,
    pub predicate: EntityPredicate,
}

impl CompileCondition for EntityProperties {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let Self {
            entity, predicate, ..
        } = self;
        let target = match entity {
            EntityTarget::This => quote! { LootContextEntity::This },
            EntityTarget::Attacker => quote! { LootContextEntity::Killer },
            EntityTarget::DirectAttacker => quote! { LootContextEntity::DirectKiller },
            EntityTarget::LastDamagePlayer => quote! { LootContextEntity::KillerPlayer },
            EntityTarget::InteractingEntity => quote! { LootContextEntity::Interacting },
        };
        let predicate = Compiler::entity_predicate(predicate);
        quote! { match ctx.get_entity(#target) { Some(entity) => { let _ = &entity; #predicate }, None => false } }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageSourceProperties {
    // TODO: Accept an absent predicate while requiring origin and damage source.
    pub predicate: Box<DamageSourcePredicate>,
}

impl CompileCondition for DamageSourceProperties {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let Self { predicate, .. } = self;
        let predicate = Compiler::damage_source_predicate(predicate);
        quote! { ctx.origin.is_some() && (#predicate) }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationCheck {
    #[serde(default, rename = "offsetX")]
    pub offset_x: i32,
    #[serde(default, rename = "offsetY")]
    pub offset_y: i32,
    #[serde(default, rename = "offsetZ")]
    pub offset_z: i32,
    pub predicate: Option<LocationPredicate>,
}

/// Vanilla `LocationPredicate`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationPredicate {
    pub position: Option<IgnoredAny>,
    pub biomes: Option<HolderSet>,
    pub structures: Option<IgnoredAny>,
    pub dimension: Option<IgnoredAny>,
    pub smokey: Option<IgnoredAny>,
    pub light: Option<IgnoredAny>,
    pub block: Option<LocationBlockPredicate>,
    pub fluid: Option<IgnoredAny>,
    pub can_see_sky: Option<IgnoredAny>,
}

/// Vanilla `BlockPredicate`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationBlockPredicate {
    pub blocks: Option<HolderSet>,
    pub state: Option<StateProperties>,
    pub nbt: Option<IgnoredAny>,
    pub components: Option<IgnoredAny>,
    pub predicates: Option<IgnoredAny>,
}

impl CompileCondition for LocationCheck {
    fn compile(&self, _compiler: &mut Compiler) -> TokenStream {
        let Self {
            offset_x,
            offset_y,
            offset_z,
            predicate,
        } = self;
        let Some(predicate) = predicate else {
            // Vanilla `LocationCheck.test`: an absent predicate only needs an origin.
            return quote! { ctx.origin.is_some() };
        };
        let checks = all_of(&location_predicate(predicate));
        quote! {
            match (ctx.world, ctx.origin) {
                (Some(world), Some(origin)) => {
                    let pos = steel_utils::BlockPos::containing(
                        origin.x + f64::from(#offset_x),
                        origin.y + f64::from(#offset_y),
                        origin.z + f64::from(#offset_z),
                    );
                    let loaded = world.is_loaded(pos);
                    let _ = (world, pos, loaded);
                    #checks
                }
                _ => false,
            }
        }
    }
}

/// Vanilla `LocationPredicate.matches`, in its check order, against `world`, `pos` and
/// `loaded` in scope.
fn location_predicate(predicate: &LocationPredicate) -> Vec<TokenStream> {
    let LocationPredicate {
        position,
        biomes,
        structures,
        dimension,
        smokey,
        light,
        block,
        fluid,
        can_see_sky,
    } = predicate;
    let mut checks = Vec::new();
    // TODO: Compile the position, dimension, structures, smokey, light, fluid and
    // can_see_sky location predicates; no extracted table uses them yet.
    for (present, operation) in [
        (position.is_some(), "minecraft:location_check position"),
        (dimension.is_some(), "minecraft:location_check dimension"),
    ] {
        if present {
            checks.push(quote! { ctx.unsupported::<bool>(#operation)? });
        }
    }
    if let Some(biomes) = biomes {
        let contains = holder_set_contains(biomes, &quote! { biome }, &quote! { biomes });
        checks.push(quote! { loaded && world.biome_at(pos).is_some_and(|biome| #contains) });
    }
    for (present, operation) in [
        (structures.is_some(), "minecraft:location_check structures"),
        (smokey.is_some(), "minecraft:location_check smokey"),
        (light.is_some(), "minecraft:location_check light"),
    ] {
        if present {
            checks.push(quote! { ctx.unsupported::<bool>(#operation)? });
        }
    }
    if let Some(block) = block {
        checks.push(block_predicate(block));
    }
    for (present, operation) in [
        (fluid.is_some(), "minecraft:location_check fluid"),
        (
            can_see_sky.is_some(),
            "minecraft:location_check can_see_sky",
        ),
    ] {
        if present {
            checks.push(quote! { ctx.unsupported::<bool>(#operation)? });
        }
    }
    checks
}

/// Vanilla `BlockPredicate.matches(level, pos)`.
fn block_predicate(predicate: &LocationBlockPredicate) -> TokenStream {
    let LocationBlockPredicate {
        blocks,
        state,
        nbt,
        components,
        predicates,
    } = predicate;
    let mut checks = Vec::new();
    if let Some(blocks) = blocks {
        checks.push(holder_set_contains(
            blocks,
            &quote! { state.get_block() },
            &quote! { blocks },
        ));
    }
    for (name, expected) in state.iter().flatten() {
        checks
            .push(quote! { state.get_property_str(#name).is_some_and(|value| value == #expected) });
    }
    // TODO: Compile block-entity NBT and component predicates; no extracted table uses
    // them yet.
    for (present, operation) in [
        (nbt.is_some(), "minecraft:location_check block nbt"),
        (
            components.is_some() || predicates.is_some(),
            "minecraft:location_check block components",
        ),
    ] {
        if present {
            checks.push(quote! { ctx.unsupported::<bool>(#operation)? });
        }
    }
    let checks = all_of(&checks);
    quote! { loaded && { let state = world.get_block_state(pos); let _ = state; #checks } }
}

/// `checks` joined with `&&`, or `true` when there are none.
fn all_of(checks: &[TokenStream]) -> TokenStream {
    checks.split_first().map_or_else(
        || quote! { true },
        |(first, rest)| quote! { #first #(&& #rest)* },
    )
}

/// Whether the registry entry `value` is in a vanilla holder set of the `registry` field
/// of `REGISTRY`.
fn holder_set_contains(
    set: &HolderSet,
    value: &TokenStream,
    registry: &TokenStream,
) -> TokenStream {
    let entry = |key: &str| {
        let key = identifier(key);
        quote! { #value.key == #key }
    };
    match set {
        HolderSet::Single(key) => key.strip_prefix('#').map_or_else(
            || entry(key),
            |tag| {
                let tag = identifier(tag);
                quote! { REGISTRY.#registry.is_in_tag(#value, &#tag) }
            },
        ),
        HolderSet::List(keys) => {
            let keys = keys.iter().map(|key| identifier(key));
            quote! { [#(#keys),*].contains(&#value.key) }
        }
    }
}
