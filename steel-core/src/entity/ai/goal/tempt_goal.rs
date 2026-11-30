use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_attributes;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{Entity, LivingEntity, PathfinderMob, SharedEntity};
use crate::player::Player;

const DEFAULT_STOP_DISTANCE: f64 = 2.5;
/// Vanilla `SulfurCubeTemptGoal.navigateTowards`: `lookAt(player, 10.0F, 10.0F)`.
const CUBE_MOB_LOOK_MAX_TURN: f32 = 10.0;

type TemptItemPredicate = Box<dyn Fn(&dyn PathfinderMob, &ItemStack) -> bool + Send + Sync>;

/// How a tempted mob moves towards the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TemptNavigation {
    /// Paths to the player.
    Path,
    /// Vanilla `TemptGoal.ForNonPathfinders`: steers the move control straight
    /// towards a random point on the way to the player's eyes.
    MoveControl,
    /// Vanilla `SulfurCube.SulfurCubeTemptGoal`: a cube mob turns to the player and hops
    /// that way, looking only.
    CubeMob,
}

pub struct TemptGoal {
    player: Option<Arc<Player>>,
    player_position: DVec3,
    player_yaw: f32,
    player_pitch: f32,
    speed_modifier: f64,
    calm_down: i32,
    is_running: bool,
    items: TemptItemPredicate,
    can_scare: bool,
    /// Whether the mob is still shy enough to be scared, as vanilla subclasses override
    /// `canScare`.
    scare_condition: fn(&dyn PathfinderMob) -> bool,
    stop_distance: f64,
    navigation: TemptNavigation,
}

impl TemptGoal {
    #[must_use]
    pub(crate) fn new(
        speed_modifier: f64,
        items: impl Fn(&ItemStack) -> bool + Send + Sync + 'static,
        can_scare: bool,
    ) -> Self {
        Self::with_stop_distance(speed_modifier, items, can_scare, DEFAULT_STOP_DISTANCE)
    }

    #[must_use]
    pub(crate) fn with_stop_distance(
        speed_modifier: f64,
        items: impl Fn(&ItemStack) -> bool + Send + Sync + 'static,
        can_scare: bool,
        stop_distance: f64,
    ) -> Self {
        Self::with_navigation(
            speed_modifier,
            move |_, item_stack| items(item_stack),
            can_scare,
            stop_distance,
            TemptNavigation::Path,
        )
    }

    /// Vanilla `TemptGoal.ForNonPathfinders`, whose item predicate may depend on the
    /// tempted mob.
    #[must_use]
    pub(crate) fn for_non_pathfinders(
        speed_modifier: f64,
        items: impl Fn(&dyn PathfinderMob, &ItemStack) -> bool + Send + Sync + 'static,
        can_scare: bool,
        stop_distance: f64,
    ) -> Self {
        Self::with_navigation(
            speed_modifier,
            items,
            can_scare,
            stop_distance,
            TemptNavigation::MoveControl,
        )
    }

    /// Vanilla `SulfurCube.SulfurCubeTemptGoal`, a `ForNonPathfinders` goal for cube mobs.
    #[must_use]
    pub(crate) fn for_cube_mobs(
        speed_modifier: f64,
        items: impl Fn(&dyn PathfinderMob, &ItemStack) -> bool + Send + Sync + 'static,
        can_scare: bool,
        stop_distance: f64,
    ) -> Self {
        Self::with_navigation(
            speed_modifier,
            items,
            can_scare,
            stop_distance,
            TemptNavigation::CubeMob,
        )
    }

    fn with_navigation(
        speed_modifier: f64,
        items: impl Fn(&dyn PathfinderMob, &ItemStack) -> bool + Send + Sync + 'static,
        can_scare: bool,
        stop_distance: f64,
        navigation: TemptNavigation,
    ) -> Self {
        Self {
            player: None,
            player_position: DVec3::ZERO,
            player_yaw: 0.0,
            player_pitch: 0.0,
            speed_modifier,
            calm_down: 0,
            is_running: false,
            items: Box::new(items),
            can_scare,
            scare_condition: |_| true,
            stop_distance,
            navigation,
        }
    }

    /// Only scares a mob `scare_condition` accepts.
    #[must_use]
    pub(crate) fn with_scare_condition(
        mut self,
        scare_condition: fn(&dyn PathfinderMob) -> bool,
    ) -> Self {
        self.scare_condition = scare_condition;
        self
    }

    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.is_running
    }

    /// The player the mob follows, as vanilla subclasses read `this.player`.
    #[must_use]
    pub(crate) const fn player(&self) -> Option<&Arc<Player>> {
        self.player.as_ref()
    }

    fn should_follow(&self, mob: &dyn PathfinderMob, player: &dyn LivingEntity) -> bool {
        player.is_holding(&mut |item_stack| (self.items)(mob, item_stack))
    }

    fn stop_navigation(&self, mob: &dyn PathfinderMob) {
        match self.navigation {
            TemptNavigation::Path => mob.mob_base().navigation().lock().stop(),
            TemptNavigation::MoveControl => {
                mob.mob_base().controls().lock().move_control.set_wait();
            }
            TemptNavigation::CubeMob => {
                mob.mob_base()
                    .controls()
                    .lock()
                    .move_control
                    .set_wanted_movement(0.0);
            }
        }
    }

    fn navigate_towards(&self, mob: &dyn PathfinderMob, player: &Player) {
        match self.navigation {
            TemptNavigation::Path => {
                mob.move_to_pos(player.position(), self.speed_modifier);
            }
            TemptNavigation::MoveControl => {
                let player_position = player.position();
                let eye_position =
                    DVec3::new(player_position.x, player.get_eye_y(), player_position.z);
                let target =
                    (eye_position - mob.position()) * rand::random::<f64>() + mob.position();
                mob.mob_base()
                    .controls()
                    .lock()
                    .move_control
                    .set_wanted_position(target, self.speed_modifier);
            }
            TemptNavigation::CubeMob => {
                mob.look_at_turning(player, CUBE_MOB_LOOK_MAX_TURN, CUBE_MOB_LOOK_MAX_TURN);
                if let Some(cube_mob) = mob.as_cube_mob() {
                    cube_mob
                        .cube_mob_base()
                        .move_control()
                        .lock()
                        .set_direction(mob.rotation().0, true);
                }
            }
        }
    }

    fn can_scare(&self, mob: &dyn PathfinderMob) -> bool {
        self.can_scare && (self.scare_condition)(mob)
    }

    const fn targeting_conditions(range: f64) -> TargetingConditions {
        TargetingConditions::for_non_combat()
            .ignore_line_of_sight()
            .range(range)
    }

    fn update_player_scare_state(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(player) = &self.player else {
            return false;
        };

        if mob.position().distance_squared(player.position()) < 36.0 {
            if player.position().distance_squared(self.player_position) > 0.01 {
                return false;
            }

            let (yaw, pitch) = player.rotation();
            if (pitch - self.player_pitch).abs() > 5.0 || (yaw - self.player_yaw).abs() > 5.0 {
                return false;
            }
        } else {
            self.player_position = player.position();
        }

        let (yaw, pitch) = player.rotation();
        self.player_yaw = yaw;
        self.player_pitch = pitch;
        true
    }
}

impl Goal for TemptGoal {
    fn controls(&self) -> GoalControls {
        if self.navigation == TemptNavigation::CubeMob {
            return GoalControls::LOOK;
        }
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self.calm_down > 0 {
            self.calm_down -= 1;
            return false;
        }

        let Some(world) = mob.level() else {
            return false;
        };
        let range = mob
            .attributes()
            .lock()
            .required_value(vanilla_attributes::TEMPT_RANGE);
        let targeting_conditions = Self::targeting_conditions(range);
        self.player = world.nearest_player(mob.position(), range, |player| {
            targeting_conditions.test(world.as_ref(), Some(mob), player)
                && self.should_follow(mob, player)
        });
        self.player.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self.can_scare(mob) && !self.update_player_scare_state(mob) {
            return false;
        }

        self.can_use(mob)
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        if let Some(player) = &self.player {
            self.player_position = player.position();
        }
        self.is_running = true;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.player = None;
        self.stop_navigation(mob);
        self.calm_down = reduced_tick_delay(100);
        self.is_running = false;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(player) = &self.player else {
            return;
        };

        let player_position = player.position();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(player_position.x, player.get_eye_y(), player_position.z),
            mob.max_head_y_rot() + 20.0,
            mob.max_head_x_rot(),
        );

        if mob.position().distance_squared(player_position)
            < self.stop_distance * self.stop_distance
        {
            self.stop_navigation(mob);
        } else {
            self.navigate_towards(mob, player);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use steel_registry::item_stack::ItemStack;
    use steel_registry::{init_vanilla_registry, vanilla_entities, vanilla_items};

    use super::*;
    use crate::entity::entities::PigEntity;
    use crate::inventory::equipment::EquipmentSlot;

    #[test]
    fn tempt_goal_uses_move_and_look_controls() {
        let goal = TemptGoal::new(1.2, |_| false, false);

        assert_eq!(goal.controls(), GoalControls::MOVE | GoalControls::LOOK);
        assert!(!goal.is_running());
    }

    #[test]
    fn tempt_goal_should_follow_checks_both_hands() {
        init_vanilla_registry();
        let goal = TemptGoal::new(
            1.2,
            |item_stack| item_stack.is(&vanilla_items::CARROT),
            false,
        );
        let pig = PigEntity::new(&vanilla_entities::PIG, 1, DVec3::ZERO, Weak::new());

        assert!(!goal.should_follow(&pig, &pig));

        pig.with_equipment_slot_mut(EquipmentSlot::OffHand, &mut |item_stack| {
            *item_stack = ItemStack::new(&vanilla_items::CARROT);
        });

        assert!(goal.should_follow(&pig, &pig));
    }
}
