//! Vanilla `Zombie` and its subclasses: the overworld's common undead, which burns in
//! daylight, and the desert husk, which does not.

mod drowned;
mod goals;
mod husk;
#[cfg(test)]
mod tests;
mod zombie_villager;
mod zombified_piglin;

pub use drowned::DrownedEntity;
pub use husk::HuskEntity;
pub use zombie_villager::ZombieVillagerEntity;
pub use zombified_piglin::ZombifiedPiglinEntity;

use std::sync::Weak;

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityAttachments, EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::sound_events;
use steel_registry::vanilla_entity_data::ZombieEntityData;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use crate::entity::damage::DamageSource;
use crate::entity::zombie::{
    BABY_HEIGHT, BABY_VEHICLE_ATTACHMENTS, BABY_WIDTH, ZombieBase, zombie_entity,
};
use crate::entity::{
    EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason, LivingEntity, LivingEntityBase,
    Mob as _, MobBase, Monster, SharedEntity, SpawnGroupData, SpawnRule, Zombie,
};
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
const BABY_EYE_HEIGHT: f32 = 0.775;
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&[], &BABY_VEHICLE_ATTACHMENTS, &[], &[]),
);

/// Vanilla `Zombie`.
#[entity_behavior(class = "Zombie", spawn_rule)]
pub struct ZombieEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    zombie_base: ZombieBase,
    entity_data: SyncMutex<ZombieEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies ZombieEntity.
unsafe impl DowncastType for ZombieEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/zombie");
}

impl ZombieEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new zombie.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved zombie.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        let mut entity_data = ZombieEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        ZombieBase::register_goals(&mob_base, goals::TURTLE_EGG_SOUNDS);
        ZombieBase::add_behaviour_goals(&mob_base);

        let zombie = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            zombie_base: ZombieBase::new(),
            entity_data: SyncMutex::new(entity_data),
        };
        zombie.set_xp_reward(zombie.default_xp_reward_monster());
        zombie
    }
}

zombie_entity! {
    ZombieEntity;
    entity {
        fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
            zombie_dimensions(self, BABY_DIMENSIONS)
        }

        fn play_step_sound(&self, _pos: BlockPos, _state: BlockStateId) {
            self.play_sound(&sound_events::ENTITY_ZOMBIE_STEP, STEP_SOUND_VOLUME, STEP_SOUND_PITCH);
        }
    }
    living {
        fn hurt_sound(
            &self,
            _source: &DamageSource,
        ) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIE_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIE_DEATH)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIE_AMBIENT)
        }

        fn do_hurt_target(
            &self,
            entity: &SharedEntity,
            world: &World,
            target: &SharedEntity,
        ) -> bool {
            Zombie::do_hurt_target_zombie(self, entity, world, target)
        }

        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            Zombie::finalize_spawn_zombie(
                self,
                level,
                difficulty,
                spawn_reason,
                group_data,
            )
        }
    }
    zombie {}
}

/// The type's dimensions, or `baby` while a baby, at the entity's scale.
fn zombie_dimensions(
    zombie: &(impl LivingEntity + ?Sized),
    baby: EntityDimensions,
) -> EntityDimensions {
    let scale = zombie.get_scale();
    let entity_type = zombie.entity_type();
    if zombie.is_baby() {
        baby.scale(scale)
    } else if entity_type.fixed {
        entity_type.dimensions
    } else {
        entity_type.dimensions.scale(scale)
    }
}
