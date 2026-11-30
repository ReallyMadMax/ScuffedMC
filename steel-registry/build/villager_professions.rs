use crate::generator_functions::{
    generate_identifier, generate_option, generate_sound_event_ref, read_json_asset,
    sort_contiguous_registry_entries,
};
use heck::ToShoutySnakeCase;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;
use serde::Deserialize;
use std::collections::BTreeSet;
use steel_utils::Identifier;

#[derive(Deserialize)]
struct VillagerProfessionEntry {
    id: usize,
    key: Identifier,
    work_sound: Option<Identifier>,
    held_job_sites: Vec<Identifier>,
    acquirable_job_sites: Vec<Identifier>,
    requested_items: Vec<Identifier>,
    secondary_pois: Vec<Identifier>,
    trade_sets: std::collections::BTreeMap<i32, Identifier>,
}

fn static_refs(module: &str, keys: &[Identifier]) -> TokenStream {
    let module = Ident::new(module, Span::call_site());
    let refs = keys.iter().map(|key| {
        let ident = Ident::new(&key.path.to_shouty_snake_case(), Span::call_site());
        quote! { &crate::#module::#ident }
    });
    quote! { &[#(#refs),*] }
}

#[derive(Deserialize)]
struct SoundEventEntry {
    key: Identifier,
}

pub(crate) fn build() -> TokenStream {
    const ASSET: &str = "build_assets/villager_professions.json";

    let mut villager_professions: Vec<VillagerProfessionEntry> = read_json_asset(ASSET);
    sort_contiguous_registry_entries(&mut villager_professions, ASSET, |entry| entry.id);
    let sound_events: Vec<SoundEventEntry> = read_json_asset("build_assets/sound_events.json");
    let sound_event_keys: BTreeSet<String> = sound_events
        .into_iter()
        .map(|entry| entry.key.to_string())
        .collect();

    let mut constants = TokenStream::new();
    let mut registrations = TokenStream::new();

    for villager_profession in &villager_professions {
        let ident = Ident::new(
            &villager_profession.key.path.to_shouty_snake_case(),
            Span::call_site(),
        );
        let key = generate_identifier(&villager_profession.key);
        if let Some(work_sound) = &villager_profession.work_sound {
            assert!(
                sound_event_keys.contains(&work_sound.to_string()),
                "Villager profession {} references missing work sound {}",
                villager_profession.key,
                work_sound
            );
        }
        let work_sound = generate_option(&villager_profession.work_sound, generate_sound_event_ref);

        let held_job_sites = static_refs("vanilla_poi_types", &villager_profession.held_job_sites);
        let acquirable_job_sites = static_refs(
            "vanilla_poi_types",
            &villager_profession.acquirable_job_sites,
        );
        let requested_items = static_refs("vanilla_items", &villager_profession.requested_items);
        let secondary_pois = static_refs("vanilla_blocks", &villager_profession.secondary_pois);
        let trade_sets = villager_profession.trade_sets.iter().map(|(level, set)| {
            let set = generate_identifier(set);
            quote! { (#level, #set) }
        });

        constants.extend(quote! {
            pub static #ident: VillagerProfession = VillagerProfession {
                key: #key,
                work_sound: #work_sound,
                held_job_sites: #held_job_sites,
                acquirable_job_sites: #acquirable_job_sites,
                requested_items: #requested_items,
                secondary_pois: #secondary_pois,
                trade_sets: &[#(#trade_sets),*],
            };
        });

        registrations.extend(quote! {
            registry.register(&#ident);
        });
    }

    quote! {
        use crate::villager_profession::{VillagerProfession, VillagerProfessionRegistry};
        use std::borrow::Cow;
        use steel_utils::Identifier;

        #constants

        pub fn register_villager_professions(registry: &mut VillagerProfessionRegistry) {
            #registrations
        }
    }
}
