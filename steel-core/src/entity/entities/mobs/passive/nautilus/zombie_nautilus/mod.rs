//! Vanilla `ZombieNautilus`: the undead nautilus drowned ride. It shares the
//! nautilus's taming, saddle, dashing and charge, but burns in daylight, never grows up
//! or breeds, comes in biome variants, and has its own brain.

mod ai;

use std::str::FromStr as _;
use std::sync::{Arc, Weak};

use ai::ZombieNautilusAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::data_components::vanilla_components::ZOMBIE_NAUTILUS_VARIANT;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ZombieNautilusEntityData;
use steel_registry::zombie_nautilus_variant::ZombieNautilusVariantRef;
use steel_registry::{REGISTRY, RegistryExt as _, RegistryReference, sound_events};
use steel_utils::locks::SyncMutex;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::{DowncastType, DowncastTypeKey, Identifier};

use super::{AbstractNautilus as _, AbstractNautilusBase, NautilusAi, abstract_nautilus_entity};
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, Entity as _, EntityBase, EntityBaseLoad,
    EntitySpawnReason, LivingEntity as _, LivingEntityBase, Mob, MobBase, SharedEntity,
    SpawnGroupData, TamableAnimalBase,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `VariantUtils`' save key.
const VARIANT_TAG: &str = "variant";

/// Vanilla `setPathfindingMalus(PathType.WATER, 0.0F)`.
const WATER_MALUS: f32 = 0.0;

static BRAIN_MEMORIES: [MemoryKey; 2] =
    [memory::ANGRY_AT.key(), memory::ATTACK_TARGET_COOLDOWN.key()];
static BRAIN_SENSORS: [SensorType<ZombieNautilusEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_adult(),
    SensorType::nearest_players(),
    SensorType::hurt_by(),
    SensorType::nautilus_temptations(),
];
static BRAIN_PROVIDER: BrainProvider<ZombieNautilusEntity> = BrainProvider::with_memories(
    &BRAIN_MEMORIES,
    &BRAIN_SENSORS,
    ZombieNautilusAi::activities,
);

/// A zombie nautilus.
#[entity_behavior(class = "ZombieNautilus")]
pub struct ZombieNautilusEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    tamable_base: TamableAnimalBase,
    nautilus_base: AbstractNautilusBase,
    entity_data: SyncMutex<ZombieNautilusEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies ZombieNautilusEntity.
unsafe impl DowncastType for ZombieNautilusEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/zombie_nautilus");
}

impl ZombieNautilusEntity {
    /// Creates a new zombie nautilus.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved zombie nautilus.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let nautilus_base = AbstractNautilusBase::new();
        let living_base = nautilus_base.new_living_base(entity_type);
        let mob_base = MobBase::new();
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Water, WATER_MALUS);
        mob_base
            .navigation()
            .lock()
            .set_navigation_type(NavigationType::WaterBound);
        let mut entity_data = ZombieNautilusEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let zombie_nautilus = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            tamable_base: TamableAnimalBase::new(),
            nautilus_base,
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER.make_brain(zombie_nautilus.living_base.brain());
        zombie_nautilus
    }

    /// Picks the underwater or on-land form of a sound.
    fn voice(&self, underwater: SoundEventRef, on_land: SoundEventRef) -> SoundEventRef {
        if self.is_under_water() {
            underwater
        } else {
            on_land
        }
    }

    /// Vanilla `getVariant`.
    #[must_use]
    pub fn variant(&self) -> ZombieNautilusVariantRef {
        self.entity_data.lock().variant.get().value()
    }

    /// Vanilla `setVariant`.
    pub fn set_variant(&self, variant: ZombieNautilusVariantRef) {
        self.entity_data
            .lock()
            .variant
            .set(RegistryReference::new(variant));
    }
}

abstract_nautilus_entity! {
    ZombieNautilusEntity;
    entity {
        fn base_tick(&self) {
            Mob::base_tick_mob(self);
        }

        fn swim_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_ZOMBIE_NAUTILUS_SWIM
        }

        /// Vanilla `applyImplicitComponents`: a spawn egg or bucket sets the variant.
        fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
            if let Some(variant) = item_stack.get(ZOMBIE_NAUTILUS_VARIANT) {
                self.set_variant(variant.value());
            }
        }
    }
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_HURT,
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_HURT_LAND,
            ))
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_DEATH,
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_DEATH_LAND,
            ))
        }
    }
    ageable {
        /// Vanilla `ZombieNautilus.canBeABaby`.
        fn can_be_a_baby(&self) -> bool {
            false
        }

        /// Vanilla `ZombieNautilus.getBreedOffspring`.
        fn get_breed_offspring(
            &self,
            _world: &Arc<World>,
            _partner: &dyn AgeableMob,
        ) -> Option<SharedEntity> {
            None
        }
    }
    animal {
        fn play_eating_sound(&self) {
            self.make_sound(Some(&sound_events::ENTITY_ZOMBIE_NAUTILUS_EAT));
        }
    }
    nautilus {
        fn dash_sound(&self) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_DASH,
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_DASH_LAND,
            ))
        }

        fn dash_ready_sound(&self) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_DASH_READY,
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_DASH_READY_LAND,
            ))
        }

        /// Vanilla `VariantUtils.writeVariant`.
        fn save_nautilus_kind(&self, nbt: &mut NbtCompound) {
            nbt.insert(VARIANT_TAG, self.variant().key.to_string());
        }

        /// Vanilla `VariantUtils.readVariant`: an unknown variant keeps the current one.
        fn load_nautilus_kind(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            if let Some(key) = nbt.string(VARIANT_TAG)
                && let Ok(key) = Identifier::from_str(key.to_str().as_ref())
                && let Some(variant) = REGISTRY.zombie_nautilus_variants.by_key(&key)
            {
                self.set_variant(variant);
            }
        }
    }
    mob {
        fn custom_server_ai_step(&self, entity: &SharedEntity) {
            if let Some(world) = self.level() {
                self.living_base.brain().tick(&world, entity);
            }
            ZombieNautilusAi::update_activity(self);
            self.check_restriction();
            Animal::custom_server_ai_step_animal(self);
        }

        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_AMBIENT,
                &sound_events::ENTITY_ZOMBIE_NAUTILUS_AMBIENT_LAND,
            ))
        }

        /// Vanilla `ZombieNautilus.sunProtectionSlot`: its armor shades it.
        fn sun_protection_slot(&self) -> EquipmentSlot {
            EquipmentSlot::Body
        }

        /// Vanilla `ZombieNautilus.canBeLeashed`: not while angry or mob-ridden.
        fn mob_can_be_leashed(&self) -> bool {
            !self.is_aggravated() && !self.is_mob_controlled()
        }

        /// Vanilla `ZombieNautilus.finalizeSpawn`: the variant of its biome, then the
        /// nautilus spawn.
        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            let mut random = LegacyRandom::from_seed(rand::random());
            if let Some(variant) = level.biome_at(self.block_position()).and_then(|biome| {
                REGISTRY
                    .zombie_nautilus_variants
                    .select_spawn_variant(biome, &mut random)
            }) {
                self.set_variant(variant);
            }
            NautilusAi::init_memories(self);
            self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
        }
    }
}
