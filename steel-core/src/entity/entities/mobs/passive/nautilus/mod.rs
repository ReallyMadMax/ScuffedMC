//! Vanilla `Nautilus`: a tamable sea mount. Wild ones occasionally hunt pufferfish and
//! charge whoever hurts them; a pufferfish may tame one, which then carries its owner,
//! wears a saddle and armor, and dashes when its rider jumps.

mod abstract_nautilus;
mod ai;
mod glue;
#[cfg(test)]
mod tests;
mod zombie_nautilus;

use std::sync::Weak;

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::NautilusEntityData;
use steel_registry::{sound_events, vanilla_damage_types};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

#[cfg(test)]
use abstract_nautilus::DASH_COOLDOWN_TICKS;
pub use abstract_nautilus::{AbstractNautilus, AbstractNautilusBase};
pub use ai::NautilusAi;
use glue::abstract_nautilus_entity;
pub use zombie_nautilus::ZombieNautilusEntity;

use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::control::{SmoothSwimmingLookControl, SmoothSwimmingMoveControl};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, Entity, EntityBase, EntityBaseLoad,
    EntitySpawnReason, LivingEntity, LivingEntityBase, Mob, MobBase, OwnableEntity as _,
    SharedEntity, SpawnGroupData, SpawnRule, TamableAnimal, TamableAnimalBase,
};
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `NAUTILUS_TOTAL_AIR_SUPPLY`, in ticks.
const NAUTILUS_TOTAL_AIR_SUPPLY: i32 = 300;
/// Vanilla `handleAirSupply`: out of water it dries out once its air falls this low.
const DRY_OUT_AIR_SUPPLY: i32 = -20;
const DRY_OUT_DAMAGE: f32 = 2.0;
/// Vanilla `BABY_DIMENSIONS`: half size, carrying riders half a block up.
const BABY_SCALE: f32 = 0.5;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.5, 0.0)];
/// Vanilla `SmoothSwimmingMoveControl(this, 85, 10, 0.011F, 0.0F, true)` and
/// `SmoothSwimmingLookControl(this, 10)`.
static MOVE_CONTROL: SmoothSwimmingMoveControl =
    SmoothSwimmingMoveControl::new(85, 10, 0.011, 0.0, true);
static LOOK_CONTROL: SmoothSwimmingLookControl = SmoothSwimmingLookControl::new(10);
/// Vanilla `setPathfindingMalus(PathType.WATER, 0.0F)`.
const WATER_MALUS: f32 = 0.0;
/// Vanilla `getWalkTargetValue`: every spot is as good.
const WALK_TARGET_VALUE: f32 = 0.0;

static BRAIN_MEMORIES: [MemoryKey; 2] =
    [memory::ANGRY_AT.key(), memory::ATTACK_TARGET_COOLDOWN.key()];
static BRAIN_SENSORS: [SensorType<NautilusEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_adult(),
    SensorType::nearest_players(),
    SensorType::hurt_by(),
    SensorType::nautilus_temptations(),
];
static BRAIN_PROVIDER: BrainProvider<NautilusEntity> =
    BrainProvider::with_memories(&BRAIN_MEMORIES, &BRAIN_SENSORS, NautilusAi::activities);

/// A nautilus.
#[entity_behavior(class = "Nautilus", spawn_rule)]
pub struct NautilusEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    tamable_base: TamableAnimalBase,
    nautilus_base: AbstractNautilusBase,
    entity_data: SyncMutex<NautilusEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies NautilusEntity.
unsafe impl DowncastType for NautilusEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/nautilus");
}

impl NautilusEntity {
    /// Vanilla `SpawnPlacements`: `AbstractNautilus.checkNautilusSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        <Self as AbstractNautilus>::check_nautilus_spawn_rules(level, pos)
    };

    /// Creates a new adult nautilus, its air full.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        let nautilus = Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        );
        nautilus.set_air_supply(NAUTILUS_TOTAL_AIR_SUPPLY);
        nautilus
    }

    /// Loads a saved nautilus.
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
        let mut entity_data = NautilusEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let nautilus = Self {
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
        BRAIN_PROVIDER.make_brain(nautilus.living_base.brain());
        nautilus
    }

    /// Vanilla `BABY_DIMENSIONS`.
    fn baby_dimensions(&self) -> EntityDimensions {
        let scaled = self.entity_type.dimensions.scale(BABY_SCALE);
        EntityDimensions::new_with_attachments(
            scaled.width,
            scaled.height,
            scaled.eye_height,
            EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
        )
    }

    /// Vanilla `handleAirSupply`: dries out on land, and refills in water.
    fn handle_air_supply(&self, world: &World, pre_tick_air_supply: i32) {
        if Entity::is_alive(self) && !self.is_in_water() {
            self.set_air_supply(pre_tick_air_supply - 1);
            if self.air_supply() <= DRY_OUT_AIR_SUPPLY {
                self.set_air_supply(0);
                self.hurt_server(
                    world,
                    &DamageSource::environment(&vanilla_damage_types::DRY_OUT),
                    DRY_OUT_DAMAGE,
                );
            }
        } else {
            self.set_air_supply(NAUTILUS_TOTAL_AIR_SUPPLY);
        }
    }

    /// Picks a sound for its age and whether it is underwater.
    fn voice(
        &self,
        baby_underwater: SoundEventRef,
        baby_on_land: SoundEventRef,
        adult_underwater: SoundEventRef,
        adult_on_land: SoundEventRef,
    ) -> SoundEventRef {
        match (AgeableMob::is_baby(self), self.is_under_water()) {
            (true, true) => baby_underwater,
            (true, false) => baby_on_land,
            (false, true) => adult_underwater,
            (false, false) => adult_on_land,
        }
    }
}

abstract_nautilus_entity! {
    NautilusEntity;
    entity {
        fn base_tick(&self) {
            let air_supply = self.air_supply();
            Mob::base_tick_mob(self);
            if !self.is_no_ai()
                && let Some(world) = self.level()
            {
                self.handle_air_supply(&world, air_supply);
            }
        }

        fn max_air_supply(&self) -> i32 {
            NAUTILUS_TOTAL_AIR_SUPPLY
        }

        fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
            let scale = LivingEntity::get_scale(self);
            if AgeableMob::is_baby(self) {
                self.baby_dimensions().scale(scale)
            } else {
                self.entity_type.dimensions.scale(scale)
            }
        }

        fn swim_sound(&self) -> SoundEventRef {
            if AgeableMob::is_baby(self) {
                &sound_events::ENTITY_BABY_NAUTILUS_SWIM
            } else {
                &sound_events::ENTITY_NAUTILUS_SWIM
            }
        }
    }
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_BABY_NAUTILUS_HURT,
                &sound_events::ENTITY_BABY_NAUTILUS_HURT_LAND,
                &sound_events::ENTITY_NAUTILUS_HURT,
                &sound_events::ENTITY_NAUTILUS_HURT_LAND,
            ))
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_BABY_NAUTILUS_DEATH,
                &sound_events::ENTITY_BABY_NAUTILUS_DEATH_LAND,
                &sound_events::ENTITY_NAUTILUS_DEATH,
                &sound_events::ENTITY_NAUTILUS_DEATH_LAND,
            ))
        }
    }
    ageable {
        /// Vanilla `Nautilus.getBreedOffspring`: a tame parent's baby is tame and shares its
        /// owner.
        fn initialize_breed_offspring(&self, _partner: &dyn AgeableMob, offspring: &dyn AgeableMob) {
            if !self.is_tame() {
                return;
            }
            let Some(baby) = offspring.as_tamable_animal() else {
                return;
            };
            baby.set_owner_reference(self.owner_reference());
            baby.set_tame(true, true);
        }
    }
    animal {
        fn play_eating_sound(&self) {
            self.make_sound(Some(if AgeableMob::is_baby(self) {
                &sound_events::ENTITY_BABY_NAUTILUS_EAT
            } else {
                &sound_events::ENTITY_NAUTILUS_EAT
            }));
        }
    }
    nautilus {
        fn dash_sound(&self) -> Option<SoundEventRef> {
            Some(if self.is_under_water() {
                &sound_events::ENTITY_NAUTILUS_DASH
            } else {
                &sound_events::ENTITY_NAUTILUS_DASH_LAND
            })
        }

        fn dash_ready_sound(&self) -> Option<SoundEventRef> {
            Some(if self.is_under_water() {
                &sound_events::ENTITY_NAUTILUS_DASH_READY
            } else {
                &sound_events::ENTITY_NAUTILUS_DASH_READY_LAND
            })
        }
    }
    mob {
        fn custom_server_ai_step(&self, entity: &SharedEntity) {
            if let Some(world) = self.level() {
                self.living_base.brain().tick(&world, entity);
            }
            NautilusAi::update_activity(self);
            self.check_restriction();
            Animal::custom_server_ai_step_animal(self);
        }

        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(self.voice(
                &sound_events::ENTITY_BABY_NAUTILUS_AMBIENT,
                &sound_events::ENTITY_BABY_NAUTILUS_AMBIENT_LAND,
                &sound_events::ENTITY_NAUTILUS_AMBIENT,
                &sound_events::ENTITY_NAUTILUS_AMBIENT_LAND,
            ))
        }

        /// Vanilla `Nautilus.canBeLeashed`: not while angry.
        fn mob_can_be_leashed(&self) -> bool {
            !self.is_aggravated()
        }

        /// Vanilla `AbstractNautilus.finalizeSpawn`.
        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            NautilusAi::init_memories(self);
            self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
        }
    }
}
