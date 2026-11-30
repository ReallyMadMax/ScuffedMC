//! Vanilla `StrollToPoi`.

use steel_utils::GlobalPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, MemoryModuleType, WalkTarget};

/// Ticks between walks back to the POI (vanilla's literal `80L`).
const MIN_TIME_BETWEEN_STROLLS: i64 = 80;

/// Walks back to a nearby remembered POI now and then (vanilla `StrollToPoi`).
pub struct StrollToPoi;

impl StrollToPoi {
    /// Walks to the POI `memory_type` remembers at `speed_modifier` until within
    /// `close_enough_dist` blocks, at most every four seconds, while within
    /// `max_distance_from_poi` blocks of it.
    pub fn create<E: PathfinderMob>(
        memory_type: &'static MemoryModuleType<GlobalPos>,
        speed_modifier: f32,
        close_enough_dist: i32,
        max_distance_from_poi: i32,
    ) -> impl BehaviorControl<E> {
        let mut next_ok_start_time: i64 = 0;
        BehaviorBuilder::create(
            (registered(&memory::WALK_TARGET), present(memory_type)),
            move |ctx: &BehaviorContext<'_, E>, (walk_target, memory)| {
                let pos = memory.get();
                if ctx.world.key != pos.dimension
                    || !pos.pos.closer_to_center_than(
                        ctx.body.position(),
                        f64::from(max_distance_from_poi),
                    )
                {
                    return false;
                }

                if ctx.game_time <= next_ok_start_time {
                    return true;
                }

                walk_target.set(
                    ctx.brain(),
                    WalkTarget::to_block(pos.pos, speed_modifier, close_enough_dist),
                );
                next_ok_start_time = ctx.game_time + MIN_TIME_BETWEEN_STROLLS;
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::{BlockPos, GlobalPos, Identifier};

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::StrollToPoi;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 2] = [memory::WALK_TARGET.key(), memory::JOB_SITE.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.4;
    const CLOSE_ENOUGH: i32 = 1;
    const MAX_DISTANCE_FROM_POI: i32 = 10;
    const JOB_SITE: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5))
    }

    fn walked_to_job_site(fixture: &Fixture) -> bool {
        let walk_target = fixture.brain().get_memory(&memory::WALK_TARGET);
        fixture.brain().erase_memory(&memory::WALK_TARGET);
        walk_target.is_some_and(|target| {
            target.target().current_block_position() == JOB_SITE
                && target.close_enough_dist() == CLOSE_ENOUGH
        })
    }

    #[test]
    fn walks_back_to_the_poi_at_most_every_four_seconds() {
        let fixture = fixture("stroll_to_poi_rate");
        fixture
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(JOB_SITE));
        let mut behavior = StrollToPoi::create(
            &memory::JOB_SITE,
            SPEED,
            CLOSE_ENOUGH,
            MAX_DISTANCE_FROM_POI,
        );

        assert!(fixture.try_start(&mut behavior));
        assert!(walked_to_job_site(&fixture));
        for _ in 0..80 {
            assert!(fixture.try_start(&mut behavior), "still near the POI");
            assert!(!walked_to_job_site(&fixture), "too soon");
        }

        assert!(fixture.try_start(&mut behavior));
        assert!(walked_to_job_site(&fixture));
    }

    #[test]
    fn a_poi_out_of_range_or_in_another_dimension_is_left_alone() {
        let fixture = fixture("stroll_to_poi_range");
        let far = BlockPos::new(12, FLOOR_Y + 1, 8);
        fixture
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(far));
        let mut behavior = StrollToPoi::create(
            &memory::JOB_SITE,
            SPEED,
            CLOSE_ENOUGH,
            MAX_DISTANCE_FROM_POI,
        );
        assert!(!fixture.try_start(&mut behavior));

        fixture.brain().set_memory(
            &memory::JOB_SITE,
            GlobalPos::new(Identifier::vanilla_static("the_nether"), JOB_SITE),
        );
        assert!(!fixture.try_start(&mut behavior));
        assert!(!fixture.brain().has_memory_value(&memory::WALK_TARGET));
    }
}
