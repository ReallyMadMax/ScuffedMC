//! Vanilla `Fox`'s hunting goals: stalking prey, pouncing, face-planting into snow,
//! biting, and defending those it trusts.

use std::f64::consts::PI;
use std::ops::Range;

use glam::DVec3;
use steel_math::wrap_degrees;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{sound_events, vanilla_blocks};
use steel_utils::{BlockPos, Downcast as _};

use super::fox;
use crate::entity::ai::goal::{
    Goal, GoalControls, MeleeAttackGoal, NearestAttackableTargetGoal, reduced_tick_delay,
};
use crate::entity::entities::FoxEntity;
use crate::entity::{Entity, EntityReference, LivingEntity, PathfinderMob, SharedEntity};

/// Vanilla `StalkPreyGoal`: prey closer than this, squared, is crouched at, not walked to.
const STALK_DISTANCE_SQR: f64 = 36.0;
const STALK_SPEED: f64 = 1.5;
/// Vanilla `isPathClear`: steps along the way, and the heights above the fox checked
/// at each.
const PATH_CHECK_STEPS: i32 = 6;
const PATH_CHECK_HEIGHTS: Range<i32> = 1..4;

/// Vanilla `FoxPounceGoal`: the leap's horizontal push and lift...
const POUNCE_HORIZONTAL: f64 = 0.8;
const POUNCE_LIFT: f64 = 0.9;
/// ...the look at the prey while in the air...
const POUNCE_LOOK_Y_MAX: f32 = 60.0;
const POUNCE_LOOK_X_MAX: f32 = 30.0;
/// ...landing once barely moving vertically, squared, and nearly level...
const POUNCE_LANDED_SPEED_SQR: f32 = 0.05;
const POUNCE_LEVEL_PITCH: f32 = 15.0;
/// ...easing the pitch level when this slow vertically, squared, by this much...
const POUNCE_EASE_SPEED_SQR: f32 = 0.03;
const POUNCE_EASE: f32 = 0.2;
/// ...steeper on the way up...
const POUNCE_UPWARDS_BIAS: f32 = 6.5;
const POUNCE_MIN_SPEED: f32 = 1.0e-5;
/// ...biting prey this close...
const POUNCE_BITE_DISTANCE: f32 = 2.0;
/// ...and nose-diving into snow at this pitch.
const FACEPLANT_PITCH: f32 = 60.0;

/// Vanilla `FaceplantGoal`: the fox stays stuck this many ticks.
const FACEPLANT_TICKS: i32 = 40;

/// Vanilla `FoxMeleeAttackGoal(1.2F, true)`.
const MELEE_SPEED: f64 = 1.2_f32 as f64;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// Vanilla `DefendTrustedTargetGoal`'s `super(..., LivingEntity.class, 10, false, false,
/// ...)`.
const DEFEND_INTERVAL: i32 = 10;
/// Vanilla `TRUSTED_TARGET_SELECTOR`: only someone who hurt something within this many
/// ticks.
const RECENT_HURT_TICKS: i32 = 600;

/// Vanilla `Fox.isPathClear`: whether nothing solid stands between the fox and `target`
/// for three blocks above the fox's feet.
pub(super) fn is_path_clear(fox: &FoxEntity, target: &dyn Entity) -> bool {
    let Some(world) = fox.level() else {
        return false;
    };
    let fox_position = fox.position();
    let target_position = target.position();
    let z_diff = target_position.z - fox_position.z;
    let x_diff = target_position.x - fox_position.x;
    let slope = z_diff / x_diff;
    for step in 0..PATH_CHECK_STEPS {
        let fraction = f64::from(step as f32 / PATH_CHECK_STEPS as f32);
        let z = if slope == 0.0 { 0.0 } else { z_diff * fraction };
        let x = if slope == 0.0 {
            x_diff * fraction
        } else {
            z / slope
        };
        for height in PATH_CHECK_HEIGHTS {
            let pos = BlockPos::containing(
                fox_position.x + x,
                fox_position.y + f64::from(height),
                fox_position.z + z,
            );
            if !world.get_block_state(pos).is_replaceable() {
                return false;
            }
        }
    }
    true
}

/// Vanilla `Vec3.normalize`, which zeroes vectors shorter than `1.0E-5F`.
fn normalize(vector: DVec3) -> DVec3 {
    let length = vector.length();
    if length < f64::from(POUNCE_MIN_SPEED) {
        DVec3::ZERO
    } else {
        vector / length
    }
}

fn look_at(mob: &dyn PathfinderMob, target: &dyn Entity, y_max: f32, x_max: f32) {
    let position = target.position();
    mob.mob_base().controls().lock().look_control.set_look_at(
        DVec3::new(position.x, target.get_eye_y(), position.z),
        y_max,
        x_max,
    );
}

/// Vanilla `StalkPreyGoal`: walks up on a chicken or rabbit, then crouches to watch it once
/// close.
pub(in super::super) struct StalkPreyGoal;

impl StalkPreyGoal {
    pub(in super::super) const fn new() -> Self {
        Self
    }
}

impl Goal for StalkPreyGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fox) = fox(mob) else {
            return false;
        };
        if fox.is_sleeping() {
            return false;
        }
        mob.target().is_some_and(|target| {
            target.is_alive()
                && FoxEntity::is_land_prey(target.as_ref())
                && mob.position().distance_squared(target.position()) > STALK_DISTANCE_SQR
                && !fox.is_crouching()
                && !fox.is_interested()
                && !mob.is_jumping()
        })
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.set_sitting(false);
            fox.set_faceplanted(false);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let Some(fox) = fox(mob) else {
            return;
        };
        match mob.target() {
            Some(target) if is_path_clear(fox, target.as_ref()) => {
                fox.set_is_interested(true);
                fox.set_is_crouching(true);
                mob.mob_base().navigation().lock().stop();
                look_at(
                    mob,
                    target.as_ref(),
                    mob.max_head_y_rot(),
                    mob.max_head_x_rot(),
                );
            }
            _ => {
                fox.set_is_interested(false);
                fox.set_is_crouching(false);
            }
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(fox), Some(target)) = (fox(mob), mob.target()) else {
            return;
        };
        look_at(
            mob,
            target.as_ref(),
            mob.max_head_y_rot(),
            mob.max_head_x_rot(),
        );
        if mob.position().distance_squared(target.position()) <= STALK_DISTANCE_SQR {
            fox.set_is_interested(true);
            fox.set_is_crouching(true);
            mob.mob_base().navigation().lock().stop();
        } else {
            mob.move_to_pos(target.position(), STALK_SPEED);
        }
    }
}

/// Vanilla `FoxPounceGoal`, a `JumpGoal`: a fully crouched fox leaps at prey in the open.
pub(in super::super) struct FoxPounceGoal;

impl FoxPounceGoal {
    pub(in super::super) const fn new() -> Self {
        Self
    }

    /// The pitch of a pounce, following its arc.
    fn follow_arc(fox: &FoxEntity) {
        let movement = fox.velocity();
        let pitch = fox.rotation().1;
        if movement.y * movement.y < f64::from(POUNCE_EASE_SPEED_SQR) && pitch != 0.0 {
            fox.base()
                .set_x_rot(pitch + POUNCE_EASE * wrap_degrees(0.0 - pitch));
            return;
        }
        let direction = (movement.x * movement.x + movement.z * movement.z).sqrt();
        let upwards_bias = if fox.is_jumping() && movement.y > 0.0 {
            POUNCE_UPWARDS_BIAS
        } else {
            1.0
        };
        let biased_y = movement.y * f64::from(upwards_bias);
        let length = (direction * direction + biased_y * biased_y).sqrt();
        if length > f64::from(POUNCE_MIN_SPEED) {
            // Java's `Math.signum` keeps a zero; f64's would turn it into one.
            let sign = if biased_y == 0.0 {
                0.0
            } else {
                (-biased_y).signum()
            };
            let rotation = sign * (direction / length).acos() * 180.0 / f64::from(PI as f32);
            fox.base().set_x_rot(rotation as f32);
        }
    }
}

impl Goal for FoxPounceGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::JUMP
    }

    fn is_interruptable(&self) -> bool {
        false
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fox) = fox(mob) else {
            return false;
        };
        if !fox.is_fully_crouched() {
            return false;
        }
        let Some(target) = mob.target().filter(|target| target.is_alive()) else {
            return false;
        };
        if target.motion_direction() != target.direction_yaw() {
            return false;
        }
        let clear = is_path_clear(fox, target.as_ref());
        if !clear {
            // Vanilla also builds a path to the target here, then drops it unused.
            fox.set_is_crouching(false);
            fox.set_is_interested(false);
        }
        clear
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fox) = fox(mob) else {
            return false;
        };
        if mob.target().is_none_or(|target| !target.is_alive()) {
            return false;
        }
        let vertical = mob.velocity().y;
        let landed = vertical * vertical < f64::from(POUNCE_LANDED_SPEED_SQR)
            && mob.rotation().1.abs() < POUNCE_LEVEL_PITCH
            && mob.on_ground();
        !landed && !fox.is_faceplanted()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.set_jumping(true);
        if let Some(fox) = fox(mob) {
            fox.set_is_pouncing(true);
            fox.set_is_interested(false);
        }
        if let Some(target) = mob.target() {
            look_at(mob, target.as_ref(), POUNCE_LOOK_Y_MAX, POUNCE_LOOK_X_MAX);
            let towards = normalize(target.position() - mob.position());
            mob.set_velocity(
                mob.velocity()
                    + DVec3::new(
                        towards.x * POUNCE_HORIZONTAL,
                        POUNCE_LIFT,
                        towards.z * POUNCE_HORIZONTAL,
                    ),
            );
        }
        mob.mob_base().navigation().lock().stop();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let Some(fox) = fox(mob) else {
            return;
        };
        fox.set_is_crouching(false);
        fox.reset_crouch_amount();
        fox.set_is_interested(false);
        fox.set_is_pouncing(false);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(fox) = fox(mob) else {
            return;
        };
        let target = mob.target();
        if let Some(target) = &target {
            look_at(mob, target.as_ref(), POUNCE_LOOK_Y_MAX, POUNCE_LOOK_X_MAX);
        }
        if !fox.is_faceplanted() {
            Self::follow_arc(fox);
        }
        if let Some(target) = target.filter(|target| {
            mob.position().distance(target.position()) <= f64::from(POUNCE_BITE_DISTANCE)
        }) {
            if let Some(world) = mob.level() {
                let _ = mob.do_hurt_target(entity, &world, &target);
            }
            return;
        }
        let Some(world) = mob.level() else {
            return;
        };
        if mob.rotation().1 > 0.0
            && mob.on_ground()
            && mob.velocity().y as f32 != 0.0
            && world.get_block_state(mob.block_position()).get_block() == &vanilla_blocks::SNOW
        {
            fox.base().set_x_rot(FACEPLANT_PITCH);
            let _ = mob.set_target(None);
            fox.set_faceplanted(true);
        }
    }
}

/// Vanilla `FaceplantGoal`: a face-planted fox stays stuck a moment.
pub(in super::super) struct FaceplantGoal {
    countdown: i32,
}

impl FaceplantGoal {
    pub(in super::super) const fn new() -> Self {
        Self { countdown: 0 }
    }
}

impl Goal for FaceplantGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK | GoalControls::JUMP | GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        fox(mob).is_some_and(FoxEntity::is_faceplanted)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.can_use(mob) && self.countdown > 0
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.countdown = reduced_tick_delay(FACEPLANT_TICKS);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.set_faceplanted(false);
        }
    }

    fn tick(&mut self, _mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        self.countdown -= 1;
    }
}

/// Vanilla `FoxMeleeAttackGoal`: a fox bites, unswung, when it is free to.
pub(in super::super) struct FoxMeleeAttackGoal {
    inner: MeleeAttackGoal,
}

impl FoxMeleeAttackGoal {
    pub(super) const fn new() -> Self {
        Self {
            inner: MeleeAttackGoal::with_attack(MELEE_SPEED, true, Self::bite),
        }
    }

    fn bite(
        goal: &mut MeleeAttackGoal,
        mob: &dyn PathfinderMob,
        entity: &SharedEntity,
        target: &SharedEntity,
    ) {
        let Some(target_living) = target.as_living_entity() else {
            return;
        };
        if !goal.can_perform_attack(mob, target_living) {
            return;
        }
        goal.reset_attack_cooldown();
        if let Some(world) = mob.level() {
            let _ = mob.do_hurt_target(entity, &world, target);
        }
        mob.play_sound(&sound_events::ENTITY_FOX_BITE, SOUND_VOLUME, SOUND_PITCH);
    }
}

impl Goal for FoxMeleeAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        fox(mob).is_some_and(|fox| {
            !fox.is_sitting() && !fox.is_sleeping() && !fox.is_crouching() && !fox.is_faceplanted()
        }) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.set_is_interested(false);
        }
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `TRUSTED_TARGET_SELECTOR` with the fox's own `!trusts(target)`.
fn is_untrusted_attacker(target: &dyn LivingEntity, fox: Option<&dyn LivingEntity>) -> bool {
    target.last_hurt_mob().is_some()
        && target.last_hurt_mob_timestamp() < target.tick_count() + RECENT_HURT_TICKS
        && fox
            .and_then(|fox| fox.downcast_ref::<FoxEntity>())
            .is_some_and(|fox| !fox.trusts(target))
}

/// Vanilla `DefendTrustedTargetGoal`: a fox takes on whoever last hurt the first player
/// it trusts that is around.
pub(in super::super) struct DefendTrustedTargetGoal {
    inner: NearestAttackableTargetGoal,
    trusted_last_hurt_by: Option<SharedEntity>,
    trusted_last_hurt: Option<SharedEntity>,
    timestamp: i32,
}

impl DefendTrustedTargetGoal {
    pub(in super::super) fn new() -> Self {
        Self {
            inner: NearestAttackableTargetGoal::new_with_targeter_selector(
                DEFEND_INTERVAL,
                false,
                false,
                |target, _, fox| is_untrusted_attacker(target, fox),
            ),
            trusted_last_hurt_by: None,
            trusted_last_hurt: None,
            timestamp: 0,
        }
    }
}

impl Goal for DefendTrustedTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if !self.inner.passes_random_interval() {
            return false;
        }
        let (Some(fox), Some(world)) = (fox(mob), mob.level()) else {
            return false;
        };
        for uuid in fox.trusted() {
            let Some(trusted) = EntityReference::from_uuid(uuid)
                .get_entity(&world)
                .filter(|entity| entity.is_living_entity())
            else {
                continue;
            };
            let Some(trusted_living) = trusted.as_living_entity() else {
                continue;
            };
            self.trusted_last_hurt_by = trusted_living.last_hurt_by_mob();
            let timestamp = trusted_living.last_hurt_by_mob_timestamp();
            self.trusted_last_hurt = Some(trusted);
            let attacker = self
                .trusted_last_hurt_by
                .as_ref()
                .and_then(|attacker| attacker.as_living_entity());
            return timestamp != self.timestamp && self.inner.can_attack(mob, attacker);
        }
        false
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.set_target(self.trusted_last_hurt_by.clone());
        if let Some(trusted) = self
            .trusted_last_hurt
            .as_ref()
            .and_then(|trusted| trusted.as_living_entity())
        {
            self.timestamp = trusted.last_hurt_by_mob_timestamp();
        }
        mob.play_sound(&sound_events::ENTITY_FOX_AGGRO, SOUND_VOLUME, SOUND_PITCH);
        if let Some(fox) = fox(mob) {
            fox.set_defending(true);
            fox.wake_up();
        }
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}
