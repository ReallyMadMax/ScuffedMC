//! Vanilla `Fox`'s resting goals: sleeping in shelter through the day, perching to look
//! around, and running for shelter from daylight and thunder. The first two share
//! vanilla `FoxBehaviorGoal`'s shelter and alertness checks.

use std::f64::consts::TAU;

use glam::DVec3;
use steel_utils::types::GameType;
use steel_utils::{BlockPos, Downcast as _};

use super::fox;
use crate::entity::ai::goal::{FleeSunGoal, Goal, GoalControls, reduced_tick_delay};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::{ChickenEntity, FoxEntity, RabbitEntity};
use crate::entity::{Entity, LivingEntity, PathfinderMob, SharedEntity};

/// Vanilla `FoxBehaviorGoal.alertableTargeting`: anything this close keeps a fox alert...
const ALERT_RANGE: f64 = 12.0;
/// ...searched this far up and down.
const ALERT_RANGE_Y: f64 = 6.0;

/// Vanilla `SleepGoal.WAIT_TIME_BEFORE_SLEEP`, `reducedTickDelay(140)`.
const WAIT_TIME_BEFORE_SLEEP: i32 = reduced_tick_delay(140);

/// Vanilla `PerchAndSearchGoal`: a fox at rest perches with this chance each check...
const PERCH_CHANCE: f32 = 0.02;
/// ...for two to four looks...
const MIN_LOOKS: i32 = 2;
const LOOKS_SPREAD: i32 = 3;
/// ...of 80 to 99 ticks each.
const LOOK_TICKS: i32 = 80;
const LOOK_TICKS_SPREAD: i32 = 20;

/// Vanilla `SeekShelterGoal`: in daylight a fox checks for shelter this often, in ticks.
/// It starts at the reduced delay, but resets to the full one.
const SHELTER_CHECK_INTERVAL: i32 = 100;

/// Vanilla `FoxAlertableEntitiesSelector`: what keeps a fox from resting.
fn keeps_alert(target: &dyn LivingEntity, fox: Option<&dyn LivingEntity>) -> bool {
    if target.downcast_ref::<FoxEntity>().is_some() {
        return false;
    }
    if target.downcast_ref::<ChickenEntity>().is_some()
        || target.downcast_ref::<RabbitEntity>().is_some()
        || target.is_monster()
    {
        return true;
    }
    if let Some(tamable) = target.as_tamable_animal() {
        return !tamable.is_tame();
    }
    if target
        .as_player()
        .is_some_and(|player| player.is_spectator() || player.game_mode() == GameType::Creative)
    {
        return false;
    }
    let trusted = fox
        .and_then(|fox| fox.downcast_ref::<FoxEntity>())
        .is_some_and(|fox| fox.trusts(target));
    !trusted && !target.is_sleeping() && !target.is_discrete()
}

/// Vanilla `FoxBehaviorGoal.hasShelter`: the sky is hidden above the fox's head, where it
/// would walk.
fn has_shelter(fox: &FoxEntity) -> bool {
    let Some(world) = fox.level() else {
        return false;
    };
    let position = fox.position();
    let head = BlockPos::containing(position.x, fox.bounding_box().max_y(), position.z);
    !world.can_see_sky(head) && fox.get_walk_target_value(head) >= 0.0
}

/// Vanilla `FoxBehaviorGoal.alertable`: something near keeps the fox alert.
fn alertable(fox: &FoxEntity) -> bool {
    let Some(world) = fox.level() else {
        return false;
    };
    let targeting = TargetingConditions::for_combat()
        .range(ALERT_RANGE)
        .ignore_line_of_sight()
        .targeter_selector(|target, _, fox| keeps_alert(target, fox));
    let search_box = fox
        .bounding_box()
        .inflate_xyz(ALERT_RANGE, ALERT_RANGE_Y, ALERT_RANGE);
    world.has_entity_in_aabb_matching(&search_box, |entity| {
        entity
            .as_living_entity()
            .is_some_and(|living| targeting.test(world.as_ref(), Some(fox), living))
    })
}

/// Vanilla `SleepGoal`: a still fox in shelter by day, with nothing around to keep it
/// alert, falls asleep after a while.
pub(in super::super) struct SleepGoal {
    countdown: i32,
}

impl SleepGoal {
    pub(in super::super) fn new() -> Self {
        Self {
            countdown: rand::random_range(0..WAIT_TIME_BEFORE_SLEEP),
        }
    }

    /// Waits out the countdown, then whether it is a sheltered, quiet day.
    fn can_sleep(&mut self, fox: &FoxEntity) -> bool {
        if self.countdown > 0 {
            self.countdown -= 1;
            return false;
        }
        fox.level().is_some_and(|world| world.is_bright_outside())
            && has_shelter(fox)
            && !alertable(fox)
            && !fox.is_in_powder_snow()
    }
}

impl Goal for SleepGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK | GoalControls::JUMP
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fox) = fox(mob) else {
            return false;
        };
        let input = mob.travel_input();
        if input.sideways() != 0.0 || input.vertical() != 0.0 || input.forward() != 0.0 {
            return false;
        }
        self.can_sleep(fox) || fox.is_sleeping()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        fox(mob).is_some_and(|fox| self.can_sleep(fox))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(fox) = fox(mob) else {
            return;
        };
        fox.set_sitting(false);
        fox.set_is_crouching(false);
        fox.set_is_interested(false);
        fox.set_jumping(false);
        fox.set_sleeping(true);
        mob.mob_base().navigation().lock().stop();
        mob.mob_base()
            .controls()
            .lock()
            .move_control
            .set_wanted_position(mob.position(), 0.0);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.countdown = rand::random_range(0..WAIT_TIME_BEFORE_SLEEP);
        if let Some(fox) = fox(mob) {
            fox.clear_states();
        }
    }
}

/// Vanilla `PerchAndSearchGoal`: an idle fox sits and looks around a few times.
pub(in super::super) struct PerchAndSearchGoal {
    rel_x: f64,
    rel_z: f64,
    look_time: i32,
    looks_remaining: i32,
}

impl PerchAndSearchGoal {
    pub(in super::super) const fn new() -> Self {
        Self {
            rel_x: 0.0,
            rel_z: 0.0,
            look_time: 0,
            looks_remaining: 0,
        }
    }

    /// Picks a new direction and how long to look that way.
    fn reset_look(&mut self) {
        let angle = TAU * rand::random::<f64>();
        self.rel_x = angle.cos();
        self.rel_z = angle.sin();
        self.look_time = reduced_tick_delay(LOOK_TICKS + rand::random_range(0..LOOK_TICKS_SPREAD));
    }
}

impl Goal for PerchAndSearchGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fox) = fox(mob) else {
            return false;
        };
        mob.last_hurt_by_mob().is_none()
            && rand::random::<f32>() < PERCH_CHANCE
            && !fox.is_sleeping()
            && mob.target().is_none()
            && mob.mob_base().navigation().lock().is_done()
            && !alertable(fox)
            && !fox.is_pouncing()
            && !fox.is_crouching()
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        self.looks_remaining > 0
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.reset_look();
        self.looks_remaining = MIN_LOOKS + rand::random_range(0..LOOKS_SPREAD);
        if let Some(fox) = fox(mob) {
            fox.set_sitting(true);
        }
        mob.mob_base().navigation().lock().stop();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.set_sitting(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        self.look_time -= 1;
        if self.look_time <= 0 {
            self.looks_remaining -= 1;
            self.reset_look();
        }
        let position = mob.position();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(
                position.x + self.rel_x,
                mob.get_eye_y(),
                position.z + self.rel_z,
            ),
            mob.max_head_y_rot(),
            mob.max_head_x_rot(),
        );
    }
}

/// Vanilla `SeekShelterGoal`, a `FleeSunGoal`: from thunder at once, and by day from the
/// open sky outside villages now and then.
pub(in super::super) struct SeekShelterGoal {
    inner: FleeSunGoal,
    interval: i32,
}

impl SeekShelterGoal {
    pub(in super::super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: FleeSunGoal::new(speed_modifier),
            interval: reduced_tick_delay(SHELTER_CHECK_INTERVAL),
        }
    }
}

impl Goal for SeekShelterGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(fox), Some(world)) = (fox(mob), mob.level()) else {
            return false;
        };
        if fox.is_sleeping() || mob.target().is_some() {
            return false;
        }
        let pos = mob.block_position();
        if world.is_thundering() && world.can_see_sky(pos) {
            return self.inner.set_wanted_pos(mob, &world);
        }
        if self.interval > 0 {
            self.interval -= 1;
            return false;
        }
        self.interval = SHELTER_CHECK_INTERVAL;
        world.is_bright_outside()
            && world.can_see_sky(pos)
            && !world.is_village(pos)
            && self.inner.set_wanted_pos(mob, &world)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.clear_states();
        }
        self.inner.start(mob);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};

    use super::keeps_alert;
    use crate::entity::EntityReference;
    use crate::entity::entities::WolfEntity;
    use crate::entity::{TamableAnimal as _, next_entity_id};

    #[test]
    fn an_untamed_tamable_animal_keeps_a_fox_alert_and_a_tamed_one_does_not() {
        init_vanilla_registry();
        let wolf = Arc::new(WolfEntity::new(
            &vanilla_entities::WOLF,
            next_entity_id(),
            DVec3::ZERO,
            Weak::new(),
        ));
        assert!(keeps_alert(wolf.as_ref(), None));

        wolf.set_owner_reference(Some(EntityReference::from_uuid(uuid::Uuid::from_u128(1))));
        wolf.set_tame(true, false);
        assert!(!keeps_alert(wolf.as_ref(), None));
    }
}
