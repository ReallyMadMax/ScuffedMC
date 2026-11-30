//! Vanilla `Parched`: the desert skeleton. Its arrows weaken, it shoots slower, and
//! weakness never takes on it.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ParchedEntityData;
use steel_registry::{sound_events, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::damage::DamageSource;
use crate::entity::skeleton::{
    INCREASED_HARD_ATTACK_INTERVAL, INCREASED_NORMAL_ATTACK_INTERVAL, abstract_skeleton_entity,
    add_arrow_effect,
};
use crate::entity::{
    EntityBase, EntityBaseLoad, LivingEntityBase, Mob as _, MobBase, MobEffectInstance, Monster,
    SharedEntity, SkeletonBase, SpawnRule, get_mob_arrow,
};
use crate::world::World;

/// Vanilla `new MobEffectInstance(MobEffects.WEAKNESS, 600)`.
const ARROW_WEAKNESS_TICKS: i32 = 600;

/// Vanilla `Parched`.
#[entity_behavior(class = "Parched", spawn_rule)]
pub struct ParchedEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    skeleton_base: SkeletonBase,
    entity_data: SyncMutex<ParchedEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies ParchedEntity.
unsafe impl DowncastType for ParchedEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/parched");
}

impl ParchedEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_surface_monsters_spawn_rules;

    /// Creates a new parched.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved parched.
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
        let mut entity_data = ParchedEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        SkeletonBase::register_goals(&mob_base);
        let skeleton_base = SkeletonBase::new(&mob_base);
        let parched = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            skeleton_base,
            entity_data: SyncMutex::new(entity_data),
        };
        parched.set_xp_reward(parched.default_xp_reward_monster());
        parched
    }
}

abstract_skeleton_entity! {
    ParchedEntity;
    entity {}
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_PARCHED_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_PARCHED_DEATH)
        }

        /// Vanilla `Parched.canBeAffected`: weakness never takes.
        fn can_be_affected(&self, effect: &MobEffectInstance) -> bool {
            effect.effect() != vanilla_mob_effects::WEAKNESS
                && self.default_can_be_affected(effect)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_PARCHED_AMBIENT)
        }
    }
    skeleton {
        fn skeleton_step_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_PARCHED_STEP
        }

        fn hard_attack_interval(&self) -> i32 {
            INCREASED_HARD_ATTACK_INTERVAL
        }

        fn attack_interval(&self) -> i32 {
            INCREASED_NORMAL_ATTACK_INTERVAL
        }

        fn skeleton_get_arrow(
            &self,
            world: &Arc<World>,
            entity: &SharedEntity,
            projectile: &ItemStack,
            power: f32,
            fired_from_weapon: &ItemStack,
        ) -> SharedEntity {
            let arrow = get_mob_arrow(world, entity, projectile, power, Some(fired_from_weapon));
            add_arrow_effect(&arrow, vanilla_mob_effects::WEAKNESS, ARROW_WEAKNESS_TICKS);
            arrow
        }
    }
}
