//! The guardians' goals: the charging laser, and the stroll and home goals vanilla gives
//! `MOVE` and `LOOK` flags.

use glam::DVec3;
use steel_registry::vanilla_damage_types;
use steel_utils::entity_events::EntityStatus;
use steel_utils::types::Difficulty;

use super::{Guardian, guardian_of};
use crate::entity::ai::goal::{Goal, GoalControls, MoveTowardsRestrictionGoal, RandomStrollGoal};
use crate::entity::damage::DamageSource;
use crate::entity::{LivingEntity, PathfinderMob, SharedEntity};

/// Vanilla `setLookAt(target, 90.0F, 90.0F)`.
const LASER_LOOK_ROT: f32 = 90.0;
/// The laser waits this long after starting before it locks on (attack time starts here).
const LASER_LOCK_DELAY: i32 = -10;
/// Beyond this (squared) a regular guardian keeps lasering; the elder always does.
const MIN_LASER_DISTANCE_SQR: f64 = 9.0;
const BASE_LASER_DAMAGE: f32 = 1.0;
const HARD_LASER_BONUS: f32 = 2.0;
const ELDER_LASER_BONUS: f32 = 2.0;

fn look_at_entity(mob: &dyn PathfinderMob, target: &SharedEntity) {
    let position = target.position();
    let y = if target.as_living_entity().is_some() {
        target.get_eye_y()
    } else {
        let bounding_box = target.bounding_box();
        f64::midpoint(bounding_box.min_y(), bounding_box.max_y())
    };
    mob.mob_base().controls().lock().look_control.set_look_at(
        DVec3::new(position.x, y, position.z),
        LASER_LOOK_ROT,
        LASER_LOOK_ROT,
    );
}

/// Vanilla `Guardian.GuardianAttackGoal`: locks on, charges, then zaps for magic damage
/// on top of a melee hit.
pub(crate) struct GuardianAttackGoal {
    attack_time: i32,
}

impl GuardianAttackGoal {
    pub(crate) const fn new() -> Self {
        Self { attack_time: 0 }
    }
}

impl Goal for GuardianAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some_and(|target| {
            target
                .as_living_entity()
                .is_some_and(LivingEntity::is_alive)
        })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.can_use(mob)
            && (guardian_of(mob).is_some_and(Guardian::is_elder)
                || mob.target().is_some_and(|target| {
                    mob.position().distance_squared(target.position()) > MIN_LASER_DISTANCE_SQR
                }))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.attack_time = LASER_LOCK_DELAY;
        mob.mob_base().navigation().lock().stop();
        if let Some(target) = mob.target() {
            look_at_entity(mob, &target);
        }
        mob.mark_velocity_sync();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(guardian) = guardian_of(mob) {
            guardian.set_active_attack_target(0);
            guardian.trigger_stroll();
        }
        let _ = mob.set_target(None);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let (Some(target), Some(guardian), Some(world)) =
            (mob.target(), guardian_of(mob), mob.level())
        else {
            return;
        };
        mob.mob_base().navigation().lock().stop();
        look_at_entity(mob, &target);
        if !mob.has_line_of_sight(target.as_ref()) {
            let _ = mob.set_target(None);
            return;
        }
        self.attack_time += 1;
        if self.attack_time == 0 {
            guardian.set_active_attack_target(target.id());
            if !mob.is_silent() {
                mob.broadcast_entity_event(EntityStatus::GuardianAttackSound);
            }
        } else if self.attack_time >= guardian.attack_duration() {
            let mut magic_damage = BASE_LASER_DAMAGE;
            if world.difficulty() == Difficulty::Hard {
                magic_damage += HARD_LASER_BONUS;
            }
            if guardian.is_elder() {
                magic_damage += ELDER_LASER_BONUS;
            }
            if let Some(living) = target.as_living_entity() {
                let source = DamageSource::direct(
                    &vanilla_damage_types::INDIRECT_MAGIC,
                    SharedEntity::clone(entity),
                );
                let _ = living.hurt_server(&world, &source, magic_damage);
            }
            let _ = mob.do_hurt_target(entity, &world, &target);
            let _ = mob.set_target(None);
        }
    }
}

/// Vanilla `RandomStrollGoal(this, 1.0, 80)` with `MOVE` and `LOOK` flags, which a hurt
/// or stopped guardian triggers.
pub(super) struct GuardianStrollGoal {
    inner: RandomStrollGoal,
}

impl GuardianStrollGoal {
    pub(super) const fn new(interval: i32) -> Self {
        Self {
            inner: RandomStrollGoal::with_interval(1.0, interval),
        }
    }
}

impl Goal for GuardianStrollGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if guardian_of(mob).is_some_and(Guardian::take_stroll_trigger) {
            self.inner.trigger();
        }
        self.inner.can_use(mob)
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

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `MoveTowardsRestrictionGoal(this, 1.0)` with `MOVE` and `LOOK` flags.
pub(super) struct GuardianMoveHomeGoal {
    inner: MoveTowardsRestrictionGoal,
}

impl GuardianMoveHomeGoal {
    pub(super) const fn new() -> Self {
        Self {
            inner: MoveTowardsRestrictionGoal::new(1.0),
        }
    }
}

impl Goal for GuardianMoveHomeGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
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
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}
