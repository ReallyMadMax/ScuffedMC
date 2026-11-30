//! Vanilla `SecondaryPoiSensor`.

use std::sync::Arc;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;

use steel_utils::{GlobalPos, Identifier};

use super::super::VillagerEntity;
use crate::entity::ai::brain::memory::{self, GlobalPosList, MemoryKey};
use crate::entity::ai::brain::sensing::{Sensor, SensorType};
use crate::entity::{Entity as _, LivingEntity as _};
use crate::world::World;

/// Vanilla `SCAN_RATE`, in ticks.
const SCAN_RATE: i32 = 40;
/// Vanilla `doTick`'s horizontal and vertical search distances, in blocks.
const HORIZONTAL_SEARCH: i32 = 4;
const VERTICAL_SEARCH: i32 = 2;

/// Remembers the blocks around the villager its profession also works at, such as a
/// farmer's farmland (vanilla `SecondaryPoiSensor`).
pub struct SecondaryPoiSensor;

impl Sensor<VillagerEntity> for SecondaryPoiSensor {
    fn scan_rate(&self) -> i32 {
        SCAN_RATE
    }

    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::SECONDARY_JOB_SITE.key()]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &VillagerEntity) {
        let center = body.block_position();
        let secondary_pois = body.villager_data().profession().secondary_pois;
        let mut job_sites = Vec::new();
        for x in -HORIZONTAL_SEARCH..=HORIZONTAL_SEARCH {
            for y in -VERTICAL_SEARCH..=VERTICAL_SEARCH {
                for z in -HORIZONTAL_SEARCH..=HORIZONTAL_SEARCH {
                    let test_pos = center.offset(x, y, z);
                    let block = world.get_block_state(test_pos).get_block();
                    if secondary_pois.contains(&block) {
                        job_sites.push(GlobalPos::new(world.key.clone(), test_pos));
                    }
                }
            }
        }

        let brain = body.living_base().brain();
        if job_sites.is_empty() {
            brain.erase_memory(&memory::SECONDARY_JOB_SITE);
        } else {
            brain.set_memory(&memory::SECONDARY_JOB_SITE, GlobalPosList::new(job_sites));
        }
    }
}

impl SensorType<VillagerEntity> {
    /// Vanilla `SensorType.SECONDARY_POIS`.
    #[must_use]
    pub const fn secondary_pois() -> Self {
        Self::new(Identifier::vanilla_static("secondary_pois"), || {
            Box::new(SecondaryPoiSensor)
        })
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{vanilla_blocks, vanilla_villager_professions};
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, on_floor};
    use super::SecondaryPoiSensor;
    use crate::entity::ai::brain::memory::{self, GlobalPosList};
    use crate::entity::ai::brain::sensing::Sensor as _;

    /// Farmland within the farmer's search box, and some beyond it.
    const NEAR_FARMLAND: [BlockPos; 2] =
        [BlockPos::new(10, FLOOR_Y, 8), BlockPos::new(8, FLOOR_Y, 12)];
    const FAR_FARMLAND: BlockPos = BlockPos::new(14, FLOOR_Y, 8);

    fn with_farmland(key: &'static str) -> Fixture {
        let fixture = Fixture::new(key);
        for pos in NEAR_FARMLAND.into_iter().chain([FAR_FARMLAND]) {
            fixture.set_block(pos, vanilla_blocks::FARMLAND.default_state());
        }
        fixture
    }

    #[test]
    fn a_farmer_remembers_the_farmland_around_it() {
        let fixture = with_farmland("secondary_poi_sensor_farmer");
        let villager = fixture.spawn_villager(on_floor(8.5, 8.5));
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::FARMER));

        SecondaryPoiSensor.do_tick(fixture.world(), &villager.villager);

        let mut remembered = villager
            .brain()
            .get_memory(&memory::SECONDARY_JOB_SITE)
            .expect("farmland is nearby")
            .iter()
            .map(|site| site.pos)
            .collect::<Vec<_>>();
        remembered.sort_by_key(|pos| (pos.x(), pos.z()));
        let mut expected = NEAR_FARMLAND.to_vec();
        expected.sort_by_key(|pos| (pos.x(), pos.z()));
        assert_eq!(remembered, expected);
    }

    #[test]
    fn other_professions_ignore_farmland() {
        let fixture = with_farmland("secondary_poi_sensor_librarian");
        let villager = fixture.spawn_villager(on_floor(8.5, 8.5));
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::LIBRARIAN));

        SecondaryPoiSensor.do_tick(fixture.world(), &villager.villager);

        assert!(
            !villager
                .brain()
                .has_memory_value(&memory::SECONDARY_JOB_SITE)
        );
    }

    #[test]
    fn a_remembered_secondary_job_site_is_forgotten_once_none_is_nearby() {
        let fixture = Fixture::new("secondary_poi_sensor_forget");
        let villager = fixture.spawn_villager(on_floor(8.5, 8.5));
        let far_away = fixture.here(BlockPos::new(100, FLOOR_Y + 1, 100));
        villager.brain().set_memory(
            &memory::SECONDARY_JOB_SITE,
            GlobalPosList::new(vec![far_away]),
        );

        SecondaryPoiSensor.do_tick(fixture.world(), &villager.villager);

        assert!(
            !villager
                .brain()
                .has_memory_value(&memory::SECONDARY_JOB_SITE)
        );
        assert_eq!(
            SecondaryPoiSensor.requires(),
            vec![memory::SECONDARY_JOB_SITE.key()]
        );
    }
}
