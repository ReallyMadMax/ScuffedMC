//! Vanilla `SpearUseGoal`: a monster holding a kinetic weapon closes in on its target,
//! raises the weapon and charges, then backs off to charge again.

use glam::DVec3;
use steel_registry::data_components::components::KineticWeapon;
use steel_registry::data_components::vanilla_components::KINETIC_WEAPON;
use steel_utils::types::InteractionHand;

use super::random_pos::land_random_pos_away_between;
use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::{Mob, PathfinderMob, SharedEntity, mob_item_use};
use crate::inventory::equipment::EquipmentSlot;

/// The retreat after a charge ends between these distances (plus the mount offset)
/// from the target.
const MIN_REPOSITION_DISTANCE: f64 = 6.0;
const MAX_REPOSITION_DISTANCE: f64 = 7.0;
/// The retreat once the weapon is lowered ends between these distances.
const MIN_COOLDOWN_DISTANCE: f64 = 9.0;
const MAX_COOLDOWN_DISTANCE: f64 = 11.0;
/// Vanilla `Math.max(1.0, ...)` keeps the cooldown retreat at least a block long.
const MIN_COOLDOWN_RETREAT: f64 = 1.0;
const AWAY_POS_VERTICAL_DIST: i32 = 7;
/// Riding mobs keep this much more distance, for the mount's size.
const MOUNTED_EXTRA_DISTANCE: f64 = 2.0;
const MAX_FLEEING_TICKS: i32 = 100;
const LOOK_MAX_ROTATION: f32 = 30.0;

/// Vanilla `SpearUseGoal.SpearUseState`: the phases of one charge.
#[derive(Debug, Default)]
pub(crate) struct SpearUseState {
    /// Ticks left with the weapon raised; negative before engaging.
    engage_time: i32,
    /// Ticks spent retreating after the weapon is lowered; negative before that.
    fleeing_time: i32,
    away_pos: Option<DVec3>,
    done: bool,
}

impl SpearUseState {
    const fn new() -> Self {
        Self {
            engage_time: -1,
            fleeing_time: -1,
            away_pos: None,
            done: false,
        }
    }

    const fn not_engaged_yet(&self) -> bool {
        self.engage_time < 0
    }

    const fn start_engagement(&mut self, spear_down_time: i32) {
        self.engage_time = spear_down_time;
    }

    /// Counts down the raised weapon; true on the tick it comes down.
    const fn tick_and_check_engagement(&mut self) -> bool {
        if self.engage_time > 0 {
            self.engage_time -= 1;
            if self.engage_time == 0 {
                return true;
            }
        }
        false
    }

    /// Counts the retreat; true (and done) once it has lasted too long.
    const fn tick_and_check_fleeing(&mut self) -> bool {
        if self.fleeing_time > 0 {
            self.fleeing_time += 1;
            if self.fleeing_time > reduced_tick_delay(MAX_FLEEING_TICKS) {
                self.done = true;
                return true;
            }
        }
        false
    }
}

/// Vanilla `SpearUseGoal`.
pub(crate) struct SpearUseGoal {
    state: Option<SpearUseState>,
    speed_modifier_when_charging: f64,
    speed_modifier_when_repositioning: f64,
    approach_distance_sq: f32,
    target_in_range_radius_sq: f32,
}

impl SpearUseGoal {
    #[must_use]
    pub(crate) const fn new(
        speed_modifier_when_charging: f64,
        speed_modifier_when_repositioning: f64,
        approach_distance: f32,
        target_in_range_radius: f32,
    ) -> Self {
        Self {
            state: None,
            speed_modifier_when_charging,
            speed_modifier_when_repositioning,
            approach_distance_sq: approach_distance * approach_distance,
            target_in_range_radius_sq: target_in_range_radius * target_in_range_radius,
        }
    }

    fn able_to_attack(mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some() && Self::main_hand_kinetic_use_duration(mob).is_some()
    }

    /// The main-hand kinetic weapon's damage window, if the mob holds one.
    fn main_hand_kinetic_use_duration(mob: &dyn PathfinderMob) -> Option<i32> {
        let mut duration = None;
        mob.with_equipment_slot(EquipmentSlot::MainHand, &mut |stack| {
            duration = stack
                .get(KINETIC_WEAPON)
                .map(KineticWeapon::compute_damage_use_duration);
        });
        duration
    }

    /// A position between `min` and `max` blocks from `target`, away from it.
    fn pos_away(mob: &dyn PathfinderMob, min: f64, max: f64, target: DVec3) -> Option<DVec3> {
        land_random_pos_away_between(mob, min, max, AWAY_POS_VERTICAL_DIST, target)
    }
}

impl Goal for SpearUseGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::able_to_attack(mob) && !mob.is_using_item()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.state.as_ref().is_some_and(|state| !state.done) && Self::able_to_attack(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.set_aggressive(true);
        self.state = Some(SpearUseState::new());
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
        mob.set_aggressive(false);
        self.state = None;
        mob_item_use::stop_using_item(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let Some(target) = mob.target() else {
            return;
        };
        let target_position = target.position();
        let target_dist_sqr = mob.position().distance_squared(target_position);
        // Vanilla's root vehicle is the mob itself when it rides nothing.
        let speed_modifier = mob.root_vehicle().map_or_else(
            || mob.charge_speed_modifier(),
            |root| root.as_mob().map_or(1.0, Mob::charge_speed_modifier),
        );
        let speed_modifier = f64::from(speed_modifier);
        let mount_distance = if mob.is_passenger() {
            MOUNTED_EXTRA_DISTANCE
        } else {
            0.0
        };
        mob.look_at_turning(target.as_ref(), LOOK_MAX_ROTATION, LOOK_MAX_ROTATION);
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(target_position.x, target.get_eye_y(), target_position.z),
            LOOK_MAX_ROTATION,
            LOOK_MAX_ROTATION,
        );

        if state.not_engaged_yet() {
            if target_dist_sqr > f64::from(self.approach_distance_sq) {
                mob.move_to_pos(
                    target_position,
                    speed_modifier * self.speed_modifier_when_repositioning,
                );
                return;
            }
            let use_duration = Self::main_hand_kinetic_use_duration(mob).unwrap_or(0);
            state.start_engagement(reduced_tick_delay(use_duration));
            mob_item_use::start_using_item(mob, InteractionHand::MainHand);
        }

        if state.tick_and_check_engagement() {
            mob_item_use::stop_using_item(mob);
            let distance = target_dist_sqr.sqrt();
            state.away_pos = Self::pos_away(
                mob,
                (MIN_COOLDOWN_DISTANCE + mount_distance - distance).max(0.0),
                (MAX_COOLDOWN_DISTANCE + mount_distance - distance).max(MIN_COOLDOWN_RETREAT),
                target_position,
            );
            state.fleeing_time = 1;
        }

        if state.tick_and_check_fleeing() {
            return;
        }
        if let Some(away_pos) = state.away_pos {
            mob.move_to_pos(
                away_pos,
                speed_modifier * self.speed_modifier_when_repositioning,
            );
            if mob.mob_base().navigation().lock().is_done() {
                if state.fleeing_time > 0 {
                    state.done = true;
                    return;
                }
                state.away_pos = None;
            }
        } else {
            mob.move_to_pos(
                target_position,
                speed_modifier * self.speed_modifier_when_charging,
            );
            if target_dist_sqr < f64::from(self.target_in_range_radius_sq)
                || mob.mob_base().navigation().lock().is_done()
            {
                let distance = target_dist_sqr.sqrt();
                state.away_pos = Self::pos_away(
                    mob,
                    MIN_REPOSITION_DISTANCE + mount_distance - distance,
                    MAX_REPOSITION_DISTANCE + mount_distance - distance,
                    target_position,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use glam::DVec3;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{init_vanilla_registry, vanilla_entities, vanilla_items};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::LivingEntity as _;
    use crate::entity::entities::PigEntity;

    const APPROACH_DISTANCE: f32 = 10.0;
    const TARGET_IN_RANGE_RADIUS: f32 = 2.0;

    fn goal() -> SpearUseGoal {
        SpearUseGoal::new(1.0, 1.0, APPROACH_DISTANCE, TARGET_IN_RANGE_RADIUS)
    }

    fn pig(id: i32, position: DVec3) -> Arc<PigEntity> {
        Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            id,
            position,
            Weak::new(),
        ))
    }

    fn hold_spear(mob: &PigEntity) {
        mob.with_equipment_slot_mut(EquipmentSlot::MainHand, &mut |stack| {
            *stack = ItemStack::new(&vanilla_items::IRON_SPEAR);
        });
    }

    #[test]
    fn spear_use_needs_a_target_and_a_kinetic_main_hand() {
        init_vanilla_registry();
        let mut goal = goal();
        let mob = pig(1, DVec3::ZERO);
        let target: SharedEntity = pig(2, DVec3::new(3.0, 0.0, 0.0));

        hold_spear(&mob);
        assert!(!goal.can_use(mob.as_ref()));

        assert!(mob.set_target(Some(&target)));
        assert!(goal.can_use(mob.as_ref()));

        mob.with_equipment_slot_mut(EquipmentSlot::MainHand, &mut |stack| {
            *stack = ItemStack::new(&vanilla_items::IRON_SWORD);
        });
        assert!(!goal.can_use(mob.as_ref()));
    }

    #[test]
    fn spear_use_raises_the_weapon_once_within_approach_distance() {
        init_vanilla_registry();
        init_behaviors();
        let mut goal = goal();
        let mob = pig(1, DVec3::ZERO);
        let entity: SharedEntity = Arc::<PigEntity>::clone(&mob);
        hold_spear(&mob);

        let far_target: SharedEntity = pig(2, DVec3::new(20.0, 0.0, 0.0));
        assert!(mob.set_target(Some(&far_target)));
        goal.start(mob.as_ref());
        goal.tick(mob.as_ref(), &entity);
        assert!(!mob.living_base().is_using_item());

        let near_target: SharedEntity = pig(3, DVec3::new(5.0, 0.0, 0.0));
        assert!(mob.set_target(Some(&near_target)));
        goal.tick(mob.as_ref(), &entity);
        assert!(mob.living_base().is_using_item());
        let spear = ItemStack::new(&vanilla_items::IRON_SPEAR);
        let damage_window = spear
            .get(KINETIC_WEAPON)
            .expect("spears are kinetic weapons")
            .compute_damage_use_duration();
        let state = goal.state.as_ref().expect("the goal is running");
        // One tick of the raised weapon has already passed.
        assert_eq!(state.engage_time, reduced_tick_delay(damage_window) - 1);

        goal.stop(mob.as_ref());
        assert!(!mob.living_base().is_using_item());
    }

    #[test]
    fn spear_use_state_lowers_the_weapon_then_gives_up_retreating() {
        let mut state = SpearUseState::new();
        assert!(state.not_engaged_yet());
        state.start_engagement(2);
        assert!(!state.tick_and_check_engagement());
        assert!(state.tick_and_check_engagement());
        assert!(!state.tick_and_check_engagement());

        state.fleeing_time = 1;
        let max_fleeing = reduced_tick_delay(MAX_FLEEING_TICKS);
        for _ in 1..max_fleeing {
            assert!(!state.tick_and_check_fleeing());
        }
        assert!(state.tick_and_check_fleeing());
        assert!(state.done);
    }
}
