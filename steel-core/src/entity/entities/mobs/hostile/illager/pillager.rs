//! Vanilla `Pillager`: a crossbow illager that patrols, leads raids and loots banners.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::PillagerEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    sound_events, vanilla_enchantment_providers, vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey, Identifier};

use super::{illager_can_attack, illager_considers_ally};
use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::items::CrossbowItem;
use crate::enchantment_helper;
use crate::entity::ai::goal::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal,
    RandomStrollGoal, RangedCrossbowAttackGoal,
};
use crate::entity::entities::ItemEntity;
use crate::entity::inventory_carrier::InventoryCarrier;
use crate::entity::mob::{SPAWNED_WEAPON_ENCHANT_CHANCE, enchant_spawned_equipment};
use crate::entity::raid::goals::{HoldGroundAttackGoal, register_raider_goals};
use crate::entity::raid::{check_patrolling_monster_spawn_rules, num_groups, raider_entity};
use crate::entity::tamable_animal::runtime_random;
use crate::entity::{
    CrossbowAttackMob, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity,
    LivingEntityBase, Mob as _, MobBase, Monster, Raider, RaiderBase, RangedAttackMob,
    SharedEntity, SpawnRule,
};
use crate::inventory::container::SimpleContainer;
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

/// Vanilla `INVENTORY_SIZE`.
const INVENTORY_SIZE: usize = 5;
/// Vanilla `AvoidEntityGoal(this, Creaking.class, 8.0F, 1.0, 1.2)`.
const AVOID_CREAKING_DISTANCE: f32 = 8.0;
const AVOID_CREAKING_WALK_SPEED: f64 = 1.0;
const AVOID_CREAKING_SPRINT_SPEED: f64 = 1.2;
/// Vanilla `HoldGroundAttackGoal(this, 10.0F)`.
const HOLD_GROUND_RADIUS: f32 = 10.0;
/// Vanilla `RangedCrossbowAttackGoal(this, 1.0, 8.0F)`.
const CROSSBOW_SPEED: f64 = 1.0;
const CROSSBOW_ATTACK_RADIUS: f32 = 8.0;
const STROLL_SPEED: f64 = 0.6;
const LOOK_DISTANCE: f64 = 15.0;
/// Vanilla `LookAtPlayerGoal(this, Player.class, 15.0F, 1.0F)`.
const LOOK_AT_PLAYER_PROBABILITY: f32 = 1.0;
/// Vanilla `LookAtPlayerGoal`'s default `0.02F`.
const LOOK_AT_MOB_PROBABILITY: f32 = 0.02;
/// Vanilla `performCrossbowAttack(this, 1.6F)`.
const CROSSBOW_POWER: f32 = CrossbowItem::MOB_ARROW_POWER;
/// Vanilla `enchantSpawnedWeapon`: one crossbow in 300 gets piercing.
const SPAWN_PIERCING_ROLL: i32 = 300;
/// Vanilla `getMaxSpawnClusterSize`.
const MAX_SPAWN_CLUSTER_SIZE: i32 = 1;
/// Vanilla `getWalkTargetValue`: pillagers have no favourite ground.
const WALK_TARGET_VALUE: f32 = 0.0;

/// Vanilla `Pillager`.
#[entity_behavior(class = "Pillager", spawn_rule)]
pub struct PillagerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    raider_base: RaiderBase,
    entity_data: SyncMutex<PillagerEntityData>,
    inventory: SyncMutex<SimpleContainer>,
}

// SAFETY: The owner-scoped type key uniquely identifies PillagerEntity.
unsafe impl DowncastType for PillagerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/pillager");
}

impl PillagerEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = check_patrolling_monster_spawn_rules::<Self>;

    /// Creates a new pillager.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved pillager.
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
        let mut entity_data = PillagerEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        register_raider_goals(&mob_base);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(
                1,
                AvoidEntityGoal::with_selector(
                    AVOID_CREAKING_DISTANCE,
                    AVOID_CREAKING_WALK_SPEED,
                    AVOID_CREAKING_SPRINT_SPEED,
                    |target, _| target.entity_type() == &vanilla_entities::CREAKING,
                ),
            );
            goals.add_goal(2, HoldGroundAttackGoal::new(HOLD_GROUND_RADIUS));
            goals.add_goal(
                3,
                RangedCrossbowAttackGoal::new(CROSSBOW_SPEED, CROSSBOW_ATTACK_RADIUS),
            );
            goals.add_goal(8, RandomStrollGoal::new(STROLL_SPEED));
            goals.add_goal(
                9,
                LookAtPlayerGoal::new_with_probability(LOOK_DISTANCE, LOOK_AT_PLAYER_PROBABILITY),
            );
            goals.add_goal(
                10,
                LookAtPlayerGoal::new_for_living_entities(
                    LOOK_DISTANCE,
                    LOOK_AT_MOB_PROBABILITY,
                    |living, _| living.as_mob().is_some(),
                ),
            );
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(
                1,
                HurtByTargetGoal::new()
                    .with_ignored_raiders()
                    .set_alert_others([]),
            );
            targets.add_goal(
                2,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
            // Vanilla `AbstractVillager`; every Steel merchant is one.
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(false, |target, _| target.as_merchant().is_some()),
            );
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(true, |target, _| {
                    target.entity_type() == &vanilla_entities::IRON_GOLEM
                }),
            );
        }
        let pillager = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            raider_base: RaiderBase::new(),
            entity_data: SyncMutex::new(entity_data),
            inventory: SyncMutex::new(SimpleContainer::new(INVENTORY_SIZE)),
        };
        pillager.set_xp_reward(pillager.default_xp_reward_monster());
        pillager
    }

    /// Vanilla `isChargingCrossbow`.
    #[must_use]
    pub fn is_charging_crossbow(&self) -> bool {
        *self.entity_data.lock().is_charging_crossbow.get()
    }

    /// Vanilla `wantsItem`: white banners, during an active raid.
    fn wants_item(&self, stack: &ItemStack) -> bool {
        self.has_active_raid() && stack.is(&vanilla_items::WHITE_BANNER)
    }

    /// Vanilla `applyRaidBuffs`: later waves may bring a quick-charge crossbow.
    fn pillager_raid_buffs(&self, world: &Arc<World>, wave: i32) {
        let Some(raid) = self.current_raid() else {
            return;
        };
        if rand::random::<f32>() > raid.enchant_odds() {
            return;
        }
        let provider = if wave > num_groups(Difficulty::Normal) {
            &vanilla_enchantment_providers::RAID_PILLAGER_POST_WAVE_5
        } else if wave > num_groups(Difficulty::Easy) {
            &vanilla_enchantment_providers::RAID_PILLAGER_POST_WAVE_3
        } else {
            return;
        };
        let mut crossbow = ItemStack::new(&vanilla_items::CROSSBOW);
        enchantment_helper::enchant_item_from_provider(
            &mut crossbow,
            provider,
            world.get_current_difficulty_at(self.block_position()),
            &mut runtime_random(),
        );
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, crossbow);
    }
}

impl InventoryCarrier for PillagerEntity {
    fn inventory(&self) -> &SyncMutex<SimpleContainer> {
        &self.inventory
    }
}

impl RangedAttackMob for PillagerEntity {
    fn perform_ranged_attack(&self, entity: &SharedEntity, _target: &SharedEntity, _power: f32) {
        self.perform_crossbow_attack(entity, CROSSBOW_POWER);
    }
}

impl CrossbowAttackMob for PillagerEntity {
    fn set_charging_crossbow(&self, charging: bool) {
        self.entity_data.lock().is_charging_crossbow.set(charging);
    }

    fn on_crossbow_attack_performed(&self) {
        self.set_no_action_time(0);
    }
}

raider_entity! {
    PillagerEntity;
    sounds {
        ambient: &sound_events::ENTITY_PILLAGER_AMBIENT,
        hurt: &sound_events::ENTITY_PILLAGER_HURT,
        death: &sound_events::ENTITY_PILLAGER_DEATH,
    }
    raider {
        fn apply_raid_buffs(&self, world: &Arc<World>, wave: i32, _is_captain: bool) {
            self.pillager_raid_buffs(world, wave);
        }

        fn celebrate_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_PILLAGER_CELEBRATE
        }

        /// Vanilla `Pillager.finalizeSpawn`: a crossbow, maybe enchanted.
        fn raider_finalize_spawn_extra(
            &self,
            _level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            _spawn_reason: EntitySpawnReason,
        ) {
            self.populate_default_equipment_slots(difficulty);
            self.populate_default_equipment_enchantments(difficulty);
        }

        fn save_raider_extra(&self, nbt: &mut NbtCompound) {
            self.write_inventory_to_tag(nbt);
        }

        /// Vanilla `readAdditionalSaveData`: the inventory, and loot pickup back on.
        fn load_raider_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            self.read_inventory_from_tag(nbt);
            self.set_can_pick_up_loot(true);
        }

        /// Vanilla `Pillager.pickUpItem`: banners as any mob would, white banners into
        /// the inventory during a raid.
        fn raider_pick_up_other(&self, world: &Arc<World>, item_entity: &ItemEntity) {
            let item = item_entity.get_item();
            if ITEM_BEHAVIORS
                .get_behavior(item.item())
                .as_banner_item()
                .is_some()
            {
                self.mob_pick_up_item(world, item_entity);
            } else if self.wants_item(&item) {
                self.pick_up_item_into_inventory(world, item_entity);
            }
        }

        fn raider_walk_target_value(&self, _pos: BlockPos, _level: &dyn LevelReader) -> f32 {
            WALK_TARGET_VALUE
        }
    }
    entity {
        fn considers_entity_as_ally(&self, other: &dyn Entity) -> bool {
            illager_considers_ally(other)
        }
    }
    living {}
    mob {
        fn can_attack(&self, target: &dyn LivingEntity) -> bool {
            illager_can_attack(self, target)
        }

        fn can_use_non_melee_weapon(&self, item: &ItemStack) -> bool {
            item.is(&vanilla_items::CROSSBOW)
        }

        fn get_preferred_weapon_type(&self) -> Option<Identifier> {
            Some(ItemTag::PILLAGER_PREFERRED_WEAPONS)
        }

        fn max_spawn_cluster_size(&self) -> i32 {
            MAX_SPAWN_CLUSTER_SIZE
        }

        /// Vanilla `populateDefaultEquipmentSlots`: always a crossbow.
        fn populate_default_equipment_slots(&self, _difficulty: DifficultyInstance) {
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::CROSSBOW));
        }

        /// Vanilla `enchantSpawnedWeapon`: the usual roll, then one in 300 gets piercing.
        fn enchant_spawned_weapon(&self, difficulty: DifficultyInstance) {
            enchant_spawned_equipment(
                self,
                EquipmentSlot::MainHand,
                SPAWNED_WEAPON_ENCHANT_CHANCE,
                difficulty,
            );
            if rand::random_range(0..SPAWN_PIERCING_ROLL) != 0 {
                return;
            }
            let mut weapon = self.equipment_in_slot(EquipmentSlot::MainHand);
            if !weapon.is(&vanilla_items::CROSSBOW) {
                return;
            }
            enchantment_helper::enchant_item_from_provider(
                &mut weapon,
                &vanilla_enchantment_providers::PILLAGER_SPAWN_CROSSBOW,
                difficulty,
                &mut runtime_random(),
            );
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, weapon);
        }
    }
}
