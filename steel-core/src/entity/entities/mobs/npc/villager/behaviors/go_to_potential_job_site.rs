//! Vanilla `GoToPotentialJobSite`.

use super::super::VillagerEntity;
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, BlockPosTracker,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};

/// Vanilla `TICKS_UNTIL_TIMEOUT`.
const TICKS_UNTIL_TIMEOUT: i32 = 1200;
/// Vanilla `tick`'s close-enough distance, in blocks.
const CLOSE_ENOUGH_DISTANCE: i32 = 1;

/// Walks to the potential job site while idle, working or playing, freeing it when
/// giving up (vanilla `GoToPotentialJobSite`).
pub struct GoToPotentialJobSite {
    speed_modifier: f32,
}

impl GoToPotentialJobSite {
    /// Walks at `speed_modifier` for at most a minute.
    #[must_use]
    pub fn new(speed_modifier: f32) -> Behavior<Self> {
        Behavior::with_duration(
            vec![(memory::POTENTIAL_JOB_SITE.key(), MemoryStatus::ValuePresent)],
            TICKS_UNTIL_TIMEOUT,
            Self { speed_modifier },
        )
    }
}

impl BehaviorHooks<VillagerEntity> for GoToPotentialJobSite {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        ctx.brain()
            .active_non_core_activity()
            .is_none_or(|activity| {
                activity == Activity::IDLE
                    || activity == Activity::WORK
                    || activity == Activity::PLAY
            })
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        ctx.brain().has_memory_value(&memory::POTENTIAL_JOB_SITE)
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(potential_job_site) = ctx.brain().get_memory(&memory::POTENTIAL_JOB_SITE) else {
            return;
        };
        BehaviorUtils::set_walk_and_look_target_memories(
            ctx.body,
            BlockPosTracker::new(potential_job_site.pos).into(),
            self.speed_modifier,
            CLOSE_ENOUGH_DISTANCE,
        );
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let brain = ctx.brain();
        if let Some(potential_job_site) = brain.get_memory(&memory::POTENTIAL_JOB_SITE) {
            // TODO(world lookup): vanilla frees a job site in another dimension through
            // that level's POI manager; Steel worlds cannot reach each other yet.
            if potential_job_site.dimension == ctx.world.key {
                let mut poi_storage = ctx.world.poi_storage.lock();
                if poi_storage.get_type(potential_job_site.pos).is_some() {
                    let _ = poi_storage.release_ticket(potential_job_site.pos);
                }
                // Vanilla's `debugSynchronizers().updatePoi` only feeds debug renderers.
            }
        }
        brain.erase_memory(&memory::POTENTIAL_JOB_SITE);
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_poi_types;
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, on_floor};
    use super::GoToPotentialJobSite;
    use crate::entity::ai::brain::Activity;
    use crate::entity::ai::brain::behavior::{BehaviorControl as _, BehaviorStatus};
    use crate::entity::ai::brain::memory;

    const SPEED_MODIFIER: f32 = 0.5;
    const LECTERN: BlockPos = BlockPos::new(12, FLOOR_Y + 1, 8);
    /// Vanilla `TICKS_UNTIL_TIMEOUT`.
    const TICKS_UNTIL_TIMEOUT: usize = 1200;

    #[test]
    fn walks_to_the_potential_job_site_unless_resting_or_meeting() {
        let fixture = Fixture::new("go_to_potential_job_site_walk");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        villager
            .brain()
            .set_memory(&memory::POTENTIAL_JOB_SITE, fixture.here(LECTERN));
        let mut behavior = GoToPotentialJobSite::new(SPEED_MODIFIER);
        villager
            .brain()
            .set_active_activity_if_possible(Activity::REST);
        assert!(!fixture.try_start(&villager, &mut behavior), "resting");

        villager
            .brain()
            .set_active_activity_if_possible(Activity::IDLE);
        assert!(fixture.try_start(&villager, &mut behavior));
        fixture.tick(&villager, &mut behavior);

        let walk_target = villager
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("the villager walks to the job site");
        assert_eq!(walk_target.target().current_block_position(), LECTERN);
        assert_eq!(walk_target.close_enough_dist(), 1);
        assert!(villager.brain().has_memory_value(&memory::LOOK_TARGET));
    }

    #[test]
    fn giving_up_after_a_minute_frees_the_job_site() {
        let fixture = Fixture::new("go_to_potential_job_site_timeout");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        fixture.add_poi(LECTERN, &vanilla_poi_types::LIBRARIAN);
        assert!(fixture.world().poi_storage.lock().reserve_ticket(LECTERN));
        villager
            .brain()
            .set_memory(&memory::POTENTIAL_JOB_SITE, fixture.here(LECTERN));
        villager
            .brain()
            .set_active_activity_if_possible(Activity::IDLE);
        let mut behavior = GoToPotentialJobSite::new(SPEED_MODIFIER);
        assert!(fixture.try_start(&villager, &mut behavior));

        for _ in 0..TICKS_UNTIL_TIMEOUT {
            fixture.tick(&villager, &mut behavior);
        }
        assert_eq!(behavior.status(), BehaviorStatus::Running);
        fixture.tick(&villager, &mut behavior);

        assert_eq!(behavior.status(), BehaviorStatus::Stopped);
        assert!(
            !villager
                .brain()
                .has_memory_value(&memory::POTENTIAL_JOB_SITE)
        );
        assert!(!fixture.world().poi_storage.lock().is_occupied(LECTERN));
    }
}
