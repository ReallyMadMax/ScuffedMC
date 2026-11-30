//! Vanilla `WorkAtPoi`.

use std::sync::Arc;

use super::super::VillagerEntity;
use crate::entity::Entity as _;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorContext, BehaviorHooks, BlockPosTracker,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::world::World;

/// Vanilla `CHECK_COOLDOWN`: ticks between two looks at the job site.
const CHECK_COOLDOWN: i64 = 300;
/// Vanilla `DISTANCE`: the villager works closer than this to its job site, in blocks.
const DISTANCE: f64 = 1.73;
/// Vanilla `checkExtraStartConditions`: one look in this many goes ahead.
const CHECK_CHANCE: i32 = 2;

/// Works at the job site now and then, restocking trades when due (vanilla `WorkAtPoi`).
///
/// Vanilla subclasses override `useWorkstation`; Steel passes it in, as
/// [`WorkAtComposter`](super::WorkAtComposter) does.
pub struct WorkAtPoi {
    last_check: i64,
    use_workstation: fn(&Arc<World>, &VillagerEntity),
}

impl WorkAtPoi {
    /// Works at any job site.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Self::with_workstation(|_, _| {})
    }

    /// Works at the job site, then runs `use_workstation` (vanilla `useWorkstation`).
    pub(super) fn with_workstation(
        use_workstation: fn(&Arc<World>, &VillagerEntity),
    ) -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::JOB_SITE.key(), MemoryStatus::ValuePresent),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
            ],
            Self {
                last_check: 0,
                use_workstation,
            },
        )
    }

    fn is_at_job_site(ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        ctx.brain()
            .get_memory(&memory::JOB_SITE)
            .is_some_and(|target| {
                target.dimension == ctx.world.key
                    && target
                        .pos
                        .closer_to_center_than(ctx.body.position(), DISTANCE)
            })
    }
}

impl BehaviorHooks<VillagerEntity> for WorkAtPoi {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        let game_time = ctx.world.game_time();
        if game_time - self.last_check < CHECK_COOLDOWN {
            return false;
        }
        if rand::random_range(0..CHECK_CHANCE) != 0 {
            return false;
        }
        self.last_check = game_time;
        Self::is_at_job_site(ctx)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let brain = ctx.brain();
        brain.set_memory(&memory::LAST_WORKED_AT_POI, ctx.game_time);
        if let Some(job_site) = brain.get_memory(&memory::JOB_SITE) {
            brain.set_memory(
                &memory::LOOK_TARGET,
                BlockPosTracker::new(job_site.pos).into(),
            );
        }
        let body = ctx.body;
        body.play_work_sound();
        (self.use_workstation)(ctx.world, body);
        if body.should_restock(ctx.world) {
            body.restock();
        }
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        Self::is_at_job_site(ctx)
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, TICK_LIMIT, on_floor};
    use super::WorkAtPoi;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::behavior::{
        BehaviorControl as _, BehaviorStatus, BlockPosTracker, PositionTracker,
    };
    use crate::entity::ai::brain::memory;

    const JOB_SITE: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);
    /// Vanilla `CHECK_COOLDOWN`.
    const CHECK_COOLDOWN: i64 = 300;

    #[test]
    fn works_at_the_job_site_at_most_every_fifteen_seconds() {
        let fixture = Fixture::new("work_at_poi_cooldown");
        let villager = fixture.spawn_villager(on_floor(9.5, 8.5));
        villager
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(JOB_SITE));
        let mut behavior = WorkAtPoi::new();

        let first = fixture.run_until_started(&villager, &mut behavior);
        assert!(matches!(
            villager.brain().get_memory(&memory::LOOK_TARGET),
            Some(PositionTracker::Block(tracker)) if tracker == BlockPosTracker::new(JOB_SITE)
        ));
        behavior.do_stop(&fixture.ctx(&villager));
        let second = fixture.run_until_started(&villager, &mut behavior);

        assert!(second - first >= CHECK_COOLDOWN, "{second} after {first}");
        assert!(second - first < CHECK_COOLDOWN + TICK_LIMIT / 2);
    }

    #[test]
    fn work_stops_once_the_villager_leaves_the_job_site() {
        let fixture = Fixture::new("work_at_poi_leave");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        villager
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(JOB_SITE));
        let mut behavior = WorkAtPoi::new();
        for _ in 0..CHECK_COOLDOWN * 2 {
            assert!(
                !fixture.try_start(&villager, &mut behavior),
                "too far to work"
            );
        }

        assert!(
            villager
                .villager
                .try_set_position(on_floor(9.5, 8.5))
                .is_ok()
        );
        fixture.run_until_started(&villager, &mut behavior);
        fixture.tick(&villager, &mut behavior);
        assert_eq!(behavior.status(), BehaviorStatus::Running);
        assert!(
            villager
                .villager
                .try_set_position(on_floor(10.5, 8.5))
                .is_ok()
        );
        fixture.tick(&villager, &mut behavior);

        assert_eq!(behavior.status(), BehaviorStatus::Stopped);
    }
}
