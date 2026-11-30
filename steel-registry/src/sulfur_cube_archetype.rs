//! Vanilla `SulfurCubeArchetype`: how a sulfur cube behaves with an item swallowed, keyed
//! by the item tags its archetypes list.

use rustc_hash::FxHashMap;
use simdnbt::ToNbtTag;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::Identifier;
use steel_utils::value_providers::FloatProvider;

use crate::attribute::{AttributeModifierOperation, AttributeRef};
use crate::damage_type::DamageTypeRef;
use crate::sound_event::SoundEventRef;

/// Vanilla `SulfurCubeArchetype.AttributeEntry`: a transient modifier the swallowed item
/// applies.
#[derive(Debug)]
pub struct SulfurCubeAttributeEntry {
    pub attribute: AttributeRef,
    pub id: Identifier,
    pub amount: f64,
    pub operation: AttributeModifierOperation,
}

/// Vanilla `SulfurCubeArchetype.ExplosionData`.
#[derive(Debug, Clone, Copy)]
pub struct SulfurCubeExplosionData {
    pub power: i32,
    pub causes_fire: bool,
    pub fuse: i32,
}

/// Vanilla `SulfurCubeArchetype.ContactDamage`.
#[derive(Debug, Clone, Copy)]
pub struct SulfurCubeContactDamage {
    pub damage_type: DamageTypeRef,
    pub amount: FloatProvider,
    pub attribute_to_source: bool,
}

/// Vanilla `SulfurCubeArchetype.KnockbackModifiers`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SulfurCubeKnockbackModifiers {
    pub horizontal_power: f32,
    pub vertical_power: f32,
}

/// Vanilla `SulfurCubeArchetype.SoundSettings`.
#[derive(Debug, Clone, Copy)]
pub struct SulfurCubeSoundSettings {
    pub hit_sound: SoundEventRef,
    pub push_sound: SoundEventRef,
    pub push_sound_impulse_threshold: f32,
    pub push_sound_cooldown: f32,
}

/// Vanilla `SulfurCubeArchetype.DEFAULT_KNOCKBACK_MODIFIERS`.
pub const DEFAULT_KNOCKBACK_MODIFIERS: SulfurCubeKnockbackModifiers =
    SulfurCubeKnockbackModifiers {
        horizontal_power: 0.33,
        vertical_power: 0.06,
    };

/// Vanilla `SulfurCubeArchetype.DEFAULT_SOUND_SETTINGS`.
pub const DEFAULT_SOUND_SETTINGS: SulfurCubeSoundSettings = SulfurCubeSoundSettings {
    hit_sound: &crate::sound_events::ENTITY_SULFUR_CUBE_REGULAR_HIT,
    push_sound: &crate::sound_events::ENTITY_SULFUR_CUBE_REGULAR_PUSH,
    push_sound_impulse_threshold: 0.2,
    push_sound_cooldown: 0.5,
};

/// A sulfur cube archetype from a data pack JSON file.
#[derive(Debug)]
pub struct SulfurCubeArchetype {
    pub key: Identifier,
    /// The item tag whose items give a sulfur cube this archetype.
    pub items: Identifier,
    pub attribute_modifiers: &'static [SulfurCubeAttributeEntry],
    pub buoyant: bool,
    pub explosion: Option<SulfurCubeExplosionData>,
    pub contact_damage: Option<SulfurCubeContactDamage>,
    pub knockback_modifiers: SulfurCubeKnockbackModifiers,
    pub sound_settings: SulfurCubeSoundSettings,
}

pub type SulfurCubeArchetypeRef = &'static SulfurCubeArchetype;

/// Vanilla `SulfurCubeArchetype.DIRECT_CODEC`, which the registry sync sends. Defaulted
/// and absent optional fields are left out, as the codec's encoder does.
impl ToNbtTag for &SulfurCubeArchetype {
    fn to_nbt_tag(self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.insert("items", format!("#{}", self.items));
        compound.insert(
            "attribute_modifiers",
            NbtList::Compound(
                self.attribute_modifiers
                    .iter()
                    .map(attribute_entry_to_nbt)
                    .collect(),
            ),
        );
        if self.buoyant {
            compound.insert("buoyant", i8::from(self.buoyant));
        }
        if let Some(explosion) = self.explosion {
            let mut explosion_nbt = NbtCompound::new();
            explosion_nbt.insert("power", explosion.power);
            explosion_nbt.insert("causes_fire", i8::from(explosion.causes_fire));
            explosion_nbt.insert("fuse", explosion.fuse);
            compound.insert("explosion", explosion_nbt);
        }
        if let Some(contact_damage) = self.contact_damage {
            let mut damage_nbt = NbtCompound::new();
            damage_nbt.insert("damage_type", contact_damage.damage_type.key.to_string());
            damage_nbt.insert("amount", float_provider_to_nbt(contact_damage.amount));
            damage_nbt.insert(
                "attribute_to_source",
                i8::from(contact_damage.attribute_to_source),
            );
            compound.insert("contact_damage", damage_nbt);
        }
        let mut knockback = NbtCompound::new();
        knockback.insert(
            "horizontal_power",
            self.knockback_modifiers.horizontal_power,
        );
        knockback.insert("vertical_power", self.knockback_modifiers.vertical_power);
        compound.insert("knockback_modifiers", knockback);
        let sounds = self.sound_settings;
        let mut sounds_nbt = NbtCompound::new();
        sounds_nbt.insert("hit_sound", sounds.hit_sound.key.to_string());
        sounds_nbt.insert("push_sound", sounds.push_sound.key.to_string());
        sounds_nbt.insert(
            "push_sound_impulse_threshold",
            sounds.push_sound_impulse_threshold,
        );
        sounds_nbt.insert("push_sound_cooldown", sounds.push_sound_cooldown);
        compound.insert("sound_settings", sounds_nbt);
        NbtTag::Compound(compound)
    }
}

/// Vanilla `SulfurCubeArchetype.AttributeEntry.CODEC`: the attribute with the
/// `AttributeModifier.MAP_CODEC` fields inline.
fn attribute_entry_to_nbt(entry: &SulfurCubeAttributeEntry) -> NbtCompound {
    let mut compound = NbtCompound::new();
    compound.insert("attribute", entry.attribute.key.to_string());
    compound.insert("id", entry.id.to_string());
    compound.insert("amount", entry.amount);
    compound.insert(
        "operation",
        match entry.operation {
            AttributeModifierOperation::AddValue => "add_value",
            AttributeModifierOperation::AddMultipliedBase => "add_multiplied_base",
            AttributeModifierOperation::AddMultipliedTotal => "add_multiplied_total",
        },
    );
    compound
}

/// Vanilla `FloatProviders.CODEC`: a constant is a plain float, the rest dispatch on
/// `type`.
fn float_provider_to_nbt(provider: FloatProvider) -> NbtTag {
    let mut compound = NbtCompound::new();
    match provider {
        FloatProvider::Constant(value) => return NbtTag::Float(value),
        FloatProvider::Uniform {
            min_inclusive,
            max_exclusive,
        } => {
            compound.insert("type", "minecraft:uniform");
            compound.insert("min_inclusive", min_inclusive);
            compound.insert("max_exclusive", max_exclusive);
        }
        FloatProvider::Trapezoid { min, max, plateau } => {
            compound.insert("type", "minecraft:trapezoid");
            compound.insert("min", min);
            compound.insert("max", max);
            compound.insert("plateau", plateau);
        }
        FloatProvider::ClampedNormal {
            mean,
            deviation,
            min,
            max,
        } => {
            compound.insert("type", "minecraft:clamped_normal");
            compound.insert("mean", mean);
            compound.insert("deviation", deviation);
            compound.insert("min", min);
            compound.insert("max", max);
        }
    }
    NbtTag::Compound(compound)
}

pub struct SulfurCubeArchetypeRegistry {
    sulfur_cube_archetypes_by_id: Vec<SulfurCubeArchetypeRef>,
    sulfur_cube_archetypes_by_key: FxHashMap<Identifier, usize>,
    allows_registering: bool,
}

impl SulfurCubeArchetypeRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            sulfur_cube_archetypes_by_id: Vec::new(),
            sulfur_cube_archetypes_by_key: FxHashMap::default(),
            allows_registering: true,
        }
    }
}

crate::impl_standard_methods!(
    SulfurCubeArchetypeRegistry,
    SulfurCubeArchetypeRef,
    sulfur_cube_archetypes_by_id,
    sulfur_cube_archetypes_by_key,
    allows_registering
);

crate::impl_registry!(
    SulfurCubeArchetypeRegistry,
    SulfurCubeArchetype,
    sulfur_cube_archetypes_by_id,
    sulfur_cube_archetypes_by_key,
    sulfur_cube_archetypes
);

#[cfg(test)]
mod tests;
