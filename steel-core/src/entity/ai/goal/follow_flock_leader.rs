//! Vanilla `FollowFlockLeaderGoal`: schooling fish join and follow a leader.

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::schooling_fish::same_class_fish_nearby;
use crate::entity::{AbstractSchoolingFish, PathfinderMob, SharedEntity};

/// Vanilla `INTERVAL_TICKS`: a lone fish looks for a school about this often.
const INTERVAL_TICKS: i32 = 200;
/// Vanilla `nextStartTick` adds `nextInt(START_TICK_ROLL_BOUND) % START_TICK_SPREAD`.
const START_TICK_ROLL_BOUND: i32 = 200;
const START_TICK_SPREAD: i32 = 20;
/// Ticks between path updates towards the leader.
const RECALCULATE_PATH_TICKS: i32 = 10;

/// Joins a school nearby, or starts one, then follows its leader.
pub(crate) struct FollowFlockLeaderGoal {
    time_to_recalc_path: i32,
    next_start_tick: i32,
}

impl FollowFlockLeaderGoal {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            time_to_recalc_path: 0,
            next_start_tick: Self::next_start_tick(),
        }
    }

    fn next_start_tick() -> i32 {
        reduced_tick_delay(
            INTERVAL_TICKS + rand::random_range(0..START_TICK_ROLL_BOUND) % START_TICK_SPREAD,
        )
    }

    /// The end of vanilla `canUse`: the fish nearby that lead a school with room or follow
    /// none, then the first school with room, or this fish, takes the loners in.
    fn gather_school(fish: &dyn AbstractSchoolingFish) {
        let candidates = same_class_fish_nearby(fish, |other| {
            other.can_be_followed() || !other.is_follower()
        });
        let leader = candidates
            .iter()
            .find(|candidate| {
                candidate
                    .as_schooling_fish()
                    .is_some_and(AbstractSchoolingFish::can_be_followed)
            })
            .cloned()
            .or_else(|| Self::shared_self(fish, &candidates));
        let Some(leader) = leader else {
            return;
        };
        let Some(leader_fish) = leader.as_schooling_fish() else {
            return;
        };
        let loners: Vec<SharedEntity> = candidates
            .into_iter()
            .filter(|candidate| {
                candidate
                    .as_schooling_fish()
                    .is_some_and(|other| !other.is_follower())
            })
            .collect();
        leader_fish.add_followers(&leader, &loners);
    }

    /// `fish` as the world holds it: among the search results, or looked up by id.
    fn shared_self(
        fish: &dyn AbstractSchoolingFish,
        candidates: &[SharedEntity],
    ) -> Option<SharedEntity> {
        candidates
            .iter()
            .find(|candidate| candidate.id() == fish.id())
            .cloned()
            .or_else(|| fish.level()?.get_entity_by_id(fish.id()))
    }
}

impl Goal for FollowFlockLeaderGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fish) = mob.as_schooling_fish() else {
            return false;
        };
        if fish.has_followers() {
            return false;
        }
        if fish.is_follower() {
            return true;
        }
        if self.next_start_tick > 0 {
            self.next_start_tick -= 1;
            return false;
        }
        self.next_start_tick = Self::next_start_tick();
        Self::gather_school(fish);
        fish.is_follower()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.as_schooling_fish()
            .is_some_and(|fish| fish.is_follower() && fish.in_range_of_leader())
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.time_to_recalc_path = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fish) = mob.as_schooling_fish() {
            fish.stop_following();
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        self.time_to_recalc_path -= 1;
        if self.time_to_recalc_path > 0 {
            return;
        }
        self.time_to_recalc_path = reduced_tick_delay(RECALCULATE_PATH_TICKS);
        if let Some(fish) = mob.as_schooling_fish() {
            fish.path_to_leader();
        }
    }
}
