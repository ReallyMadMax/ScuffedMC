//! Vanilla `Ghast.GhastLookGoal` and `Ghast.GhastShootFireballGoal`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{level_events, vanilla_entities};

use super::GhastEntity;
use crate::entity::ai::control::face_movement_direction;
use crate::entity::ai::goal::{Goal, GoalControls};
use crate::entity::entities::LargeFireballEntity;
use crate::entity::{
    Entity as _, LivingEntity as _, PathfinderMob, Projectile as _, SharedEntity, next_entity_id,
};
use steel_utils::Downcast as _;

/// Vanilla `maxDist = 64.0`: it only shoots targets this close.
const SHOOT_DISTANCE_SQR: f64 = 64.0 * 64.0;
/// Vanilla `chargeTime == 10`: the warning sound.
const WARN_TICKS: i32 = 10;
/// Vanilla `chargeTime == 20`: the shot.
const SHOOT_TICKS: i32 = 20;
/// Vanilla `chargeTime = -40` after a shot.
const RECHARGE_TICKS: i32 = -40;
/// Vanilla `d = 4.0`: the fireball leaves four blocks ahead of the ghast.
const MUZZLE_DISTANCE: f64 = 4.0;
/// Vanilla `getY(0.5)` and the half block above it.
const HALF_HEIGHT: f64 = 0.5;

/// Faces where it is going, or its target (vanilla `Ghast.GhastLookGoal`).
pub(crate) struct GhastLookGoal;

impl Goal for GhastLookGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK
    }

    fn can_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        true
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        face_movement_direction(mob);
    }
}

/// Charges, warns, then shoots a fireball at its target (vanilla
/// `Ghast.GhastShootFireballGoal`).
pub(super) struct GhastShootFireballGoal {
    charge_time: i32,
}

impl GhastShootFireballGoal {
    pub(super) const fn new() -> Self {
        Self { charge_time: 0 }
    }

    /// Vanilla's shot: a fireball four blocks ahead, aimed at the target's middle.
    pub(super) fn shoot(ghast: &GhastEntity, owner: &SharedEntity, target: &SharedEntity) {
        let Some(world) = ghast.level() else {
            return;
        };
        let (yaw, pitch) = ghast.rotation();
        let view = ghast.calculate_view_vector(pitch, yaw);
        let position = ghast.position();
        let ghast_middle = position.y + f64::from(ghast.base().dimensions().height) * HALF_HEIGHT;
        let target_position = target.position();
        let direction = DVec3::new(
            target_position.x - (position.x + view.x * MUZZLE_DISTANCE),
            target_position.y + f64::from(target.base().dimensions().height) * HALF_HEIGHT
                - (HALF_HEIGHT + ghast_middle),
            target_position.z - (position.z + view.z * MUZZLE_DISTANCE),
        );
        if !ghast.is_silent() {
            world.level_event(
                level_events::SOUND_GHAST_FIREBALL,
                ghast.block_position(),
                0,
                None,
            );
        }
        let fireball = LargeFireballEntity::new(
            &vanilla_entities::FIREBALL,
            next_entity_id(),
            DVec3::new(
                position.x + view.x * MUZZLE_DISTANCE,
                ghast_middle + HALF_HEIGHT,
                position.z + view.z * MUZZLE_DISTANCE,
            ),
            Arc::downgrade(&world),
        );
        fireball.set_owner_entity(Some(owner));
        fireball.set_rotation(ghast.rotation());
        fireball.set_explosion_power(ghast.explosion_power());
        fireball.assign_directional_movement(direction);
        fireball.mark_velocity_sync();
        if let Err(error) = world.try_add_entity(Arc::new(fireball) as SharedEntity) {
            log::debug!("failed to spawn ghast fireball: {error}");
        }
    }
}

impl Goal for GhastShootFireballGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some()
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.charge_time = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(ghast) = mob.downcast_ref::<GhastEntity>() {
            ghast.set_charging(false);
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(ghast) = mob.downcast_ref::<GhastEntity>() else {
            return;
        };
        let Some(target) = mob.target() else {
            return;
        };
        if target.distance_to_sqr(ghast.position()) < SHOOT_DISTANCE_SQR
            && ghast.has_line_of_sight(target.as_ref())
        {
            self.charge_time += 1;
            if self.charge_time == WARN_TICKS
                && !ghast.is_silent()
                && let Some(world) = ghast.level()
            {
                world.level_event(
                    level_events::SOUND_GHAST_WARNING,
                    ghast.block_position(),
                    0,
                    None,
                );
            }
            if self.charge_time == SHOOT_TICKS {
                Self::shoot(ghast, entity, &target);
                self.charge_time = RECHARGE_TICKS;
            }
        } else if self.charge_time > 0 {
            self.charge_time -= 1;
        }
        ghast.set_charging(self.charge_time > WARN_TICKS);
    }
}
