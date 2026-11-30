//! Vanilla `LlamaFollowCaravanGoal`: unleashed llamas line up behind a leashed one.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;
use steel_utils::Downcast as _;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::entities::{LeashFenceKnotEntity, Llama};
use crate::entity::{PathfinderMob, SharedEntity};

/// Vanilla `CARAVAN_LIMIT`: how many llamas back a caravan may reach its leashed head.
const CARAVAN_LIMIT: i32 = 8;
/// Vanilla `canUse`: llamas this far around (horizontally) are candidates...
const SEARCH_HORIZONTAL: f64 = 9.0;
/// ...and this far up or down.
const SEARCH_VERTICAL: f64 = 4.0;
/// Vanilla `canUse`: a candidate closer than this (squared) is not followed.
const MIN_JOIN_DISTANCE_SQR: f64 = 4.0;
/// Vanilla `canContinueToUse`: past this (squared), the follower speeds up.
const FALLING_BEHIND_DISTANCE_SQR: f64 = 676.0;
/// Vanilla `canContinueToUse`: catching up multiplies the speed by this each time...
const CATCH_UP_SPEED_FACTOR: f64 = 1.2;
/// ...until it passes this.
const MAX_CATCH_UP_SPEED: f64 = 3.0;
/// Vanilla `canContinueToUse`: ticks a follower may lag before giving up.
const CATCH_UP_TICKS: i32 = 40;
/// Vanilla `tick`: a follower keeps this far behind the llama ahead.
const WANTED_DISTANCE: f64 = 2.0;
/// Vanilla `stop`: the speed a follower resets to.
const DEFAULT_SPEED_MODIFIER: f64 = 2.1;

/// Makes an unleashed llama follow the nearest free caravan end, or a leashed llama
/// without a follower, as long as a leashed llama heads the line within reach.
pub struct LlamaFollowCaravanGoal {
    speed_modifier: f64,
    dist_check_counter: i32,
}

impl LlamaFollowCaravanGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            dist_check_counter: 0,
        }
    }

    /// Vanilla `firstIsLeashed`: whether a leashed llama heads `llama`'s line within
    /// [`CARAVAN_LIMIT`] steps from `counter`.
    fn first_is_leashed(llama: &dyn Llama, counter: i32) -> bool {
        if counter > CARAVAN_LIMIT || !llama.in_caravan() {
            return false;
        }
        let Some(head) = llama.caravan_head() else {
            return false;
        };
        let Some(head_llama) = head.as_llama() else {
            return false;
        };
        head_llama.is_leashed() || Self::first_is_leashed(head_llama, counter + 1)
    }

    /// The closest of `candidates` passing `accept`, preferring later ones on ties.
    fn closest(
        mob: &dyn PathfinderMob,
        candidates: &[SharedEntity],
        closest_dist_sqr: &mut f64,
        mut accept: impl FnMut(&dyn Llama) -> bool,
    ) -> Option<SharedEntity> {
        let mut closest = None;
        for candidate in candidates {
            let Some(llama) = candidate.as_llama() else {
                continue;
            };
            if !accept(llama) {
                continue;
            }
            let dist_sqr = mob.position().distance_squared(candidate.position());
            if dist_sqr <= *closest_dist_sqr {
                *closest_dist_sqr = dist_sqr;
                closest = Some(Arc::clone(candidate));
            }
        }
        closest
    }
}

impl Goal for LlamaFollowCaravanGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(llama) = mob.as_llama() else {
            return false;
        };
        if llama.is_leashed() || llama.in_caravan() {
            return false;
        }
        let Some(world) = mob.level() else {
            return false;
        };
        let search =
            mob.bounding_box()
                .inflate_xyz(SEARCH_HORIZONTAL, SEARCH_VERTICAL, SEARCH_HORIZONTAL);
        let candidates = world.get_entities_in_aabb_matching(&search, |entity| {
            entity.id() != mob.id()
                && (entity.entity_type() == &vanilla_entities::LLAMA
                    || entity.entity_type() == &vanilla_entities::TRADER_LLAMA)
        });

        let mut closest_dist_sqr = f64::MAX;
        let mut closest = Self::closest(mob, &candidates, &mut closest_dist_sqr, |candidate| {
            candidate.in_caravan() && !candidate.has_caravan_tail()
        });
        if closest.is_none() {
            closest = Self::closest(mob, &candidates, &mut closest_dist_sqr, |candidate| {
                candidate.is_leashed() && !candidate.has_caravan_tail()
            });
        }
        let Some(closest) = closest else {
            return false;
        };
        if closest_dist_sqr < MIN_JOIN_DISTANCE_SQR {
            return false;
        }
        let Some(closest_llama) = closest.as_llama() else {
            return false;
        };
        if !closest_llama.is_leashed() && !Self::first_is_leashed(closest_llama, 1) {
            return false;
        }
        let Some(this) = world.get_entity_by_id(mob.id()) else {
            return false;
        };
        llama.join_caravan(&this, &closest);
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(llama) = mob.as_llama() else {
            return false;
        };
        let Some(head) = llama.caravan_head() else {
            return false;
        };
        if !head.is_alive() || !Self::first_is_leashed(llama, 0) {
            return false;
        }
        let dist_sqr = mob.position().distance_squared(head.position());
        if dist_sqr > FALLING_BEHIND_DISTANCE_SQR {
            if self.speed_modifier <= MAX_CATCH_UP_SPEED {
                self.speed_modifier *= CATCH_UP_SPEED_FACTOR;
                self.dist_check_counter = reduced_tick_delay(CATCH_UP_TICKS);
                return true;
            }
            if self.dist_check_counter == 0 {
                return false;
            }
        }
        if self.dist_check_counter > 0 {
            self.dist_check_counter -= 1;
        }
        true
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(llama) = mob.as_llama() {
            llama.leave_caravan();
        }
        self.speed_modifier = DEFAULT_SPEED_MODIFIER;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(llama) = mob.as_llama() else {
            return;
        };
        let Some(head) = llama.caravan_head() else {
            return;
        };
        if llama
            .leash_holder()
            .is_some_and(|holder| holder.downcast_ref::<LeashFenceKnotEntity>().is_some())
        {
            return;
        }
        let distance = mob.position().distance(head.position());
        let delta = (head.position() - mob.position()).normalize_or_zero()
            * (distance - WANTED_DISTANCE).max(0.0);
        mob.move_to_pos(
            mob.position() + DVec3::new(delta.x, delta.y, delta.z),
            self.speed_modifier,
        );
    }
}
