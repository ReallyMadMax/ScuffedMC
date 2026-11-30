//! Vanilla `DefendVillageTargetGoal`: an iron golem turns on a player the villagers
//! around it hate.

use std::sync::Arc;

use steel_registry::vanilla_entities;
use steel_utils::Downcast as _;

use super::selector::{Goal, GoalControls};
use super::target_goal::TargetGoalBase;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::VillagerEntity;
use crate::entity::{Entity, Mob, PathfinderMob, SharedEntity};

/// Vanilla `canUse`'s search box: the golem's box grown by (10, 8, 10).
const SEARCH_HORIZONTAL_DISTANCE: f64 = 10.0;
const SEARCH_VERTICAL_DISTANCE: f64 = 8.0;
/// Vanilla `attackTargeting`'s range.
const ATTACK_RANGE: f64 = 64.0;
/// Vanilla `canUse`: villagers turn the golem on players at this reputation or below.
const HATED_REPUTATION: i32 = -100;

/// Vanilla `DefendVillageTargetGoal`.
///
/// Vanilla never clears the potential target, so once found it stays the goal's target
/// for good.
pub(crate) struct DefendVillageTargetGoal {
    target_goal: TargetGoalBase,
    potential_target: Option<SharedEntity>,
}

impl DefendVillageTargetGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target_goal: TargetGoalBase::new(false, true),
            potential_target: None,
        }
    }
}

impl Goal for DefendVillageTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::TARGET
    }

    /// Vanilla `canUse`: among the players a villager nearby rates at -100 or less, the
    /// last one found becomes the potential target, and it stays even once forgiven.
    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if let Some(world) = mob.level() {
            let grow = mob.bounding_box().inflate_xyz(
                SEARCH_HORIZONTAL_DISTANCE,
                SEARCH_VERTICAL_DISTANCE,
                SEARCH_HORIZONTAL_DISTANCE,
            );
            let attack_targeting = TargetingConditions::for_combat().range(ATTACK_RANGE);
            let villagers = world.get_entities_in_aabb_matching(&grow, |entity| {
                entity.entity_type() == &vanilla_entities::VILLAGER
                    && entity.as_living_entity().is_some_and(|villager| {
                        attack_targeting.test(world.as_ref(), Some(mob), villager)
                    })
            });
            let players = world.get_entities_in_aabb_matching(&grow, |entity| {
                entity
                    .as_player()
                    .is_some_and(|player| attack_targeting.test(world.as_ref(), Some(mob), player))
            });
            for villager in &villagers {
                let Some(villager) = villager.downcast_ref::<VillagerEntity>() else {
                    continue;
                };
                for player in &players {
                    if villager.player_reputation(&player.uuid()) <= HATED_REPUTATION {
                        self.potential_target = Some(Arc::clone(player));
                    }
                }
            }
        }
        self.potential_target.as_ref().is_some_and(|target| {
            target
                .as_player()
                .is_none_or(|player| !player.is_spectator() && !player.has_infinite_materials())
        })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let _ = Mob::set_target(mob, self.potential_target.as_ref());
        self.target_goal.start();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target_goal.stop(mob);
    }
}
