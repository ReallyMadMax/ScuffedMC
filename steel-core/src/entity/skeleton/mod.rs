//! Vanilla `AbstractSkeleton`: the shared body of skeletons, strays, bogged and parched.
//! A skeleton shoots its bow from range and falls back to melee without one, hides from
//! the sun and runs from wolves.

mod glue;

pub(crate) use glue::abstract_skeleton_entity;

use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::mob_effect::MobEffectRef;
use steel_registry::mob_effect_instance::MobEffectInstance as SavedMobEffect;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::types::Difficulty;
use steel_utils::{Downcast as _, Identifier};

use crate::entity::ai::goal::{
    AvoidEntityGoal, FleeSunGoal, GoalId, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal,
    NearestAttackableTargetGoal, RandomLookAroundGoal, RangedBowAttackGoal, RestrictSunGoal,
    WaterAvoidingRandomStrollGoal,
};
use crate::entity::entities::{ArrowEntity, TurtleEntity};
use crate::entity::mob::populate_default_equipment_slots_default;
use crate::entity::{
    EntitySpawnReason, MobBase, Monster, RangedAttackMob, SharedEntity, SpawnGroupData,
    apply_on_projectile_spawned, entity_selector, get_mob_arrow, mob_item_use,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::special_dates;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Step height when the attribute is missing.
pub(crate) const DEFAULT_STEP_HEIGHT: f32 = 0.6;
/// Vanilla `HARD_ATTACK_INTERVAL` / `NORMAL_ATTACK_INTERVAL`: bow cooldowns.
pub(crate) const HARD_ATTACK_INTERVAL: i32 = 20;
pub(crate) const NORMAL_ATTACK_INTERVAL: i32 = 40;
/// Vanilla `INCREASED_HARD_ATTACK_INTERVAL` / `INCREASED_NORMAL_ATTACK_INTERVAL`: the
/// slower bogged and parched.
pub(crate) const INCREASED_HARD_ATTACK_INTERVAL: i32 = 50;
pub(crate) const INCREASED_NORMAL_ATTACK_INTERVAL: i32 = 70;
const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;

const WEAPON_GOAL_PRIORITY: i32 = 4;
const BOW_SPEED_MODIFIER: f64 = 1.0;
const BOW_ATTACK_RADIUS: f32 = 15.0;
const MELEE_SPEED_MODIFIER: f64 = 1.2;
const AVOID_WOLF_DISTANCE: f32 = 6.0;
const AVOID_WOLF_WALK_SPEED: f64 = 1.0;
const AVOID_WOLF_SPRINT_SPEED: f64 = 1.2;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const TURTLE_TARGET_INTERVAL: i32 = 10;

const PICK_UP_LOOT_CHANCE: f32 = 0.55;
const HALLOWEEN_HEAD_CHANCE: f32 = 0.25;
const HALLOWEEN_JACK_O_LANTERN_CHANCE: f32 = 0.1;
/// Vanilla `target.getY(0.3333333333333333)`: skeletons aim a third up the target.
const AIM_HEIGHT: f64 = 0.333_333_333_333_333_3;
/// Vanilla `distanceToTarget * 0.2F`: the arc that carries the arrow to the target.
const AIM_ARC: f64 = 0.2_f32 as f64;
const ARROW_POWER: f32 = 1.6;
const SHOOT_PITCH_MIN: f32 = 0.8;
const SHOOT_PITCH_SPREAD: f32 = 0.4;

/// Vanilla `arrow.addEffect(new MobEffectInstance(effect, duration))` for a plain arrow:
/// strays, bogged and parched tip what they shoot. Spectral arrows stay as they are.
pub(crate) fn add_arrow_effect(arrow: &SharedEntity, effect: MobEffectRef, duration: i32) {
    if let Some(arrow) = arrow.downcast_ref::<ArrowEntity>() {
        arrow.add_effect(SavedMobEffect::new(
            effect, duration, 0, false, true, true, None,
        ));
    }
}

/// Which attack goal a skeleton runs (vanilla `bowGoal` or `meleeGoal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonWeaponGoal {
    /// `RangedBowAttackGoal`, shooting at most every `min_attack_interval` ticks.
    Bow {
        /// The cooldown after each shot.
        min_attack_interval: i32,
    },
    /// `MeleeAttackGoal`.
    Melee,
}

/// The shared skeleton state: the attack goal it currently runs.
pub struct SkeletonBase {
    weapon_goal: SyncMutex<Option<(GoalId, SkeletonWeaponGoal)>>,
}

impl SkeletonBase {
    /// Vanilla's constructor `reassessWeaponGoal`: a new skeleton holds nothing, so it
    /// starts with the melee goal.
    #[must_use]
    pub fn new(mob_base: &MobBase) -> Self {
        let id = mob_base.goal_selector().lock().add_goal(
            WEAPON_GOAL_PRIORITY,
            MeleeAttackGoal::new(MELEE_SPEED_MODIFIER, false),
        );
        Self {
            weapon_goal: SyncMutex::new(Some((id, SkeletonWeaponGoal::Melee))),
        }
    }

    /// Vanilla `AbstractSkeleton.registerGoals`, without the weapon goal.
    pub(crate) fn register_goals(mob_base: &MobBase) {
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(2, RestrictSunGoal::new());
            goals.add_goal(3, FleeSunGoal::new(1.0));
            goals.add_goal(
                3,
                AvoidEntityGoal::with_selector(
                    AVOID_WOLF_DISTANCE,
                    AVOID_WOLF_WALK_SPEED,
                    AVOID_WOLF_SPRINT_SPEED,
                    |target, _| {
                        target.entity_type() == &vanilla_entities::WOLF
                            && entity_selector::no_creative_or_spectator(
                                target.as_entity_event_source(),
                            )
                    },
                ),
            );
            goals.add_goal(5, WaterAvoidingRandomStrollGoal::new(1.0));
            goals.add_goal(6, LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE));
            goals.add_goal(6, RandomLookAroundGoal::new());
        }
        let mut targets = mob_base.target_selector().lock();
        targets.add_goal(1, HurtByTargetGoal::new());
        targets.add_goal(
            2,
            NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
        );
        targets.add_goal(
            3,
            NearestAttackableTargetGoal::new(true, |target, _| {
                target.entity_type() == &vanilla_entities::IRON_GOLEM
            }),
        );
        targets.add_goal(
            3,
            NearestAttackableTargetGoal::new_with_interval(
                TURTLE_TARGET_INTERVAL,
                true,
                false,
                |target, _| TurtleEntity::is_baby_on_land(target),
            ),
        );
    }
}

/// Vanilla `AbstractSkeleton`. Concrete skeletons keep a [`SkeletonBase`] and delegate
/// their entity hooks to the `skeleton_` methods here through
/// [`abstract_skeleton_entity!`].
pub trait AbstractSkeleton: Monster + RangedAttackMob {
    /// The shared skeleton state.
    fn skeleton_base(&self) -> &SkeletonBase;

    /// Vanilla `getStepSound`.
    fn skeleton_step_sound(&self) -> SoundEventRef;

    /// Vanilla `getHardAttackInterval`.
    fn hard_attack_interval(&self) -> i32 {
        HARD_ATTACK_INTERVAL
    }

    /// Vanilla `getAttackInterval`: the bow cooldown below hard difficulty.
    fn attack_interval(&self) -> i32 {
        NORMAL_ATTACK_INTERVAL
    }

    /// Vanilla `getArrow`: the arrow a shot fires. Strays and bogged tip it.
    fn skeleton_get_arrow(
        &self,
        world: &Arc<World>,
        entity: &SharedEntity,
        projectile: &ItemStack,
        power: f32,
        fired_from_weapon: &ItemStack,
    ) -> SharedEntity {
        get_mob_arrow(world, entity, projectile, power, Some(fired_from_weapon))
    }

    /// Runs before the living tick each tick (the skeleton's freezing tracker).
    fn skeleton_pre_tick(&self) {}

    /// Runs after vanilla `AbstractSkeleton.finalizeSpawn`, for kinds whose own
    /// `finalizeSpawn` calls `super` first.
    fn skeleton_post_finalize_spawn(&self) {}

    /// Saves subclass state after the mob's.
    fn save_skeleton_extra(&self, _nbt: &mut NbtCompound) {}

    /// Loads subclass state after the mob's.
    fn load_skeleton_extra(&self, _nbt: BorrowedNbtCompoundView<'_, '_>) {}

    /// The attack goal this skeleton runs.
    fn skeleton_weapon_goal(&self) -> Option<SkeletonWeaponGoal> {
        self.skeleton_base()
            .weapon_goal
            .lock()
            .map(|(_, goal)| goal)
    }

    /// Vanilla `ProjectileUtil.getWeaponHoldingHand(this, Items.BOW)`, as a slot.
    fn bow_hand(&self) -> EquipmentSlot {
        if self
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::BOW)
        {
            EquipmentSlot::MainHand
        } else {
            EquipmentSlot::OffHand
        }
    }

    /// Vanilla `reassessWeaponGoal`: the bow goal with a bow in hand, the melee goal
    /// otherwise.
    fn reassess_weapon_goal(&self) {
        let (Some(world), Some(mob)) = (self.level(), self.as_pathfinder_mob()) else {
            return;
        };
        let mut goals = self.mob_base().goal_selector().lock();
        let mut weapon_goal = self.skeleton_base().weapon_goal.lock();
        if let Some((id, _)) = weapon_goal.take() {
            goals.remove_goal(mob, id);
        }
        let goal = if self
            .equipment_in_slot(self.bow_hand())
            .is(&vanilla_items::BOW)
        {
            let min_attack_interval = if world.difficulty() == Difficulty::Hard {
                self.hard_attack_interval()
            } else {
                self.attack_interval()
            };
            let id = goals.add_goal(
                WEAPON_GOAL_PRIORITY,
                RangedBowAttackGoal::new(
                    BOW_SPEED_MODIFIER,
                    min_attack_interval,
                    BOW_ATTACK_RADIUS,
                ),
            );
            (
                id,
                SkeletonWeaponGoal::Bow {
                    min_attack_interval,
                },
            )
        } else {
            let id = goals.add_goal(
                WEAPON_GOAL_PRIORITY,
                MeleeAttackGoal::new(MELEE_SPEED_MODIFIER, false),
            );
            (id, SkeletonWeaponGoal::Melee)
        };
        *weapon_goal = Some(goal);
    }

    /// Stands in for vanilla's `onEquipItem` reassessment: Steel has no central
    /// `setItemSlot`, so each tick the skeleton reassesses when gaining or losing a bow
    /// changed which goal it should run.
    fn reassess_weapon_goal_if_changed(&self) {
        let holds_bow = self.is_holding(&mut |stack| stack.is(&vanilla_items::BOW));
        let runs_bow_goal = matches!(
            self.skeleton_weapon_goal(),
            Some(SkeletonWeaponGoal::Bow { .. })
        );
        if holds_bow != runs_bow_goal {
            self.reassess_weapon_goal();
        }
    }

    /// Vanilla `populateDefaultEquipmentSlots`: the random armor, then a bow.
    fn populate_skeleton_equipment_slots(&self, difficulty: DifficultyInstance) {
        populate_default_equipment_slots_default(self, difficulty);
        self.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::BOW));
    }

    /// Vanilla `AbstractSkeleton.finalizeSpawn`.
    fn finalize_spawn_skeleton(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data);
        self.populate_default_equipment_slots(difficulty);
        self.populate_default_equipment_enchantments(difficulty);
        self.reassess_weapon_goal();
        self.set_can_pick_up_loot(
            rand::random::<f32>() < PICK_UP_LOOT_CHANCE * difficulty.special_multiplier(),
        );
        if self.equipment_in_slot(EquipmentSlot::Head).is_empty()
            && special_dates::is_halloween()
            && rand::random::<f32>() < HALLOWEEN_HEAD_CHANCE
        {
            let head = if rand::random::<f32>() < HALLOWEEN_JACK_O_LANTERN_CHANCE {
                &vanilla_items::JACK_O_LANTERN
            } else {
                &vanilla_items::CARVED_PUMPKIN
            };
            self.living_base()
                .equipment()
                .lock()
                .set(EquipmentSlot::Head, ItemStack::new(head));
            self.set_equipment_drop_chance(EquipmentSlot::Head, 0.0);
        }
        group_data
    }

    /// Vanilla `AbstractSkeleton.performRangedAttack`.
    fn perform_skeleton_ranged_attack(
        &self,
        entity: &SharedEntity,
        target: &SharedEntity,
        power: f32,
    ) {
        let Some(world) = self.level() else {
            return;
        };
        let bow = self.equipment_in_slot(self.bow_hand());
        let projectile = self.monster_get_projectile(&bow);
        let arrow = self.skeleton_get_arrow(&world, entity, &projectile, power, &bow);
        let position = self.position();
        let target_position = target.position();
        let target_height = f64::from(target.base().dimensions().height);
        let xd = target_position.x - position.x;
        let yd = target_position.y + target_height * AIM_HEIGHT - arrow.position().y;
        let zd = target_position.z - position.z;
        let distance = (xd * xd + zd * zd).sqrt();
        if let Some(projectile_entity) = arrow.as_projectile() {
            projectile_entity.shoot(
                DVec3::new(xd, yd + distance * AIM_ARC, zd),
                ARROW_POWER,
                self.ranged_attack_uncertainty(&world),
            );
        }
        match world.try_add_entity(Arc::clone(&arrow)) {
            Ok(()) => apply_on_projectile_spawned(&world, &arrow, &projectile, Some(entity)),
            Err(error) => log::debug!("failed to add a skeleton's arrow: {error}"),
        }
        let pitch = 1.0 / (rand::random::<f32>() * SHOOT_PITCH_SPREAD + SHOOT_PITCH_MIN);
        self.play_sound(&sound_events::ENTITY_SKELETON_SHOOT, 1.0, pitch);
    }

    /// Vanilla `AbstractSkeleton.wantsToPickUp`: never spears.
    fn skeleton_wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
        !REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::SPEARS)
            && self.can_hold_item(item_stack)
    }

    /// Vanilla `getPreferredWeaponType`.
    fn skeleton_preferred_weapon_type(&self) -> Option<Identifier> {
        Some(ItemTag::SKELETON_PREFERRED_WEAPONS)
    }

    /// Vanilla `playStepSound`.
    fn play_skeleton_step_sound(&self) {
        self.play_sound(
            self.skeleton_step_sound(),
            STEP_SOUND_VOLUME,
            STEP_SOUND_PITCH,
        );
    }

    /// The monster `aiStep`, plus the mob item use vanilla ticks for every living entity.
    fn skeleton_ai_step(&self, entity: &SharedEntity) -> Option<MoveResult>
    where
        Self: Sized,
    {
        mob_item_use::tick_using_item(self, entity);
        self.monster_ai_step(entity)
    }
}
