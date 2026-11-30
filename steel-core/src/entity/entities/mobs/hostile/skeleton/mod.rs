//! Vanilla `Skeleton` and its kin: the overworld archer, which burns in daylight and
//! turns into a stray after freezing in powder snow, and the stray, bogged and parched.

mod bogged;
mod parched;
mod stray;
#[cfg(test)]
mod tests;
mod wither_skeleton;

pub use bogged::BoggedEntity;
pub use parched::ParchedEntity;
pub use stray::StrayEntity;
pub use wither_skeleton::WitherSkeletonEntity;

use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::SkeletonEntityData;
use steel_registry::{level_events, sound_events, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::conversion_tracker::{ConversionSubject, ConversionTracker};
use crate::entity::damage::DamageSource;
use crate::entity::skeleton::abstract_skeleton_entity;
use crate::entity::{
    Entity as _, EntityBase, EntityBaseLoad, LivingEntityBase, Mob as _, MobBase, Monster,
    SkeletonBase, SpawnRule,
};
use crate::world::World;

/// Vanilla `FreezingTime` / `StrayConversionTime`: ticks in powder snow before the
/// conversion starts, and how long it then takes.
const TOTAL_FREEZING_TIME: i32 = 140;
const TOTAL_STRAY_CONVERSION_TIME: i32 = 300;

/// Vanilla `Skeleton`.
#[entity_behavior(class = "Skeleton", spawn_rule)]
pub struct SkeletonEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    skeleton_base: SkeletonBase,
    entity_data: SyncMutex<SkeletonEntityData>,
    freezing_tracker: ConversionTracker,
}

// SAFETY: The owner-scoped type key uniquely identifies SkeletonEntity.
unsafe impl DowncastType for SkeletonEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/skeleton");
}

impl SkeletonEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new skeleton.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved skeleton.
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
        let mut entity_data = SkeletonEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        SkeletonBase::register_goals(&mob_base);
        let skeleton_base = SkeletonBase::new(&mob_base);

        let skeleton = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            skeleton_base,
            entity_data: SyncMutex::new(entity_data),
            freezing_tracker: ConversionTracker::new(
                "FreezingTime",
                TOTAL_FREEZING_TIME,
                "StrayConversionTime",
                TOTAL_STRAY_CONVERSION_TIME,
            ),
        };
        skeleton.set_xp_reward(skeleton.default_xp_reward_monster());
        skeleton
    }

    /// The tracker that turns a frozen skeleton into a stray.
    #[cfg(test)]
    pub(crate) const fn freezing_tracker(&self) -> &ConversionTracker {
        &self.freezing_tracker
    }
}

impl ConversionSubject for SkeletonEntity {
    fn is_converting(&self) -> bool {
        *self.entity_data.lock().stray_conversion.get()
    }

    fn set_converting(&self, converting: bool) {
        self.entity_data.lock().stray_conversion.set(converting);
    }

    fn is_afflicted(&self) -> bool {
        self.is_in_powder_snow()
    }

    fn converts_to(&self) -> EntityTypeRef {
        &vanilla_entities::STRAY
    }

    fn conversion_sound(&self) -> i32 {
        level_events::SOUND_SKELETON_TO_STRAY
    }
}

abstract_skeleton_entity! {
    SkeletonEntity;
    entity {
        fn can_freeze(&self) -> bool {
            false
        }
    }
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_SKELETON_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_SKELETON_DEATH)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_SKELETON_AMBIENT)
        }
    }
    skeleton {
        fn skeleton_step_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_SKELETON_STEP
        }

        fn skeleton_pre_tick(&self) {
            self.freezing_tracker.tick(self);
        }

        fn save_skeleton_extra(&self, nbt: &mut NbtCompound) {
            self.freezing_tracker.save(self, nbt);
        }

        fn load_skeleton_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            self.freezing_tracker.load(self, nbt);
        }
    }
}
