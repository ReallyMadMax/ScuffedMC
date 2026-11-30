use std::sync::Arc;

use glam::DVec3;

use super::{Goal, GoalControls, reduced_tick_delay};
use crate::entity::{Entity, MoverType, PathfinderMob, SharedEntity};

/// Vanilla `FollowPlayerRiddenEntityGoal`: ridden entities are looked for this far around
/// the mob's box, in blocks.
const SEARCH_RANGE: f64 = 5.0;
/// Extra swimming speed while heading for the ridden entity, and while racing along.
const GO_TO_ENTITY_SPEED: f32 = 0.015;
const GO_IN_ENTITY_DIRECTION_SPEED: f32 = 0.01;
/// Ticks between path recalculations, before vanilla's reduced tick delay.
const RECALCULATE_PATH_INTERVAL: i32 = 10;
/// It races along once within this many blocks of the player, and heads back past this.
const START_RACING_DISTANCE: f32 = 4.0;
const STOP_RACING_DISTANCE: f32 = 12.0;
/// While racing it aims this many blocks ahead of the player.
const RACE_AHEAD_DISTANCE: i32 = 10;
const PATH_SPEED_MODIFIER: f64 = 1.0;
/// Vanilla `Entity.hasMovedHorizontallyRecently`: movement smaller than this is none.
const MOVED_HORIZONTALLY_EPSILON: f64 = 1.0e-5_f32 as f64;

/// The two phases of following (vanilla `FollowPlayerRiddenEntityGoal.FollowEntityGoal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FollowEntityGoal {
    GoToEntity,
    GoInEntityDirection,
}

/// Swims alongside entities a moving player rides, like dolphins escorting boats.
pub struct FollowPlayerRiddenEntityGoal {
    is_entity_to_follow: fn(&dyn Entity) -> bool,
    time_to_recalc_path: i32,
    following: Option<SharedEntity>,
    current_goal: FollowEntityGoal,
}

impl FollowPlayerRiddenEntityGoal {
    /// Follows entities `is_entity_to_follow` accepts (vanilla's `entityTypeToFollow`
    /// class).
    #[must_use]
    pub const fn new(is_entity_to_follow: fn(&dyn Entity) -> bool) -> Self {
        Self {
            is_entity_to_follow,
            time_to_recalc_path: 0,
            following: None,
            current_goal: FollowEntityGoal::GoToEntity,
        }
    }

    /// Vanilla `Entity.hasMovedHorizontallyRecently`.
    fn has_moved_horizontally_recently(entity: &dyn Entity) -> bool {
        let speed = entity.base().known_speed();
        (speed.x * speed.x + speed.z * speed.z).sqrt().abs() > MOVED_HORIZONTALLY_EPSILON
    }

    /// The followable entities near `mob`.
    fn followable_entities(&self, mob: &dyn PathfinderMob) -> Vec<SharedEntity> {
        let Some(world) = mob.level() else {
            return Vec::new();
        };
        world.get_entities_of_class_matching(
            &mob.bounding_box().inflate(SEARCH_RANGE),
            self.is_entity_to_follow,
        )
    }

    fn controlling_player(entity: &SharedEntity) -> Option<SharedEntity> {
        entity
            .controlling_passenger()
            .filter(|passenger| passenger.as_player().is_some())
    }
}

impl Goal for FollowPlayerRiddenEntityGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self
            .following
            .as_ref()
            .is_some_and(|following| Self::has_moved_horizontally_recently(following.as_ref()))
        {
            return true;
        }

        self.followable_entities(mob).iter().any(|entity| {
            Self::controlling_player(entity)
                .is_some_and(|player| Self::has_moved_horizontally_recently(player.as_ref()))
        })
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        self.following.as_ref().is_some_and(|following| {
            following.is_passenger() && Self::has_moved_horizontally_recently(following.as_ref())
        })
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(player) = self
            .followable_entities(mob)
            .iter()
            .find_map(Self::controlling_player)
        {
            self.following = Some(player);
        }
        self.time_to_recalc_path = 0;
        self.current_goal = FollowEntityGoal::GoToEntity;
    }

    fn stop(&mut self, _mob: &dyn PathfinderMob) {
        self.following = None;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let speed = if self.current_goal == FollowEntityGoal::GoInEntityDirection {
            GO_IN_ENTITY_DIRECTION_SPEED
        } else {
            GO_TO_ENTITY_SPEED
        };
        let input = mob.travel_input();
        mob.move_relative(
            speed,
            DVec3::new(
                f64::from(input.sideways()),
                f64::from(input.vertical()),
                f64::from(input.forward()),
            ),
        );
        let _ = Arc::clone(entity).move_entity(MoverType::SelfMovement, mob.velocity());

        self.time_to_recalc_path -= 1;
        if self.time_to_recalc_path > 0 {
            return;
        }
        let Some(following) = self.following.clone() else {
            return;
        };
        self.time_to_recalc_path = reduced_tick_delay(RECALCULATE_PATH_INTERVAL);
        let distance = mob.position().distance(following.position()) as f32;
        match self.current_goal {
            FollowEntityGoal::GoToEntity => {
                let behind = following
                    .block_position()
                    .relative(following.direction_yaw().opposite())
                    .offset(0, -1, 0);
                mob.move_to_pos(behind.0.as_dvec3(), PATH_SPEED_MODIFIER);
                if distance < START_RACING_DISTANCE {
                    self.time_to_recalc_path = 0;
                    self.current_goal = FollowEntityGoal::GoInEntityDirection;
                }
            }
            FollowEntityGoal::GoInEntityDirection => {
                let go_to = following
                    .block_position()
                    .relative_n(following.motion_direction(), RACE_AHEAD_DISTANCE);
                mob.move_to_pos(
                    DVec3::new(
                        f64::from(go_to.x()),
                        f64::from(go_to.y() - 1),
                        f64::from(go_to.z()),
                    ),
                    PATH_SPEED_MODIFIER,
                );
                if distance > STOP_RACING_DISTANCE {
                    self.time_to_recalc_path = 0;
                    self.current_goal = FollowEntityGoal::GoToEntity;
                }
            }
        }
    }
}
