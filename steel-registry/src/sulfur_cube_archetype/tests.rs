//! The registry-sync encoding of sulfur cube archetypes (vanilla `DIRECT_CODEC`).

use simdnbt::ToNbtTag as _;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use crate::vanilla_sulfur_cube_archetypes::{EXPLOSIVE, HOT, SLOW_FLAT};

fn encode(archetype: &super::SulfurCubeArchetype) -> NbtCompound {
    match archetype.to_nbt_tag() {
        NbtTag::Compound(compound) => compound,
        other => panic!("an archetype encodes as a compound, got {other:?}"),
    }
}

fn string(compound: &NbtCompound, key: &str) -> String {
    compound
        .string(key)
        .unwrap_or_else(|| panic!("{key} is a string"))
        .to_str()
        .into_owned()
}

#[test]
fn an_archetype_encodes_its_items_modifiers_and_settings() {
    let nbt = encode(&EXPLOSIVE);

    assert_eq!(
        string(&nbt, "items"),
        "#minecraft:sulfur_cube_archetype/explosive"
    );
    assert_eq!(nbt.byte("buoyant"), Some(1));
    let Some(NbtList::Compound(modifiers)) = nbt.list("attribute_modifiers") else {
        panic!("attribute_modifiers is a list of compounds");
    };
    assert_eq!(modifiers.len(), 5);
    let first = &modifiers[0];
    assert_eq!(string(first, "attribute"), "minecraft:knockback_resistance");
    assert_eq!(
        string(first, "id"),
        "minecraft:explosive_add_knockback_resistance"
    );
    assert_eq!(first.double("amount"), Some(-1.0));
    assert_eq!(string(first, "operation"), "add_value");
    assert_eq!(string(&modifiers[3], "operation"), "add_multiplied_total");

    let explosion = nbt.compound("explosion").expect("an explosion");
    assert_eq!(explosion.int("power"), Some(3));
    assert_eq!(explosion.byte("causes_fire"), Some(0));
    assert_eq!(explosion.int("fuse"), Some(120));

    let knockback = nbt
        .compound("knockback_modifiers")
        .expect("knockback modifiers");
    assert_eq!(knockback.float("horizontal_power"), Some(0.4125));
    assert_eq!(knockback.float("vertical_power"), Some(0.09));

    let sounds = nbt.compound("sound_settings").expect("sound settings");
    assert_eq!(
        string(sounds, "hit_sound"),
        "minecraft:entity.sulfur_cube.explosive.hit"
    );
    assert_eq!(
        string(sounds, "push_sound"),
        "minecraft:entity.sulfur_cube.explosive.push"
    );
    assert_eq!(sounds.float("push_sound_impulse_threshold"), Some(0.1));
    assert_eq!(sounds.float("push_sound_cooldown"), Some(0.7));
}

#[test]
fn contact_damage_encodes_its_type_and_constant_amount() {
    let nbt = encode(&HOT);

    let damage = nbt.compound("contact_damage").expect("contact damage");
    assert_eq!(string(damage, "damage_type"), "minecraft:sulfur_cube_hot");
    assert_eq!(
        damage.float("amount"),
        Some(1.0),
        "a constant is a plain float"
    );
    assert_eq!(damage.byte("attribute_to_source"), Some(0));
}

#[test]
fn defaults_and_absent_optionals_are_left_out() {
    let nbt = encode(&SLOW_FLAT);

    assert!(!nbt.contains("buoyant"), "buoyant defaults to false");
    assert!(!nbt.contains("explosion"));
    assert!(!nbt.contains("contact_damage"));
}

/// Whether `nbt` carries exactly what the vanilla data pack `json` says, numbers to
/// single precision where the codec stores floats.
fn matches_json(nbt: &NbtTag, json: &serde_json::Value) -> bool {
    match (nbt, json) {
        (NbtTag::Compound(compound), serde_json::Value::Object(object)) => {
            compound.len() == object.len()
                && object.iter().all(|(key, value)| {
                    compound
                        .get(key)
                        .is_some_and(|tag| matches_json(tag, value))
                })
        }
        (NbtTag::List(NbtList::Compound(list)), serde_json::Value::Array(array)) => {
            list.len() == array.len()
                && list.iter().zip(array).all(|(compound, value)| {
                    matches_json(&NbtTag::Compound(compound.clone()), value)
                })
        }
        (NbtTag::String(string), serde_json::Value::String(expected)) => {
            string.to_str() == expected.as_str()
        }
        (NbtTag::Byte(byte), serde_json::Value::Bool(expected)) => (*byte != 0) == *expected,
        (NbtTag::Int(int), serde_json::Value::Number(expected)) => {
            expected.as_i64() == Some(i64::from(*int))
        }
        (NbtTag::Float(float), serde_json::Value::Number(expected)) => {
            expected.as_f64().map(|value| value as f32) == Some(*float)
        }
        (NbtTag::Double(double), serde_json::Value::Number(expected)) => {
            expected.as_f64() == Some(*double)
        }
        _ => false,
    }
}

#[test]
fn every_archetype_encodes_exactly_its_vanilla_json() {
    crate::init_vanilla_registry();
    let dir = format!(
        "{}/../steel-utils/build_assets/builtin_datapacks/minecraft/sulfur_cube_archetype",
        env!("CARGO_MANIFEST_DIR")
    );

    let files = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{dir}: {error}"))
        .count();
    assert_eq!(
        crate::RegistryExt::len(&crate::REGISTRY.sulfur_cube_archetypes),
        files,
        "one archetype per vanilla file"
    );

    for (_, archetype) in crate::REGISTRY.sulfur_cube_archetypes.iter() {
        let path = format!("{dir}/{}.json", archetype.key.path);
        let json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}")),
        )
        .unwrap_or_else(|error| panic!("{path}: {error}"));

        assert!(
            matches_json(&archetype.to_nbt_tag(), &json),
            "{} encodes {:?}, vanilla has {json}",
            archetype.key,
            archetype.to_nbt_tag()
        );
    }
}
