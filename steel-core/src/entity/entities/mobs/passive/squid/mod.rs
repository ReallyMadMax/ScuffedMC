//! Vanilla `Squid` and its glowing kin, `GlowSquid`.

mod glow_squid;
#[cfg(test)]
mod tests;

use std::{
    f64::consts::{PI, TAU},
    sync::{Arc, Weak},
};

pub use glow_squid::GlowSquidEntity;

use glam::DVec3;
use simdnbt::{borrow, owned};
use steel_macros::entity_behavior;
use steel_math::trig;
use steel_math::{RAD_TO_DEG_F64, angle::DEGREE_90, vector};
use steel_registry::{
    entity_data::{EntityPose, ParticleData},
    entity_type::{EntityAttachments, EntityDimensions, EntityTypeRef},
    particle_type::ParticleTypeRef,
    sound_event::SoundEventRef,
    sound_events, vanilla_attributes,
    vanilla_entity_data::SquidEntityData,
    vanilla_mob_effects::LEVITATION,
    vanilla_particle_types,
};
use steel_utils::{
    DowncastType, DowncastTypeKey, entity_events, locks::SyncMutex, types::InteractionHand,
};

use crate::entity::{AgeableWaterCreature, SpawnRule, check_surface_water_spawn};
use crate::world::ServerLevelAccessor;
use crate::{
    behavior::InteractionResult,
    entity::{
        AgeableMob, AgeableMobBase, Entity, EntityBase, EntityBaseLoad, EntitySyncedData,
        LivingEntity, LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity,
        ai::goal::SquidRandomMovementGoal,
    },
    physics::{MoveResult, MoverType},
    world::{DifficultyInstance, World},
};
use crate::{
    entity::{
        EntityMovementEmission, EntitySpawnReason, SpawnGroupData,
        ai::{goal::SquidFleeGoal, path::PathType},
        damage::DamageSource,
        water_creature_experience_reward,
    },
    player::Player,
};

const SQUID_DEFAULT_HEALTH: f64 = 10.0;

const SQUID_BABY_WIDTH: f32 = 0.5;
const SQUID_BABY_HEIGHT: f32 = 0.5;
const SQUID_BABY_EYE_HEIGHT: f32 = 0.37;

const SQUID_BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    SQUID_BABY_WIDTH,
    SQUID_BABY_HEIGHT,
    SQUID_BABY_EYE_HEIGHT,
    EntityAttachments::fallback(),
);

const SQUID_AIR_DRAG: f32 = 0.98;
const SQUID_GRAVITY: f64 = 0.08;
const SQUID_SOUND_VOLUME: f32 = 0.4;
const INK_PARTICLE_COUNT: u32 = 30;
const ADULT_POSITION_SCALE: f32 = 0.3;
const BABY_POSITION_SCALE: f32 = 0.1;
/// Const version of Vanilla `AgeableWaterCreature.getAmbientSoundInterval` function.
const SQUID_AMBIENT_SOUND_INTERVAL: i32 = 120;

const SQUID_MOVEMENT_THRESHOLD: f64 = 1.0e-5;
/// Vanilla `Squid.aiStep`: past this share of a tentacle stroke, the squid pushes off.
const SQUID_TENTACLE_SCALE_MOVEMENT_THRESHOLD: f32 = 0.75;
/// Vanilla `Squid.aiStep`: a squid picks a new tentacle speed once in this many strokes.
const TENTACLE_SPEED_CHANGE_ODDS: i32 = 10;

/// Runtime state every squid has.
pub struct SquidBase {
    state: SyncMutex<SquidState>,
}

struct SquidState {
    x_body_rot: f32,
    // Required for inking on fleeing.
    x_body_rot_old: f32,
    movement_vector: DVec3,
    tentacle_speed: f32,
    tentacle_movement: f32,
}

impl SquidBase {
    /// Fresh squid state with a random tentacle speed.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SyncMutex::new(SquidState {
                x_body_rot: 0.0,
                x_body_rot_old: 0.0,
                movement_vector: DVec3::ZERO,
                tentacle_speed: Self::random_tentacle_speed(),
                tentacle_movement: 0.0,
            }),
        }
    }

    /// Vanilla `1.0F / (random.nextFloat() + 1.0F) * 0.2F`.
    fn random_tentacle_speed() -> f32 {
        1.0 / (rand::random::<f32>() + 1.0) * 0.2
    }

    /// The living and mob state a new squid starts with, goals included.
    fn new_living_and_mob_base(entity_type: EntityTypeRef) -> (LivingEntityBase, MobBase) {
        let living_base = LivingEntityBase::new(entity_type);
        living_base
            .attributes()
            .lock()
            .set_base_value(vanilla_attributes::MAX_HEALTH, SQUID_DEFAULT_HEALTH);

        let mob_base = MobBase::new();
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Water, 0.0);
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(0, SquidRandomMovementGoal::new());
            goal_selector.add_goal(1, SquidFleeGoal::new());
        }
        (living_base, mob_base)
    }
}

impl Default for SquidBase {
    fn default() -> Self {
        Self::new()
    }
}

/// A squid (vanilla `Squid`), which glow squids extend.
///
/// Concrete squids delegate their hooks to the provided `squid` methods here.
pub trait Squid: AgeableWaterCreature {
    /// Returns the shared squid state.
    fn squid_base(&self) -> &SquidBase;

    /// The particle the squid's ink cloud is made of.
    fn ink_particle(&self) -> ParticleTypeRef {
        &vanilla_particle_types::SQUID_INK
    }

    /// The sound of squirting ink.
    fn squirt_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_SQUID_SQUIRT
    }

    /// Checks if the squid has a movement vector.
    fn has_movement_vector(&self) -> bool {
        self.squid_base()
            .state
            .lock()
            .movement_vector
            .length_squared()
            > SQUID_MOVEMENT_THRESHOLD
    }

    /// Sets the squid's movement vector
    fn set_movement_vector(&self, new_vec: DVec3) {
        self.squid_base().state.lock().movement_vector = new_vec;
    }

    /// Returns the squid's movement vector
    fn movement_vector(&self) -> DVec3 {
        self.squid_base().state.lock().movement_vector
    }

    /// Vanilla `Squid.rotateVector`, squid-local space into world space.
    fn rotate_vector(&self, vector: DVec3) -> DVec3 {
        let x_rot = self.squid_base().state.lock().x_body_rot_old.to_radians();
        let y_rot = -self.living_rotation_state().y_body_rot_o().to_radians();

        vector::y_rot(vector::x_rot(vector, x_rot), y_rot)
    }

    /// Vanilla `Squid.spawnInk`.
    fn spawn_ink(&self) {
        let Some(world) = self.level() else {
            return;
        };

        self.make_sound(Some(self.squirt_sound()));

        let position = self.position() + self.rotate_vector(DVec3::new(0.0, -1.0, 0.0));
        let particle_position = position + DVec3::new(0.0, 0.5, 0.0);
        let particle = ParticleData::simple(self.ink_particle());
        let position_scale = if AgeableMob::is_baby(self) {
            BABY_POSITION_SCALE
        } else {
            ADULT_POSITION_SCALE
        };

        for _ in 0..INK_PARTICLE_COUNT {
            let direction = self.rotate_vector(DVec3::new(
                rand::random_range(-0.3..0.3),
                -1.0,
                rand::random_range(-0.3..0.3),
            ));
            let offset = direction * f64::from(position_scale + rand::random::<f32>() * 2.0_f32);
            world.send_particles(particle.clone(), particle_position, 0, offset, 0.1);
        }
    }

    /// Vanilla `Squid.hurtServer`: a squid hurt by a mob inks; only that counts as hurt.
    fn hurt_squid(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let hurt = LivingEntity::hurt_server(self, world, source, amount);
        if hurt && self.last_hurt_by_mob().is_some() {
            self.spawn_ink();
            return true;
        }
        false
    }

    /// Vanilla `Squid.aiStep`.
    fn ai_step_squid(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);

        self.advance_body_rotation();
        self.tick_squid_movement();
        self.update_squid_rotation();

        AgeableMob::tick_ageable_mob(self);
        result
    }

    /// The tentacle strokes that push the squid along in water, and the fall out of it.
    fn tick_squid_movement(&self) {
        let (tentacle_movement, movement_vector, animation_sync) = {
            let mut state = self.squid_base().state.lock();

            state.tentacle_movement += state.tentacle_speed;

            let animation_sync = f64::from(state.tentacle_movement) > TAU;

            if animation_sync {
                state.tentacle_movement -= TAU as f32;

                if rand::random_range(0..TENTACLE_SPEED_CHANGE_ODDS) == 0 {
                    state.tentacle_speed = SquidBase::random_tentacle_speed();
                }
            }

            (
                state.tentacle_movement,
                state.movement_vector,
                animation_sync,
            )
        };

        if animation_sync {
            self.broadcast_entity_event(entity_events::EntityStatus::SquidAnimSynch);
        }

        if self.is_in_water() {
            if tentacle_movement < PI as f32 {
                let tentacle_scale = tentacle_movement / PI as f32;

                if tentacle_scale > SQUID_TENTACLE_SCALE_MOVEMENT_THRESHOLD {
                    self.set_velocity(movement_vector);
                }
            } else {
                self.set_velocity(self.velocity() * 0.9);
            }
            return;
        }

        let velocity = self.velocity();
        let y = self
            .mob_effect(LEVITATION)
            .map_or(velocity.y - self.get_gravity(), |effect| {
                0.05 * f64::from(effect.amplifier() + 1)
            });

        if let Some(living_entity) = self.as_living_entity() {
            self.set_velocity(DVec3::new(
                0.0,
                // TODO: depending on how `LivingEntity.air_travel_vertical_friction` implements `FlyingAnimal`'s
                // different base friction value, the input value may change here (e.g. replace with
                // a const value added to `LivingEntity`).
                y * f64::from(living_entity.air_travel_vertical_friction(SQUID_AIR_DRAG)),
                0.0,
            ));
        }
    }

    /// Copies the body pitch to vanilla `xBodyRotO`, which
    /// [`Self::rotate_vector`] reads. `yBodyRotO` is advanced by the base tick.
    fn advance_body_rotation(&self) {
        let mut state = self.squid_base().state.lock();
        state.x_body_rot_old = state.x_body_rot;
    }

    /// Turns the squid's body along its movement.
    fn update_squid_rotation(&self) {
        let mut state = self.squid_base().state.lock();

        if self.is_in_water() {
            let movement = self.velocity();
            let horizontal = movement.x.hypot(movement.z);

            let y_body_rot = self.living_rotation_state().y_body_rot();
            let y_body_rot = y_body_rot
                + (-(trig::atan2(movement.x, movement.z) * RAD_TO_DEG_F64) as f32 - y_body_rot)
                    * 0.1;

            self.set_y_body_rot(y_body_rot);
            self.set_rotation((y_body_rot, self.rotation().1));
            state.x_body_rot += (-(trig::atan2(horizontal, movement.y) * RAD_TO_DEG_F64) as f32
                - state.x_body_rot)
                * 0.1;
        } else {
            state.x_body_rot += (-DEGREE_90 - state.x_body_rot) * 0.02;
        }
    }

    /// Vanilla `Squid.getDefaultDimensions`.
    fn squid_dimensions(&self) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if AgeableMob::is_baby(self) {
            SQUID_BABY_DIMENSIONS.scale(scale)
        } else if self.entity_type().fixed {
            self.entity_type().dimensions
        } else {
            self.entity_type().dimensions.scale(scale)
        }
    }

    /// Vanilla `Squid.travel`: squids drift on their own velocity.
    fn squid_travel(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity())
    }
}

#[entity_behavior(class = "Squid", spawn_rule)]
/// Vanilla Squid entity
pub struct SquidEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    squid_base: SquidBase,
    entity_data: SyncMutex<SquidEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `SquidEntity`.
unsafe impl DowncastType for SquidEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/squid");
}

impl SquidEntity {
    /// Vanilla `SpawnPlacements` predicate:
    /// `AgeableWaterCreature.checkSurfaceAgeableWaterCreatureSpawnRules`, water near the surface.
    pub(crate) const SPAWN_RULE: SpawnRule =
        |_entity_type, level, _spawn_reason, pos, _random| check_surface_water_spawn(level, pos);

    /// Creates a new Squid entity
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Recreates a squid from saved entity state
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (living_base, mob_base) = SquidBase::new_living_and_mob_base(entity_type);
        let mut entity_data = SquidEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            squid_base: SquidBase::new(),
            entity_data: SyncMutex::new(entity_data),
        }
    }
}

impl Entity for SquidEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn hurt(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        self.hurt_squid(world, source, amount)
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::Events
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        let air_supply = self.air_supply();
        Mob::base_tick_mob(self);
        self.handle_ageable_water_creature_air_supply(air_supply);
    }

    fn get_default_gravity(&self) -> f64 {
        SQUID_GRAVITY
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.squid_dimensions()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn save_additional(&self, nbt: &mut owned::NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
    }

    fn load_additional(&self, nbt: borrow::NbtCompound<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
    }
}

impl LivingEntity for SquidEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn sound_volume(&self) -> f32 {
        SQUID_SOUND_VOLUME
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        let clamped = health.clamp(0.0, max_health);
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    fn travel(&self, entity: &SharedEntity, _input: DVec3) -> Option<MoveResult> {
        self.squid_travel(entity)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.ai_step_squid(entity)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SQUID_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SQUID_DEATH)
    }

    fn base_experience_reward(&self) -> i32 {
        water_creature_experience_reward()
    }
}

impl AgeableMob for SquidEntity {
    fn ageable_base(&self) -> &AgeableMobBase {
        &self.ageable_base
    }

    fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().ageable_mob().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data
            .lock()
            .ageable_mob_mut()
            .age_locked
            .set(age_locked);
    }

    fn set_synced_baby(&self, baby: bool) {
        self.entity_data.lock().ageable_mob_mut().baby.set(baby);
    }
}

impl Mob for SquidEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    /// Vanilla `AgeableWaterCreature.checkSpawnObstruction`: water does not obstruct.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self)
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        AgeableMob::mob_interact_ageable(self, player, hand)
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SQUID_AMBIENT)
    }

    fn ambient_sound_interval(&self) -> i32 {
        SQUID_AMBIENT_SOUND_INTERVAL
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for SquidEntity {}

impl AgeableWaterCreature for SquidEntity {}

impl Squid for SquidEntity {
    fn squid_base(&self) -> &SquidBase {
        &self.squid_base
    }
}
