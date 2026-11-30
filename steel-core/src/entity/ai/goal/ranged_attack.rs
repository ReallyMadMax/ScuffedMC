//! Vanilla `RangedAttackGoal`: closes in on the target and fires a ranged attack at an
//! interval that grows with distance.

use glam::DVec3;
use steel_math::fast_floor;

use super::selector::{Goal, GoalControls};
use crate::entity::{LivingEntity, PathfinderMob, SharedEntity};

/// Ticks the target must stay in sight before the mob stops closing in.
const SEE_TIME_TO_HOLD_POSITION: i32 = 5;
/// Vanilla `Mth.clamp(dist, 0.1F, 1.0F)`: the attack power range.
const MIN_ATTACK_POWER: f32 = 0.1;
const MAX_ATTACK_POWER: f32 = 1.0;
const LOOK_MAX_ROT: f32 = 30.0;
/// The attack timer while no attack is scheduled.
const NO_ATTACK_SCHEDULED: i32 = -1;

/// Vanilla `RangedAttackGoal`; the mob must be a
/// [`RangedAttackMob`](crate::entity::RangedAttackMob).
pub(crate) struct RangedAttackGoal {
    target: Option<SharedEntity>,
    attack_time: i32,
    speed_modifier: f64,
    see_time: i32,
    attack_interval_min: i32,
    attack_interval_max: i32,
    attack_radius: f32,
    attack_radius_sqr: f32,
}

impl RangedAttackGoal {
    /// Attacks every `attack_interval` ticks from up to `attack_radius` blocks.
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64, attack_interval: i32, attack_radius: f32) -> Self {
        Self::with_interval_range(
            speed_modifier,
            attack_interval,
            attack_interval,
            attack_radius,
        )
    }

    /// Attacks every `attack_interval_min` ticks point blank to every
    /// `attack_interval_max` ticks at `attack_radius` blocks.
    #[must_use]
    pub(crate) const fn with_interval_range(
        speed_modifier: f64,
        attack_interval_min: i32,
        attack_interval_max: i32,
        attack_radius: f32,
    ) -> Self {
        Self {
            target: None,
            attack_time: NO_ATTACK_SCHEDULED,
            speed_modifier,
            see_time: 0,
            attack_interval_min,
            attack_interval_max,
            attack_radius,
            attack_radius_sqr: attack_radius * attack_radius,
        }
    }

    fn is_alive(target: &SharedEntity) -> bool {
        target
            .as_living_entity()
            .is_some_and(LivingEntity::is_alive)
    }
}

impl Goal for RangedAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(target) = mob.target().filter(Self::is_alive) else {
            return false;
        };
        self.target = Some(target);
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.can_use(mob)
            || self.target.as_ref().is_some_and(Self::is_alive)
                && !mob.mob_base().navigation().lock().is_done()
    }

    fn stop(&mut self, _mob: &dyn PathfinderMob) {
        self.target = None;
        self.see_time = 0;
        self.attack_time = NO_ATTACK_SCHEDULED;
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(target) = self.target.clone() else {
            return;
        };
        let Some(target_living) = target.as_living_entity() else {
            return;
        };
        let target_position = target.position();
        let target_dist_sqr = mob.position().distance_squared(target_position);
        let has_line_of_sight = mob.has_line_of_sight_cached(target_living);
        if has_line_of_sight {
            self.see_time += 1;
        } else {
            self.see_time = 0;
        }

        if target_dist_sqr <= f64::from(self.attack_radius_sqr)
            && self.see_time >= SEE_TIME_TO_HOLD_POSITION
        {
            mob.mob_base().navigation().lock().stop();
        } else {
            mob.move_to_pos(target_position, self.speed_modifier);
        }

        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(target_position.x, target.get_eye_y(), target_position.z),
            LOOK_MAX_ROT,
            LOOK_MAX_ROT,
        );

        self.attack_time -= 1;
        if self.attack_time == 0 {
            if !has_line_of_sight {
                return;
            }
            let Some(ranged_attack_mob) = mob.as_ranged_attack_mob() else {
                return;
            };
            let dist = target_dist_sqr.sqrt() as f32 / self.attack_radius;
            let power = dist.clamp(MIN_ATTACK_POWER, MAX_ATTACK_POWER);
            ranged_attack_mob.perform_ranged_attack(entity, &target, power);
            self.attack_time = fast_floor(f64::from(
                dist * (self.attack_interval_max - self.attack_interval_min) as f32
                    + self.attack_interval_min as f32,
            ));
        } else if self.attack_time < 0 {
            let alpha = target_dist_sqr.sqrt() / f64::from(self.attack_radius);
            let min = f64::from(self.attack_interval_min);
            let max = f64::from(self.attack_interval_max);
            self.attack_time = fast_floor(min + alpha * (max - min));
        }
    }
}
