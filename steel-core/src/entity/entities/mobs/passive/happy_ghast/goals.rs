//! The adult happy ghast's goals.

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _};
use steel_utils::Downcast as _;

use super::HappyGhastEntity;
use crate::entity::ai::goal::{FloatGoal, Goal, GoalControls, TemptGoal};
use crate::entity::{MobBase, PathfinderMob, SharedEntity};

pub(super) const FLOAT_PRIORITY: i32 = 3;
pub(super) const TEMPT_PRIORITY: i32 = 4;
pub(super) const RANDOM_FLOAT_PRIORITY: i32 = 5;
const TEMPT_SPEED_MODIFIER: f64 = 1.0;
const TEMPT_CAN_SCARE: bool = false;
const TEMPT_STOP_DISTANCE: f64 = 7.0;

/// Floats in water unless holding still (vanilla `HappyGhast.HappyGhastFloatGoal`).
pub(super) struct HappyGhastFloatGoal(FloatGoal);

impl HappyGhastFloatGoal {
    pub(super) fn new(mob_base: &MobBase) -> Self {
        Self(FloatGoal::new(mob_base))
    }
}

impl Goal for HappyGhastFloatGoal {
    fn controls(&self) -> GoalControls {
        self.0.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.downcast_ref::<HappyGhastEntity>()
            .is_some_and(HappyGhastEntity::is_on_still_timeout)
            && self.0.can_use(mob)
    }

    fn requires_update_every_tick(&self) -> bool {
        self.0.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.0.tick(mob, entity);
    }
}

/// Unharnessed adults follow players holding a harness, everything else follows food.
pub(super) fn tempt_goal() -> TemptGoal {
    TemptGoal::for_non_pathfinders(
        TEMPT_SPEED_MODIFIER,
        |mob, item_stack| {
            let tag = if !mob.is_wearing_body_armor() && !mob.is_baby() {
                &ItemTag::HAPPY_GHAST_TEMPT_ITEMS
            } else {
                &ItemTag::HAPPY_GHAST_FOOD
            };
            tempts(item_stack, tag)
        },
        TEMPT_CAN_SCARE,
        TEMPT_STOP_DISTANCE,
    )
}

fn tempts(item_stack: &ItemStack, tag: &steel_utils::Identifier) -> bool {
    REGISTRY.items.is_in_tag(item_stack.item(), tag)
}
