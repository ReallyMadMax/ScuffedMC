//! Vanilla breeze behaviors: `Shoot`, `ShootWhenStuck`, `Slide`, `LongJump` and the
//! `BreezeUtil` helpers they share.

use std::sync::Arc;

use glam::DVec3;
use rand::seq::SliceRandom as _;
use steel_math::vector::direction_from_rotation;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{sound_events, vanilla_blocks, vanilla_entities, vanilla_mob_effects};
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::{BlockPos, Direction};

use super::BreezeEntity;
use super::ai::SPEED_MULTIPLIER_WHEN_SLIDING;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks, LongJumpUtil};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus, WalkTarget};
use crate::entity::ai::goal::random_pos::default_random_pos_away;
use crate::entity::entities::BreezeWindChargeEntity;
use crate::entity::spawn_placements::SpawnPlacements;
use crate::entity::{
    Entity as _, EntityAnchor, EntityPose, LivingEntity, Projectile as _, SharedEntity,
    next_entity_id,
};
use crate::fluid::get_fluid_state_from_block;
use crate::world::{ClipBlockShape, ClipFluid, World};

/// Vanilla `BreezeUtil.MAX_LINE_OF_SIGHT_TEST_RANGE`.
const MAX_LINE_OF_SIGHT_TEST_RANGE: f64 = 50.0;
/// Vanilla `createAttributes`: the breeze's follow range.
const FOLLOW_RANGE: f64 = 24.0;
/// Vanilla `randomPointBehindTarget`: a quarter turn of spread, four to eight blocks back.
const BEHIND_TARGET_SPREAD_DEGREES: f32 = 90.0;
const BEHIND_TARGET_MIN_DISTANCE: f32 = 4.0;
const BEHIND_TARGET_MAX_DISTANCE: f32 = 8.0;
const HALF_TURN_DEGREES: f32 = 180.0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
/// Vanilla `Shoot.ATTACK_RANGE_MAX_SQRT`.
const SHOOT_RANGE_SQR: f64 = 256.0;
/// Vanilla `Shoot.UNCERTAINTY_BASE` and `UNCERTAINTY_MULTIPLIER`.
const UNCERTAINTY_BASE: i32 = 5;
const UNCERTAINTY_MULTIPLIER: i32 = 4;
/// Vanilla `Shoot.PROJECTILE_MOVEMENT_SCALE`.
const PROJECTILE_MOVEMENT_SCALE: f32 = 0.7;
const SHOOT_INITIAL_DELAY_TICKS: i32 = 15;
const SHOOT_RECOVER_DELAY_TICKS: i32 = 4;
const SHOOT_COOLDOWN_TICKS: i64 = 10;
const SHOOT_VOLUME: f32 = 1.5;
/// Vanilla `getY(0.8)` for a riding target and `getY(0.3)` otherwise.
const PASSENGER_TARGET_HEIGHT: f64 = 0.8;
const TARGET_HEIGHT: f64 = 0.3;
/// Vanilla `ShootWhenStuck.start`.
const STUCK_SHOOT_TICKS: i64 = 60;
/// Vanilla `Slide.start`: a spot away from a close target, `getPosAway(5, 5)`.
const SLIDE_AWAY_DISTANCE: i32 = 5;
const SLIDE_CLOSE_ENOUGH: i32 = 1;
/// Vanilla `randomPointInMiddleCircle`: eight to four blocks short of the target.
const MIDDLE_CIRCLE_FAR: f64 = 8.0;
const MIDDLE_CIRCLE_NEAR: f64 = 4.0;
/// Vanilla `LongJump` constants.
const REQUIRED_AIR_BLOCKS_ABOVE: i32 = 4;
const JUMP_COOLDOWN_TICKS: i64 = 10;
const JUMP_COOLDOWN_WHEN_HURT_TICKS: i64 = 2;
const INHALING_DURATION_TICKS: i64 = 10;
const LONG_JUMP_DURATION: i32 = 200;
/// Vanilla `LongJump.tick`: a landed breeze shoots within this many ticks.
const LANDED_SHOOT_TICKS: i64 = 100;
const MAX_JUMP_VELOCITY_MULTIPLIER: f32 = 0.058_333_334;
const ALLOWED_ANGLES: [i32; 5] = [40, 55, 60, 75, 80];
/// Vanilla `tooCloseForJump`.
const TOO_CLOSE_FOR_JUMP: f64 = 4.0;
/// Vanilla `snapToSurface`: how far down, then up, it looks for ground.
const SNAP_TO_SURFACE_DISTANCE: f64 = 10.0;

/// Vanilla `BreezeUtil.randomPointBehindTarget`.
pub(super) fn random_point_behind_target(enemy: &dyn LivingEntity) -> DVec3 {
    let gaussian = rand_distr_gaussian();
    let view_angle =
        enemy.y_head_rot() + HALF_TURN_DEGREES + gaussian * BEHIND_TARGET_SPREAD_DEGREES / 2.0;
    let distance = BEHIND_TARGET_MIN_DISTANCE
        + rand::random::<f32>() * (BEHIND_TARGET_MAX_DISTANCE - BEHIND_TARGET_MIN_DISTANCE);
    enemy.position() + direction_from_rotation(0.0, view_angle) * f64::from(distance)
}

/// A standard normal sample, like vanilla `RandomSource.nextGaussian`.
fn rand_distr_gaussian() -> f32 {
    let mut random = LegacyRandom::from_seed(rand::random());
    random.next_gaussian() as f32
}

/// Vanilla `BreezeUtil.hasLineOfSight`: an unblocked straight line within range.
pub(super) fn has_line_of_sight(breeze: &BreezeEntity, world: &World, target: DVec3) -> bool {
    let from = breeze.position();
    if target.distance(from) > MAX_LINE_OF_SIGHT_TEST_RANGE.max(FOLLOW_RANGE) {
        return false;
    }
    world
        .clip(from, target, ClipBlockShape::Collider, ClipFluid::None)
        .is_miss()
}

/// Vanilla `Shoot`: inhales, then fires a wind charge at its target.
pub(super) struct Shoot;

impl Shoot {
    pub(super) fn create() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (
                    memory::BREEZE_SHOOT_COOLDOWN.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (
                    memory::BREEZE_SHOOT_CHARGING.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (
                    memory::BREEZE_SHOOT_RECOVERING.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::BREEZE_SHOOT.key(), MemoryStatus::ValuePresent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::BREEZE_JUMP_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            SHOOT_INITIAL_DELAY_TICKS + 1 + SHOOT_RECOVER_DELAY_TICKS,
            Self,
        )
    }

    fn is_target_within_range(breeze: &BreezeEntity, target: &LivingEntityHandle) -> bool {
        breeze
            .position()
            .distance_squared(target.entity().position())
            < SHOOT_RANGE_SQR
    }

    /// Vanilla `Projectile.spawnProjectileUsingShoot` with a new `BreezeWindCharge`.
    pub(super) fn shoot_wind_charge(
        world: &Arc<World>,
        breeze: &BreezeEntity,
        owner: &SharedEntity,
        target: &LivingEntityHandle,
    ) {
        let Some(living) = target.living() else {
            return;
        };
        let height = if living.is_passenger() {
            PASSENGER_TARGET_HEIGHT
        } else {
            TARGET_HEIGHT
        };
        let position = breeze.position();
        let firing_y = breeze.firing_y_position();
        let target_position = living.position();
        let direction = DVec3::new(
            target_position.x - position.x,
            target_position.y + f64::from(living.base().dimensions().height) * height - firing_y,
            target_position.z - position.z,
        );
        let charge = BreezeWindChargeEntity::new(
            &vanilla_entities::BREEZE_WIND_CHARGE,
            next_entity_id(),
            DVec3::new(position.x, firing_y, position.z),
            Arc::downgrade(world),
        );
        charge.set_owner_entity(Some(owner));
        let difficulty = world.difficulty() as i32;
        let uncertainty = UNCERTAINTY_BASE - difficulty * UNCERTAINTY_MULTIPLIER;
        charge.shoot(direction, PROJECTILE_MOVEMENT_SCALE, uncertainty as f32);
        if let Err(error) = world.try_add_entity(Arc::new(charge) as SharedEntity) {
            log::debug!("failed to spawn breeze wind charge: {error}");
        }
    }
}

impl BehaviorHooks<BreezeEntity> for Shoot {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        if ctx.body.pose() != EntityPose::Standing {
            return false;
        }
        let brain = ctx.brain();
        let Some(target) = brain.get_memory(&memory::ATTACK_TARGET) else {
            return false;
        };
        let within_range = Self::is_target_within_range(ctx.body, &target);
        if !within_range {
            brain.erase_memory(&memory::BREEZE_SHOOT);
        }
        within_range
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        let brain = ctx.brain();
        brain.has_memory_value(&memory::ATTACK_TARGET)
            && brain.has_memory_value(&memory::BREEZE_SHOOT)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        let brain = ctx.brain();
        if brain.has_memory_value(&memory::ATTACK_TARGET) {
            ctx.body.set_pose(EntityPose::Shooting);
        }
        brain.set_memory_with_expiry(
            &memory::BREEZE_SHOOT_CHARGING,
            (),
            i64::from(SHOOT_INITIAL_DELAY_TICKS),
        );
        ctx.body.play_sound(
            &sound_events::ENTITY_BREEZE_INHALE,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        if ctx.body.pose() == EntityPose::Shooting {
            ctx.body.set_pose(EntityPose::Standing);
        }
        let brain = ctx.brain();
        brain.set_memory_with_expiry(&memory::BREEZE_SHOOT_COOLDOWN, (), SHOOT_COOLDOWN_TICKS);
        brain.erase_memory(&memory::BREEZE_SHOOT);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        let brain = ctx.brain();
        let Some(target) = brain.get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        ctx.body
            .look_at(EntityAnchor::Eyes, target.entity().position());
        if brain.has_memory_value(&memory::BREEZE_SHOOT_CHARGING)
            || brain.has_memory_value(&memory::BREEZE_SHOOT_RECOVERING)
        {
            return;
        }
        brain.set_memory_with_expiry(
            &memory::BREEZE_SHOOT_RECOVERING,
            (),
            i64::from(SHOOT_RECOVER_DELAY_TICKS),
        );
        Self::shoot_wind_charge(ctx.world, ctx.body, ctx.entity, &target);
        ctx.body.play_sound(
            &sound_events::ENTITY_BREEZE_SHOOT,
            SHOOT_VOLUME,
            SOUND_PITCH,
        );
    }
}

/// Vanilla `ShootWhenStuck`: shoots when riding, swimming or levitating.
pub(super) struct ShootWhenStuck;

impl ShootWhenStuck {
    pub(super) fn create() -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (
                    memory::BREEZE_JUMP_INHALING.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::BREEZE_JUMP_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::BREEZE_SHOOT.key(), MemoryStatus::ValueAbsent),
            ],
            Self,
        )
    }
}

impl BehaviorHooks<BreezeEntity> for ShootWhenStuck {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        let body = ctx.body;
        body.is_passenger()
            || body.is_in_water()
            || body.has_mob_effect(vanilla_mob_effects::LEVITATION)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        ctx.brain()
            .set_memory_with_expiry(&memory::BREEZE_SHOOT, (), STUCK_SHOOT_TICKS);
    }
}

/// Vanilla `Slide`: slides around its target, away when it is close.
pub(super) struct Slide;

impl Slide {
    pub(super) fn create() -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (
                    memory::BREEZE_JUMP_COOLDOWN.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::BREEZE_SHOOT.key(), MemoryStatus::ValueAbsent),
            ],
            Self,
        )
    }

    /// Vanilla `randomPointInMiddleCircle`.
    fn random_point_in_middle_circle(breeze: &BreezeEntity, enemy: DVec3) -> DVec3 {
        let direction = enemy - breeze.position();
        let t = rand::random::<f64>();
        let distance =
            direction.length() - (MIDDLE_CIRCLE_FAR + t * (MIDDLE_CIRCLE_NEAR - MIDDLE_CIRCLE_FAR));
        breeze.position() + direction.normalize_or_zero() * distance
    }
}

impl BehaviorHooks<BreezeEntity> for Slide {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        ctx.body.on_ground() && !ctx.body.is_in_water() && ctx.body.pose() == EntityPose::Standing
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        let breeze = ctx.body;
        let brain = ctx.brain();
        let Some(enemy) = brain.get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        let enemy_position = enemy.entity().position();
        let mut position = None;
        if breeze.within_inner_circle_range(enemy_position)
            && let Some(away) = default_random_pos_away(
                breeze,
                SLIDE_AWAY_DISTANCE,
                SLIDE_AWAY_DISTANCE,
                enemy_position,
            )
            && has_line_of_sight(breeze, ctx.world, away)
            && enemy_position.distance_squared(away)
                > enemy_position.distance_squared(breeze.position())
        {
            position = Some(away);
        }
        let position = position.unwrap_or_else(|| {
            if rand::random::<bool>() {
                enemy
                    .living()
                    .map_or(enemy_position, random_point_behind_target)
            } else {
                Self::random_point_in_middle_circle(breeze, enemy_position)
            }
        });
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_block(
                BlockPos::containing(position.x, position.y, position.z),
                SPEED_MULTIPLIER_WHEN_SLIDING,
                SLIDE_CLOSE_ENOUGH,
            ),
        );
    }
}

/// Vanilla `LongJump`: inhales, then leaps behind its target.
pub(super) struct LongJump;

impl LongJump {
    pub(super) fn create() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
                (
                    memory::BREEZE_JUMP_COOLDOWN.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::BREEZE_JUMP_INHALING.key(), MemoryStatus::Registered),
                (memory::BREEZE_JUMP_TARGET.key(), MemoryStatus::Registered),
                (memory::BREEZE_SHOOT.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::BREEZE_LEAVING_WATER.key(), MemoryStatus::Registered),
            ],
            LONG_JUMP_DURATION,
            Self,
        )
    }

    /// Vanilla `canRun`: picks a landing spot behind the target when it can leap.
    fn can_run(world: &World, breeze: &BreezeEntity) -> bool {
        if !breeze.on_ground() && !breeze.is_in_water() {
            return false;
        }
        let in_deep_water = breeze.is_in_water()
            && breeze.fluid_contact().water_height() > breeze.get_fluid_jump_threshold();
        if in_deep_water || breeze.is_in_lava() {
            return false;
        }
        let brain = breeze.living_base().brain();
        if brain.has_memory_value(&memory::BREEZE_JUMP_TARGET) {
            return true;
        }
        let Some(attack_target) = brain.get_memory(&memory::ATTACK_TARGET) else {
            return false;
        };
        let Some(target) = attack_target.living() else {
            return false;
        };
        let distance = target.position().distance(breeze.position());
        if distance >= FOLLOW_RANGE {
            brain.erase_memory(&memory::ATTACK_TARGET);
            return false;
        }
        if distance - TOO_CLOSE_FOR_JUMP <= 0.0
            || !Self::can_jump_from_current_position(world, breeze)
        {
            return false;
        }
        let Some(target_pos) = Self::snap_to_surface(world, random_point_behind_target(target))
        else {
            return false;
        };
        let below = world.get_block_state(target_pos.below());
        if SpawnPlacements::is_block_dangerous(breeze.entity_type(), below) {
            return false;
        }
        if !has_line_of_sight(breeze, world, target_pos.get_center())
            && !has_line_of_sight(
                breeze,
                world,
                target_pos.above_n(REQUIRED_AIR_BLOCKS_ABOVE).get_center(),
            )
        {
            return false;
        }
        brain.set_memory(&memory::BREEZE_JUMP_TARGET, target_pos);
        true
    }

    /// Vanilla `canJumpFromCurrentPosition`: open air (or water) above, and no honey.
    fn can_jump_from_current_position(world: &World, breeze: &BreezeEntity) -> bool {
        let current = breeze.block_position();
        if world.get_block_state(current).get_block() == &vanilla_blocks::HONEY_BLOCK {
            return false;
        }
        (1..=REQUIRED_AIR_BLOCKS_ABOVE).all(|offset| {
            let state = world.get_block_state(current.above_n(offset));
            state.is_air()
                || get_fluid_state_from_block(state)
                    .fluid_id
                    .has_tag(&FluidTag::WATER)
        })
    }

    /// Vanilla `snapToSurface`: the ground ten blocks below, or else ten above.
    fn snap_to_surface(world: &World, target: DVec3) -> Option<BlockPos> {
        for direction in [Direction::Down, Direction::Up] {
            let end = target + direction.offset_vec().as_dvec3() * SNAP_TO_SURFACE_DISTANCE;
            let hit = world.clip(target, end, ClipBlockShape::Collider, ClipFluid::None);
            if !hit.is_miss() {
                let location = hit.location;
                return Some(BlockPos::containing(location.x, location.y, location.z).above());
            }
        }
        None
    }

    fn is_finished_inhaling(breeze: &BreezeEntity) -> bool {
        !breeze
            .living_base()
            .brain()
            .has_memory_value(&memory::BREEZE_JUMP_INHALING)
            && breeze.pose() == EntityPose::Inhaling
    }

    fn is_finished_jumping(breeze: &BreezeEntity) -> bool {
        let landed_in_water = breeze.is_in_water()
            && !breeze
                .living_base()
                .brain()
                .has_memory_value(&memory::BREEZE_LEAVING_WATER);
        breeze.pose() == EntityPose::LongJumping && (breeze.on_ground() || landed_in_water)
    }

    /// Vanilla `calculateOptimalJumpVector`: the first reachable angle, shuffled.
    fn optimal_jump_vector(breeze: &BreezeEntity, target_pos: DVec3) -> Option<DVec3> {
        let mut angles = ALLOWED_ANGLES;
        angles.shuffle(&mut rand::rng());
        let max_jump_velocity = MAX_JUMP_VELOCITY_MULTIPLIER * FOLLOW_RANGE as f32;
        angles.into_iter().find_map(|angle| {
            let velocity = LongJumpUtil::calculate_jump_vector_for_angle(
                breeze,
                target_pos,
                max_jump_velocity,
                angle,
                false,
            )?;
            if breeze.has_mob_effect(vanilla_mob_effects::JUMP_BOOST) {
                let boost =
                    velocity.normalize_or_zero().y * f64::from(breeze.get_jump_boost_power());
                return Some(velocity + DVec3::new(0.0, boost, 0.0));
            }
            Some(velocity)
        })
    }
}

impl BehaviorHooks<BreezeEntity> for LongJump {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        Self::can_run(ctx.world, ctx.body)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) -> bool {
        ctx.body.pose() != EntityPose::Standing
            && !ctx.brain().has_memory_value(&memory::BREEZE_JUMP_COOLDOWN)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        let brain = ctx.brain();
        if !brain.has_memory_value(&memory::BREEZE_JUMP_INHALING) {
            brain.set_memory_with_expiry(
                &memory::BREEZE_JUMP_INHALING,
                (),
                INHALING_DURATION_TICKS,
            );
        }
        ctx.body.set_pose(EntityPose::Inhaling);
        ctx.body.play_sound(
            &sound_events::ENTITY_BREEZE_CHARGE,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
        if let Some(target_pos) = brain.get_memory(&memory::BREEZE_JUMP_TARGET) {
            ctx.body
                .look_at(EntityAnchor::Eyes, target_pos.get_center());
        }
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        let breeze = ctx.body;
        let brain = ctx.brain();
        let in_water = breeze.is_in_water();
        if !in_water && brain.has_memory_value(&memory::BREEZE_LEAVING_WATER) {
            brain.erase_memory(&memory::BREEZE_LEAVING_WATER);
        }
        if Self::is_finished_inhaling(breeze) {
            let Some(velocity) =
                brain
                    .get_memory(&memory::BREEZE_JUMP_TARGET)
                    .and_then(|target_pos| {
                        Self::optimal_jump_vector(breeze, target_pos.get_bottom_center())
                    })
            else {
                breeze.set_pose(EntityPose::Standing);
                return;
            };
            if in_water {
                brain.set_memory(&memory::BREEZE_LEAVING_WATER, ());
            }
            breeze.play_sound(&sound_events::ENTITY_BREEZE_JUMP, SOUND_VOLUME, SOUND_PITCH);
            breeze.set_pose(EntityPose::LongJumping);
            breeze.set_rotation((breeze.y_body_rot(), breeze.rotation().1));
            breeze.set_discard_friction(true);
            breeze.set_velocity(velocity);
            breeze.mark_velocity_sync();
        } else if Self::is_finished_jumping(breeze) {
            breeze.play_sound(&sound_events::ENTITY_BREEZE_LAND, SOUND_VOLUME, SOUND_PITCH);
            breeze.set_pose(EntityPose::Standing);
            breeze.set_discard_friction(false);
            let cooldown = if brain.has_memory_value(&memory::HURT_BY) {
                JUMP_COOLDOWN_WHEN_HURT_TICKS
            } else {
                JUMP_COOLDOWN_TICKS
            };
            brain.set_memory_with_expiry(&memory::BREEZE_JUMP_COOLDOWN, (), cooldown);
            brain.set_memory_with_expiry(&memory::BREEZE_SHOOT, (), LANDED_SHOOT_TICKS);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, BreezeEntity>) {
        let pose = ctx.body.pose();
        if pose == EntityPose::LongJumping || pose == EntityPose::Inhaling {
            ctx.body.set_pose(EntityPose::Standing);
        }
        let brain = ctx.brain();
        brain.erase_memory(&memory::BREEZE_JUMP_TARGET);
        brain.erase_memory(&memory::BREEZE_JUMP_INHALING);
        brain.erase_memory(&memory::BREEZE_LEAVING_WATER);
    }
}
