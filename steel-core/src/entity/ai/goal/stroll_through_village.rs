//! Vanilla `StrollThroughVillageGoal`: at night a mob near a village strolls towards and
//! through it.

use glam::DVec3;
use steel_utils::{BlockPos, SectionPos};

use super::random_pos::land_random_pos_weighted;
use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::{PathfinderMob, SharedEntity};

/// Vanilla `isCloseToVillage(pos, 6)`: only mobs this many sections from a village stroll.
const VILLAGE_SECTION_DISTANCE: i32 = 6;
/// Each stroll heads for a spot this far away horizontally and vertically...
const STROLL_HORIZONTAL: i32 = 15;
const STROLL_VERTICAL: i32 = 7;
/// ...and ends within this distance of it (vanilla `DISTANCE_THRESHOLD`).
const DISTANCE_THRESHOLD: f64 = 10.0;
/// Each leg aims at the spot pulled this fraction back towards the mob...
const LONG_DISTANCE_PULL: f64 = 0.4;
/// ...and walks this far towards it.
const LEG_LENGTH: f64 = 10.0;
/// A failed leg wanders to a random spot this far off on each axis instead.
const RANDOM_LEG_SPREAD: i32 = 16;
const SPEED_MODIFIER: f64 = 1.0;

pub(crate) struct StrollThroughVillageGoal {
    interval: i32,
    wanted_pos: Option<BlockPos>,
}

impl StrollThroughVillageGoal {
    #[must_use]
    pub(crate) const fn new(interval: i32) -> Self {
        Self {
            interval: reduced_tick_delay(interval),
            wanted_pos: None,
        }
    }

    /// Wanders to a random spot nearby when a leg cannot be pathed.
    fn move_randomly(mob: &dyn PathfinderMob) {
        let Some(world) = mob.level() else {
            return;
        };
        let half_spread = RANDOM_LEG_SPREAD / 2;
        let offset = mob.block_position().offset(
            -half_spread + rand::random_range(0..RANDOM_LEG_SPREAD),
            0,
            -half_spread + rand::random_range(0..RANDOM_LEG_SPREAD),
        );
        let target = world.heightmap_pos(HeightmapType::MotionBlockingNoLeaves, offset);
        mob.move_to_pos(block_corner(target), SPEED_MODIFIER);
    }
}

fn block_corner(pos: BlockPos) -> DVec3 {
    DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()))
}

impl Goal for StrollThroughVillageGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if mob.has_controlling_passenger() {
            return false;
        }
        let Some(world) = mob.level() else {
            return false;
        };
        if world.is_bright_outside() || rand::random_range(0..self.interval) != 0 {
            return false;
        }
        let pos = mob.block_position();
        if !world.is_close_to_village(pos, VILLAGE_SECTION_DISTANCE) {
            return false;
        }
        let land_pos = land_random_pos_weighted(mob, STROLL_HORIZONTAL, STROLL_VERTICAL, |pos| {
            -f64::from(world.sections_to_village(SectionPos::from_block_pos(pos)))
        });
        self.wanted_pos = land_pos.map(|pos| BlockPos::containing(pos.x, pos.y, pos.z));
        self.wanted_pos.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let navigation = mob.mob_base().navigation().lock();
        self.wanted_pos.is_some()
            && !navigation.is_done()
            && navigation.target_pos() == self.wanted_pos
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(wanted_pos) = self.wanted_pos else {
            return;
        };
        if !mob.mob_base().navigation().lock().is_done()
            || wanted_pos.closer_to_center_than(mob.position(), DISTANCE_THRESHOLD)
        {
            return;
        }
        let Some(world) = mob.level() else {
            return;
        };
        let position = mob.position();
        let wanted = wanted_pos.get_bottom_center();
        let long_distance_target = (position - wanted) * LONG_DISTANCE_PULL + wanted;
        let move_target = (long_distance_target - position).normalize() * LEG_LENGTH + position;
        let leg = world.heightmap_pos(
            HeightmapType::MotionBlockingNoLeaves,
            BlockPos::containing(move_target.x, move_target.y, move_target.z),
        );
        if !mob.move_to_pos(block_corner(leg), SPEED_MODIFIER) {
            Self::move_randomly(mob);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::RegistryEntry as _;
    use steel_registry::{
        init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_poi_types,
        vanilla_world_clocks,
    };
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos, SectionPos};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::PigEntity;
    use crate::entity::{Entity, Mob, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const FLOOR_Y: i32 = 63;
    /// The loaded chunks run from block 0 to this along x.
    const FIELD_MAX_X: i32 = 63;
    const CHUNK_MAX: i32 = 15;
    /// Vanilla `StrollThroughVillageGoal` tries spots up to seven blocks down.
    const GROUND_DEPTH: i32 = 7;
    /// Vanilla `StrollThroughVillageGoal(mob, 200)`'s check interval, reduced.
    const INTERVAL: i32 = 200;
    /// Checks enough to pass the one-in-a-hundred roll many times over.
    const CHECKS: usize = 4000;
    const MIDNIGHT: i64 = 18_000;
    const NOON: i64 = 6000;

    fn field(key: &'static str, clock: i64) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(key);
        let world = &fixture.world;
        for chunk_x in 0..=FIELD_MAX_X / 16 {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, 0));
        }
        for x in 0..=FIELD_MAX_X {
            for z in 0..=CHUNK_MAX {
                assert!(world.set_block(
                    BlockPos::new(x, FLOOR_Y, z),
                    vanilla_blocks::STONE.default_state(),
                    UpdateFlags::UPDATE_CLIENTS
                ));
            }
        }
        world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, clock);
        fixture
    }

    /// Fills the ground under the field's floor, so tries that land underground rise to
    /// the surface rather than fail on the air below it.
    fn fill_ground(fixture: &TestWorld) {
        for x in 0..=FIELD_MAX_X {
            for z in 0..=CHUNK_MAX {
                for y in FLOOR_Y - GROUND_DEPTH..FLOOR_Y {
                    assert!(fixture.world.set_block(
                        BlockPos::new(x, y, z),
                        vanilla_blocks::STONE.default_state(),
                        UpdateFlags::UPDATE_CLIENTS
                    ));
                }
            }
        }
    }

    fn claim_bed(fixture: &TestWorld, bed: BlockPos) {
        let home = &vanilla_poi_types::HOME;
        let mut storage = fixture.world.poi_storage.lock();
        storage.add(bed, home.id(), home.ticket_count);
        assert!(storage.reserve_ticket(bed));
    }

    fn pig(fixture: &TestWorld, x: f64) -> Arc<PigEntity> {
        let pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            DVec3::new(x, f64::from(FLOOR_Y + 1), 8.5),
            Arc::downgrade(&fixture.world),
        ));
        fixture
            .world
            .try_add_entity(Arc::<PigEntity>::clone(&pig))
            .expect("the pig attaches to the loaded chunk");
        pig.set_on_ground(true);
        pig
    }

    #[test]
    fn at_night_a_mob_near_a_village_picks_spots_towards_it() {
        let fixture = field("stroll_through_village_night", MIDNIGHT);
        claim_bed(&fixture, BlockPos::new(56, FLOOR_Y + 1, 8));
        let pig = pig(&fixture, 8.5);
        let start = SectionPos::from_block_pos(pig.block_position());
        let mut goal = StrollThroughVillageGoal::new(INTERVAL);
        let mut chosen = 0;

        for _ in 0..CHECKS {
            if !goal.can_use(pig.as_ref()) {
                continue;
            }
            chosen += 1;
            let Some(wanted) = goal.wanted_pos else {
                panic!("a usable stroll has a spot");
            };
            assert!(
                fixture
                    .world
                    .sections_to_village(SectionPos::from_block_pos(wanted))
                    <= fixture.world.sections_to_village(start),
                "{wanted:?} is no farther from the village"
            );
        }
        assert!(chosen > 0, "the stroll starts now and then");
    }

    #[test]
    fn of_its_ten_tries_the_stroll_keeps_the_spot_nearest_the_village() {
        let fixture = field("stroll_through_village_nearest", MIDNIGHT);
        fill_ground(&fixture);
        claim_bed(&fixture, BlockPos::new(56, FLOOR_Y + 1, 8));
        // Near the eastern edge of its section, so most tries reach the next one over.
        let pig = pig(&fixture, 14.5);
        let start = fixture
            .world
            .sections_to_village(SectionPos::from_block_pos(pig.block_position()));
        let mut goal = StrollThroughVillageGoal::new(INTERVAL);
        let mut chosen = 0;
        let mut nearer = 0;

        for _ in 0..CHECKS {
            if !goal.can_use(pig.as_ref()) {
                continue;
            }
            let Some(wanted) = goal.wanted_pos else {
                panic!("a usable stroll has a spot");
            };
            chosen += 1;
            if fixture
                .world
                .sections_to_village(SectionPos::from_block_pos(wanted))
                < start
            {
                nearer += 1;
            }
        }

        assert!(chosen > 0, "the stroll starts now and then");
        assert!(
            nearer * 2 > chosen,
            "{nearer} of {chosen} spots are a section nearer"
        );
    }

    #[test]
    fn nobody_strolls_through_villages_by_day_or_far_from_them() {
        let day = field("stroll_through_village_day", NOON);
        claim_bed(&day, BlockPos::new(56, FLOOR_Y + 1, 8));
        let pig_by_day = pig(&day, 8.5);
        let mut goal = StrollThroughVillageGoal::new(INTERVAL);
        assert!((0..CHECKS).all(|_| !goal.can_use(pig_by_day.as_ref())));

        let night = field("stroll_through_village_no_village", MIDNIGHT);
        let lonely_pig = pig(&night, 8.5);
        let mut goal = StrollThroughVillageGoal::new(INTERVAL);
        assert!((0..CHECKS).all(|_| !goal.can_use(lonely_pig.as_ref())));
    }

    #[test]
    fn the_stroll_heads_ten_blocks_at_a_time_towards_its_spot() {
        let fixture = field("stroll_through_village_steps", MIDNIGHT);
        let pig = pig(&fixture, 8.5);
        let entity: SharedEntity = Arc::<PigEntity>::clone(&pig);
        let mut goal = StrollThroughVillageGoal::new(INTERVAL);
        goal.wanted_pos = Some(BlockPos::new(60, FLOOR_Y + 1, 8));

        goal.tick(pig.as_ref(), &entity);

        let target = pig
            .mob_base()
            .navigation()
            .lock()
            .target_pos()
            .unwrap_or_else(|| panic!("the stroll set off"));
        assert!(
            (16..=19).contains(&target.x()),
            "ten blocks along, at {target:?}"
        );
    }
}
