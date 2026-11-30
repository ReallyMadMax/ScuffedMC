use glam::DVec3;
use steel_registry::vanilla_attributes;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use super::target_goal::TargetGoalBase;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{LivingEntity, PathfinderMob, SharedEntity};
use crate::world::World;

const DEFAULT_RANDOM_INTERVAL: i32 = 10;

enum TargetSearch {
    Players,
    Entities,
}

pub(crate) struct NearestAttackableTargetGoal {
    target_goal: TargetGoalBase,
    random_interval: i32,
    target: Option<SharedEntity>,
    target_conditions: TargetingConditions,
    search: TargetSearch,
}

impl NearestAttackableTargetGoal {
    #[must_use]
    pub(crate) fn new(
        must_see: bool,
        selector: impl Fn(&dyn LivingEntity, &World) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self::new_with_interval(DEFAULT_RANDOM_INTERVAL, must_see, false, selector)
    }

    #[must_use]
    pub(crate) fn new_with_interval(
        random_interval: i32,
        must_see: bool,
        must_reach: bool,
        selector: impl Fn(&dyn LivingEntity, &World) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self::new_with_options(
            random_interval,
            must_see,
            must_reach,
            TargetingConditions::for_combat().selector(selector),
            TargetSearch::Entities,
        )
    }

    #[must_use]
    pub(crate) fn new_for_players(
        must_see: bool,
        selector: impl Fn(&dyn LivingEntity, &World) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self::new_for_players_with_interval(DEFAULT_RANDOM_INTERVAL, must_see, false, selector)
    }

    #[must_use]
    pub(crate) fn new_for_players_with_interval(
        random_interval: i32,
        must_see: bool,
        must_reach: bool,
        selector: impl Fn(&dyn LivingEntity, &World) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self::new_with_options(
            random_interval,
            must_see,
            must_reach,
            TargetingConditions::for_combat().selector(selector),
            TargetSearch::Players,
        )
    }

    /// Like [`Self::new_with_interval`], with a selector that also gets the searching mob,
    /// as vanilla's selectors bound to it read it.
    #[must_use]
    pub(crate) fn new_with_targeter_selector(
        random_interval: i32,
        must_see: bool,
        must_reach: bool,
        selector: impl Fn(&dyn LivingEntity, &World, Option<&dyn LivingEntity>) -> bool
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self::new_with_options(
            random_interval,
            must_see,
            must_reach,
            TargetingConditions::for_combat().targeter_selector(selector),
            TargetSearch::Entities,
        )
    }

    /// Like [`Self::new_for_players_with_interval`], with a selector that also gets the
    /// searching mob, as vanilla's selectors bound to it (`this::isAngryAt`) read it.
    #[must_use]
    pub(crate) fn new_for_players_with_targeter_selector(
        random_interval: i32,
        must_see: bool,
        must_reach: bool,
        selector: impl Fn(&dyn LivingEntity, &World, Option<&dyn LivingEntity>) -> bool
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self::new_with_options(
            random_interval,
            must_see,
            must_reach,
            TargetingConditions::for_combat().targeter_selector(selector),
            TargetSearch::Players,
        )
    }

    fn new_with_options(
        random_interval: i32,
        must_see: bool,
        must_reach: bool,
        target_conditions: TargetingConditions,
        search: TargetSearch,
    ) -> Self {
        Self {
            target_goal: TargetGoalBase::new(must_see, must_reach),
            random_interval: reduced_tick_delay(random_interval),
            target: None,
            target_conditions,
            search,
        }
    }

    pub(crate) fn find_target(&mut self, mob: &dyn PathfinderMob) {
        let Some(world) = mob.level() else {
            self.target = None;
            return;
        };

        let follow = self.target_goal.follow_distance(mob);
        let position = mob.position();
        let origin = DVec3::new(position.x, mob.get_eye_y(), position.z);
        let target_conditions = self.target_conditions.clone().range(follow);
        let level = world.as_ref();

        self.target = match self.search {
            TargetSearch::Players => level
                .nearest_player(origin, follow, |player| {
                    target_conditions.test(level, Some(mob), player)
                })
                .map(|player| -> SharedEntity { player }),
            TargetSearch::Entities => {
                let search_box = mob.bounding_box().inflate_xyz(follow, follow, follow);
                level.nearest_entity_in_aabb_matching(&search_box, origin, |entity| {
                    entity
                        .as_living_entity()
                        .is_some_and(|target| target_conditions.test(level, Some(mob), target))
                })
            }
        };
    }

    pub(crate) fn set_target(&mut self, target: Option<SharedEntity>) {
        self.target = target;
    }

    /// Vanilla's protected `target` field, for subclasses that pick their own target.
    pub(crate) const fn target(&self) -> Option<&SharedEntity> {
        self.target.as_ref()
    }

    /// Vanilla's `randomInterval` roll: whether this check passes, for subclasses that
    /// replace `canUse`.
    #[must_use]
    pub(crate) fn passes_random_interval(&self) -> bool {
        self.random_interval <= 0 || rand::random_range(0..self.random_interval) == 0
    }

    /// Vanilla `canAttack(target, this.targetConditions)`, for subclasses that pick their
    /// own target. Vanilla ranged those conditions once, with the base follow range the mob
    /// has when its goals register.
    pub(crate) fn can_attack(
        &mut self,
        mob: &dyn PathfinderMob,
        target: Option<&dyn LivingEntity>,
    ) -> bool {
        let range = mob
            .attributes()
            .lock()
            .get_base_value(vanilla_attributes::FOLLOW_RANGE)
            .unwrap_or(0.0);
        let conditions = self.target_conditions.clone().range(range);
        self.target_goal.can_attack(mob, target, &conditions)
    }

    /// Vanilla `targetConditions.test(level, mob, target)` on the target this goal found,
    /// for subclasses that keep a target only while it still matches. Vanilla ranged those
    /// conditions once, with the base follow range the mob has when its goals register.
    pub(crate) fn found_target_still_matches(&self, mob: &dyn PathfinderMob) -> bool {
        let (Some(world), Some(target)) = (
            mob.level(),
            self.target
                .as_ref()
                .and_then(|target| target.as_living_entity()),
        ) else {
            return false;
        };
        let range = mob
            .attributes()
            .lock()
            .get_base_value(vanilla_attributes::FOLLOW_RANGE)
            .unwrap_or(0.0);
        self.target_conditions
            .clone()
            .range(range)
            .test(world.as_ref(), Some(mob), target)
    }

    /// Vanilla `setUnseenMemoryTicks`: keeps an unseen target this long.
    #[must_use]
    pub(crate) const fn with_unseen_memory_ticks(mut self, ticks: i32) -> Self {
        self.target_goal.set_unseen_memory_ticks(ticks);
        self
    }

    /// Searches and keeps targets within `scale` times the follow range, as vanilla
    /// subclasses override `getFollowDistance`.
    #[must_use]
    pub(crate) const fn with_follow_distance_scale(mut self, scale: f64) -> Self {
        self.target_goal.set_follow_distance_scale(scale);
        self
    }
}

impl Goal for NearestAttackableTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::TARGET
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self.random_interval > 0 && rand::random_range(0..self.random_interval) != 0 {
            return false;
        }

        self.find_target(mob);
        self.target.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let _ = mob.set_target(self.target.as_ref());
        self.target_goal.start();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target_goal.stop(mob);
        self.target = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::{CowEntity, PigEntity};
    use crate::entity::{Entity, Mob};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    fn animal_fixture(
        name: &'static str,
    ) -> (TestWorld, Arc<PigEntity>, Arc<PigEntity>, Arc<CowEntity>) {
        init_vanilla_registry();
        init_behaviors();
        let world_fixture = fresh_test_world(name);
        let world = &world_fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));

        let pig_hunter = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            1,
            DVec3::new(8.0, 65.0, 8.0),
            Arc::downgrade(world),
        ));
        let nearer_pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            2,
            DVec3::new(9.0, 65.0, 8.0),
            Arc::downgrade(world),
        ));
        let farther_cow = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            3,
            DVec3::new(10.0, 65.0, 8.0),
            Arc::downgrade(world),
        ));

        let entities: [SharedEntity; 3] = [
            Arc::<PigEntity>::clone(&pig_hunter),
            Arc::<PigEntity>::clone(&nearer_pig),
            Arc::<CowEntity>::clone(&farther_cow),
        ];
        for entity in entities {
            world
                .try_add_entity(entity)
                .expect("test entity should attach to the loaded chunk");
        }

        (world_fixture, pig_hunter, nearer_pig, farther_cow)
    }

    #[test]
    fn selects_nearest_living_entity_matching_selector() {
        let (_world, pig_hunter, nearer_pig, _farther_cow) =
            animal_fixture("nearest_attackable_selector");
        let mut goal =
            NearestAttackableTargetGoal::new_with_interval(0, false, false, |target, _| {
                target.as_animal().is_some()
            });

        assert!(goal.can_use(pig_hunter.as_ref()));
        goal.start(pig_hunter.as_ref());

        let Some(target) = pig_hunter.target() else {
            panic!("selector goal should assign a target");
        };
        assert_eq!(target.uuid(), nearer_pig.uuid());
    }

    #[test]
    fn selector_can_reject_all_candidates() {
        let (_world, pig_hunter, _nearer_pig, _farther_cow) =
            animal_fixture("nearest_attackable_selector_rejects");
        let mut goal = NearestAttackableTargetGoal::new(false, |_, _| false);

        assert!(!goal.can_use(pig_hunter.as_ref()));
    }
}
