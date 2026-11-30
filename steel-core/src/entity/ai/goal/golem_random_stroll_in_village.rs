//! Vanilla `GolemRandomStrollInVillageGoal`: a golem wanders the village, towards villagers
//! that want a golem and the village's claimed POIs.

use glam::DVec3;
use steel_utils::{BlockPos, SectionPos};

use super::random_pos::{land_random_pos, land_random_pos_towards};
use super::random_stroll::RandomStrollGoal;
use super::selector::{Goal, GoalControls};
use steel_utils::Downcast as _;

use crate::entity::PathfinderMob;
use crate::entity::entities::VillagerEntity;
use crate::poi::OccupationStatus;

/// Vanilla `GolemRandomStrollInVillageGoal`'s stroll interval, in ticks.
const STROLL_INTERVAL: i32 = 240;
/// Vanilla `POI_SECTION_SCAN_RADIUS`: how many sections around its own the golem looks for
/// village sections.
const POI_SECTION_SCAN_RADIUS: i32 = 2;
/// Vanilla `RANDOM_POS_XY_DISTANCE` and `RANDOM_POS_Y_DISTANCE`: how far one stroll goes.
const RANDOM_POS_XY_DISTANCE: i32 = 10;
const RANDOM_POS_Y_DISTANCE: i32 = 7;
/// Vanilla `getRandomPoiWithinSection`: POIs this many blocks from a section's center count.
const POI_SEARCH_RADIUS: i32 = 8;
/// Chance of strolling anywhere instead of towards the village.
const ANYWHERE_CHANCE: f32 = 0.3;
/// Chance of preferring a villager over a POI as the destination.
const VILLAGER_FIRST_CHANCE: f32 = 0.7;
/// Vanilla `getPositionTowardsVillagerWhoWantsGolem` looks this far around the golem.
const VILLAGER_SEARCH_DISTANCE: f64 = 32.0;

/// Vanilla `GolemRandomStrollInVillageGoal`.
pub(crate) struct GolemRandomStrollInVillageGoal {
    stroll: RandomStrollGoal,
}

impl GolemRandomStrollInVillageGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self {
            stroll: RandomStrollGoal::with_interval_and_no_action_time_check(
                speed_modifier,
                STROLL_INTERVAL,
                false,
            ),
        }
    }

    /// Where to stroll: anywhere now and then, otherwise towards a villager that wants a
    /// golem or a claimed POI of the village, whichever the roll prefers and is found.
    fn position(mob: &dyn PathfinderMob) -> Option<DVec3> {
        if rand::random::<f32>() < ANYWHERE_CHANCE {
            return Self::position_towards_anywhere(mob);
        }
        let target = if rand::random::<f32>() < VILLAGER_FIRST_CHANCE {
            Self::position_towards_villager_who_wants_golem(mob)
                .or_else(|| Self::position_towards_poi(mob))
        } else {
            Self::position_towards_poi(mob)
                .or_else(|| Self::position_towards_villager_who_wants_golem(mob))
        };
        target.or_else(|| Self::position_towards_anywhere(mob))
    }

    fn position_towards_anywhere(mob: &dyn PathfinderMob) -> Option<DVec3> {
        land_random_pos(mob, RANDOM_POS_XY_DISTANCE, RANDOM_POS_Y_DISTANCE)
    }

    /// Vanilla `getPositionTowardsVillagerWhoWantsGolem`: towards a random villager within
    /// 32 blocks of the golem's box that wants a golem.
    fn position_towards_villager_who_wants_golem(mob: &dyn PathfinderMob) -> Option<DVec3> {
        let world = mob.level()?;
        let search_box = mob.bounding_box().inflate_xyz(
            VILLAGER_SEARCH_DISTANCE,
            VILLAGER_SEARCH_DISTANCE,
            VILLAGER_SEARCH_DISTANCE,
        );
        let game_time = world.game_time();
        let villagers = world.get_entities_in_aabb_matching(&search_box, |entity| {
            entity
                .downcast_ref::<VillagerEntity>()
                .is_some_and(|villager| villager.wants_to_spawn_golem(game_time))
        });
        if villagers.is_empty() {
            return None;
        }
        let villager = &villagers[rand::random_range(0..villagers.len())];
        land_random_pos_towards(
            mob,
            RANDOM_POS_XY_DISTANCE,
            RANDOM_POS_Y_DISTANCE,
            villager.position(),
        )
    }

    fn position_towards_poi(mob: &dyn PathfinderMob) -> Option<DVec3> {
        let section = Self::random_village_section(mob)?;
        let poi = Self::random_poi_within_section(mob, section)?;
        land_random_pos_towards(
            mob,
            RANDOM_POS_XY_DISTANCE,
            RANDOM_POS_Y_DISTANCE,
            poi.get_bottom_center(),
        )
    }

    /// Vanilla `getRandomVillageSection`: one of the nearby sections inside a village.
    fn random_village_section(mob: &dyn PathfinderMob) -> Option<SectionPos> {
        let world = mob.level()?;
        let storage = world.poi_storage.lock();
        let sections: Vec<SectionPos> = SectionPos::cube(
            SectionPos::from_block_pos(mob.block_position()),
            POI_SECTION_SCAN_RADIUS,
        )
        .filter(|&section| storage.sections_to_village(section) == 0)
        .collect();
        (!sections.is_empty()).then(|| sections[rand::random_range(0..sections.len())])
    }

    /// Vanilla `getRandomPoiWithinSection`: any claimed POI near the section's center.
    fn random_poi_within_section(mob: &dyn PathfinderMob, section: SectionPos) -> Option<BlockPos> {
        let world = mob.level()?;
        let pois = world.poi_storage.lock().get_in_range(
            &|_| true,
            section.center(),
            POI_SEARCH_RADIUS,
            OccupationStatus::Occupied,
        );
        (!pois.is_empty()).then(|| pois[rand::random_range(0..pois.len())].0)
    }
}

impl Goal for GolemRandomStrollInVillageGoal {
    fn controls(&self) -> GoalControls {
        self.stroll.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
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

    use super::GolemRandomStrollInVillageGoal;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::IronGolemEntity;
    use crate::entity::{Entity, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    const FLOOR_Y: i32 = 63;
    const CHUNK_MAX: i32 = 15;
    /// Enough draws that some find a spot on the one-block floor and a wrong direction
    /// would show.
    const DRAWS: usize = 50;

    #[test]
    fn walks_towards_a_claimed_poi_of_its_village() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("golem_stroll_towards_poi");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        for x in 0..=CHUNK_MAX {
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
            DVec3::new(2.5, f64::from(FLOOR_Y + 1), 8.5),
            Arc::downgrade(world),
        ));
        // Within reach of the center of the golem's section.
        let bed = BlockPos::new(12, FLOOR_Y + 5, 8);
        let home = &vanilla_poi_types::HOME;
        world
            .poi_storage
            .lock()
            .add(bed, home.id(), home.ticket_count);
        let draw = || -> Vec<DVec3> {
            (0..DRAWS)
                .filter_map(|_| {
                    GolemRandomStrollInVillageGoal::position_towards_poi(golem.as_ref())
                })
                .collect()
        };
        assert!(draw().is_empty(), "an unclaimed bed makes no village");

        assert!(world.poi_storage.lock().reserve_ticket(bed));
        let targets = draw();
        assert!(!targets.is_empty(), "the golem heads for the bed");
        for target in targets {
            assert!(
                target.x >= golem.position().x.floor(),
                "{target:?} is towards the bed"
            );
        }
    }
}
