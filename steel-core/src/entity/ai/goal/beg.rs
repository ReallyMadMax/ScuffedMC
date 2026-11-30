//! Vanilla `BegGoal`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_items;
use steel_utils::Downcast as _;
use steel_utils::types::InteractionHand;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::WolfEntity;
use crate::entity::{Animal as _, Entity as _, PathfinderMob, SharedEntity};
use crate::player::Player;

/// Vanilla `BegGoal.start`: a wolf begs for 40 to 79 ticks at a time.
const MIN_LOOK_TICKS: i32 = 40;
const LOOK_TICKS_SPREAD: i32 = 40;
/// Vanilla `setLookAt(..., 10.0F, ...)`.
const LOOK_Y_MAX_ROT_SPEED: f32 = 10.0;

/// Vanilla `BegGoal`: a wolf tilts its head at a nearby player holding a bone or its food.
pub struct BegGoal {
    player: Option<Arc<Player>>,
    look_distance: f64,
    look_time: i32,
}

impl BegGoal {
    #[must_use]
    pub(crate) const fn new(look_distance: f64) -> Self {
        Self {
            player: None,
            look_distance,
            look_time: 0,
        }
    }

    fn wolf(mob: &dyn PathfinderMob) -> Option<&WolfEntity> {
        mob.downcast_ref::<WolfEntity>()
    }

    /// Vanilla `playerHoldingInteresting`: a bone or wolf food in either hand.
    fn player_holding_interesting(wolf: &WolfEntity, player: &Player) -> bool {
        let inventory = player.inventory.lock();
        [InteractionHand::MainHand, InteractionHand::OffHand]
            .into_iter()
            .any(|hand| {
                let item_stack = inventory.get_item_in_hand(hand);
                item_stack.is(&vanilla_items::BONE) || wolf.is_food(item_stack)
            })
    }
}

impl Goal for BegGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(wolf), Some(world)) = (Self::wolf(mob), mob.level()) else {
            return false;
        };
        let targeting = TargetingConditions::for_non_combat().range(self.look_distance);
        self.player = world.nearest_player(mob.position(), self.look_distance, |player| {
            targeting.test(world.as_ref(), Some(mob), player)
        });
        self.player
            .as_ref()
            .is_some_and(|player| Self::player_holding_interesting(wolf, player))
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(wolf), Some(player)) = (Self::wolf(mob), &self.player) else {
            return false;
        };
        if !player.is_alive() {
            return false;
        }
        if mob.position().distance_squared(player.position())
            > self.look_distance * self.look_distance
        {
            return false;
        }
        self.look_time > 0 && Self::player_holding_interesting(wolf, player)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(wolf) = Self::wolf(mob) {
            wolf.set_is_interested(true);
        }
        self.look_time =
            reduced_tick_delay(MIN_LOOK_TICKS + rand::random_range(0..LOOK_TICKS_SPREAD));
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(wolf) = Self::wolf(mob) {
            wolf.set_is_interested(false);
        }
        self.player = None;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(player) = &self.player {
            let position = player.position();
            mob.mob_base().controls().lock().look_control.set_look_at(
                DVec3::new(position.x, player.get_eye_y(), position.z),
                LOOK_Y_MAX_ROT_SPEED,
                mob.max_head_x_rot(),
            );
        }
        self.look_time -= 1;
    }
}
