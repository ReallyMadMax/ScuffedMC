//! Vanilla `Witch`: throws harmful splash potions at players and drinks helpful ones. In a
//! raid it heals its fellow raiders instead, on a cooldown that pauses its player target
//! goal.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::data_components::PotionContents;
use steel_registry::data_components::vanilla_components::{POTION_CONTENTS, POTION_DURATION_SCALE};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::potion::PotionRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::WitchEntityData;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_entities, vanilla_game_events, vanilla_items,
    vanilla_mob_effects, vanilla_potions,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey, Identifier};

use crate::behavior::ITEM_BEHAVIORS;
use crate::enchantment_helper;
use crate::entity::ai::goal::{
    FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal,
    RandomLookAroundGoal, RangedAttackGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::entities::SplashPotionEntity;
use crate::entity::potion_contents::to_runtime_instance;
use crate::entity::raid::goals::register_raider_goals;
use crate::entity::raid::raider_entity;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, LivingEntity, LivingEntityBase, Mob as _, MobBase, Monster,
    Projectile as _, Raider, RaiderBase, RangedAttackMob, SharedEntity, SpawnRule,
    ThrowableItemProjectile as _, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;
use goals::{NearestAttackableWitchTargetGoal, NearestHealableRaiderTargetGoal};

const SPEED_MODIFIER_DRINKING_ID: Identifier = Identifier::vanilla_static("drinking");
const SPEED_MODIFIER_DRINKING: f64 = -0.25;
/// Drink rolls: water breathing, fire resistance, healing, then swiftness.
const DRINK_WATER_BREATHING_CHANCE: f32 = 0.15;
const DRINK_FIRE_RESISTANCE_CHANCE: f32 = 0.15;
const DRINK_HEALING_CHANCE: f32 = 0.05;
const DRINK_SWIFTNESS_CHANCE: f32 = 0.5;
/// A target further than this (squared) makes the witch drink swiftness.
const SWIFTNESS_TARGET_DISTANCE_SQR: f64 = 121.0;
const HAT_MAGIC_CHANCE: f32 = 7.5e-4;
/// Throw choices: slow a target this far away, poison one this healthy, weaken one this
/// close a quarter of the time.
const SLOWNESS_DISTANCE: f64 = 8.0;
const POISON_MIN_HEALTH: f32 = 8.0;
const WEAKNESS_DISTANCE: f64 = 3.0;
const WEAKNESS_CHANCE: f32 = 0.25;
/// Throw aim: `getEyeY() - 1.1F`, an arc of `dist * 0.2`, and a softer throw up close.
const AIM_EYE_OFFSET: f64 = 1.1_f32 as f64;
const AIM_ARC: f64 = 0.2;
const CLOSE_THROW_DISTANCE: f64 = 2.0;
const CLOSE_THROW_POWER: f32 = 0.45;
const THROW_POWER: f32 = 0.75;
/// Vanilla `Witch.rangedAttackUncertainty`.
const THROW_UNCERTAINTY: f32 = 8.0;
/// `ThrowableItemProjectile(type, mob, ...)` spawns at the owner's eyes minus this.
const THROWN_EYE_OFFSET: f64 = 0.1_f32 as f64;
const SOUND_PITCH_MIN: f32 = 0.8;
const SOUND_PITCH_SPREAD: f32 = 0.4;
/// Damage the witch takes from `#witch_resistant_to` sources.
const MAGIC_RESISTANCE: f32 = 0.15;
const PLAYER_TARGET_INTERVAL: i32 = 10;
/// Vanilla `NearestHealableRaiderTargetGoal`'s `randomInterval`.
const HEAL_RAIDER_TARGET_INTERVAL: i32 = 500;
/// Vanilla `performRangedAttack`: a raider this hurt gets healing, else regeneration.
const RAIDER_HEALING_HEALTH: f32 = 4.0;

#[derive(Debug)]
struct WitchState {
    using_time: i32,
}

/// Vanilla `Witch`.
#[entity_behavior(class = "Witch", spawn_rule)]
pub struct WitchEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    raider_base: RaiderBase,
    entity_data: SyncMutex<WitchEntityData>,
    state: SyncMutex<WitchState>,
    /// Vanilla `healRaidersGoal`'s cooldown, shared with the goal.
    heal_cooldown: Arc<AtomicI32>,
    /// Vanilla `attackPlayersGoal.canAttack`, shared with the goal.
    can_attack_players: Arc<AtomicBool>,
}

// SAFETY: The owner-scoped type key uniquely identifies WitchEntity.
unsafe impl DowncastType for WitchEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/witch");
}

fn sound_pitch() -> f32 {
    SOUND_PITCH_MIN + rand::random::<f32>() * SOUND_PITCH_SPREAD
}

impl WitchEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new witch.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved witch.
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
        let mut entity_data = WitchEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let heal_cooldown = Arc::new(AtomicI32::new(0));
        let can_attack_players = Arc::new(AtomicBool::new(true));
        register_raider_goals(&mob_base);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(1, FloatGoal::new(&mob_base));
            goals.add_goal(2, RangedAttackGoal::new(1.0, 60, 10.0));
            goals.add_goal(2, WaterAvoidingRandomStrollGoal::new(1.0));
            goals.add_goal(3, LookAtPlayerGoal::new(8.0));
            goals.add_goal(3, RandomLookAroundGoal::new());
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(1, HurtByTargetGoal::new().with_ignored_raiders());
            targets.add_goal(
                2,
                NearestHealableRaiderTargetGoal::new(
                    NearestAttackableTargetGoal::new_with_targeter_selector(
                        HEAL_RAIDER_TARGET_INTERVAL,
                        true,
                        false,
                        |target, _, witch| {
                            witch
                                .and_then(|witch| witch.as_raider())
                                .is_some_and(Raider::has_active_raid)
                                && target.as_raider().is_some()
                                && target.entity_type() != &vanilla_entities::WITCH
                        },
                    ),
                    Arc::clone(&heal_cooldown),
                ),
            );
            targets.add_goal(
                3,
                NearestAttackableWitchTargetGoal::new(
                    NearestAttackableTargetGoal::new_for_players_with_interval(
                        PLAYER_TARGET_INTERVAL,
                        true,
                        false,
                        |_, _| true,
                    ),
                    Arc::clone(&can_attack_players),
                ),
            );
        }

        let witch = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            raider_base: RaiderBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(WitchState { using_time: 0 }),
            heal_cooldown,
            can_attack_players,
        };
        witch.set_xp_reward(witch.default_xp_reward_monster());
        witch
    }

    /// The healing-cooldown part of vanilla `Witch.aiStep`: the player goal waits for it.
    fn tick_heal_cooldown(&self) {
        if !LivingEntity::is_alive(self) {
            return;
        }
        let cooldown = self.heal_cooldown.fetch_sub(1, Ordering::Relaxed) - 1;
        self.can_attack_players
            .store(cooldown <= 0, Ordering::Relaxed);
    }

    /// Vanilla `isDrinkingPotion`.
    pub fn is_drinking_potion(&self) -> bool {
        *self.entity_data.lock().using_item.get()
    }

    /// Vanilla `setUsingItem`.
    fn set_using_item(&self, using: bool) {
        self.entity_data.lock().using_item.set(using);
    }

    /// The witch part of vanilla `Witch.aiStep`: finishes the potion it drinks, or picks
    /// one to drink, and now and then shows its hat magic.
    pub(crate) fn tick_potion_drinking(&self, _entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        if !LivingEntity::is_alive(self) {
            return;
        }
        if self.is_drinking_potion() {
            let finished = {
                let mut state = self.state.lock();
                let time = state.using_time;
                state.using_time -= 1;
                time <= 0
            };
            if finished {
                self.finish_drinking();
            }
        } else if let Some(potion) = self.choose_drunk_potion() {
            self.start_drinking(&world, potion);
        }
        if rand::random::<f32>() < HAT_MAGIC_CHANCE {
            self.broadcast_entity_event(EntityStatus::WitchHatMagic);
        }
    }

    /// The drink rolls of vanilla `aiStep`.
    fn choose_drunk_potion(&self) -> Option<PotionRef> {
        if rand::random::<f32>() < DRINK_WATER_BREATHING_CHANCE
            && self.is_eye_in_water()
            && self
                .mob_effect(vanilla_mob_effects::WATER_BREATHING)
                .is_none()
        {
            return Some(&vanilla_potions::WATER_BREATHING);
        }
        if rand::random::<f32>() < DRINK_FIRE_RESISTANCE_CHANCE
            && (self.is_on_fire()
                || self
                    .last_damage_source()
                    .is_some_and(|source| source.is(&DamageTypeTag::IS_FIRE)))
            && self
                .mob_effect(vanilla_mob_effects::FIRE_RESISTANCE)
                .is_none()
        {
            return Some(&vanilla_potions::FIRE_RESISTANCE);
        }
        if rand::random::<f32>() < DRINK_HEALING_CHANCE && self.get_health() < self.get_max_health()
        {
            return Some(&vanilla_potions::HEALING);
        }
        if rand::random::<f32>() < DRINK_SWIFTNESS_CHANCE
            && self.mob_effect(vanilla_mob_effects::SPEED).is_none()
            && self.target().is_some_and(|target| {
                target.position().distance_squared(self.position()) > SWIFTNESS_TARGET_DISTANCE_SQR
            })
        {
            return Some(&vanilla_potions::SWIFTNESS);
        }
        None
    }

    fn start_drinking(&self, world: &World, potion: PotionRef) {
        let stack = PotionContents::create_item_stack(&vanilla_items::POTION, potion);
        let duration = ITEM_BEHAVIORS
            .get_behavior(stack.item())
            .get_use_duration(&stack, self);
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, stack);
        self.state.lock().using_time = duration;
        self.set_using_item(true);
        if !self.is_silent() {
            world.play_sound_at(
                &sound_events::ENTITY_WITCH_DRINK,
                self.sound_source(),
                self.position(),
                1.0,
                sound_pitch(),
                None,
            );
        }
        let mut attributes = self.attributes().lock();
        attributes.remove_modifier(
            vanilla_attributes::MOVEMENT_SPEED,
            &SPEED_MODIFIER_DRINKING_ID,
        );
        let _ = attributes.add_modifier(
            vanilla_attributes::MOVEMENT_SPEED,
            AttributeModifier {
                id: SPEED_MODIFIER_DRINKING_ID,
                amount: SPEED_MODIFIER_DRINKING,
                operation: AttributeModifierOperation::AddValue,
            },
            false,
        );
    }

    fn finish_drinking(&self) {
        self.set_using_item(false);
        let stack = self.equipment_in_slot(EquipmentSlot::MainHand);
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, ItemStack::empty());
        if stack.is(&vanilla_items::POTION)
            && let Some(contents) = stack.get(POTION_CONTENTS)
        {
            // Vanilla `forEachEffect(this::addEffect, durationScale)`.
            let scale = stack.get_or_default(POTION_DURATION_SCALE, 1.0);
            for effect in contents.all_effects() {
                let scaled = effect.with_scaled_duration(scale);
                let _ = self.add_mob_effect(to_runtime_instance(&scaled, scaled.duration()));
            }
        }
        self.game_event_with_source_entity(&vanilla_game_events::DRINK, Some(self));
        self.attributes().lock().remove_modifier(
            vanilla_attributes::MOVEMENT_SPEED,
            &SPEED_MODIFIER_DRINKING_ID,
        );
    }

    /// The potion choice of vanilla `performRangedAttack` for a target `dist` blocks away
    /// (horizontally, leading its movement). Raiders get healing when hurt, else
    /// regeneration.
    pub(crate) fn choose_thrown_potion(target: &dyn LivingEntity, dist: f64) -> PotionRef {
        if target.as_raider().is_some() {
            if target.get_health() <= RAIDER_HEALING_HEALTH {
                &vanilla_potions::HEALING
            } else {
                &vanilla_potions::REGENERATION
            }
        } else if dist >= SLOWNESS_DISTANCE
            && target.mob_effect(vanilla_mob_effects::SLOWNESS).is_none()
        {
            &vanilla_potions::SLOWNESS
        } else if target.get_health() >= POISON_MIN_HEALTH
            && target.mob_effect(vanilla_mob_effects::POISON).is_none()
        {
            &vanilla_potions::POISON
        } else if dist <= WEAKNESS_DISTANCE
            && target.mob_effect(vanilla_mob_effects::WEAKNESS).is_none()
            && rand::random::<f32>() < WEAKNESS_CHANCE
        {
            &vanilla_potions::WEAKNESS
        } else {
            &vanilla_potions::HARMING
        }
    }

    /// Vanilla `Witch.performRangedAttack`: a splash potion lobbed where the target is
    /// heading.
    fn throw_potion(&self, entity: &SharedEntity, target: &SharedEntity) {
        if self.is_drinking_potion() {
            return;
        }
        let (Some(world), Some(living_target)) = (self.level(), target.as_living_entity()) else {
            return;
        };
        let position = self.position();
        let target_position = target.position();
        let target_movement = target.velocity();
        let xd = target_position.x + target_movement.x - position.x;
        let yd = target.get_eye_y() - AIM_EYE_OFFSET - position.y;
        let zd = target_position.z + target_movement.z - position.z;
        let dist = (xd * xd + zd * zd).sqrt();
        let potion = Self::choose_thrown_potion(living_target, dist);
        if living_target.as_raider().is_some() {
            let _ = self.set_target(None);
        }
        let mut stack = PotionContents::create_item_stack(&vanilla_items::SPLASH_POTION, potion);
        let thrown = SplashPotionEntity::new(
            &vanilla_entities::SPLASH_POTION,
            next_entity_id(),
            DVec3::new(position.x, self.get_eye_y() - THROWN_EYE_OFFSET, position.z),
            Arc::downgrade(&world),
        );
        thrown.set_owner_entity(Some(entity));
        thrown.set_item(stack.clone());
        let power = if dist <= CLOSE_THROW_DISTANCE {
            CLOSE_THROW_POWER
        } else {
            THROW_POWER
        };
        thrown.shoot(
            DVec3::new(xd, yd + dist * AIM_ARC, zd),
            power,
            self.ranged_attack_uncertainty(&world),
        );
        let thrown: SharedEntity = Arc::new(thrown);
        match world.try_add_entity(Arc::clone(&thrown)) {
            Ok(()) => enchantment_helper::on_projectile_spawned(
                &world,
                &mut stack,
                thrown.as_ref(),
                Some(entity),
            ),
            Err(error) => log::debug!("failed to add a witch's potion: {error}"),
        }
        if !self.is_silent() {
            world.play_sound_at(
                &sound_events::ENTITY_WITCH_THROW,
                self.sound_source(),
                position,
                1.0,
                sound_pitch(),
                None,
            );
        }
    }
}

impl RangedAttackMob for WitchEntity {
    fn perform_ranged_attack(&self, entity: &SharedEntity, target: &SharedEntity, _power: f32) {
        self.throw_potion(entity, target);
    }

    fn ranged_attack_uncertainty(&self, _world: &World) -> f32 {
        THROW_UNCERTAINTY
    }
}

raider_entity! {
    WitchEntity;
    sounds {
        ambient: &sound_events::ENTITY_WITCH_AMBIENT,
        hurt: &sound_events::ENTITY_WITCH_HURT,
        death: &sound_events::ENTITY_WITCH_DEATH,
    }
    raider {
        fn apply_raid_buffs(&self, _world: &Arc<World>, _wave: i32, _is_captain: bool) {}

        fn celebrate_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_WITCH_CELEBRATE
        }

        fn can_be_leader(&self) -> bool {
            false
        }

        fn raider_pre_ai_step(&self, entity: &SharedEntity) {
            self.tick_heal_cooldown();
            self.tick_potion_drinking(entity);
        }
    }
    entity {}
    living {
        /// Vanilla `Witch.getDamageAfterMagicAbsorb`: its own potions never hurt it, and
        /// `#witch_resistant_to` damage barely does.
        fn get_damage_after_magic_absorb(&self, source: &DamageSource, damage: f32) -> f32 {
            let mut damage = self.default_get_damage_after_magic_absorb(source, damage);
            if source
                .causing_entity()
                .is_some_and(|entity| entity.id() == self.id())
            {
                damage = 0.0;
            }
            if source.is(&DamageTypeTag::WITCH_RESISTANT_TO) {
                damage *= MAGIC_RESISTANCE;
            }
            damage
        }
    }
    mob {}
}
