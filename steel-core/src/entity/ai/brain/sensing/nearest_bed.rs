//! Vanilla `NearestBedSensor`.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use steel_registry::{RegistryEntry as _, vanilla_poi_types};
use steel_utils::{BlockPos, Identifier};

use super::{Sensor, SensorType};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::behavior::AcquirePoi;
use crate::entity::ai::brain::memory::{self, MemoryKey};
use crate::entity::ai::path::Path;
use crate::poi::OccupationStatus;
use crate::world::World;

/// Vanilla `NearestBedSensor.CACHE_TIMEOUT`: ticks past a scan a tried bed stays skipped.
const CACHE_TIMEOUT: i64 = 40;
/// Vanilla `NearestBedSensor.BATCH_SIZE`: one more than the beds tried per scan.
const BATCH_SIZE: i32 = 5;
/// Vanilla `NearestBedSensor.RATE`, in ticks; also bounds the random scan time offset.
const RATE: i32 = 20;
/// Vanilla `NearestBedSensor` looks for beds this many blocks around the body.
const SEARCH_RADIUS: i32 = 48;

/// Lets a baby find the closest bed it can walk to (vanilla `NearestBedSensor`, the
/// `NEAREST_BED` sensor).
///
/// Vanilla's body is any `Mob`; Steel's navigation lives on `PathfinderMob`.
#[derive(Default)]
pub struct NearestBedSensor {
    /// Vanilla `batchCache`: tried beds and the time until which they are skipped.
    batch_cache: FxHashMap<BlockPos, i64>,
    tried_count: i32,
    last_update: i64,
}

impl NearestBedSensor {
    fn create<E: PathfinderMob>() -> Box<dyn Sensor<E>> {
        Box::new(Self::default())
    }

    /// Vanilla's `cacheTest`: skips cached beds and admits at most
    /// `BATCH_SIZE - 1` new ones per scan, caching each admitted bed.
    fn cache_test(&mut self, pos: BlockPos) -> bool {
        if self.batch_cache.contains_key(&pos) {
            return false;
        }
        self.tried_count += 1;
        if self.tried_count >= BATCH_SIZE {
            return false;
        }
        self.batch_cache
            .insert(pos, self.last_update + CACHE_TIMEOUT);
        true
    }
}

impl<E: PathfinderMob> Sensor<E> for NearestBedSensor {
    fn scan_rate(&self) -> i32 {
        RATE
    }

    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::NEAREST_BED.key()]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        if !body.is_baby() {
            return;
        }
        let Some(home) = vanilla_poi_types::HOME.try_id() else {
            return;
        };

        self.tried_count = 0;
        self.last_update = world.game_time() + i64::from(rand::random_range(0..RATE));
        let candidates = world.poi_storage.lock().get_in_range(
            &|type_id| type_id == home,
            body.block_position(),
            SEARCH_RADIUS,
            OccupationStatus::Any,
        );
        let pois: Vec<(BlockPos, usize)> = candidates
            .into_iter()
            .filter(|(pos, _)| self.cache_test(*pos))
            .collect();
        let path = AcquirePoi::find_path_to_pois(body, &pois);
        if let Some(path) = path.filter(Path::can_reach) {
            let target_pos = path.target();
            if world.poi_storage.lock().get_type(target_pos).is_some() {
                body.living_base()
                    .brain()
                    .set_memory(&memory::NEAREST_BED, target_pos);
            }
        } else if self.tried_count < BATCH_SIZE {
            let last_update = self.last_update;
            self.batch_cache
                .retain(|_, skip_until| *skip_until >= last_update);
        }
    }
}

impl<E: PathfinderMob> SensorType<E> {
    /// Vanilla `SensorType.NEAREST_BED`.
    #[must_use]
    pub const fn nearest_bed() -> Self {
        Self::new(
            Identifier::vanilla_static("nearest_bed"),
            NearestBedSensor::create::<E>,
        )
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

    use crate::behavior::init_behaviors;
    use crate::entity::ai::brain::memory;
    use crate::entity::ai::brain::sensing::SensorType;
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{Entity as _, LivingEntity as _, Mob as _, next_entity_id};
    use crate::test_support::{
        TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
    };
    use crate::world::World;

    const FLOOR_Y: i32 = 63;
    const BODY_POSITION: DVec3 = DVec3::new(8.5, 64.0, 8.5);
    const BED: BlockPos = BlockPos::new(12, 64, 8);
    /// Longer than a bed stays in the batch cache plus the largest scan delay.
    const PAST_CACHE_EXPIRY: i64 = 61;

    static SENSORS: [SensorType<CowEntity>; 1] = [SensorType::nearest_bed()];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::new(&SENSORS, Vec::<ActivityData<_>>::new);

    /// A stone floor, a bed POI at [`BED`] and a cow, a calf if `baby`, standing on it.
    fn bed_field(key: &'static str, baby: bool) -> (TestWorld, Arc<CowEntity>) {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(key);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        for x in 0..16 {
            for z in 0..16 {
                assert!(world.set_block(
                    BlockPos::new(x, FLOOR_Y, z),
                    vanilla_blocks::STONE.default_state(),
                    UpdateFlags::UPDATE_NONE
                ));
            }
        }
        let home = &vanilla_poi_types::HOME;
        world
            .poi_storage
            .lock()
            .add(BED, home.id(), home.ticket_count);
        let body = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            BODY_POSITION,
            Arc::downgrade(world),
        ));
        body.set_baby(baby);
        body.set_on_ground(true);
        PROVIDER.make_brain(body.living_base().brain());
        (fixture, body)
    }

    fn nearest_bed(body: &CowEntity) -> Option<BlockPos> {
        body.living_base().brain().get_memory(&memory::NEAREST_BED)
    }

    #[test]
    fn a_baby_remembers_the_bed_it_can_walk_to() {
        let (fixture, body) = bed_field("nearest_bed_sensor_reachable", true);
        let mut sensor = SENSORS[0].create();

        sensor.do_tick(&fixture.world, &body);

        assert_eq!(nearest_bed(&body), Some(BED));
    }

    #[test]
    fn adults_do_not_look_for_beds() {
        let (fixture, body) = bed_field("nearest_bed_sensor_adult", false);
        let mut sensor = SENSORS[0].create();

        sensor.do_tick(&fixture.world, &body);

        assert_eq!(nearest_bed(&body), None);
    }

    /// Vanilla only forgets a cached bed on a failed scan after its entry expired, so
    /// a bed tried in vain stays skipped until the second scan past its expiry.
    #[test]
    fn a_bed_tried_in_vain_is_skipped_until_its_cache_entry_expires() {
        let (fixture, body) = bed_field("nearest_bed_sensor_cache", true);
        let world: &Arc<World> = &fixture.world;
        let mut sensor = SENSORS[0].create();

        body.set_on_ground(false);
        sensor.do_tick(world, &body);
        assert_eq!(nearest_bed(&body), None, "a body in the air cannot path");

        body.set_on_ground(true);
        sensor.do_tick(world, &body);
        assert_eq!(nearest_bed(&body), None, "the bed is still cached");

        advance_test_game_time_to(world, world.game_time() + PAST_CACHE_EXPIRY);
        sensor.do_tick(world, &body);
        assert_eq!(
            nearest_bed(&body),
            None,
            "the expired entry is only dropped by this failed scan"
        );

        sensor.do_tick(world, &body);
        assert_eq!(nearest_bed(&body), Some(BED));
    }
}
