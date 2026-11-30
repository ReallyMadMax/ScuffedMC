//! Vanilla `StrollAroundPoi`.

use steel_utils::GlobalPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, MemoryModuleType, WalkTarget};
use crate::entity::ai::goal::random_pos::land_random_pos;

/// Vanilla `MIN_TIME_BETWEEN_STROLLS`, in ticks.
const MIN_TIME_BETWEEN_STROLLS: i64 = 180;
/// Vanilla `STROLL_MAX_XZ_DIST`, in blocks.
const STROLL_MAX_XZ_DIST: i32 = 8;
/// Vanilla `STROLL_MAX_Y_DIST`, in blocks.
const STROLL_MAX_Y_DIST: i32 = 6;
/// How close, in blocks, a stroll counts as arrived.
const STROLL_CLOSE_ENOUGH_DIST: i32 = 1;

/// Wanders about near a remembered POI now and then (vanilla `StrollAroundPoi`).
pub struct StrollAroundPoi;

impl StrollAroundPoi {
    /// Strolls to a random spot nearby at `speed_modifier`, at most every nine seconds,
    /// while within `max_distance_from_poi` blocks of the POI `memory_type` remembers.
    pub fn create<E: PathfinderMob>(
        memory_type: &'static MemoryModuleType<GlobalPos>,
        speed_modifier: f32,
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

                let land_pos = land_random_pos(ctx.body, STROLL_MAX_XZ_DIST, STROLL_MAX_Y_DIST);
                walk_target.set_or_erase(
                    ctx.brain(),
                    land_pos.map(|pos| {
                        WalkTarget::to_position(pos, speed_modifier, STROLL_CLOSE_ENOUGH_DIST)
                    }),
                );
                next_ok_start_time = ctx.game_time + MIN_TIME_BETWEEN_STROLLS;
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{
        FLOOR_Y, Fixture, TICK_LIMIT, memories_only, on_floor,
    };
    use super::StrollAroundPoi;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::BehaviorControl;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 2] = [memory::WALK_TARGET.key(), memory::MEETING_POINT.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.4;
    const MAX_DISTANCE_FROM_POI: i32 = 4;

    fn fixture(key: &'static str, bell: BlockPos) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, -1..=1, on_floor(8.5, 8.5));
        fixture
            .brain()
            .set_memory(&memory::MEETING_POINT, fixture.here(bell));
        fixture
    }

    fn behavior() -> impl BehaviorControl<GoatEntity> {
        StrollAroundPoi::create(&memory::MEETING_POINT, SPEED, MAX_DISTANCE_FROM_POI)
    }

    #[test]
    fn strolls_nearby_at_most_every_nine_seconds() {
        let fixture = fixture("stroll_around_poi_rate", BlockPos::new(10, FLOOR_Y + 1, 8));
        let start = fixture.goat.block_position();
        let mut behavior = behavior();

        let walk_target = (0..TICK_LIMIT)
            .find_map(|_| {
                assert!(fixture.try_start(&mut behavior));
                fixture.brain().get_memory(&memory::WALK_TARGET)
            })
            .expect("a stroll");
        let stroll = walk_target.target().current_block_position();
        assert!(
            (stroll.x() - start.x()).abs() <= 8 && (stroll.z() - start.z()).abs() <= 8,
            "{stroll:?} is within eight blocks of {start:?}"
        );
        assert_eq!(walk_target.close_enough_dist(), 1);

        fixture.brain().erase_memory(&memory::WALK_TARGET);
        for _ in 0..180 {
            assert!(fixture.try_start(&mut behavior));
            assert!(
                !fixture.brain().has_memory_value(&memory::WALK_TARGET),
                "too soon"
            );
        }
    }

    #[test]
    fn a_poi_out_of_range_is_left_alone() {
        let fixture = fixture("stroll_around_poi_range", BlockPos::new(12, FLOOR_Y + 1, 8));

        assert!(!fixture.try_start(&mut behavior()));
    }
}
