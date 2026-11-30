//! Vanilla `VillagerHostilesSensor`.

use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entities;
use steel_utils::Identifier;

use super::{NearestVisibleLivingEntitySensor, Sensor, SensorType};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey, MemoryModuleType};
use crate::world::World;

/// How close each hostile type may come before villagers flee, in blocks.
static ACCEPTABLE_DISTANCE_FROM_HOSTILES: [(EntityTypeRef, f32); 11] = [
    (&vanilla_entities::DROWNED, 8.0),
    (&vanilla_entities::EVOKER, 12.0),
    (&vanilla_entities::HUSK, 8.0),
    (&vanilla_entities::ILLUSIONER, 12.0),
    (&vanilla_entities::PILLAGER, 15.0),
    (&vanilla_entities::RAVAGER, 12.0),
    (&vanilla_entities::VEX, 8.0),
    (&vanilla_entities::VINDICATOR, 10.0),
    (&vanilla_entities::ZOGLIN, 10.0),
    (&vanilla_entities::ZOMBIE, 8.0),
    (&vanilla_entities::ZOMBIE_VILLAGER, 8.0),
];

/// Remembers the closest visible hostile mob that came too close (vanilla
/// `VillagerHostilesSensor`, the `VILLAGER_HOSTILES` sensor).
pub struct VillagerHostilesSensor;

impl VillagerHostilesSensor {
    fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }

    /// The distance `entity_type` is feared within, if it is hostile at all.
    fn acceptable_distance(entity_type: EntityTypeRef) -> Option<f32> {
        ACCEPTABLE_DISTANCE_FROM_HOSTILES
            .iter()
            .find(|(hostile, _)| *hostile == entity_type)
            .map(|(_, distance)| *distance)
    }

    fn is_close(body: &dyn LivingEntity, mob: &LivingEntityHandle) -> bool {
        Self::acceptable_distance(mob.entity_type()).is_some_and(|dist_threshold| {
            mob.distance_to_sqr(body.position()) <= f64::from(dist_threshold * dist_threshold)
        })
    }

    fn is_hostile(entity: &LivingEntityHandle) -> bool {
        Self::acceptable_distance(entity.entity_type()).is_some()
    }
}

impl<E: LivingEntity> NearestVisibleLivingEntitySensor<E> for VillagerHostilesSensor {
    fn is_matching_entity(&self, _world: &World, body: &E, entity: &LivingEntityHandle) -> bool {
        Self::is_hostile(entity) && Self::is_close(body, entity)
    }

    fn memory_to_set(&self) -> &'static MemoryModuleType<LivingEntityHandle> {
        &memory::NEAREST_HOSTILE
    }
}

impl<E: LivingEntity> Sensor<E> for VillagerHostilesSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        NearestVisibleLivingEntitySensor::<E>::requires_nearest_visible(self)
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        self.tick_nearest_visible(world, body);
    }
}

impl<E: LivingEntity> SensorType<E> {
    /// Vanilla `SensorType.VILLAGER_HOSTILES`.
    #[must_use]
    pub const fn villager_hostiles() -> Self {
        Self::new(
            Identifier::vanilla_static("villager_hostiles"),
            VillagerHostilesSensor::create::<E>,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::entity_type::EntityTypeRef;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use crate::entity::ai::brain::memory::{
        self, LivingEntityHandle, LivingEntityList, NearestVisibleLivingEntities,
    };
    use crate::entity::ai::brain::sensing::SensorType;
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const BODY_POSITION: DVec3 = DVec3::new(1.5, 64.0, 8.5);

    static SENSORS: [SensorType<CowEntity>; 1] = [SensorType::villager_hostiles()];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::new(&SENSORS, Vec::<ActivityData<_>>::new);

    /// A living stand-in of `entity_type`, whose mob Steel does not implement yet.
    fn spawn(world: &Arc<World>, entity_type: EntityTypeRef, distance: f64) -> SharedEntity {
        let mob = Arc::new(CowEntity::new(
            entity_type,
            next_entity_id(),
            BODY_POSITION + DVec3::new(distance, 0.0, 0.0),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<CowEntity>::clone(&mob))
            .expect("the mob attaches to the loaded chunk");
        mob
    }

    fn villager(fixture: &TestWorld) -> CowEntity {
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        insert_ready_full_chunk(world, ChunkPos::new(1, 0));
        let body = CowEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            BODY_POSITION,
            Arc::downgrade(world),
        );
        PROVIDER.make_brain(body.living_base().brain());
        body
    }

    fn see(body: &CowEntity, entities: &[&SharedEntity]) {
        body.living_base().brain().set_memory(
            &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
            NearestVisibleLivingEntities::new(LivingEntityList::new(
                entities
                    .iter()
                    .map(|entity| {
                        LivingEntityHandle::new(Arc::clone(entity)).expect("test mobs are living")
                    })
                    .collect(),
            )),
        );
    }

    fn nearest_hostile(body: &CowEntity) -> Option<i32> {
        body.living_base()
            .brain()
            .get_memory(&memory::NEAREST_HOSTILE)
            .map(|hostile| hostile.id())
    }

    #[test]
    fn each_hostile_type_is_feared_within_its_own_distance() {
        init_vanilla_registry();
        let fixture = fresh_test_world("villager_hostiles_sensor_distances");
        let world = &fixture.world;
        let body = villager(&fixture);
        let cow = spawn(world, &vanilla_entities::COW, 1.0);
        let far_zombie = spawn(world, &vanilla_entities::ZOMBIE, 8.5);
        let pillager = spawn(world, &vanilla_entities::PILLAGER, 14.5);
        see(&body, &[&cow, &far_zombie, &pillager]);
        let mut sensor = SENSORS[0].create();

        sensor.do_tick(world, &body);

        assert_eq!(
            nearest_hostile(&body),
            Some(pillager.id()),
            "zombies are feared within 8 blocks, pillagers within 15"
        );
    }

    #[test]
    fn a_hostile_exactly_at_its_distance_counts_and_none_erases_the_memory() {
        init_vanilla_registry();
        let fixture = fresh_test_world("villager_hostiles_sensor_edge");
        let world = &fixture.world;
        let body = villager(&fixture);
        let zombie = spawn(world, &vanilla_entities::ZOMBIE, 8.0);
        see(&body, &[&zombie]);
        let mut sensor = SENSORS[0].create();

        sensor.do_tick(world, &body);
        assert_eq!(nearest_hostile(&body), Some(zombie.id()));

        let cow = spawn(world, &vanilla_entities::COW, 1.0);
        see(&body, &[&cow]);
        sensor.do_tick(world, &body);
        assert_eq!(nearest_hostile(&body), None);
    }
}
