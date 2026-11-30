//! Vanilla `PolarBear`'s own goals: rising up to strike, cubs calling for help, and adults
//! turning on players near cubs.

use steel_utils::Downcast as _;

use super::PolarBearEntity;
use crate::entity::ai::goal::{
    Goal, GoalControls, HurtByTargetGoal, MeleeAttackGoal, NearestAttackableTargetGoal,
};
use crate::entity::{AgeableMob, Mob, PathfinderMob, SharedEntity};

/// Vanilla `PolarBearMeleeAttackGoal`'s `super(PolarBear.this, 1.25, true)`.
const MELEE_SPEED: f64 = 1.25;
/// The bear rises up while its target is within this many blocks beyond the target's
/// width...
const STAND_REACH: f32 = 3.0;
/// ...and its attack is at most this many ticks away.
const STAND_TICKS_BEFORE_ATTACK: i32 = 10;

/// Vanilla `PolarBearAttackPlayersGoal`'s `super(..., Player.class, 20, true, true, null)`.
const PROTECT_CUBS_INTERVAL: i32 = 20;
/// It only reaches half the follow range...
const PROTECT_CUBS_FOLLOW_DISTANCE_SCALE: f64 = 0.5;
/// ...and only when a cub is within this many blocks horizontally and vertically.
const CUB_SEARCH_HORIZONTAL: f64 = 8.0;
const CUB_SEARCH_VERTICAL: f64 = 4.0;

fn polar_bear(mob: &dyn PathfinderMob) -> Option<&PolarBearEntity> {
    mob.downcast_ref::<PolarBearEntity>()
}

/// Vanilla `PolarBearMeleeAttackGoal`: rises up and growls just before striking, without
/// swinging.
pub(super) struct PolarBearMeleeAttackGoal {
    inner: MeleeAttackGoal,
}

impl PolarBearMeleeAttackGoal {
    pub(super) const fn new() -> Self {
        Self {
            inner: MeleeAttackGoal::with_attack(MELEE_SPEED, true, Self::check_and_perform_attack),
        }
    }

    fn check_and_perform_attack(
        goal: &mut MeleeAttackGoal,
        mob: &dyn PathfinderMob,
        entity: &SharedEntity,
        target: &SharedEntity,
    ) {
        let (Some(bear), Some(target_living)) = (polar_bear(mob), target.as_living_entity()) else {
            return;
        };
        if goal.can_perform_attack(mob, target_living) {
            goal.reset_attack_cooldown();
            if let Some(world) = mob.level() {
                let _ = mob.do_hurt_target(entity, &world, target);
            }
            bear.set_standing(false);
            return;
        }
        let stand_reach = target.base().dimensions().width + STAND_REACH;
        if mob.position().distance_squared(target.position()) < f64::from(stand_reach * stand_reach)
        {
            if goal.is_time_to_attack() {
                bear.set_standing(false);
                goal.reset_attack_cooldown();
            }
            if goal.get_ticks_until_next_attack() <= STAND_TICKS_BEFORE_ATTACK {
                bear.set_standing(true);
                bear.play_warning_sound();
            }
        } else {
            goal.reset_attack_cooldown();
            bear.set_standing(false);
        }
    }
}

impl Goal for PolarBearMeleeAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(bear) = polar_bear(mob) {
            bear.set_standing(false);
        }
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `PolarBearHurtByTargetGoal`: a hurt adult fights back; a hurt cub calls the
/// adults around it instead.
pub(super) struct PolarBearHurtByTargetGoal {
    inner: HurtByTargetGoal,
}

impl PolarBearHurtByTargetGoal {
    pub(super) const fn new() -> Self {
        Self {
            inner: HurtByTargetGoal::new().with_alert_other(Self::alerts),
        }
    }

    /// Vanilla `alertOther`: only adult polar bears answer.
    fn alerts(_mob: &dyn PathfinderMob, other: &dyn Mob, hurt_by_mob: &SharedEntity) {
        if other
            .downcast_ref::<PolarBearEntity>()
            .is_some_and(|bear| !AgeableMob::is_baby(bear))
        {
            let _ = other.set_target(Some(hurt_by_mob));
        }
    }
}

impl Goal for PolarBearHurtByTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        if !mob.is_baby() {
            return;
        }
        if let Some(hurt_by_mob) = mob.last_hurt_by_mob() {
            self.inner.alert_others(mob, &hurt_by_mob);
        }
        self.inner.stop(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}

/// Vanilla `PolarBearAttackPlayersGoal`: an adult turns on players near cubs.
pub(super) struct PolarBearAttackPlayersGoal {
    inner: NearestAttackableTargetGoal,
}

impl PolarBearAttackPlayersGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: NearestAttackableTargetGoal::new_for_players_with_interval(
                PROTECT_CUBS_INTERVAL,
                true,
                true,
                |_, _| true,
            )
            .with_follow_distance_scale(PROTECT_CUBS_FOLLOW_DISTANCE_SCALE),
        }
    }

    fn has_cub_nearby(mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        let search_box = mob.bounding_box().inflate_xyz(
            CUB_SEARCH_HORIZONTAL,
            CUB_SEARCH_VERTICAL,
            CUB_SEARCH_HORIZONTAL,
        );
        !world
            .get_entities_in_aabb_matching(&search_box, |entity| {
                entity
                    .downcast_ref::<PolarBearEntity>()
                    .is_some_and(AgeableMob::is_baby)
            })
            .is_empty()
    }
}

impl Goal for PolarBearAttackPlayersGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.is_baby() && self.inner.can_use(mob) && Self::has_cub_nearby(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}
