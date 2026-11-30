//! Vanilla `StrollToPoiList`.

use steel_utils::GlobalPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, GlobalPosList, MemoryModuleType, WalkTarget};

/// Ticks between strolls (vanilla's literal `100L`).
const MIN_TIME_BETWEEN_STROLLS: i64 = 100;

/// Strolls to one of several remembered POIs now and then, staying near another
/// (vanilla `StrollToPoiList`).
pub struct StrollToPoiList;

impl StrollToPoiList {
    /// Walks to a random position `stroll_to_memory_type` lists at `speed_modifier`
    /// until within `close_enough_dist` blocks, at most every five seconds, while within
    /// `max_distance_from_poi` blocks of the POI `must_be_close_to_memory_type`
    /// remembers.
    pub fn create<E: PathfinderMob>(
        stroll_to_memory_type: &'static MemoryModuleType<GlobalPosList>,
        speed_modifier: f32,
        close_enough_dist: i32,
        max_distance_from_poi: i32,
        must_be_close_to_memory_type: &'static MemoryModuleType<GlobalPos>,
    ) -> impl BehaviorControl<E> {
        let mut next_ok_start_time: i64 = 0;
        BehaviorBuilder::create(
            (
                registered(&memory::WALK_TARGET),
                present(stroll_to_memory_type),
                present(must_be_close_to_memory_type),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (walk_target, stroll_to_memory, must_be_close_to_memory)| {
                let stroll_to = stroll_to_memory.get();
                let stay_close_to = must_be_close_to_memory.get();
                if stroll_to.is_empty() {
                    return false;
                }

                let target_pos = &stroll_to[rand::random_range(0..stroll_to.len())];
                if ctx.world.key != target_pos.dimension
                    || !stay_close_to.pos.closer_to_center_than(
                        ctx.body.position(),
                        f64::from(max_distance_from_poi),
                    )
                {
                    return false;
                }

                if ctx.game_time > next_ok_start_time {
                    walk_target.set(
                        ctx.brain(),
                        WalkTarget::to_block(target_pos.pos, speed_modifier, close_enough_dist),
                    );
                    next_ok_start_time = ctx.game_time + MIN_TIME_BETWEEN_STROLLS;
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::StrollToPoiList;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::BehaviorControl;
    use crate::entity::ai::brain::memory::{self, GlobalPosList, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 3] = [
        memory::WALK_TARGET.key(),
        memory::SECONDARY_JOB_SITE.key(),
        memory::JOB_SITE.key(),
    ];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.5;
    const CLOSE_ENOUGH: i32 = 1;
    const MAX_DISTANCE_FROM_POI: i32 = 6;
    const FIELDS: [BlockPos; 2] = [
        BlockPos::new(10, FLOOR_Y + 1, 4),
        BlockPos::new(12, FLOOR_Y + 1, 12),
    ];

    fn fixture(key: &'static str, job_site: BlockPos) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        fixture.brain().set_memory(
            &memory::SECONDARY_JOB_SITE,
            GlobalPosList::new(FIELDS.iter().map(|&pos| fixture.here(pos)).collect()),
        );
        fixture
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(job_site));
        fixture
    }

    fn behavior() -> impl BehaviorControl<GoatEntity> {
        StrollToPoiList::create(
            &memory::SECONDARY_JOB_SITE,
            SPEED,
            CLOSE_ENOUGH,
            MAX_DISTANCE_FROM_POI,
            &memory::JOB_SITE,
        )
    }

    /// The listed position walked to, taking the walk target.
    fn walked_to(fixture: &Fixture) -> Option<BlockPos> {
        let walk_target = fixture.brain().get_memory(&memory::WALK_TARGET)?;
        fixture.brain().erase_memory(&memory::WALK_TARGET);
        assert_eq!(walk_target.close_enough_dist(), CLOSE_ENOUGH);
        Some(walk_target.target().current_block_position())
    }

    #[test]
    fn strolls_to_each_listed_poi_at_most_every_five_seconds() {
        let fixture = fixture("stroll_to_poi_list_rate", BlockPos::new(4, FLOOR_Y + 1, 8));
        let mut behavior = behavior();
        let mut visited = Vec::new();

        while visited.len() < 40 {
            assert!(fixture.try_start(&mut behavior));
            let field = walked_to(&fixture).expect("a listed position");
            assert!(FIELDS.contains(&field));
            visited.push(field);
            for _ in 0..100 {
                assert!(fixture.try_start(&mut behavior));
                assert_eq!(walked_to(&fixture), None, "too soon");
            }
        }

        assert!(FIELDS.iter().all(|field| visited.contains(field)));
    }

    #[test]
    fn strays_no_further_than_allowed_from_the_job_site() {
        let fixture = fixture("stroll_to_poi_list_range", BlockPos::new(9, FLOOR_Y + 1, 8));

        assert!(!fixture.try_start(&mut behavior()));
    }
}
