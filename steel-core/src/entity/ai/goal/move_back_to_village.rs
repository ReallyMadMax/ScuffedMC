//! Vanilla `MoveBackToVillageGoal`: a mob outside a village strolls towards the nearest one.

use glam::DVec3;
use steel_utils::SectionPos;

use super::random_pos::{QUARTER_TURN_F32_RADIANS, default_random_pos_towards};
use super::random_stroll::RandomStrollGoal;
use super::selector::{Goal, GoalControls};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::behavior::BehaviorUtils;

/// Vanilla `MoveBackToVillageGoal`'s stroll interval, in ticks.
const STROLL_INTERVAL: i32 = 10;
/// Vanilla `MAX_XZ_DIST` and `MAX_Y_DIST`: how far one stroll goes.
const MAX_XZ_DIST: i32 = 10;
const MAX_Y_DIST: i32 = 7;
/// How many sections around its own the mob looks for one nearer a village.
const SECTION_SEARCH_RADIUS: i32 = 2;

/// Vanilla `MoveBackToVillageGoal`.
pub(crate) struct MoveBackToVillageGoal {
    stroll: RandomStrollGoal,
}

impl MoveBackToVillageGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64, check_no_action_time: bool) -> Self {
        Self {
            stroll: RandomStrollGoal::with_interval_and_no_action_time_check(
                speed_modifier,
                STROLL_INTERVAL,
                check_no_action_time,
            ),
        }
    }

    /// Vanilla `getPosition`: towards the neighboring section nearest a village, if one is
    /// nearer than the mob's own.
    fn position(mob: &dyn PathfinderMob) -> Option<DVec3> {
        let world = mob.level()?;
        let section = SectionPos::from_block_pos(mob.block_position());
        let optimal =
            BehaviorUtils::find_section_closest_to_village(&world, section, SECTION_SEARCH_RADIUS);
        if optimal == section {
            return None;
        }
        default_random_pos_towards(
            mob,
            MAX_XZ_DIST,
            MAX_Y_DIST,
            optimal.center().get_bottom_center(),
            QUARTER_TURN_F32_RADIANS,
        )
    }
}

impl Goal for MoveBackToVillageGoal {
    fn controls(&self) -> GoalControls {
        self.stroll.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        if world.is_village(mob.block_position()) {
            return false;
        }
        self.stroll.can_use_with_position(mob, Self::position)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.stroll.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.stroll.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.stroll.stop(mob);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{
        RegistryEntry as _, init_vanilla_registry, vanilla_blocks, vanilla_entities,
        vanilla_poi_types,
    };
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos};

    use super::MoveBackToVillageGoal;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::IronGolemEntity;
    use crate::entity::{Entity, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    const FLOOR_Y: i32 = 63;
    /// The two loaded chunks run from block 0 to this along x.
    const FIELD_MAX_X: i32 = 31;
    const CHUNK_MAX: i32 = 15;
    /// Enough draws that a wrong direction would show.
    const DRAWS: usize = 50;

    #[test]
    fn strolls_towards_the_section_nearest_the_village() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("move_back_to_village_direction");
        let world = &fixture.world;
        for chunk_x in 0..=1 {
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
        let golem = Arc::new(IronGolemEntity::new(
            &vanilla_entities::IRON_GOLEM,
            next_entity_id(),
            DVec3::new(8.5, f64::from(FLOOR_Y + 1), 8.5),
            Arc::downgrade(world),
        ));
        assert!(
            MoveBackToVillageGoal::position(golem.as_ref()).is_none(),
            "no village, no way back"
        );

        // A claimed bed two sections east.
        let bed = BlockPos::new(40, FLOOR_Y + 1, 8);
        let home = &vanilla_poi_types::HOME;
        {
            let mut storage = world.poi_storage.lock();
            storage.add(bed, home.id(), home.ticket_count);
            assert!(storage.reserve_ticket(bed));
        }

        let targets: Vec<DVec3> = (0..DRAWS)
            .filter_map(|_| MoveBackToVillageGoal::position(golem.as_ref()))
            .collect();
        assert!(!targets.is_empty());
        for target in targets {
            assert!(
                target.x >= golem.position().x.floor(),
                "{target:?} is eastwards"
            );
        }
    }
}
