//! Vanilla `SulfurCube`'s goals: following food or swallowable blocks, and hopping to
//! swallowable items lying nearby.

use steel_utils::Downcast as _;

use super::SulfurCubeEntity;
use crate::entity::ai::goal::{Goal, GoalControls, TemptGoal};
use crate::entity::entities::ItemEntity;
use crate::entity::{AgeableMob, Entity, PathfinderMob, SharedEntity};

/// Vanilla `SulfurCubeTemptGoal(this, 1.0, ..., false, 1.0)`.
const TEMPT_SPEED_MODIFIER: f64 = 1.0;
const TEMPT_STOP_DISTANCE: f64 = 1.0;
/// Vanilla `SulfurCubeSearchForItemsGoal`: items within this many blocks each way.
const ITEM_SEARCH_RANGE: f64 = 8.0;
/// Vanilla `SulfurCubeSearchForItemsGoal.tick`: `lookAt(targetItem, 10.0F, 10.0F)`.
const ITEM_LOOK_MAX_TURN: f32 = 10.0;

/// Vanilla `SulfurCubeTemptGoal`: babies follow sulfur cube food, adults swallowable
/// blocks.
pub(super) fn tempt_goal() -> TemptGoal {
    TemptGoal::for_cube_mobs(
        TEMPT_SPEED_MODIFIER,
        |mob, item_stack| {
            if mob.as_ageable_mob().is_some_and(AgeableMob::is_baby) {
                SulfurCubeEntity::is_food(item_stack)
            } else {
                SulfurCubeEntity::is_swallowable_item(item_stack)
            }
        },
        false,
        TEMPT_STOP_DISTANCE,
    )
}

/// Vanilla `SulfurCubeSearchForItemsGoal`: an adult hops towards the nearest
/// swallowable item it may pick up.
#[derive(Default)]
pub(super) struct SearchForItemsGoal {
    target_item: Option<SharedEntity>,
}

impl SearchForItemsGoal {
    pub(super) const fn new() -> Self {
        Self { target_item: None }
    }
}

impl Goal for SearchForItemsGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(cube) = mob.downcast_ref::<SulfurCubeEntity>() else {
            return false;
        };
        if AgeableMob::is_baby(cube) || cube.pickup_timer() > 0 {
            return false;
        }
        let Some(world) = mob.level() else {
            return false;
        };
        let area = mob.bounding_box().inflate(ITEM_SEARCH_RANGE);
        self.target_item = world.nearest_entity_in_aabb_matching(&area, mob.position(), |entity| {
            entity.downcast_ref::<ItemEntity>().is_some_and(|item| {
                !item.has_pickup_delay()
                    && item.is_alive()
                    && SulfurCubeEntity::is_swallowable_item(&item.get_item())
            })
        });
        self.target_item.is_some()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(item) = &self.target_item {
            mob.look_at_turning(item.as_ref(), ITEM_LOOK_MAX_TURN, ITEM_LOOK_MAX_TURN);
        }
        if let Some(cube_mob) = mob.as_cube_mob() {
            cube_mob
                .cube_mob_base()
                .move_control()
                .lock()
                .set_direction(mob.rotation().0, true);
        }
    }
}
