//! Vanilla `RangedBowAttackGoal`: a skeleton keeps its distance, strafes around its
//! target, and draws its bow for a full second before each shot.

use glam::DVec3;
use steel_registry::vanilla_items;

use super::selector::{Goal, GoalControls};
use crate::behavior::items::BowItem;
use crate::entity::mob_item_use;
use crate::entity::{PathfinderMob, SharedEntity, get_weapon_holding_hand};

/// Ticks in sight before the mob stops walking and starts strafing.
const SEE_TIME_TO_STRAFE: i32 = 20;
/// Ticks of strafing before the strafe directions may flip.
const STRAFE_FLIP_TIME: i32 = 20;
const STRAFE_FLIP_CHANCE: f32 = 0.3;
/// Strafing backs off closer than this share of the radius, closes in beyond the other.
const STRAFE_CLOSE_IN_SHARE: f32 = 0.75;
const STRAFE_BACK_OFF_SHARE: f32 = 0.25;
const STRAFE_SPEED: f32 = 0.5;
const LOOK_MAX_ROT: f32 = 30.0;
/// Out of sight for this long, the mob lowers its bow and stops drawing.
const LOST_SIGHT_TIME: i32 = -60;
const NOT_STRAFING: i32 = -1;
const NO_ATTACK_SCHEDULED: i32 = -1;

/// Vanilla `RangedBowAttackGoal`; the mob must be a
/// [`RangedAttackMob`](crate::entity::RangedAttackMob) holding a bow.
pub(crate) struct RangedBowAttackGoal {
    speed_modifier: f64,
    attack_interval_min: i32,
    attack_radius_sqr: f32,
    attack_time: i32,
    see_time: i32,
    strafing_clockwise: bool,
    strafing_backwards: bool,
    strafing_time: i32,
}

impl RangedBowAttackGoal {
    /// Shoots every `attack_interval_min` ticks at most, within `attack_radius` blocks.
    #[must_use]
    pub(crate) const fn new(
        speed_modifier: f64,
        attack_interval_min: i32,
        attack_radius: f32,
    ) -> Self {
        Self {
            speed_modifier,
            attack_interval_min,
            attack_radius_sqr: attack_radius * attack_radius,
            attack_time: NO_ATTACK_SCHEDULED,
            see_time: 0,
            strafing_clockwise: false,
            strafing_backwards: false,
            strafing_time: NOT_STRAFING,
        }
    }

    fn is_holding_bow(mob: &dyn PathfinderMob) -> bool {
        mob.is_holding(&mut |stack| stack.is(&vanilla_items::BOW))
    }
}

impl Goal for RangedBowAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some() && Self::is_holding_bow(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        (self.can_use(mob) || !mob.mob_base().navigation().lock().is_done())
            && Self::is_holding_bow(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.set_aggressive(true);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        mob.set_aggressive(false);
        self.see_time = 0;
        self.attack_time = NO_ATTACK_SCHEDULED;
        mob_item_use::stop_using_item(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(target) = mob.target() else {
            return;
        };
        let target_position = target.position();
        let target_dist_sqr = mob.position().distance_squared(target_position);
        let has_line_of_sight = mob.has_line_of_sight_cached(target.as_ref());
        let was_in_sight = self.see_time > 0;
        if has_line_of_sight != was_in_sight {
            self.see_time = 0;
        }
        if has_line_of_sight {
            self.see_time += 1;
        } else {
            self.see_time -= 1;
        }

        let attack_radius_sqr = f64::from(self.attack_radius_sqr);
        if target_dist_sqr <= attack_radius_sqr && self.see_time >= SEE_TIME_TO_STRAFE {
            mob.mob_base().navigation().lock().stop();
            self.strafing_time += 1;
        } else {
            mob.move_to_pos(target_position, self.speed_modifier);
            self.strafing_time = NOT_STRAFING;
        }

        if self.strafing_time >= STRAFE_FLIP_TIME {
            if rand::random::<f32>() < STRAFE_FLIP_CHANCE {
                self.strafing_clockwise = !self.strafing_clockwise;
            }
            if rand::random::<f32>() < STRAFE_FLIP_CHANCE {
                self.strafing_backwards = !self.strafing_backwards;
            }
            self.strafing_time = 0;
        }

        if self.strafing_time > NOT_STRAFING {
            if target_dist_sqr > f64::from(self.attack_radius_sqr * STRAFE_CLOSE_IN_SHARE) {
                self.strafing_backwards = false;
            } else if target_dist_sqr < f64::from(self.attack_radius_sqr * STRAFE_BACK_OFF_SHARE) {
                self.strafing_backwards = true;
            }
            mob.mob_base().controls().lock().move_control.strafe(
                if self.strafing_backwards {
                    -STRAFE_SPEED
                } else {
                    STRAFE_SPEED
                },
                if self.strafing_clockwise {
                    STRAFE_SPEED
                } else {
                    -STRAFE_SPEED
                },
            );
            if let Some(vehicle) = mob.controlled_vehicle()
                && let Some(vehicle) = vehicle.as_mob()
            {
                vehicle.look_at_turning(target.as_ref(), LOOK_MAX_ROT, LOOK_MAX_ROT);
            }
            mob.look_at_turning(target.as_ref(), LOOK_MAX_ROT, LOOK_MAX_ROT);
        } else {
            mob.mob_base().controls().lock().look_control.set_look_at(
                DVec3::new(target_position.x, target.get_eye_y(), target_position.z),
                LOOK_MAX_ROT,
                LOOK_MAX_ROT,
            );
        }

        if let Some(active) = mob.living_base().active_item_use() {
            if !has_line_of_sight && self.see_time < LOST_SIGHT_TIME {
                mob_item_use::stop_using_item(mob);
            } else if has_line_of_sight {
                let pull_time = active.duration() - active.remaining_ticks();
                if pull_time >= BowItem::MAX_DRAW_DURATION {
                    mob_item_use::stop_using_item(mob);
                    if let Some(ranged_attack_mob) = mob.as_ranged_attack_mob() {
                        ranged_attack_mob.perform_ranged_attack(
                            entity,
                            &target,
                            BowItem::get_power_for_time(pull_time),
                        );
                    }
                    self.attack_time = self.attack_interval_min;
                }
            }
        } else {
            self.attack_time -= 1;
            if self.attack_time <= 0 && self.see_time >= LOST_SIGHT_TIME {
                mob_item_use::start_using_item(
                    mob,
                    get_weapon_holding_hand(mob, &vanilla_items::BOW),
                );
            }
        }
    }
}
