//! Vanilla `Shulker.ShulkerAttackGoal`, `ShulkerPeekGoal` and `ShulkerNearestAttackGoal`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::sound_events;
use steel_utils::Downcast as _;
use steel_utils::types::Difficulty;

use super::ShulkerEntity;
use crate::entity::ai::goal::{
    Goal, GoalControls, NearestAttackableTargetGoal, reduced_tick_delay,
};
use crate::entity::entities::ShulkerBulletEntity;
use crate::entity::{Entity as _, PathfinderMob, SharedEntity};

/// Vanilla `ShulkerAttackGoal.start`: the first bullet comes this many ticks in.
pub(crate) const ATTACK_INTERVAL: i32 = 20;
/// Vanilla `20 + random.nextInt(10) * 20 / 2`: later bullets add up to ten half-seconds.
const ATTACK_INTERVAL_STEPS: i32 = 10;
const ATTACK_INTERVAL_STEP: i32 = 10;
/// Vanilla `distance < 400.0`: it gives up on targets twenty blocks away.
const ATTACK_DISTANCE_SQR: f64 = 400.0;
/// Vanilla `setLookAt(target, 180.0F, 180.0F)`.
const ATTACK_LOOK_SPEED: f32 = 180.0;
/// Vanilla `setRawPeekAmount(100)`: fully open while attacking.
const OPEN_PEEK: i32 = 100;
/// Vanilla `setRawPeekAmount(30)`: a curious peek.
const CURIOUS_PEEK: i32 = 30;
/// Vanilla `reducedTickDelay(40)`: one peek roll in this many.
const PEEK_CHANCE_TICKS: i32 = 40;
/// Vanilla `20 * (1 + random.nextInt(3))`.
const PEEK_SECONDS: i32 = 3;
const TICKS_PER_SECOND: i32 = 20;
/// Vanilla shoot sound volume.
const SHOOT_VOLUME: f32 = 2.0;
/// Vanilla shoot sound pitch spread.
const SHOOT_PITCH_SPREAD: f32 = 0.2;

fn shulker(mob: &dyn PathfinderMob) -> Option<&ShulkerEntity> {
    mob.downcast_ref::<ShulkerEntity>()
}

fn is_peaceful(mob: &dyn PathfinderMob) -> bool {
    mob.level()
        .is_none_or(|world| world.difficulty() == Difficulty::Peaceful)
}

/// Vanilla `ShulkerAttackGoal`: opens up and fires bullets at its target.
pub(crate) struct ShulkerAttackGoal {
    attack_time: i32,
}

impl ShulkerAttackGoal {
    pub(crate) const fn new() -> Self {
        Self { attack_time: 0 }
    }
}

impl Goal for ShulkerAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some_and(|target| target.is_alive()) && !is_peaceful(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.attack_time = ATTACK_INTERVAL;
        if let Some(shulker) = shulker(mob) {
            shulker.set_raw_peek_amount(OPEN_PEEK);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(shulker) = shulker(mob) {
            shulker.set_raw_peek_amount(0);
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        if is_peaceful(mob) {
            return;
        }
        self.attack_time -= 1;
        let Some(target) = mob.target() else {
            return;
        };
        let target_position = target.position();
        let look_y = if target.as_living_entity().is_some() {
            target.get_eye_y()
        } else {
            let bounds = target.bounding_box();
            f64::midpoint(bounds.min_y(), bounds.max_y())
        };
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(target_position.x, look_y, target_position.z),
            ATTACK_LOOK_SPEED,
            ATTACK_LOOK_SPEED,
        );
        if mob.position().distance_squared(target_position) >= ATTACK_DISTANCE_SQR {
            let _ = mob.set_target(None);
            return;
        }
        if self.attack_time > 0 {
            return;
        }
        self.attack_time =
            ATTACK_INTERVAL + rand::random_range(0..ATTACK_INTERVAL_STEPS) * ATTACK_INTERVAL_STEP;
        let (Some(world), Some(shulker)) = (mob.level(), shulker(mob)) else {
            return;
        };
        let bullet = ShulkerBulletEntity::from_shooter(
            &world,
            entity,
            &target,
            Some(shulker.attach_face().axis()),
        );
        if let Err(error) = world.try_add_entity(Arc::new(bullet) as SharedEntity) {
            log::debug!("failed to add a shulker bullet: {error}");
        }
        let pitch = (rand::random::<f32>() - rand::random::<f32>()) * SHOOT_PITCH_SPREAD + 1.0;
        mob.play_sound(&sound_events::ENTITY_SHULKER_SHOOT, SHOOT_VOLUME, pitch);
    }
}

/// Vanilla `ShulkerPeekGoal`: with nothing to shoot, it sometimes peeks out.
pub(super) struct ShulkerPeekGoal {
    peek_time: i32,
}

impl ShulkerPeekGoal {
    pub(super) const fn new() -> Self {
        Self { peek_time: 0 }
    }
}

impl Goal for ShulkerPeekGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_none()
            && rand::random_range(0..reduced_tick_delay(PEEK_CHANCE_TICKS)) == 0
            && shulker(mob).is_some_and(|shulker| {
                mob.level().is_some_and(|world| {
                    shulker.can_stay_at(&world, shulker.block_position(), shulker.attach_face())
                })
            })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_none() && self.peek_time > 0
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.peek_time =
            reduced_tick_delay(TICKS_PER_SECOND * (1 + rand::random_range(0..PEEK_SECONDS)));
        if let Some(shulker) = shulker(mob) {
            shulker.set_raw_peek_amount(CURIOUS_PEEK);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if mob.target().is_none()
            && let Some(shulker) = shulker(mob)
        {
            shulker.set_raw_peek_amount(0);
        }
    }

    fn tick(&mut self, _mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        self.peek_time -= 1;
    }
}

/// Vanilla `ShulkerNearestAttackGoal`: hunts players, except in peaceful.
pub(super) struct ShulkerNearestAttackGoal {
    inner: NearestAttackableTargetGoal,
}

impl ShulkerNearestAttackGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
        }
    }
}

impl Goal for ShulkerNearestAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !is_peaceful(mob) && self.inner.can_use(mob)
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

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}
