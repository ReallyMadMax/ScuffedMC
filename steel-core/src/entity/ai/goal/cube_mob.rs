//! Vanilla `AbstractCubeMob`'s goals: hop in a random direction, hop after the target,
//! keep hopping, and float in liquids.
//!
//! Vanilla also requires the mob's move control to be a `CubeMobMoveControl`; every cube
//! mob has one, so being a cube mob is the whole check.

use rand::RngExt as _;
use steel_registry::vanilla_mob_effects;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::{Mob, MobBase, PathfinderMob, SharedEntity};

/// Vanilla `CubeMobFloatGoal`: the chance per tick to jump while in a liquid.
const FLOAT_JUMP_CHANCE: f32 = 0.8;
/// Vanilla `CubeMobFloatGoal`: hop speed while floating.
const FLOAT_SPEED_MODIFIER: f64 = 1.2;
/// Vanilla `CubeMobKeepOnJumpingGoal`: hop speed.
const KEEP_ON_JUMPING_SPEED_MODIFIER: f64 = 1.0;
/// Vanilla `CubeMobAttackGoal`: ticks of chasing before the cube grows tired.
const GROW_TIRED_TICKS: i32 = 300;
/// Vanilla `CubeMobAttackGoal`: how far the cube turns towards its target per tick.
const ATTACK_LOOK_MAX_TURN: f32 = 10.0;
/// Vanilla `CubeMobRandomDirectionGoal`: ticks before picking a new direction.
const MIN_RANDOMIZE_TICKS: i32 = 40;
const RANDOMIZE_TICKS_SPREAD: i32 = 60;
const FULL_TURN_DEGREES: i32 = 360;

/// Jumps out of water and lava while hopping on (vanilla `CubeMobFloatGoal`).
pub(crate) struct CubeMobFloatGoal;

impl CubeMobFloatGoal {
    #[must_use]
    pub(crate) fn new(mob_base: &MobBase) -> Self {
        mob_base.navigation().lock().set_can_float(true);
        Self
    }
}

impl Goal for CubeMobFloatGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::JUMP | GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.is_in_liquid() && mob.as_cube_mob().is_some()
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if rand::random::<f32>() < FLOAT_JUMP_CHANCE {
            mob.jump_control_jump();
        }
        if mob.as_cube_mob().is_some() {
            mob.mob_base()
                .controls()
                .lock()
                .move_control
                .set_wanted_movement(FLOAT_SPEED_MODIFIER);
        }
    }
}

/// Turns towards the target and hops after it faster, until the cube grows tired
/// (vanilla `CubeMobAttackGoal`).
pub(crate) struct CubeMobAttackGoal {
    grow_tired_timer: i32,
}

impl CubeMobAttackGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            grow_tired_timer: 0,
        }
    }

    fn can_attack_target(mob: &dyn PathfinderMob) -> bool {
        mob.target()
            .and_then(|target| {
                target
                    .as_living_entity()
                    .map(|target| Mob::can_attack(mob, target))
            })
            .unwrap_or(false)
    }
}

impl Goal for CubeMobAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::can_attack_target(mob) && mob.as_cube_mob().is_some()
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.grow_tired_timer = reduced_tick_delay(GROW_TIRED_TICKS);
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if !Self::can_attack_target(mob) {
            return false;
        }
        self.grow_tired_timer -= 1;
        self.grow_tired_timer > 0
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(target) = mob.target() {
            mob.look_at_turning(target.as_ref(), ATTACK_LOOK_MAX_TURN, ATTACK_LOOK_MAX_TURN);
        }
        if let Some(cube_mob) = mob.as_cube_mob() {
            cube_mob
                .cube_mob_base()
                .move_control()
                .lock()
                .set_direction(mob.rotation().0, cube_mob.can_deal_damage());
        }
    }
}

/// Faces a new random direction every few seconds while the cube has no target
/// (vanilla `CubeMobRandomDirectionGoal`).
pub(crate) struct CubeMobRandomDirectionGoal {
    chosen_degrees: f32,
    next_randomize_time: i32,
}

impl CubeMobRandomDirectionGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            chosen_degrees: 0.0,
            next_randomize_time: 0,
        }
    }
}

impl Goal for CubeMobRandomDirectionGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_none()
            && (mob.on_ground()
                || mob.is_in_liquid()
                || mob.has_mob_effect(vanilla_mob_effects::LEVITATION))
            && mob.as_cube_mob().is_some()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        self.next_randomize_time -= 1;
        if self.next_randomize_time <= 0 {
            let mut random = rand::rng();
            // Vanilla `adjustedTickDelay`: this goal ticks every other tick.
            self.next_randomize_time = reduced_tick_delay(
                MIN_RANDOMIZE_TICKS + random.random_range(0..RANDOMIZE_TICKS_SPREAD),
            );
            self.chosen_degrees = random.random_range(0..FULL_TURN_DEGREES) as f32;
        }
        if let Some(cube_mob) = mob.as_cube_mob() {
            cube_mob
                .cube_mob_base()
                .move_control()
                .lock()
                .set_direction(self.chosen_degrees, false);
        }
    }
}

/// Keeps the cube hopping forward while it rides nothing (vanilla
/// `CubeMobKeepOnJumpingGoal`).
pub(crate) struct CubeMobKeepOnJumpingGoal;

impl CubeMobKeepOnJumpingGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self
    }
}

impl Goal for CubeMobKeepOnJumpingGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::JUMP | GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.is_passenger()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if mob.as_cube_mob().is_some() {
            mob.mob_base()
                .controls()
                .lock()
                .move_control
                .set_wanted_movement(KEEP_ON_JUMPING_SPEED_MODIFIER);
        }
    }
}
