//! Vanilla `ShulkerBullet`: a slow homing shot that zig-zags along block axes and
//! makes whatever it hits float.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::particle_type::ParticleData;
use steel_registry::vanilla_entity_data::ShulkerBulletEntityData;
use steel_registry::{
    sound_events, vanilla_damage_types, vanilla_entities, vanilla_game_events, vanilla_mob_effects,
    vanilla_particle_types,
};
use steel_utils::axis::Axis;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, Direction, DowncastType, DowncastTypeKey};

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::projectile::rotate_towards_movement;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityEventSource as _, EntityReference, EntitySyncedData,
    MobEffectInstance, Projectile, ProjectileBase, ProjectileDeflection, ProjectileHit,
    RemovalReason, SharedEntity, next_entity_id,
};
use crate::world::game_event::GameEventContext;
use crate::world::{ClipHitResult, World};

/// Vanilla `SPEED`.
const SPEED: f64 = 0.15;
/// Vanilla `getDefaultGravity`: a bullet with nothing to chase falls.
const GRAVITY: f64 = 0.04;
/// Vanilla `onHitEntity`: the damage a bullet deals.
const BULLET_DAMAGE: f32 = 4.0;
/// Vanilla `new MobEffectInstance(MobEffects.LEVITATION, 200)`.
const LEVITATION_TICKS: i32 = 200;
/// Vanilla `tick`: the homing speed grows this much per tick...
const HOMING_ACCELERATION: f64 = 1.025;
/// ...capped at one block per tick on each axis...
const MAX_HOMING_SPEED: f64 = 1.0;
/// ...and the motion closes this fraction of the gap each tick.
const STEERING: f64 = 0.2;
/// Vanilla `rotateTowardsMovement(this, 0.5F)`.
const ROTATION_SPEED: f32 = 0.5;
/// Vanilla `selectNextMoveDirection`: a target this close is aimed at directly.
const DIRECT_AIM_DISTANCE: f64 = 2.0;
/// Vanilla `selectNextMoveDirection`: five tries to find a free random direction.
const RANDOM_DIRECTION_ATTEMPTS: i32 = 5;
/// Vanilla `flightSteps = 10 + random.nextInt(5) * 10`.
const FLIGHT_STEPS_BASE: i32 = 10;
const FLIGHT_STEP_CHOICES: i32 = 5;
const FLIGHT_STEP_SIZE: i32 = 10;
/// Vanilla `onHitBlock` explosion puff.
const HIT_PARTICLE_COUNT: i32 = 2;
/// Vanilla `hurtServer` crit puff.
const HURT_PARTICLE_COUNT: i32 = 15;
const PARTICLE_SPREAD: f64 = 0.2;

const TARGET_TAG: &str = "Target";
const DIR_TAG: &str = "Dir";
const STEPS_TAG: &str = "Steps";
const TXD_TAG: &str = "TXD";
const TYD_TAG: &str = "TYD";
const TZD_TAG: &str = "TZD";

/// Vanilla `ShulkerBullet` fields.
#[derive(Default)]
struct BulletState {
    final_target: Option<EntityReference>,
    current_move_direction: Option<Direction>,
    flight_steps: i32,
    target_delta: DVec3,
}

/// A shulker's bullet.
#[entity_behavior(class = "ShulkerBullet")]
pub struct ShulkerBulletEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<ShulkerBulletEntityData>,
    projectile_base: ProjectileBase,
    state: SyncMutex<BulletState>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `ShulkerBulletEntity`.
unsafe impl DowncastType for ShulkerBulletEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/shulker_bullet");
}

impl ShulkerBulletEntity {
    /// Creates an untargeted bullet.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved bullet.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let bullet = Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(ShulkerBulletEntityData::new()),
            projectile_base: ProjectileBase::new(),
            state: SyncMutex::new(BulletState::default()),
        };
        bullet.set_no_physics(true);
        bullet
    }

    /// Vanilla `ShulkerBullet(level, owner, target, invalidStartAxis)`: a bullet from the
    /// middle of `owner`, first heading off any axis but `avoid_axis`.
    #[must_use]
    pub fn from_shooter(
        world: &Arc<World>,
        owner: &SharedEntity,
        target: &SharedEntity,
        avoid_axis: Option<Axis>,
    ) -> Self {
        let bullet = Self::new(
            &vanilla_entities::SHULKER_BULLET,
            next_entity_id(),
            owner.bounding_box().center(),
            Arc::downgrade(world),
        );
        bullet.set_owner_entity(Some(owner));
        {
            let mut state = bullet.state.lock();
            state.final_target = Some(EntityReference::from_entity(target));
            state.current_move_direction = Some(Direction::Up);
        }
        bullet.select_next_move_direction(world, avoid_axis, Some(target));
        bullet
    }

    /// The axis direction the bullet is flying along.
    #[must_use]
    pub fn move_direction(&self) -> Option<Direction> {
        self.state.lock().current_move_direction
    }

    /// Vanilla `selectNextMoveDirection`: steps one block along a free axis toward the
    /// target, or straight at it once within two blocks.
    fn select_next_move_direction(
        &self,
        world: &World,
        avoid_axis: Option<Axis>,
        target: Option<&SharedEntity>,
    ) {
        let (target_pos, y_offset) = target.map_or_else(
            || (self.block_position().below(), 0.5),
            |target| {
                let y_offset = f64::from(target.base().dimensions().height) * 0.5;
                let position = target.position();
                (
                    BlockPos::containing(position.x, position.y + y_offset, position.z),
                    y_offset,
                )
            },
        );
        let position = self.position();
        let mut aim = DVec3::new(
            f64::from(target_pos.x()) + 0.5,
            f64::from(target_pos.y()) + y_offset,
            f64::from(target_pos.z()) + 0.5,
        );
        let mut selection = None;
        if !target_pos.closer_to_center_than(position, DIRECT_AIM_DISTANCE) {
            let current = self.block_position();
            let is_empty = |pos: BlockPos| world.get_block_state(pos).is_air();
            let mut options = Vec::new();
            let mut consider =
                |axis: Axis, from: i32, to: i32, toward: Direction, away: Direction| {
                    if avoid_axis == Some(axis) {
                        return;
                    }
                    if from < to && is_empty(toward.relative(current)) {
                        options.push(toward);
                    } else if from > to && is_empty(away.relative(current)) {
                        options.push(away);
                    }
                };
            consider(
                Axis::X,
                current.x(),
                target_pos.x(),
                Direction::East,
                Direction::West,
            );
            consider(
                Axis::Y,
                current.y(),
                target_pos.y(),
                Direction::Up,
                Direction::Down,
            );
            consider(
                Axis::Z,
                current.z(),
                target_pos.z(),
                Direction::South,
                Direction::North,
            );

            let mut chosen = Direction::random();
            if options.is_empty() {
                let mut attempts = RANDOM_DIRECTION_ATTEMPTS;
                while !is_empty(chosen.relative(current)) && attempts > 0 {
                    chosen = Direction::random();
                    attempts -= 1;
                }
            } else {
                chosen = options[rand::random_range(0..options.len())];
            }
            aim = position + chosen.offset_vec().as_dvec3();
            selection = Some(chosen);
        }

        let delta = aim - position;
        let distance = delta.length();
        let target_delta = if distance == 0.0 {
            DVec3::ZERO
        } else {
            delta / distance * SPEED
        };
        let mut state = self.state.lock();
        state.current_move_direction = selection;
        state.target_delta = target_delta;
        state.flight_steps =
            FLIGHT_STEPS_BASE + rand::random_range(0..FLIGHT_STEP_CHOICES) * FLIGHT_STEP_SIZE;
        drop(state);
        self.mark_velocity_sync();
    }

    /// Vanilla `tick`'s homing: speeds up toward the chosen step, or falls without a
    /// target.
    fn steer(&self, final_target: Option<&SharedEntity>) {
        let chasing = final_target.is_some_and(|target| {
            target.is_alive() && !(target.as_player().is_some() && target.is_spectator())
        });
        if !chasing {
            self.apply_gravity();
            return;
        }
        let target_delta = {
            let mut state = self.state.lock();
            state.target_delta = (state.target_delta * HOMING_ACCELERATION).clamp(
                DVec3::splat(-MAX_HOMING_SPEED),
                DVec3::splat(MAX_HOMING_SPEED),
            );
            state.target_delta
        };
        let movement = self.velocity();
        self.set_velocity(movement + (target_delta - movement) * STEERING);
    }

    /// Vanilla `tick`'s course correction: a new step when the flight runs out, the way
    /// ahead is solid, or the bullet lines up with the target on its axis.
    fn correct_course(&self, world: &World, final_target: &SharedEntity) {
        let (steps_ran_out, direction) = {
            let mut state = self.state.lock();
            let mut ran_out = false;
            if state.flight_steps > 0 {
                state.flight_steps -= 1;
                ran_out = state.flight_steps == 0;
            }
            (ran_out, state.current_move_direction)
        };
        if steps_ran_out {
            self.select_next_move_direction(
                world,
                direction.map(Direction::axis),
                Some(final_target),
            );
        }
        let Some(direction) = self.move_direction() else {
            return;
        };
        let current = self.block_position();
        let axis = direction.axis();
        if world.loaded_and_entity_can_stand_on_face(
            direction.relative(current),
            self,
            Direction::Up,
        ) {
            self.select_next_move_direction(world, Some(axis), Some(final_target));
            return;
        }
        let target_pos = final_target.block_position();
        let lined_up = match axis {
            Axis::X => current.x() == target_pos.x(),
            Axis::Y => current.y() == target_pos.y(),
            Axis::Z => current.z() == target_pos.z(),
        };
        if lined_up {
            self.select_next_move_direction(world, Some(axis), Some(final_target));
        }
    }

    /// Vanilla `destroy`.
    fn destroy(&self) {
        self.set_removed(RemovalReason::Discarded);
        if let Some(world) = self.level() {
            world.game_event_at(
                &vanilla_game_events::ENTITY_DAMAGE,
                self.position(),
                &GameEventContext::new(Some(self.as_entity_event_source()), None),
            );
        }
    }
}

impl Entity for ShulkerBulletEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `ShulkerBullet.tick`.
    fn tick(self: Arc<Self>) {
        self.set_old_position_to_current();
        self.base().set_old_rotation_to_current();
        self.projectile_base_tick();
        if self.is_removed() {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let final_target = {
            let reference = self.state.lock().final_target.clone();
            reference.and_then(|reference| reference.get_entity(&world))
        };
        if final_target.is_none() {
            self.state.lock().final_target = None;
        }
        self.steer(final_target.as_ref());
        let hit = self.get_hit_result_on_move_vector();

        let movement = self.velocity();
        if let Err(error) = self.try_set_position(self.position() + movement) {
            log::debug!("failed to advance shulker bullet {}: {error}", self.id());
            self.set_removed(RemovalReason::Discarded);
            return;
        }
        if !self.is_removed() {
            self.apply_effects_from_blocks();
        }
        if let Some(hit) = hit
            && self.is_alive()
        {
            Arc::clone(&self).hit_target_or_deflect_self(&hit);
        }
        rotate_towards_movement(self.as_ref(), ROTATION_SPEED);
        if let Some(final_target) = &final_target {
            self.correct_course(&world, final_target);
        }
    }

    /// Vanilla `checkDespawn`: bullets vanish in peaceful.
    fn check_despawn(&self) {
        if self
            .level()
            .is_some_and(|world| world.difficulty() == Difficulty::Peaceful)
        {
            self.set_removed(RemovalReason::Discarded);
        }
    }

    fn get_default_gravity(&self) -> f64 {
        GRAVITY
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Hostile
    }

    fn is_on_fire(&self) -> bool {
        false
    }

    fn is_pickable(&self) -> bool {
        true
    }

    fn spawn_data(&self) -> i32 {
        self.get_owner().map_or(0, |owner| owner.id())
    }

    fn restore_owner_reference(&self, owner: &SharedEntity) {
        self.cache_owner_entity(owner);
    }

    fn projectile_owner_uuid(&self) -> Option<uuid::Uuid> {
        self.owner_uuid()
    }

    fn projectile_owner(&self) -> Option<SharedEntity> {
        self.get_owner()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_projectile(nbt);
        let state = self.state.lock();
        if let Some(target) = &state.final_target {
            target.store(nbt, TARGET_TAG);
        }
        if let Some(direction) = state.current_move_direction {
            nbt.insert(DIR_TAG, direction.get_3d_data_value() as i8);
        }
        nbt.insert(STEPS_TAG, state.flight_steps);
        nbt.insert(TXD_TAG, state.target_delta.x);
        nbt.insert(TYD_TAG, state.target_delta.y);
        nbt.insert(TZD_TAG, state.target_delta.z);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_projectile(nbt);
        let mut state = self.state.lock();
        state.flight_steps = nbt.int_value(STEPS_TAG).unwrap_or(0);
        state.target_delta = DVec3::new(
            nbt.double_value(TXD_TAG).unwrap_or(0.0),
            nbt.double_value(TYD_TAG).unwrap_or(0.0),
            nbt.double_value(TZD_TAG).unwrap_or(0.0),
        );
        state.current_move_direction = nbt
            .byte_value(DIR_TAG)
            .map(|direction| Direction::from_3d_data_value(i32::from(direction)));
        state.final_target = EntityReference::read(&nbt, TARGET_TAG);
    }
}

impl Projectile for ShulkerBulletEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    /// Vanilla `hurtServer`: any hit pops the bullet.
    fn hurt(&self, world: &World, _source: &DamageSource, _amount: f32) -> bool {
        self.play_sound(&sound_events::ENTITY_SHULKER_BULLET_HURT, 1.0, 1.0);
        world.send_particles(
            ParticleData::simple(&vanilla_particle_types::CRIT),
            self.position(),
            HURT_PARTICLE_COUNT,
            DVec3::splat(PARTICLE_SPREAD),
            0.0,
        );
        self.destroy();
        true
    }

    /// Vanilla `canHitEntity`: phasing entities are passed through.
    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.base_can_hit_entity(entity) && !entity.no_physics()
    }

    /// Vanilla `onHitEntity`: four damage and ten seconds of levitation.
    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        let Some(world) = entity.level() else {
            return;
        };
        let owner = self.get_owner();
        let direct: SharedEntity = Arc::<Self>::clone(&self);
        let source = DamageSource::environment(&vanilla_damage_types::MOB_PROJECTILE)
            .with_direct_entity(direct);
        let source = match owner
            .as_ref()
            .filter(|owner| owner.as_living_entity().is_some())
        {
            Some(owner) => source.with_causing_entity(Arc::clone(owner)),
            None => source,
        };
        if !entity.hurt(&world, &source, BULLET_DAMAGE) {
            return;
        }
        let context = EnchantmentPostAttackContext::new(entity, &source);
        enchantment_helper::do_post_attack_effects(&world, entity.as_ref(), &context);
        if let Some(living) = entity.as_living_entity() {
            let effect_source: &dyn Entity = owner
                .as_deref()
                .unwrap_or_else(|| self.as_entity_event_source());
            living.add_mob_effect_with_source(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::LEVITATION,
                    LEVITATION_TICKS,
                    0,
                ),
                Some(effect_source),
            );
        }
    }

    /// Vanilla `onHitBlock`: a puff and a thud.
    fn on_hit_block(self: Arc<Self>, hit: &ClipHitResult) {
        self.projectile_on_hit_block(hit);
        if let Some(world) = self.level() {
            world.send_particles(
                ParticleData::simple(&vanilla_particle_types::EXPLOSION),
                self.position(),
                HIT_PARTICLE_COUNT,
                DVec3::splat(PARTICLE_SPREAD),
                0.0,
            );
        }
        self.play_sound(&sound_events::ENTITY_SHULKER_BULLET_HIT, 1.0, 1.0);
    }

    /// Vanilla `onRedirectProjectile`: a redirected projectile keeps the bullet's momentum.
    fn on_redirect_projectile(&self, hit_projectile: &dyn Projectile) {
        let owner = self.projectile_owner_reference();
        hit_projectile.deflect(
            ProjectileDeflection::MomentumDeflect,
            Some(self.as_entity_event_source()),
            owner,
            true,
        );
    }

    /// Vanilla `onHit`: whatever it hits, the bullet is spent.
    fn on_hit(self: Arc<Self>, hit: &ProjectileHit) {
        Arc::clone(&self).projectile_on_hit(hit);
        self.destroy();
    }
}
