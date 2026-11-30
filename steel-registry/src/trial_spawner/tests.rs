use std::io::Cursor;

use simdnbt::borrow::{BaseNbtCompound, read_compound};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::Identifier;
use steel_utils::nbt::parse_snbt_compound;

use super::*;
use crate::equipment::EquipmentSlot;
use crate::spawn_data::SpawnData;
use crate::{init_vanilla_registry, vanilla_trial_spawner_configs};

const OMINOUS_KEY: Identifier = Identifier::vanilla_static("spawners/ominous/trial_chamber/key");
const OMINOUS_CONSUMABLES: Identifier =
    Identifier::vanilla_static("spawners/ominous/trial_chamber/consumables");

fn borrowed(nbt: &NbtCompound) -> Vec<u8> {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    bytes
}

fn read(bytes: &[u8]) -> BaseNbtCompound<'_> {
    read_compound(&mut Cursor::new(bytes)).expect("test NBT should be readable")
}

fn entity(id: &str) -> NbtCompound {
    let mut entity = NbtCompound::new();
    entity.insert("id", id);
    entity
}

#[test]
fn datapack_configs_fill_omitted_fields_with_builder_defaults() {
    let normal = vanilla_trial_spawner_configs::TRIAL_CHAMBER_BREEZE_NORMAL.value();
    let defaults = TrialSpawnerConfigValue::default();
    assert_eq!(normal.spawn_range, defaults.spawn_range);
    assert_eq!(normal.loot_tables_to_eject, defaults.loot_tables_to_eject);
    assert_eq!(
        normal.items_to_drop_when_ominous,
        defaults.items_to_drop_when_ominous
    );
    assert_eq!(normal.total_mobs.to_bits(), 2.0_f32.to_bits());
    assert_eq!(
        normal.simultaneous_mobs_added_per_player.to_bits(),
        0.5_f32.to_bits()
    );
    assert_eq!(normal.ticks_between_spawn, 20);
    assert_eq!(normal.spawn_potentials.len(), 1);
    assert_eq!(
        normal.spawn_potentials[0].data,
        SpawnData::new(entity("minecraft:breeze"))
    );

    let ominous = vanilla_trial_spawner_configs::TRIAL_CHAMBER_BREEZE_OMINOUS.value();
    assert_eq!(
        ominous.loot_tables_to_eject,
        vec![
            WeightedLootTable {
                data: OMINOUS_KEY,
                weight: 3
            },
            WeightedLootTable {
                data: OMINOUS_CONSUMABLES,
                weight: 7
            },
        ]
    );
}

#[test]
fn datapack_entity_numbers_use_the_narrowest_nbt_type() {
    let slime = vanilla_trial_spawner_configs::TRIAL_CHAMBER_SMALL_MELEE_SLIME_NORMAL.value();
    let sizes: Vec<_> = slime
        .spawn_potentials
        .iter()
        .map(|entry| {
            (
                entry.weight,
                entry.data.entity_to_spawn.get("Size").cloned(),
            )
        })
        .collect();
    assert_eq!(
        sizes,
        vec![(3, Some(NbtTag::Byte(1))), (1, Some(NbtTag::Byte(2)))]
    );
}

#[test]
fn datapack_scalar_drop_chances_cover_every_slot() {
    let zombie = vanilla_trial_spawner_configs::TRIAL_CHAMBER_MELEE_ZOMBIE_OMINOUS.value();
    let Some(equipment) = &zombie.spawn_potentials[0].data.equipment else {
        panic!("ominous zombies have trial chamber equipment");
    };
    assert_eq!(
        equipment.loot_table,
        Identifier::vanilla_static("equipment/trial_chamber_melee")
    );
    for slot in EquipmentSlot::ALL {
        assert_eq!(equipment.drop_chance(slot), Some(0.0));
    }
}

#[test]
fn target_mob_counts_floor_the_per_player_scaling() {
    let config = TrialSpawnerConfigValue {
        total_mobs: 2.0,
        total_mobs_added_per_player: 1.0,
        simultaneous_mobs: 1.0,
        simultaneous_mobs_added_per_player: 0.5,
        ..TrialSpawnerConfigValue::default()
    };
    assert_eq!(config.calculate_target_total_mobs(0), 2);
    assert_eq!(config.calculate_target_total_mobs(3), 5);
    assert_eq!(config.calculate_target_simultaneous_mobs(1), 1);
    assert_eq!(config.calculate_target_simultaneous_mobs(3), 2);
}

#[test]
fn inline_configs_omit_default_fields_and_round_trip() {
    let config = TrialSpawnerConfigValue {
        spawn_range: 8,
        ..TrialSpawnerConfigValue::default()
    }
    .with_spawning(SpawnData::new(entity("minecraft:silverfish")));

    let nbt = config.to_nbt();
    let mut keys: Vec<_> = nbt.keys().map(ToString::to_string).collect();
    keys.sort();
    assert_eq!(keys, ["spawn_potentials", "spawn_range"]);

    let bytes = borrowed(&nbt);
    let loaded = TrialSpawnerConfigValue::from_nbt(&(&read(&bytes)).into());
    assert_eq!(loaded, config);
    assert!(TrialSpawnerConfigValue::default().to_nbt().is_empty());
}

#[test]
fn inline_configs_default_only_their_invalid_fields() {
    let nbt = parse_snbt_compound(
        r#"{
            spawn_range: 200,
            total_mobs: 5.0f,
            simultaneous_mobs: -1.0f,
            items_to_drop_when_ominous: "Not A Key",
            spawn_potentials: [
                {weight: 2, data: {entity: {id: "minecraft:silverfish"}}},
                {weight: -1, data: {entity: {id: "minecraft:blaze"}}},
                {weight: 1, data: {}}
            ]
        }"#,
    )
    .expect("test SNBT should parse");
    let bytes = borrowed(&nbt);
    let config = TrialSpawnerConfigValue::from_nbt(&(&read(&bytes)).into());
    let defaults = TrialSpawnerConfigValue::default();

    assert_eq!(config.spawn_range, defaults.spawn_range);
    assert_eq!(config.total_mobs.to_bits(), 5.0_f32.to_bits());
    assert_eq!(
        config.simultaneous_mobs.to_bits(),
        defaults.simultaneous_mobs.to_bits()
    );
    assert_eq!(
        config.items_to_drop_when_ominous,
        defaults.items_to_drop_when_ominous
    );
    assert_eq!(config.spawn_potentials.len(), 1);
    assert_eq!(config.spawn_potentials[0].weight, 2);
}

#[test]
fn holders_read_registry_keys_or_inline_configs() {
    init_vanilla_registry();
    let mut root = NbtCompound::new();
    root.insert("reference", "minecraft:trial_chamber/breeze/normal");
    root.insert("unknown", "minecraft:trial_chamber/missing");
    root.insert(
        "inline",
        TrialSpawnerConfigValue {
            spawn_range: 2,
            ..TrialSpawnerConfigValue::default()
        }
        .to_nbt(),
    );
    root.insert("number", 3_i32);
    root.insert("list", NbtList::Empty);
    let bytes = borrowed(&root);
    let base = read(&bytes);
    let view: simdnbt::borrow::NbtCompound<'_, '_> = (&base).into();
    let holder = |key: &str| {
        view.get(key)
            .and_then(TrialSpawnerConfigHolder::from_nbt_tag)
    };

    let Some(TrialSpawnerConfigHolder::Reference(reference)) = holder("reference") else {
        panic!("a registry key reads as a reference");
    };
    assert_eq!(
        reference.key,
        vanilla_trial_spawner_configs::TRIAL_CHAMBER_BREEZE_NORMAL.key
    );
    assert!(holder("unknown").is_none());
    assert!(holder("number").is_none());
    assert!(holder("list").is_none());
    let Some(TrialSpawnerConfigHolder::Direct(inline)) = holder("inline") else {
        panic!("a compound reads as an inline config");
    };
    assert_eq!(inline.spawn_range, 2);

    assert_eq!(
        TrialSpawnerConfigHolder::Reference(reference).to_nbt_tag(),
        NbtTag::String("minecraft:trial_chamber/breeze/normal".into())
    );
}
