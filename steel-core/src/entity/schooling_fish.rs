//! Vanilla `AbstractSchoolingFish`: fish that gather behind a leader.

use std::sync::Arc;

use steel_utils::locks::SyncMutex;
use uuid::Uuid;

use crate::entity::abstract_fish::FISH_MAX_SPAWN_CLUSTER_SIZE;
use crate::entity::ai::goal::FollowFlockLeaderGoal;
use crate::entity::{
    AbstractFish, EntitySpawnReason, MobBase, SharedEntity, SpawnGroupData, WeakEntity,
};
use crate::world::{DifficultyInstance, ServerLevelAccessor};

const FOLLOW_FLOCK_LEADER_GOAL_PRIORITY: i32 = 5;
/// Vanilla's school searches (`getEntitiesOfClass` with `inflate(8.0)`) reach this far on
/// every axis.
pub(crate) const SCHOOL_SEARCH_RANGE: f64 = 8.0;
/// Vanilla `inRangeOfLeader`: a follower more than this far from its leader drops out,
/// squared.
const LEADER_RANGE_SQR: f64 = 121.0;
/// Vanilla `AbstractSchoolingFish.tick`: a leader checks for lost followers once in this
/// many ticks on average...
const LOST_SCHOOL_CHECK_ODDS: i32 = 200;
/// ...on the roll that comes out as this.
const LOST_SCHOOL_CHECK_ROLL: i32 = 1;
const PATH_TO_LEADER_SPEED: f64 = 1.0;

/// Vanilla `AbstractSchoolingFish.SchoolSpawnGroupData`: the leader later fish of a spawn
/// group follow.
///
/// Vanilla holds the leader itself, which is not yet in the world when the group data is
/// made. Steel keeps its UUID and resolves the leader when a follower joins, once the
/// spawner has added the leader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchoolSpawnGroupData {
    leader: Uuid,
}

impl SchoolSpawnGroupData {
    /// Group data led by the fish with `leader`'s UUID.
    #[must_use]
    pub const fn new(leader: Uuid) -> Self {
        Self { leader }
    }

    /// The leader's UUID.
    #[must_use]
    pub const fn leader(self) -> Uuid {
        self.leader
    }
}

/// The school a schooling fish leads or follows.
struct School {
    leader: Option<WeakEntity>,
    school_size: i32,
}

/// Runtime state every schooling fish has.
pub struct SchoolingFishBase {
    school: SyncMutex<School>,
}

impl SchoolingFishBase {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            school: SyncMutex::new(School {
                leader: None,
                school_size: 1,
            }),
        }
    }

    /// Registers the goals every schooling fish adds to [`AbstractFish`]'s.
    pub(crate) fn register_goals(mob_base: &MobBase) {
        mob_base.goal_selector().lock().add_goal(
            FOLLOW_FLOCK_LEADER_GOAL_PRIORITY,
            FollowFlockLeaderGoal::new(),
        );
    }

    /// The fish in this school, counting the leader.
    #[must_use]
    pub fn school_size(&self) -> i32 {
        self.school.lock().school_size
    }

    /// The leader this fish follows, while it is loaded.
    #[must_use]
    pub fn leader(&self) -> Option<SharedEntity> {
        self.school.lock().leader.as_ref()?.upgrade()
    }

    fn add_follower(&self) {
        self.school.lock().school_size += 1;
    }

    fn remove_follower(&self) {
        self.school.lock().school_size -= 1;
    }
}

impl Default for SchoolingFishBase {
    fn default() -> Self {
        Self::new()
    }
}

/// A fish that schools (vanilla `AbstractSchoolingFish`).
pub trait AbstractSchoolingFish: AbstractFish {
    /// Returns the shared schooling state.
    fn schooling_base(&self) -> &SchoolingFishBase;

    /// Vanilla `getMaxSchoolSize`, which is also the max spawn cluster size.
    fn max_school_size(&self) -> i32 {
        FISH_MAX_SPAWN_CLUSTER_SIZE
    }

    /// Whether this fish follows a living leader.
    fn is_follower(&self) -> bool {
        self.schooling_base()
            .leader()
            .is_some_and(|leader| leader.is_alive())
    }

    /// Joins `leader`'s school.
    fn start_following(&self, leader: &SharedEntity) {
        let Some(leader_fish) = leader.as_schooling_fish() else {
            return;
        };
        self.schooling_base().school.lock().leader = Some(Arc::downgrade(leader));
        leader_fish.schooling_base().add_follower();
    }

    /// Leaves the school this fish follows.
    fn stop_following(&self) {
        let leader = self.schooling_base().school.lock().leader.take();
        if let Some(leader) = leader.as_ref().and_then(WeakEntity::upgrade)
            && let Some(leader_fish) = leader.as_schooling_fish()
        {
            leader_fish.schooling_base().remove_follower();
        }
    }

    /// Whether this fish leads a school with room for more.
    fn can_be_followed(&self) -> bool {
        self.has_followers() && self.schooling_base().school_size() < self.max_school_size()
    }

    /// Whether any fish follows this one.
    fn has_followers(&self) -> bool {
        self.schooling_base().school_size() > 1
    }

    /// Whether the leader is close enough to keep following.
    fn in_range_of_leader(&self) -> bool {
        self.schooling_base()
            .leader()
            .is_some_and(|leader| self.distance_to_sqr(leader.position()) <= LEADER_RANGE_SQR)
    }

    /// Swims towards the leader.
    fn path_to_leader(&self) {
        if !self.is_follower() {
            return;
        }
        if let Some(leader) = self.schooling_base().leader() {
            self.move_to_pos(leader.position(), PATH_TO_LEADER_SPEED);
        }
    }

    /// Vanilla `addFollowers`: makes `candidates`, up to the room left in the school, follow
    /// `this`, which is this fish as the world holds it.
    ///
    /// Like vanilla's `limit` before `filter`, this fish takes up a slot if it is among
    /// the candidates.
    fn add_followers(&self, this: &SharedEntity, candidates: &[SharedEntity]) {
        let room = self.max_school_size() - self.schooling_base().school_size();
        let room = usize::try_from(room).unwrap_or(0);
        for candidate in candidates.iter().take(room) {
            if candidate.id() == self.id() {
                continue;
            }
            if let Some(fish) = candidate.as_schooling_fish() {
                fish.start_following(this);
            }
        }
    }

    /// The end of vanilla `AbstractSchoolingFish.tick`: a leader whose followers are gone
    /// becomes a lone fish again.
    fn tick_schooling(&self) {
        if !self.has_followers()
            || rand::random_range(0..LOST_SCHOOL_CHECK_ODDS) != LOST_SCHOOL_CHECK_ROLL
        {
            return;
        }
        if same_class_fish_nearby(self, |_| true).len() <= 1 {
            self.schooling_base().school.lock().school_size = 1;
        }
    }

    /// Vanilla `AbstractSchoolingFish.finalizeSpawn`: the first fish of a spawn group leads
    /// it, the rest follow.
    fn finalize_spawn_schooling_fish(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data);
        let Some(group_data) = group_data else {
            return Some(SpawnGroupData::School(SchoolSpawnGroupData::new(
                self.uuid(),
            )));
        };
        if let Some(school) = group_data.school()
            && let Some(leader) = level.get_level().get_entity_by_uuid(&school.leader())
        {
            self.start_following(&leader);
        }
        Some(group_data)
    }
}

/// Searches for schooling fish of `fish`'s class around it, as vanilla `getEntitiesOfClass`
/// does with `fish.getClass()`. The result includes `fish` when it matches.
pub(crate) fn same_class_fish_nearby<F: AbstractSchoolingFish + ?Sized>(
    fish: &F,
    mut predicate: impl FnMut(&dyn AbstractSchoolingFish) -> bool,
) -> Vec<SharedEntity> {
    let Some(world) = fish.level() else {
        return Vec::new();
    };
    let class = fish.downcast_type_key();
    world.get_entities_of_class_matching(
        &fish.bounding_box().inflate(SCHOOL_SEARCH_RANGE),
        |entity| {
            entity.downcast_type_key() == class
                && entity.as_schooling_fish().is_some_and(&mut predicate)
        },
    )
}
