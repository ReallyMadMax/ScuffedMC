//! Vanilla `VillageBoundRandomStroll`.

use steel_utils::SectionPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, absent};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::ai::goal::random_pos::{
    QUARTER_TURN_F32_RADIANS, default_random_pos_towards, land_random_pos,
};

/// Vanilla `MAX_XZ_DIST`, in blocks.
const MAX_XZ_DIST: i32 = 10;
/// Vanilla `MAX_Y_DIST`, in blocks.
const MAX_Y_DIST: i32 = 7;
/// How far, in sections, a section nearer a village is looked for.
const VILLAGE_SECTION_SEARCH_RADIUS: i32 = 2;
/// The walk ends exactly on the chosen block.
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Wanders about a village, or towards one nearby (vanilla `VillageBoundRandomStroll`).
pub struct VillageBoundRandomStroll;

impl VillageBoundRandomStroll {
    /// Strolls at `speed_modifier` up to 10 blocks across and 7 up or down.
    pub fn create<E: PathfinderMob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        Self::create_within(speed_modifier, MAX_XZ_DIST, MAX_Y_DIST)
    }

    /// Strolls at `speed_modifier` up to `max_horizontal_dist` blocks across and
    /// `max_vertical_dist` up or down: anywhere inside a village, else towards a
    /// section nearer one within two sections, else anywhere.
    ///
    /// Vanilla names the horizontal reach `maxXyDist`.
    pub fn create_within<E: PathfinderMob>(
        speed_modifier: f32,
        max_horizontal_dist: i32,
        max_vertical_dist: i32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                let body = ctx.body;
                let body_pos = body.block_position();
                let land_pos = if ctx.world.is_village(body_pos) {
                    land_random_pos(body, max_horizontal_dist, max_vertical_dist)
                } else {
                    let section_pos = SectionPos::from_block_pos(body_pos);
                    let optimal_section_pos = BehaviorUtils::find_section_closest_to_village(
                        ctx.world,
                        section_pos,
                        VILLAGE_SECTION_SEARCH_RADIUS,
                    );
                    if optimal_section_pos == section_pos {
                        land_random_pos(body, max_horizontal_dist, max_vertical_dist)
                    } else {
                        default_random_pos_towards(
                            body,
                            max_horizontal_dist,
                            max_vertical_dist,
                            optimal_section_pos.center().get_bottom_center(),
                            QUARTER_TURN_F32_RADIANS,
                        )
                    }
                };
                walk_target.set_or_erase(
                    ctx.brain(),
                    land_pos.map(|pos| {
                        WalkTarget::to_position(pos, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST)
                    }),
                );
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::SQRT_2;

    use glam::{DVec2, DVec3};
    use steel_registry::vanilla_poi_types;
    use steel_utils::{BlockPos, SectionPos};

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::VillageBoundRandomStroll;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::{BehaviorControl, BehaviorUtils};
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 1] = [memory::WALK_TARGET.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.6;
    /// Enough strolls that a wrong direction would show.
    const STROLLS: usize = 60;

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, -1..=1, on_floor(8.5, 8.5))
    }

    /// Claims a village POI at `pos`, making its section a village center.
    fn found_village(fixture: &Fixture, pos: BlockPos) {
        fixture.add_poi(pos, &vanilla_poi_types::MEETING);
        assert!(fixture.world().poi_storage.lock().reserve_ticket(pos));
    }

    /// Where each of [`STROLLS`] strolls would walk to.
    fn strolls(fixture: &Fixture, behavior: &mut impl BehaviorControl<GoatEntity>) -> Vec<DVec3> {
        (0..STROLLS)
            .filter_map(|_| {
                assert!(fixture.try_start(behavior));
                let walk_target = fixture.brain().get_memory(&memory::WALK_TARGET)?;
                fixture.brain().erase_memory(&memory::WALK_TARGET);
                assert_eq!(walk_target.close_enough_dist(), 0);
                Some(walk_target.target().current_position())
            })
            .collect()
    }

    #[test]
    fn strolls_any_way_inside_a_village() {
        let fixture = fixture("village_stroll_inside");
        found_village(&fixture, BlockPos::new(8, FLOOR_Y + 6, 8));
        let start = fixture.goat.position();

        let targets = strolls(&fixture, &mut VillageBoundRandomStroll::create(SPEED));

        assert!(
            targets.iter().any(|target| target.x < start.x),
            "{targets:?}"
        );
        assert!(
            targets.iter().any(|target| target.x > start.x),
            "{targets:?}"
        );
    }

    #[test]
    fn keeps_to_the_given_reach() {
        let fixture = fixture("village_stroll_reach");
        found_village(&fixture, BlockPos::new(8, FLOOR_Y + 6, 8));
        let start = fixture.goat.block_position();

        let targets = strolls(
            &fixture,
            &mut VillageBoundRandomStroll::create_within(SPEED, 2, 2),
        );

        assert!(!targets.is_empty());
        for target in targets {
            let block = BlockPos::containing(target.x, target.y, target.z);
            assert!(
                (block.x() - start.x()).abs() <= 2 && (block.z() - start.z()).abs() <= 2,
                "{block:?} is within two blocks of {start:?}"
            );
        }
    }

    #[test]
    fn strolls_towards_a_village_nearby() {
        let fixture = fixture("village_stroll_towards");
        found_village(&fixture, BlockPos::new(56, FLOOR_Y + 6, 8));
        let start = fixture.goat.position();
        let closest = BehaviorUtils::find_section_closest_to_village(
            fixture.world(),
            SectionPos::from_block_pos(fixture.goat.block_position()),
            2,
        );
        let towards = closest.center().get_bottom_center() - start;

        let targets = strolls(&fixture, &mut VillageBoundRandomStroll::create(SPEED));

        assert!(!targets.is_empty());
        let towards = horizontal(towards);
        // Targets are block centers, up to a block diagonal off the drawn direction.
        let block_rounding = towards.length() * SQRT_2;
        for target in targets {
            assert!(
                horizontal(target - start).dot(towards) >= -block_rounding,
                "{target:?} is within a quarter turn of {towards:?}"
            );
        }
    }

    fn horizontal(vector: DVec3) -> DVec2 {
        DVec2::new(vector.x, vector.z)
    }
}
