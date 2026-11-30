//! Vanilla `IronGolem`: a village guard built from iron blocks that fights hostile mobs,
//! holds a grudge against whoever hurts it and is repaired with iron ingots.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::IronGolemEntityData;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, TICKS_PER_SECOND};

use super::GOLEM_AMBIENT_SOUND_INTERVAL;
use crate::behavior::InteractionResult;
use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::ai::goal::{
    DefendVillageTargetGoal, GolemRandomStrollInVillageGoal, HurtByTargetGoal, LookAtPlayerGoal,
    MeleeAttackGoal, MoveBackToVillageGoal, MoveTowardsTargetGoal, NearestAttackableTargetGoal,
    OfferFlowerGoal, RandomLookAroundGoal, ResetUniversalAngerTargetGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entity::EntityEventSource as _;
use crate::entity::pushing::EntityPush;
use crate::entity::{
    Crackiness, CrackinessLevel, Entity, EntityBase, EntityBaseLoad, EntitySyncedData,
    LivingEntity, LivingEntityBase, Mob, MobBase, NeutralMob, PathfinderMob, PersistentAnger,
    SharedEntity, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::World;

/// Vanilla `DATA_FLAGS_ID` bit of a golem a player built.
const PLAYER_CREATED_FLAG: i8 = 1;
/// Vanilla `IRON_INGOT_HEAL_AMOUNT`.
const IRON_INGOT_HEAL_AMOUNT: f32 = 25.0;
/// Vanilla `PERSISTENT_ANGER_TIME`, `TimeUtil.rangeOfSeconds(20, 39)`: how long the golem
/// stays angry, in seconds, both ends included.
const PERSISTENT_ANGER_SECONDS_MIN: i64 = 20;
const PERSISTENT_ANGER_SECONDS_MAX: i64 = 39;
/// How long the attack animation runs, in ticks.
const ATTACK_ANIMATION_TICKS: i32 = 10;
/// Vanilla `OfferFlowerGoal.OFFER_TICKS`: how long the golem holds out a poppy.
pub(crate) const OFFER_FLOWER_TICKS: i32 = 400;
/// Vanilla `doHurtTarget`'s `0.4F` upward knock, before the target's knockback resistance.
const ATTACK_KNOCK_UP: f64 = 0.4_f32 as f64;
/// Vanilla `doPush`: one push of an enemy in this many makes it the target.
const PUSH_TARGET_CHANCE: i32 = 20;
/// Vanilla `mobInteract`'s repair sound pitch spread.
const REPAIR_PITCH_SPREAD: f32 = 0.2;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const MELEE_SPEED: f64 = 1.0;
const MOVE_TOWARDS_TARGET_SPEED: f64 = 0.9;
const MOVE_TOWARDS_TARGET_WITHIN: f32 = 32.0;
const STROLL_SPEED: f64 = 0.6;
const LOOK_AT_PLAYER_RANGE: f64 = 6.0;
/// Vanilla `NearestAttackableTargetGoal` random intervals for players and enemies.
const PLAYER_TARGET_INTERVAL: i32 = 10;
const ENEMY_TARGET_INTERVAL: i32 = 5;

/// Animation timers only the vanilla client reads; the server keeps them in step.
struct IronGolemTimers {
    attack_animation_tick: i32,
    offer_flower_tick: i32,
}

/// An iron golem.
///
/// VANILLA CLIENT-LOCAL: sprint particles (`canSpawnSprintParticle`) and the leash offset
/// only matter to the client.
#[entity_behavior(class = "IronGolem", spawn_rule)]
pub struct IronGolemEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<IronGolemEntityData>,
    persistent_anger: SyncMutex<PersistentAnger>,
    timers: SyncMutex<IronGolemTimers>,
}

// SAFETY: The owner-scoped type key uniquely identifies IronGolemEntity.
unsafe impl DowncastType for IronGolemEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/iron_golem");
}

impl IronGolemEntity {
    /// Vanilla `SpawnPlacements` predicate: `Mob.checkMobSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates an iron golem.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved iron golem.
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
        let mut entity_data = IronGolemEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(1, MeleeAttackGoal::new(MELEE_SPEED, true));
            goal_selector.add_goal(
                2,
                MoveTowardsTargetGoal::new(MOVE_TOWARDS_TARGET_SPEED, MOVE_TOWARDS_TARGET_WITHIN),
            );
            goal_selector.add_goal(2, MoveBackToVillageGoal::new(STROLL_SPEED, false));
            goal_selector.add_goal(4, GolemRandomStrollInVillageGoal::new(STROLL_SPEED));
            goal_selector.add_goal(5, OfferFlowerGoal::new());
            goal_selector.add_goal(7, LookAtPlayerGoal::new(LOOK_AT_PLAYER_RANGE));
            goal_selector.add_goal(8, RandomLookAroundGoal::new());
        }
        {
            let mut target_selector = mob_base.target_selector().lock();
            target_selector.add_goal(1, DefendVillageTargetGoal::new());
            target_selector.add_goal(2, HurtByTargetGoal::new());
            target_selector.add_goal(
                3,
                NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
                    PLAYER_TARGET_INTERVAL,
                    true,
                    false,
                    |target, world, golem| {
                        golem
                            .and_then(Entity::as_neutral_mob)
                            .is_some_and(|golem| golem.is_angry_at(target, world))
                    },
                ),
            );
            target_selector.add_goal(
                3,
                NearestAttackableTargetGoal::new_with_interval(
                    ENEMY_TARGET_INTERVAL,
                    false,
                    false,
                    |target, _| Self::is_enemy_to_fight(target),
                ),
            );
            target_selector.add_goal(4, ResetUniversalAngerTargetGoal::new(false));
        }

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            persistent_anger: SyncMutex::new(PersistentAnger::new()),
            timers: SyncMutex::new(IronGolemTimers {
                attack_animation_tick: 0,
                offer_flower_tick: 0,
            }),
        }
    }

    /// The golem's foes: enemies, except creepers.
    fn is_enemy_to_fight(entity: &(impl Entity + ?Sized)) -> bool {
        entity.is_enemy() && entity.entity_type() != &vanilla_entities::CREEPER
    }

    /// Whether a player built this golem; it never fights players then.
    #[must_use]
    pub fn is_player_created(&self) -> bool {
        *self.entity_data.lock().flags.get() & PLAYER_CREATED_FLAG != 0
    }

    /// Marks the golem as built by a player, or not.
    pub fn set_player_created(&self, player_created: bool) {
        let mut entity_data = self.entity_data.lock();
        let flags = *entity_data.flags.get();
        entity_data.flags.set(if player_created {
            flags | PLAYER_CREATED_FLAG
        } else {
            flags & !PLAYER_CREATED_FLAG
        });
    }

    /// How cracked the golem looks at its current health.
    #[must_use]
    pub fn crackiness(&self) -> CrackinessLevel {
        Crackiness::GOLEM.by_fraction(self.get_health() / self.get_max_health())
    }

    /// Ticks left of the attack animation.
    #[must_use]
    pub fn attack_animation_tick(&self) -> i32 {
        self.timers.lock().attack_animation_tick
    }

    /// Ticks left of holding out a poppy.
    #[must_use]
    pub fn offer_flower_tick(&self) -> i32 {
        self.timers.lock().offer_flower_tick
    }

    /// Vanilla `offerFlower`: holds out a poppy, or puts it away, and tells the clients.
    pub fn offer_flower(&self, offer: bool) {
        let (ticks, event) = if offer {
            (OFFER_FLOWER_TICKS, EntityStatus::OfferFlower)
        } else {
            (0, EntityStatus::StopOfferFlower)
        };
        self.timers.lock().offer_flower_tick = ticks;
        self.broadcast_entity_event(event);
    }

    fn tick_timers(&self) {
        let mut timers = self.timers.lock();
        if timers.attack_animation_tick > 0 {
            timers.attack_animation_tick -= 1;
        }
        if timers.offer_flower_tick > 0 {
            timers.offer_flower_tick -= 1;
        }
    }
}

impl Entity for IronGolemEntity {
    fn is_hard_collision_relevant(&self) -> bool {
        false
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_IRON_GOLEM_STEP,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert("PlayerCreated", i8::from(self.is_player_created()));
        self.add_persistent_anger_save_data(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_player_created(
            nbt.byte_value("PlayerCreated")
                .is_some_and(|value| value != 0),
        );
        self.read_persistent_anger_save_data(nbt);
    }
}

impl LivingEntity for IronGolemEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(health.clamp(0.0, max_health));
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_IRON_GOLEM_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_IRON_GOLEM_DEATH)
    }

    /// Vanilla `IronGolem.hurtServer`: cracking further plays the damage sound.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let previous_crackiness = self.crackiness();
        let was_hurt = self.default_hurt_server(world, source, amount);
        if was_hurt && self.crackiness() != previous_crackiness {
            self.play_sound(
                &sound_events::ENTITY_IRON_GOLEM_DAMAGE,
                SOUND_VOLUME,
                SOUND_PITCH,
            );
        }
        was_hurt
    }

    /// Vanilla `IronGolem.decreaseAirSupply`: the golem never runs out of air.
    fn decrease_air_supply(&self, current_supply: i32) -> i32 {
        current_supply
    }

    /// Vanilla `IronGolem.doPush`: an enemy other than a creeper it bumps into becomes the
    /// target one push in twenty.
    fn push_entities_in_order(&self, entities: &[SharedEntity]) {
        for entity in entities {
            if Self::is_enemy_to_fight(entity.as_ref())
                && rand::random_range(0..PUSH_TARGET_CHANCE) == 0
            {
                let _ = self.set_target(Some(entity));
            }
        }
        EntityPush::push_entities_in_order(self.as_entity_event_source(), entities);
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        self.tick_timers();
        if let Some(world) = self.level() {
            self.update_persistent_anger(&world, true);
        }
        result
    }
}

impl Mob for IronGolemEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        None
    }

    fn ambient_sound_interval(&self) -> i32 {
        GOLEM_AMBIENT_SOUND_INTERVAL
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    /// Vanilla `IronGolem.canAttack`: never a player when a player built it, never a creeper.
    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        if self.is_player_created() && target.entity_type() == &vanilla_entities::PLAYER {
            return false;
        }
        target.entity_type() != &vanilla_entities::CREEPER && self.mob_can_attack(target)
    }

    /// Vanilla `IronGolem.doHurtTarget`: a hit of half to one and a half times the attack
    /// damage that throws the target up.
    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        self.timers.lock().attack_animation_tick = ATTACK_ANIMATION_TICKS;
        self.broadcast_entity_event(EntityStatus::StartAttacking);
        let attack_damage = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::ATTACK_DAMAGE) as f32;
        let whole_attack_damage = attack_damage as i32;
        let damage = if whole_attack_damage > 0 {
            attack_damage / 2.0 + rand::random_range(0..whole_attack_damage) as f32
        } else {
            attack_damage
        };
        let damage_source =
            DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(entity));
        let hurt = target.hurt(world, &damage_source, damage);
        if hurt {
            let knockback_resistance = target
                .as_living_entity()
                .map_or(0.0, LivingEntity::knockback_resistance);
            let scale = (1.0 - knockback_resistance).max(0.0);
            target.set_velocity(target.velocity() + DVec3::new(0.0, ATTACK_KNOCK_UP * scale, 0.0));
            let context = EnchantmentPostAttackContext::new(target, &damage_source);
            enchantment_helper::do_post_attack_effects(world, target.as_ref(), &context);
        }
        self.play_sound(
            &sound_events::ENTITY_IRON_GOLEM_ATTACK,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
        hurt
    }

    /// Vanilla `IronGolem.mobInteract`: an iron ingot heals a hurt golem.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if !player
            .inventory
            .lock()
            .get_item_in_hand(hand)
            .is(&vanilla_items::IRON_INGOT)
        {
            return InteractionResult::Pass;
        }

        let health_before = self.get_health();
        self.heal(IRON_INGOT_HEAL_AMOUNT);
        #[expect(
            clippy::float_cmp,
            reason = "vanilla checks whether the heal changed anything"
        )]
        if self.get_health() == health_before {
            return InteractionResult::Pass;
        }

        let pitch =
            SOUND_PITCH + (rand::random::<f32>() - rand::random::<f32>()) * REPAIR_PITCH_SPREAD;
        self.play_sound(&sound_events::ENTITY_IRON_GOLEM_REPAIR, SOUND_VOLUME, pitch);
        let has_infinite_materials = player.has_infinite_materials();
        player
            .inventory
            .lock()
            .mutate_item_in_hand(hand, |stack| stack.consume_one(has_infinite_materials));
        InteractionResult::Success
    }

    // TODO: Override `check_spawn_obstruction` as vanilla `IronGolem.checkSpawnObstruction`
    // does: a floor the golem can stand on and valid empty spawn blocks above it
    // (`BlockState.entityCanStandOn`, `NaturalSpawner.isValidEmptySpawnBlock`), once Steel
    // has those; spawners use the default mob obstruction check until then.
}

impl NeutralMob for IronGolemEntity {
    fn persistent_anger(&self) -> &SyncMutex<PersistentAnger> {
        &self.persistent_anger
    }

    fn start_persistent_anger_timer(&self) {
        let ticks_per_second = i64::from(TICKS_PER_SECOND);
        self.set_time_to_remain_angry(rand::random_range(
            PERSISTENT_ANGER_SECONDS_MIN * ticks_per_second
                ..=PERSISTENT_ANGER_SECONDS_MAX * ticks_per_second,
        ));
    }
}

impl PathfinderMob for IronGolemEntity {}
