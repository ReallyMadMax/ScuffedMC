//! Vanilla `RangedCrossbowAttackGoal`: closes in, loads the crossbow, waits a moment and
//! fires once the target is in sight.

use glam::DVec3;
use steel_registry::data_components::ChargedProjectiles;
use steel_registry::data_components::vanilla_components::CHARGED_PROJECTILES;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;

use super::selector::{Goal, GoalControls};
use crate::behavior::items::CrossbowItem;
use crate::entity::{
    LivingEntity, PathfinderMob, SharedEntity, get_weapon_holding_hand, mob_item_use,
};

/// Vanilla `PATHFINDING_DELAY_RANGE`: re-path every one to two seconds.
const PATHFINDING_DELAY_MIN: i32 = 20;
const PATHFINDING_DELAY_MAX: i32 = 40;
/// Vanilla `seeTime < 5`: the target must be seen this long before shooting.
const MIN_SEE_TIME: i32 = 5;
/// Vanilla `20 + nextInt(20)`: the pause between loading and firing.
const ATTACK_DELAY_MIN: i32 = 20;
const ATTACK_DELAY_SPREAD: i32 = 20;
/// Vanilla `speedModifier * 0.5` while loaded.
const LOADED_SPEED_SCALE: f64 = 0.5;
const LOOK_MAX_ROT: f32 = 30.0;
/// Vanilla `performRangedAttack(target, 1.0F)`.
const ATTACK_POWER: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrossbowState {
    Uncharged,
    Charging,
    Charged,
    ReadyToAttack,
}

/// Vanilla `RangedCrossbowAttackGoal`.
pub(crate) struct RangedCrossbowAttackGoal {
    state: CrossbowState,
    speed_modifier: f64,
    attack_radius_sqr: f64,
    see_time: i32,
    attack_delay: i32,
    update_path_delay: i32,
}

impl RangedCrossbowAttackGoal {
    pub(crate) fn new(speed_modifier: f64, attack_radius: f32) -> Self {
        Self {
            state: CrossbowState::Uncharged,
            speed_modifier,
            attack_radius_sqr: f64::from(attack_radius * attack_radius),
            see_time: 0,
            attack_delay: 0,
            update_path_delay: 0,
        }
    }

    fn is_holding_crossbow(mob: &dyn PathfinderMob) -> bool {
        mob.is_holding(&mut |stack| stack.is(&vanilla_items::CROSSBOW))
    }

    fn is_valid_target(mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some_and(|target| {
            target
                .as_living_entity()
                .is_some_and(LivingEntity::is_alive)
        })
    }

    fn set_charging(mob: &dyn PathfinderMob, charging: bool) {
        if let Some(crossbow_mob) = mob.as_crossbow_attack_mob() {
            crossbow_mob.set_charging_crossbow(charging);
        }
    }
}

impl Goal for RangedCrossbowAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::is_valid_target(mob) && Self::is_holding_crossbow(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::is_valid_target(mob)
            && (self.can_use(mob) || !mob.mob_base().navigation().lock().is_done())
            && Self::is_holding_crossbow(mob)
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        mob.set_aggressive(false);
        let _ = mob.set_target(None);
        self.see_time = 0;
        if let Some(active) = mob.living_base().active_item_use() {
            mob_item_use::stop_using_item(mob);
            Self::set_charging(mob, false);
            mob.with_equipment_slot_mut(active.hand().into(), &mut |stack| {
                stack.set(CHARGED_PROJECTILES, ChargedProjectiles::empty());
            });
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(target) = mob.target() else {
            return;
        };
        let has_line_of_sight = mob.has_line_of_sight_cached(target.as_ref());
        let saw_target = self.see_time > 0;
        if has_line_of_sight != saw_target {
            self.see_time = 0;
        }
        if has_line_of_sight {
            self.see_time += 1;
        } else {
            self.see_time -= 1;
        }

        let target_position = target.position();
        let distance_sqr = mob.position().distance_squared(target_position);
        let needs_to_move = (distance_sqr > self.attack_radius_sqr || self.see_time < MIN_SEE_TIME)
            && self.attack_delay == 0;
        if needs_to_move {
            self.update_path_delay -= 1;
            if self.update_path_delay <= 0 {
                let speed = if self.state == CrossbowState::Uncharged {
                    self.speed_modifier
                } else {
                    self.speed_modifier * LOADED_SPEED_SCALE
                };
                mob.move_to_pos(target_position, speed);
                self.update_path_delay =
                    rand::random_range(PATHFINDING_DELAY_MIN..=PATHFINDING_DELAY_MAX);
            }
        } else {
            self.update_path_delay = 0;
            mob.mob_base().navigation().lock().stop();
        }

        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(target_position.x, target.get_eye_y(), target_position.z),
            LOOK_MAX_ROT,
            LOOK_MAX_ROT,
        );

        match self.state {
            CrossbowState::Uncharged => {
                if !needs_to_move {
                    mob_item_use::start_using_item(
                        mob,
                        get_weapon_holding_hand(mob, &vanilla_items::CROSSBOW),
                    );
                    self.state = CrossbowState::Charging;
                    Self::set_charging(mob, true);
                }
            }
            CrossbowState::Charging => {
                let active = mob.living_base().active_item_use();
                if active.is_none() {
                    self.state = CrossbowState::Uncharged;
                }
                let pull_time =
                    active.map_or(0, |active| active.duration() - active.remaining_ticks());
                let use_item = active.map_or_else(ItemStack::empty, |active| {
                    mob.equipment_in_slot(active.hand().into())
                });
                if pull_time >= CrossbowItem::charge_duration(&use_item, mob) {
                    mob_item_use::release_using_item(mob, entity);
                    self.state = CrossbowState::Charged;
                    self.attack_delay =
                        ATTACK_DELAY_MIN + rand::random_range(0..ATTACK_DELAY_SPREAD);
                    Self::set_charging(mob, false);
                }
            }
            CrossbowState::Charged => {
                self.attack_delay -= 1;
                if self.attack_delay == 0 {
                    self.state = CrossbowState::ReadyToAttack;
                }
            }
            CrossbowState::ReadyToAttack => {
                if has_line_of_sight {
                    if let Some(ranged) = mob.as_ranged_attack_mob() {
                        ranged.perform_ranged_attack(entity, &target, ATTACK_POWER);
                    }
                    self.state = CrossbowState::Uncharged;
                }
            }
        }
    }
}
