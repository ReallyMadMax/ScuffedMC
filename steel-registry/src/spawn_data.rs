//! Vanilla `SpawnData`: the entity a spawner creates, with its optional light and
//! equipment rules.

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::borrow::NbtTag as BorrowedNbtTag;
use simdnbt::owned::NbtCompound;
use steel_utils::Identifier;
use steel_utils::nbt::NbtNumeric;

use crate::equipment::EquipmentSlot;

/// Vanilla `CustomSpawnRules.LIGHT_RANGE` upper bound, the brightest light level.
const MAX_LIGHT_LEVEL: i32 = 15;

/// Inclusive light range used by custom spawner rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightRange {
    /// Lowest allowed light level.
    pub min: i32,
    /// Highest allowed light level.
    pub max: i32,
}

impl LightRange {
    /// Vanilla `CustomSpawnRules.LIGHT_RANGE`: every light level.
    pub const DEFAULT: Self = Self {
        min: 0,
        max: MAX_LIGHT_LEVEL,
    };

    /// Vanilla `lightLimit`: a malformed range falls back to [`Self::DEFAULT`], while a
    /// well-formed range outside it fails (`None`).
    #[must_use]
    pub fn from_nbt(tag: Option<BorrowedNbtTag<'_, '_>>) -> Option<Self> {
        let range = tag
            .and_then(|tag| {
                if let Some(value) = tag.codec_i32() {
                    return Some(Self {
                        min: value,
                        max: value,
                    });
                }
                let (min, max) = if let Some(compound) = tag.compound() {
                    (
                        compound.get("min_inclusive")?.codec_i32()?,
                        compound.get("max_inclusive")?.codec_i32()?,
                    )
                } else {
                    let values = if let Some(list) = tag.list() {
                        list.to_owned()
                            .as_nbt_tags()
                            .iter()
                            .map(NbtNumeric::codec_i32)
                            .collect::<Option<Vec<_>>>()?
                    } else if let Some(values) = tag.int_array() {
                        values
                    } else if let Some(values) = tag.long_array() {
                        values.into_iter().map(|value| value as i32).collect()
                    } else {
                        tag.byte_array()?
                            .iter()
                            .map(|value| i32::from(*value as i8))
                            .collect()
                    };
                    let [min, max] = values.as_slice() else {
                        return None;
                    };
                    (*min, *max)
                };
                (min <= max).then_some(Self { min, max })
            })
            .unwrap_or(Self::DEFAULT);
        (range.min >= Self::DEFAULT.min && range.max <= Self::DEFAULT.max).then_some(range)
    }

    /// Encodes the range in vanilla's `InclusiveRange` compound form.
    #[must_use]
    pub fn to_nbt(self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert("min_inclusive", self.min);
        nbt.insert("max_inclusive", self.max);
        nbt
    }

    /// Returns whether `value` is in this range.
    #[must_use]
    pub const fn contains(self, value: u8) -> bool {
        value as i32 >= self.min && value as i32 <= self.max
    }
}

/// Optional light restrictions stored in a spawner's `SpawnData`.
///
/// The level-dependent `isValidPosition` check lives with the server's spawner code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomSpawnRules {
    /// Allowed block light range.
    pub block_light_limit: LightRange,
    /// Allowed sky light range.
    pub sky_light_limit: LightRange,
}

impl CustomSpawnRules {
    /// Vanilla `CustomSpawnRules.CODEC` decoding; `None` when a range is out of bounds.
    #[must_use]
    pub fn from_nbt(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        Some(Self {
            block_light_limit: LightRange::from_nbt(nbt.get("block_light_limit"))?,
            sky_light_limit: LightRange::from_nbt(nbt.get("sky_light_limit"))?,
        })
    }

    /// Vanilla `CustomSpawnRules.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert("block_light_limit", self.block_light_limit.to_nbt());
        nbt.insert("sky_light_limit", self.sky_light_limit.to_nbt());
        nbt
    }
}

/// Equipment loot-table configuration attached to spawner data.
#[derive(Debug, Clone, PartialEq)]
pub struct EquipmentTable {
    /// Loot table used to roll the spawned mob's equipment.
    pub loot_table: Identifier,
    /// Per-slot drop chances for the rolled equipment.
    pub slot_drop_chances: Vec<(EquipmentSlot, f32)>,
}

impl EquipmentTable {
    /// Vanilla `EquipmentTable(lootTable, dropChance)`: one drop chance for every slot.
    #[must_use]
    pub fn for_all_slots(loot_table: Identifier, drop_chance: f32) -> Self {
        Self {
            loot_table,
            slot_drop_chances: EquipmentSlot::ALL
                .iter()
                .map(|slot| (*slot, drop_chance))
                .collect(),
        }
    }

    /// Vanilla `EquipmentTable.CODEC` decoding.
    ///
    /// With `strict`, any malformed drop chance fails the whole table, as a
    /// `lenientOptionalFieldOf` parent sees it; otherwise it keeps vanilla's partial result.
    fn from_nbt(nbt: &NbtCompoundView<'_, '_>, strict: bool) -> Option<Self> {
        let loot_table = nbt.string("loot_table")?.to_str().parse().ok()?;
        let mut slot_drop_chances = Vec::new();
        match nbt.get("slot_drop_chances") {
            Some(tag) if tag.codec_f32().is_some() => {
                return tag
                    .codec_f32()
                    .map(|chance| Self::for_all_slots(loot_table, chance));
            }
            Some(tag) => {
                let Some(chances) = tag.compound() else {
                    return (!strict).then_some(Self {
                        loot_table,
                        slot_drop_chances,
                    });
                };
                for (name, value) in chances.iter() {
                    let name = name.to_str();
                    match (EquipmentSlot::by_name(name.as_ref()), value.codec_f32()) {
                        (Some(slot), Some(chance)) => slot_drop_chances.push((slot, chance)),
                        _ if strict => return None,
                        _ => {}
                    }
                }
            }
            None => {}
        }

        Some(Self {
            loot_table,
            slot_drop_chances,
        })
    }

    /// Vanilla `EquipmentTable.CODEC` encoding: one shared chance for every slot is a scalar.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert("loot_table", self.loot_table.to_string());
        if !self.slot_drop_chances.is_empty() {
            let all_slots = EquipmentSlot::ALL;
            let scalar = self.slot_drop_chances.len() == all_slots.len()
                && all_slots.iter().all(|slot| {
                    self.slot_drop_chances
                        .iter()
                        .find(|(entry_slot, _)| entry_slot == slot)
                        .is_some_and(|(_, chance)| {
                            self.slot_drop_chances
                                .first()
                                .is_some_and(|(_, first)| chance.to_bits() == first.to_bits())
                        })
                });
            if scalar {
                if let Some((_, chance)) = self.slot_drop_chances.first() {
                    nbt.insert("slot_drop_chances", *chance);
                }
            } else {
                let mut chances = NbtCompound::new();
                for (slot, chance) in &self.slot_drop_chances {
                    chances.insert(slot.name(), *chance);
                }
                nbt.insert("slot_drop_chances", chances);
            }
        }
        nbt
    }

    /// Returns the configured drop chance for a slot, if one was supplied.
    #[must_use]
    pub fn drop_chance(&self, slot: EquipmentSlot) -> Option<f32> {
        self.slot_drop_chances
            .iter()
            .find(|(entry_slot, _)| *entry_slot == slot)
            .map(|(_, chance)| *chance)
    }
}

/// One weighted `SpawnPotentials` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightedSpawnData {
    /// Relative selection weight of this entry.
    pub weight: i32,
    /// Spawn data used when this entry is selected.
    pub data: SpawnData,
}

impl WeightedSpawnData {
    /// Vanilla `Weighted.codec(SpawnData.CODEC)` decoding; `None` for entries a vanilla
    /// list decode drops.
    #[must_use]
    pub fn from_nbt(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let weight = nbt.get("weight")?.codec_i32()?;
        if weight < 0 {
            return None;
        }
        Some(Self {
            weight,
            data: SpawnData::from_nbt(&nbt.compound("data")?)?,
        })
    }

    /// Vanilla `Weighted.codec(SpawnData.CODEC)` encoding.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert("data", self.data.to_nbt());
        nbt.insert("weight", self.weight);
        nbt
    }
}

/// Entity and optional rules used by a spawner.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpawnData {
    /// Entity NBT, including its `id`.
    pub entity_to_spawn: NbtCompound,
    /// Optional light restrictions for the spawn position.
    pub custom_spawn_rules: Option<CustomSpawnRules>,
    /// Optional equipment loot table for the spawned mob.
    pub equipment: Option<EquipmentTable>,
}

impl SpawnData {
    /// Vanilla `SpawnData` with only an entity: the compact constructor normalizes its
    /// `id`, dropping one that is not a valid identifier.
    #[must_use]
    pub fn new(mut entity_to_spawn: NbtCompound) -> Self {
        normalize_entity_id(&mut entity_to_spawn);
        Self {
            entity_to_spawn,
            custom_spawn_rules: None,
            equipment: None,
        }
    }

    /// Vanilla `SpawnData.CODEC` decoding as a direct field read, which keeps the partial
    /// result: malformed rules or equipment are dropped and the entity kept.
    #[must_use]
    pub fn from_nbt(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        Self::decode(nbt, false)
    }

    /// Vanilla `SpawnData.CODEC` decoding under `lenientOptionalFieldOf`, which discards
    /// partial results: any malformed rule or equipment fails the whole spawn data.
    #[must_use]
    pub fn from_nbt_strict(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        Self::decode(nbt, true)
    }

    fn decode(nbt: &NbtCompoundView<'_, '_>, strict: bool) -> Option<Self> {
        let entity_to_spawn = nbt.compound("entity")?.to_owned();
        let custom_spawn_rules = match nbt.get("custom_spawn_rules") {
            None => None,
            Some(tag) => {
                let rules = tag
                    .compound()
                    .and_then(|rules| CustomSpawnRules::from_nbt(&rules));
                if strict && rules.is_none() {
                    return None;
                }
                rules
            }
        };
        let equipment = match nbt.get("equipment") {
            None => None,
            Some(tag) => {
                let equipment = tag
                    .compound()
                    .and_then(|equipment| EquipmentTable::from_nbt(&equipment, strict));
                if strict && equipment.is_none() {
                    return None;
                }
                equipment
            }
        };
        Some(Self {
            custom_spawn_rules,
            equipment,
            ..Self::new(entity_to_spawn)
        })
    }

    /// Vanilla `SpawnData.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert("entity", self.entity_to_spawn.clone());
        if let Some(rules) = self.custom_spawn_rules {
            nbt.insert("custom_spawn_rules", rules.to_nbt());
        }
        if let Some(equipment) = &self.equipment {
            nbt.insert("equipment", equipment.to_nbt());
        }
        nbt
    }

    /// Whether the entity tag names an entity type, vanilla
    /// `getEntityToSpawn().getString("id").isPresent()`.
    #[must_use]
    pub fn has_entity_id(&self) -> bool {
        self.entity_to_spawn.string("id").is_some()
    }
}

fn normalize_entity_id(entity: &mut NbtCompound) {
    let id = entity
        .string("id")
        .and_then(|id| id.to_str().parse::<Identifier>().ok());
    while entity.remove("id").is_some() {}
    if let Some(id) = id {
        entity.insert("id", id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use simdnbt::borrow::read_compound;
    use steel_utils::nbt::parse_snbt_compound;

    use super::*;

    fn decode(snbt: &str, strict: bool) -> Option<SpawnData> {
        let nbt = parse_snbt_compound(snbt).expect("test SNBT should parse");
        let mut bytes = Vec::new();
        nbt.write(&mut bytes);
        let base = read_compound(&mut Cursor::new(bytes.as_slice())).expect("readable NBT");
        let view: NbtCompoundView<'_, '_> = (&base).into();
        if strict {
            SpawnData::from_nbt_strict(&view)
        } else {
            SpawnData::from_nbt(&view)
        }
    }

    #[test]
    fn malformed_rules_keep_the_entity_unless_decoded_leniently() {
        for malformed in [
            r#"{entity: {id: "minecraft:pig"}, custom_spawn_rules: {block_light_limit: 16}}"#,
            r#"{entity: {id: "minecraft:pig"}, equipment: {slot_drop_chances: 0.5f}}"#,
            r#"{entity: {id: "minecraft:pig"}, equipment: {loot_table: "minecraft:a", slot_drop_chances: {hat: 0.5f}}}"#,
        ] {
            let partial = decode(malformed, false).expect("partial decode keeps the entity");
            assert!(partial.has_entity_id());
            assert!(decode(malformed, true).is_none(), "{malformed}");
        }

        let valid = r#"{entity: {id: "minecraft:pig"}, equipment: {loot_table: "minecraft:a", slot_drop_chances: {head: 0.5f}}}"#;
        assert_eq!(decode(valid, true), decode(valid, false));
        assert!(decode(valid, true).is_some());
    }
}
