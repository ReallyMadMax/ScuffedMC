//! Vanilla `WitherSkeleton`: the Nether fortress skeleton. It swings a stone sword that
//! withers, shoots flaming arrows, and hunts piglins.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::WitherSkeletonEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey, Identifier};

use crate::entity::ai::goal::NearestAttackableTargetGoal;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::mob::do_hurt_target_default;
use crate::entity::skeleton::abstract_skeleton_entity;
use crate::entity::{
    EntityBase, EntityBaseLoad, LivingEntity, LivingEntityBase, Mob as _, MobBase,
    MobEffectInstance, Monster, SharedEntity, SkeletonBase, SpawnRule, get_mob_arrow,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, World};

/// Vanilla `new MobEffectInstance(MobEffects.WITHER, 200)`.
const WITHER_TICKS: i32 = 200;
/// Vanilla `finalizeSpawn`: a spawned wither skeleton hits for four.
const ATTACK_DAMAGE: f64 = 4.0;
/// Vanilla `getArrow`: `igniteForSeconds(100)`.
const ARROW_FIRE_TICKS: i32 = 100 * 20;
const LAVA_MALUS: f32 = 8.0;
/// Vanilla `registerGoals`: piglins are hunted at the iron golem's priority.
const PIGLIN_TARGET_PRIORITY: i32 = 3;

/// Vanilla `WitherSkeleton`.
#[entity_behavior(class = "WitherSkeleton", spawn_rule)]
pub struct WitherSkeletonEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    skeleton_base: SkeletonBase,
    entity_data: SyncMutex<WitherSkeletonEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies WitherSkeletonEntity.
unsafe impl DowncastType for WitherSkeletonEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/wither_skeleton");
}

impl WitherSkeletonEntity {
    /// Vanilla `SpawnPlacements`: `Monster.checkMonsterSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new wither skeleton.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved wither skeleton.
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
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Lava, LAVA_MALUS);
        let mut entity_data = WitherSkeletonEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        mob_base.target_selector().lock().add_goal(
            PIGLIN_TARGET_PRIORITY,
            NearestAttackableTargetGoal::new(true, |target, _| Self::is_piglin(target)),
        );
        SkeletonBase::register_goals(&mob_base);
        let skeleton_base = SkeletonBase::new(&mob_base);
        let wither_skeleton = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            skeleton_base,
            entity_data: SyncMutex::new(entity_data),
        };
        wither_skeleton.set_xp_reward(wither_skeleton.default_xp_reward_monster());
        wither_skeleton
    }

    /// Vanilla `AbstractPiglin`: piglins and piglin brutes.
    fn is_piglin(target: &dyn LivingEntity) -> bool {
        let target_type = target.entity_type();
        target_type == &vanilla_entities::PIGLIN || target_type == &vanilla_entities::PIGLIN_BRUTE
    }
}

abstract_skeleton_entity! {
    WitherSkeletonEntity;
    entity {}
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_WITHER_SKELETON_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_WITHER_SKELETON_DEATH)
        }

        /// Vanilla `canBeAffected`: wither does not take.
        fn can_be_affected(&self, effect: &MobEffectInstance) -> bool {
            effect.effect() != vanilla_mob_effects::WITHER && self.default_can_be_affected(effect)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_WITHER_SKELETON_AMBIENT)
        }

        /// Vanilla `canHoldItem`: never a disliked weapon such as a bow.
        fn can_hold_item(&self, item_stack: &ItemStack) -> bool {
            !item_stack
                .item()
                .has_tag(&ItemTag::WITHER_SKELETON_DISLIKED_WEAPONS)
        }

        /// Vanilla `populateDefaultEquipmentEnchantments`: its sword is never enchanted.
        fn populate_default_equipment_enchantments(&self, _difficulty: DifficultyInstance) {}

        /// Vanilla `doHurtTarget`: a landed hit withers the target.
        fn do_hurt_target(
            &self,
            entity: &SharedEntity,
            world: &World,
            target: &SharedEntity,
        ) -> bool {
            if !do_hurt_target_default(self, entity, world, target) {
                return false;
            }
            if let Some(living) = target.as_living_entity() {
                let _ = living.add_mob_effect_with_source(
                    MobEffectInstance::with_duration(vanilla_mob_effects::WITHER, WITHER_TICKS, 0),
                    Some(self),
                );
            }
            true
        }
    }
    skeleton {
        fn skeleton_step_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_WITHER_SKELETON_STEP
        }

        /// Vanilla `getPreferredWeaponType`: none.
        fn skeleton_preferred_weapon_type(&self) -> Option<Identifier> {
            None
        }

        /// Vanilla `populateDefaultEquipmentSlots`: a stone sword and no armor.
        fn populate_skeleton_equipment_slots(&self, _difficulty: DifficultyInstance) {
            self.living_base()
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::STONE_SWORD));
        }

        fn skeleton_post_finalize_spawn(&self) {
            self.attributes()
                .lock()
                .set_base_value(vanilla_attributes::ATTACK_DAMAGE, ATTACK_DAMAGE);
            self.reassess_weapon_goal();
        }

        /// Vanilla `getArrow`: the arrow is on fire.
        fn skeleton_get_arrow(
            &self,
            world: &Arc<World>,
            entity: &SharedEntity,
            projectile: &ItemStack,
            power: f32,
            fired_from_weapon: &ItemStack,
        ) -> SharedEntity {
            let arrow = get_mob_arrow(world, entity, projectile, power, Some(fired_from_weapon));
            arrow.ignite_for_ticks(ARROW_FIRE_TICKS);
            arrow
        }
    }
}
