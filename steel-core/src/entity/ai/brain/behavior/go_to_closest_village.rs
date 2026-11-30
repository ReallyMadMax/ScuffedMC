//! Vanilla `GoToClosestVillage`.

use steel_utils::{BlockPos, SectionPos};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::ai::goal::random_pos::land_random_pos_weighted;

/// Random positions drawn per search (vanilla's literal `5`).
const ATTEMPTS: usize = 5;
/// Horizontal reach, in blocks, of each random position.
const SEARCH_HORIZONTAL_DISTANCE: i32 = 15;
/// Vertical reach, in blocks, of each random position.
const SEARCH_VERTICAL_DISTANCE: i32 = 7;

/// Heads for the nearest village from outside one (vanilla `GoToClosestVillage`).
pub struct GoToClosestVillage;

impl GoToClosestVillage {
    /// Outside a village, walks at `speed_modifier` to a random spot no further from the
    /// nearest village, preferring nearer ones, until within `close_enough_distance`
    /// blocks.
    pub fn create<E: PathfinderMob>(
        speed_modifier: f32,
        close_enough_distance: i32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                let world = ctx.world;
                let body = ctx.body;
                if world.is_village(body.block_position()) {
                    return false;
                }

                let sections_to_village =
                    world.sections_to_village(SectionPos::from_block_pos(body.block_position()));
                let mut target_pos = None;
                for _ in 0..ATTEMPTS {
                    let Some(land_pos) = land_random_pos_weighted(
                        body,
                        SEARCH_HORIZONTAL_DISTANCE,
                        SEARCH_VERTICAL_DISTANCE,
                        |pos| {
                            -f64::from(world.sections_to_village(SectionPos::from_block_pos(pos)))
                        },
                    ) else {
                        continue;
                    };
                    let land_pos_sections_to_village =
                        world.sections_to_village(SectionPos::from_block_pos(
                            BlockPos::containing(land_pos.x, land_pos.y, land_pos.z),
                        ));
                    if land_pos_sections_to_village < sections_to_village {
                        target_pos = Some(land_pos);
                        break;
                    }
                    if land_pos_sections_to_village == sections_to_village {
                        target_pos = Some(land_pos);
                    }
                }

                if let Some(target_pos) = target_pos {
                    walk_target.set(
                        ctx.brain(),
                        WalkTarget::to_position(target_pos, speed_modifier, close_enough_distance),
                    );
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_poi_types;
    use steel_utils::{BlockPos, SectionPos};

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::GoToClosestVillage;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 1] = [memory::WALK_TARGET.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.5;
    const CLOSE_ENOUGH: i32 = 4;
    /// Enough searches that one surely lands on the floor nearer the village.
    const SEARCHES: usize = 200;

    fn fixture(key: &'static str, village: BlockPos) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, -1..=1, on_floor(8.5, 8.5));
        fixture.add_poi(village, &vanilla_poi_types::MEETING);
        assert!(fixture.world().poi_storage.lock().reserve_ticket(village));
        fixture
    }

    #[test]
    fn heads_for_a_section_nearer_the_village() {
        let fixture = fixture("closest_village_heads", BlockPos::new(56, FLOOR_Y + 6, 8));
        let sections_to_village = |pos: BlockPos| {
            fixture
                .world()
                .sections_to_village(SectionPos::from_block_pos(pos))
        };
        let from = sections_to_village(fixture.goat.block_position());
        let mut behavior = GoToClosestVillage::create(SPEED, CLOSE_ENOUGH);
        let mut nearer = false;

        for _ in 0..SEARCHES {
            assert!(fixture.try_start(&mut behavior));
            let Some(walk_target) = fixture.brain().get_memory(&memory::WALK_TARGET) else {
                continue;
            };
            fixture.brain().erase_memory(&memory::WALK_TARGET);
            let target = walk_target.target().current_block_position();
            let distance = sections_to_village(target);
            assert!(
                distance <= from,
                "{target:?} is no further from the village"
            );
            nearer |= distance < from;
            assert_eq!(walk_target.close_enough_dist(), CLOSE_ENOUGH);
        }

        assert!(nearer, "some search finds a section nearer the village");
    }

    #[test]
    fn stays_inside_a_village() {
        let fixture = fixture("closest_village_inside", BlockPos::new(8, FLOOR_Y + 6, 8));

        assert!(!fixture.try_start(&mut GoToClosestVillage::create(SPEED, CLOSE_ENOUGH)));
    }
}
