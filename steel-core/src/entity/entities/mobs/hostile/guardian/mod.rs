//! Vanilla `Guardian` and `ElderGuardian`: ocean monument fish that charge a laser at
//! players, squid and axolotls, and prick whoever hits them while they rest.
//!
//! The tail and spike animations, the flop sound, the bubbles and the beam are
//! client-side in vanilla, so the server only keeps the synced `moving` and attack
//! target values they read.

mod elder_guardian;
mod glue;
mod goals;
#[cfg(test)]
mod tests;

pub use elder_guardian::ElderGuardianEntity;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_math::{DEG_TO_RAD, DEGREE_90, DEGREE_360, lerp, trig};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::GuardianEntityData;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{sound_events, vanilla_attributes, vanilla_damage_types};
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random as _;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, Downcast as _, DowncastType, DowncastTypeKey};

use self::glue::guardian_entity;
use self::goals::{GuardianAttackGoal, GuardianMoveHomeGoal, GuardianStrollGoal};
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::goal::{
    LookAtPlayerGoal, NearestAttackableTargetGoal, RandomLookAroundGoal,
};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::AxolotlEntity;
use crate::entity::mob::{control_degrees, rotlerp};
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, LivingEntity, LivingEntityBase, Mob as _, MobBase, Monster,
    MoverType, PathfinderMob, SharedEntity, SpawnRule,
};
use crate::physics::MoveResult;
use crate::world::{LevelReader, World};

/// Vanilla `Guardian.ATTACK_TIME`: ticks a guardian's laser charges.
const ATTACK_DURATION: i32 = 80;
const STROLL_INTERVAL: i32 = 80;
const XP_REWARD: i32 = 10;
const AMBIENT_SOUND_INTERVAL: i32 = 160;
const MAX_HEAD_X_ROT: f32 = 180.0;
/// In water a guardian never runs out of air.
const FULL_AIR_SUPPLY: i32 = 300;
/// A stranded guardian flops: a random sideways push this strong and a hop.
const FLOP_HORIZONTAL: f32 = 0.4;
const FLOP_VERTICAL: f64 = 0.5;
const THORNS_DAMAGE: f32 = 2.0;
/// Vanilla `moveRelative(0.1F, input)` while swimming.
const SWIM_SPEED: f32 = 0.1;
const WATER_DRAG: f64 = 0.9;
/// An idle guardian sinks this much a tick.
const IDLE_SINK_SPEED: f64 = 0.005;
/// Squared distance a target must keep for a guardian to aim at it.
const MIN_TARGET_DISTANCE_SQR: f64 = 9.0;
const TARGET_INTERVAL: i32 = 10;
/// The walk target value of water, before its light-level cost.
const WATER_WALK_TARGET_VALUE: f32 = 10.0;
/// A guardian spawns under open sky only one time in this many.
const OPEN_SKY_SPAWN_ROLL: i32 = 20;

const PLAYER_LOOK_DISTANCE: f64 = 8.0;
const GUARDIAN_LOOK_DISTANCE: f64 = 12.0;
const GUARDIAN_LOOK_CHANCE: f32 = 0.01;

/// The move control's turn speed, in degrees a tick.
const MOVE_TURN_SPEED: f32 = 90.0;
/// The move control eases speed and gaze towards their targets by this much a tick.
const MOVE_EASING: f32 = 0.125;
/// The swim wobble: a sideways push from `sin(phase * 0.5)` and a vertical one from
/// `sin(phase * 0.75)`, both this strong.
const WOBBLE_STRENGTH: f64 = 0.05;
const WOBBLE_HORIZONTAL_RATE: f64 = 0.5;
const WOBBLE_VERTICAL_RATE: f64 = 0.75;
const WOBBLE_VERTICAL_SCALE: f64 = 0.25;
const VERTICAL_SPEED_SCALE: f64 = 0.1;
/// The swimming gaze leads the guardian by this many blocks.
const MOVE_LOOK_AHEAD: f64 = 2.0;
const MOVE_LOOK_Y_MAX_ROT_SPEED: f32 = 10.0;
const MOVE_LOOK_X_MAX_ROT_ANGLE: f32 = 40.0;

/// The sounds a guardian makes in water and on land.
pub(crate) struct GuardianSounds {
    ambient: SoundEventRef,
    ambient_land: SoundEventRef,
    hurt: SoundEventRef,
    hurt_land: SoundEventRef,
    death: SoundEventRef,
    death_land: SoundEventRef,
}

const GUARDIAN_SOUNDS: GuardianSounds = GuardianSounds {
    ambient: &sound_events::ENTITY_GUARDIAN_AMBIENT,
    ambient_land: &sound_events::ENTITY_GUARDIAN_AMBIENT_LAND,
    hurt: &sound_events::ENTITY_GUARDIAN_HURT,
    hurt_land: &sound_events::ENTITY_GUARDIAN_HURT_LAND,
    death: &sound_events::ENTITY_GUARDIAN_DEATH,
    death_land: &sound_events::ENTITY_GUARDIAN_DEATH_LAND,
};

/// What the guardian goals and shared behavior need from either guardian.
pub(crate) trait Guardian: Monster + PathfinderMob {
    /// Vanilla `getAttackDuration`: ticks the laser charges before it fires.
    fn attack_duration(&self) -> i32;

    fn is_elder(&self) -> bool;

    fn sounds(&self) -> &'static GuardianSounds;

    /// Vanilla `isMoving`, synced for the tail and spike animations.
    fn is_moving(&self) -> bool;

    fn set_moving(&self, moving: bool);

    /// The synced id of the entity the beam is locked on, `0` for none.
    fn active_attack_target(&self) -> i32;

    fn set_active_attack_target(&self, entity_id: i32);

    fn has_active_attack_target(&self) -> bool {
        self.active_attack_target() != 0
    }

    /// Vanilla `randomStrollGoal.trigger()`: the stroll goal starts on its next check.
    fn trigger_stroll(&self);

    /// Takes a pending [`Self::trigger_stroll`].
    fn take_stroll_trigger(&self) -> bool;

    /// The guardian part of vanilla `Guardian.aiStep`: breathes in water, flops on land
    /// and faces where it looks while lasering.
    fn guardian_ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        if LivingEntity::is_alive(self) {
            if self.is_in_water() {
                self.set_air_supply(FULL_AIR_SUPPLY);
            } else if self.on_ground() {
                let push_x = (rand::random::<f32>() * 2.0 - 1.0) * FLOP_HORIZONTAL;
                let push_z = (rand::random::<f32>() * 2.0 - 1.0) * FLOP_HORIZONTAL;
                self.set_velocity(
                    self.velocity()
                        + DVec3::new(f64::from(push_x), FLOP_VERTICAL, f64::from(push_z)),
                );
                self.base().set_y_rot(rand::random::<f32>() * DEGREE_360);
                self.set_on_ground(false);
                self.mark_velocity_sync();
            }
            if self.has_active_attack_target() {
                self.base().set_y_rot(self.y_head_rot());
            }
        }
        Monster::monster_ai_step(self, entity)
    }

    /// Vanilla `Guardian.hurtServer`: a resting guardian pricks living attackers, and any
    /// hit sends it strolling.
    fn guardian_hurt_server(&self, world: &World, source: &DamageSource, damage: f32) -> bool {
        if !self.is_moving()
            && !source.is(&DamageTypeTag::AVOIDS_GUARDIAN_THORNS)
            && source.damage_type != &vanilla_damage_types::THORNS
            && let Some(cause) = source.direct_entity()
            && let Some(living) = cause.as_living_entity()
            && let Some(guardian) = world.get_entity_by_id(self.id())
        {
            let thorns = DamageSource::direct(&vanilla_damage_types::THORNS, guardian);
            let _ = living.hurt_server(world, &thorns, THORNS_DAMAGE);
        }
        self.trigger_stroll();
        self.default_hurt_server(world, source, damage)
    }

    /// Vanilla `Guardian.travelInWater`: swims without gravity, sinking slowly when idle.
    fn guardian_travel_in_water(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        self.move_relative(SWIM_SPEED, input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * WATER_DRAG);
        if !self.is_moving() && self.target().is_none() {
            self.set_velocity(self.velocity() - DVec3::new(0.0, IDLE_SINK_SPEED, 0.0));
        }
        result
    }

    /// Vanilla `Guardian.GuardianMoveControl.tick`: swims straight at the wanted position
    /// with a wobble, easing its speed and gaze.
    fn tick_guardian_move_control(&self) {
        let move_control = self.mob_base().controls().lock().move_control;
        let navigating = !self.mob_base().navigation().lock().is_done();
        if move_control.operation() != MoveControlOperation::MoveTo || !navigating {
            self.set_mob_speed(0.0);
            self.set_moving(false);
            return;
        }

        let position = self.position();
        let delta = move_control.wanted_position() - position;
        let length = delta.length();
        let direction = delta / length;
        let y_rot_d = control_degrees(trig::atan2(delta.z, delta.x)) - DEGREE_90;
        let y_rot = rotlerp(self.rotation().0, y_rot_d, MOVE_TURN_SPEED);
        self.base().set_y_rot(y_rot);
        self.set_y_body_rot(y_rot);

        let movement_speed = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        let target_speed = (move_control.speed_modifier() * movement_speed) as f32;
        let new_speed = lerp(MOVE_EASING, self.get_speed(), target_speed);
        self.set_mob_speed(new_speed);

        let phase = f64::from(self.tick_count().wrapping_add(self.id()));
        let push = (phase * WOBBLE_HORIZONTAL_RATE).sin() * WOBBLE_STRENGTH;
        let yaw = f64::from(y_rot * DEG_TO_RAD);
        let (sin, cos) = yaw.sin_cos();
        let y_push = (phase * WOBBLE_VERTICAL_RATE).sin() * WOBBLE_STRENGTH;
        self.set_velocity(
            self.velocity()
                + DVec3::new(
                    push * cos,
                    y_push * (sin + cos) * WOBBLE_VERTICAL_SCALE
                        + f64::from(new_speed) * direction.y * VERTICAL_SPEED_SCALE,
                    push * sin,
                ),
        );

        let new_look = DVec3::new(
            position.x + direction.x * MOVE_LOOK_AHEAD,
            self.get_eye_y() + direction.y / length,
            position.z + direction.z * MOVE_LOOK_AHEAD,
        );
        {
            let mut controls = self.mob_base().controls().lock();
            let look_control = &mut controls.look_control;
            let old_look = if look_control.is_looking_at_target() {
                look_control.wanted_position()
            } else {
                new_look
            };
            let easing = f64::from(MOVE_EASING);
            look_control.set_look_at(
                DVec3::new(
                    lerp(easing, old_look.x, new_look.x),
                    lerp(easing, old_look.y, new_look.y),
                    lerp(easing, old_look.z, new_look.z),
                ),
                MOVE_LOOK_Y_MAX_ROT_SPEED,
                MOVE_LOOK_X_MAX_ROT_ANGLE,
            );
        }
        self.set_moving(true);
    }
}

/// `mob` as a guardian of either kind.
pub(super) fn guardian_of(mob: &dyn PathfinderMob) -> Option<&dyn Guardian> {
    if let Some(guardian) = mob.downcast_ref::<GuardianEntity>() {
        return Some(guardian);
    }
    mob.downcast_ref::<ElderGuardianEntity>()
        .map(|elder| elder as &dyn Guardian)
}

fn is_water(level: &(impl LevelReader + ?Sized), pos: BlockPos) -> bool {
    level
        .get_block_state(pos)
        .get_fluid_state()
        .fluid_id
        .has_tag(&FluidTag::WATER)
}

/// Vanilla `Guardian.registerGoals`, with the stroll goal checking every
/// `stroll_interval` ticks.
fn register_guardian_goals(mob_base: &MobBase, stroll_interval: i32) {
    {
        let mut goals = mob_base.goal_selector().lock();
        goals.add_goal(4, GuardianAttackGoal::new());
        goals.add_goal(5, GuardianMoveHomeGoal::new());
        goals.add_goal(7, GuardianStrollGoal::new(stroll_interval));
        goals.add_goal(8, LookAtPlayerGoal::new(PLAYER_LOOK_DISTANCE));
        goals.add_goal(
            8,
            LookAtPlayerGoal::new_for_living_entities(
                GUARDIAN_LOOK_DISTANCE,
                GUARDIAN_LOOK_CHANCE,
                |entity, _| GuardianEntity::is_guardian(entity),
            ),
        );
        goals.add_goal(9, RandomLookAroundGoal::new());
    }
    mob_base.target_selector().lock().add_goal(
        1,
        NearestAttackableTargetGoal::new_with_targeter_selector(
            TARGET_INTERVAL,
            true,
            false,
            |target, _, guardian| {
                guardian.is_some_and(|guardian| GuardianEntity::is_attack_target(target, guardian))
            },
        ),
    );
}

/// The `Guardian` construction both guardians share: a water-bound swimmer.
fn new_guardian_mob_base(stroll_interval: i32) -> MobBase {
    let mob_base = MobBase::new();
    mob_base
        .navigation()
        .lock()
        .set_navigation_type(NavigationType::WaterBound);
    mob_base
        .pathfinding_malus()
        .lock()
        .set(PathType::Water, 0.0);
    register_guardian_goals(&mob_base, stroll_interval);
    mob_base
}

/// Vanilla `Guardian`.
#[entity_behavior(class = "Guardian", spawn_rule)]
pub struct GuardianEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<GuardianEntityData>,
    stroll_triggered: AtomicBool,
}

// SAFETY: The owner-scoped type key uniquely identifies GuardianEntity.
unsafe impl DowncastType for GuardianEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/guardian");
}

impl GuardianEntity {
    /// Vanilla `Guardian.checkGuardianSpawnRules`: deep or roofed water, outside peaceful.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, spawn_reason, pos, random| {
        (random.next_i32_bounded(OPEN_SKY_SPAWN_ROLL) == 0
            || !level.can_see_sky_from_below_water(pos))
            && level.difficulty() != Difficulty::Peaceful
            && (spawn_reason.is_spawner() || is_water(level, pos))
            && is_water(level, pos.below())
    };

    /// Creates a new guardian.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved guardian.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mut entity_data = GuardianEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let guardian = Self {
            base,
            entity_type,
            living_base,
            mob_base: new_guardian_mob_base(STROLL_INTERVAL),
            entity_data: SyncMutex::new(entity_data),
            stroll_triggered: AtomicBool::new(false),
        };
        guardian.set_xp_reward(XP_REWARD);
        guardian
    }

    /// Whether `entity` is a guardian of either kind (vanilla `instanceof Guardian`).
    pub(crate) fn is_guardian(entity: &dyn LivingEntity) -> bool {
        entity.downcast_ref::<Self>().is_some()
            || entity.downcast_ref::<ElderGuardianEntity>().is_some()
    }

    /// Vanilla `Guardian.GuardianAttackSelector`: players, squid and axolotls more than
    /// three blocks from `guardian`.
    pub(crate) fn is_attack_target(target: &dyn LivingEntity, guardian: &dyn LivingEntity) -> bool {
        (target.as_player().is_some()
            || target.as_squid().is_some()
            || target.downcast_ref::<AxolotlEntity>().is_some())
            && target.position().distance_squared(guardian.position()) > MIN_TARGET_DISTANCE_SQR
    }
}

guardian_entity! {
    GuardianEntity;
    guardian {
        fn attack_duration(&self) -> i32 {
            ATTACK_DURATION
        }

        fn is_elder(&self) -> bool {
            false
        }

        fn sounds(&self) -> &'static GuardianSounds {
            &GUARDIAN_SOUNDS
        }
    }
    mob {}
}
