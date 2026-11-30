//! Vanilla `VillagerBabiesSensor`.

use std::sync::Arc;

use steel_registry::vanilla_entities;
use steel_utils::Identifier;

use super::{Sensor, SensorType};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, MemoryKey, NearestVisibleLivingEntities,
};
use crate::world::World;

/// Remembers every visible baby villager (vanilla `VillagerBabiesSensor`, the
/// `VILLAGER_BABIES` sensor).
pub struct VillagerBabiesSensor;

impl VillagerBabiesSensor {
    fn create<E: LivingEntity>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }

    fn get_nearest_villager_babies(body: &dyn LivingEntity) -> LivingEntityList {
        let visible = body
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .unwrap_or_else(NearestVisibleLivingEntities::empty);
        LivingEntityList::new(visible.find_all(body, Self::is_villager_baby))
    }

    fn is_villager_baby(entity: &LivingEntityHandle) -> bool {
        entity.entity_type() == &vanilla_entities::VILLAGER
            && entity.living().is_some_and(LivingEntity::is_baby)
    }
}

impl<E: LivingEntity> Sensor<E> for VillagerBabiesSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::VISIBLE_VILLAGER_BABIES.key()]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &E) {
        body.living_base().brain().set_memory(
            &memory::VISIBLE_VILLAGER_BABIES,
            Self::get_nearest_villager_babies(body),
        );
    }
}

impl<E: LivingEntity> SensorType<E> {
    /// Vanilla `SensorType.VILLAGER_BABIES`.
    #[must_use]
    pub const fn villager_babies() -> Self {
        Self::new(
            Identifier::vanilla_static("villager_babies"),
            VillagerBabiesSensor::create::<E>,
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
        self, LivingEntityHandle, LivingEntityList, MemoryKey, NearestVisibleLivingEntities,
    };
    use crate::entity::ai::brain::sensing::SensorType;
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, Mob as _, SharedEntity, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const BODY_POSITION: DVec3 = DVec3::new(8.5, 64.0, 8.5);

    /// Vanilla's villager registers the visible entities another sensor fills.
    static MEMORIES: [MemoryKey; 1] = [memory::NEAREST_VISIBLE_LIVING_ENTITIES.key()];
    static SENSORS: [SensorType<CowEntity>; 1] = [SensorType::villager_babies()];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::with_memories(&MEMORIES, &SENSORS, Vec::<ActivityData<_>>::new);

    /// An ageable stand-in of `entity_type`: Steel's villager is not used by the brain
    /// port, and only the type and age matter here.
    fn spawn(world: &Arc<World>, entity_type: EntityTypeRef, x: f64, baby: bool) -> SharedEntity {
        let mob = Arc::new(CowEntity::new(
            entity_type,
            next_entity_id(),
            BODY_POSITION + DVec3::new(x, 0.0, 0.0),
            Arc::downgrade(world),
        ));
        mob.set_baby(baby);
        world
            .try_add_entity(Arc::<CowEntity>::clone(&mob))
            .expect("the mob attaches to the loaded chunk");
        mob
    }

    fn handle(entity: &SharedEntity) -> LivingEntityHandle {
        LivingEntityHandle::new(Arc::clone(entity)).expect("test mobs are living")
    }

    #[test]
    fn only_visible_villager_babies_are_remembered() {
        init_vanilla_registry();
        let fixture = fresh_test_world("villager_babies_sensor");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let body = CowEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            BODY_POSITION,
            Arc::downgrade(world),
        );
        PROVIDER.make_brain(body.living_base().brain());
        let calf = spawn(world, &vanilla_entities::COW, 1.0, true);
        let villager_baby = spawn(world, &vanilla_entities::VILLAGER, 2.0, true);
        let villager_adult = spawn(world, &vanilla_entities::VILLAGER, 3.0, false);
        let other_baby = spawn(world, &vanilla_entities::VILLAGER, 4.0, true);
        let brain = body.living_base().brain();
        brain.set_memory(
            &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
            NearestVisibleLivingEntities::new(LivingEntityList::new(
                [&calf, &villager_baby, &villager_adult, &other_baby]
                    .into_iter()
                    .map(handle)
                    .collect(),
            )),
        );
        let mut sensor = SENSORS[0].create();

        sensor.do_tick(world, &body);

        let babies = brain
            .get_memory(&memory::VISIBLE_VILLAGER_BABIES)
            .expect("two villager babies are in sight");
        let ids: Vec<i32> = babies.iter().map(|baby| baby.id()).collect();
        assert_eq!(ids, vec![villager_baby.id(), other_baby.id()]);

        brain.set_memory(
            &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
            NearestVisibleLivingEntities::empty(),
        );
        sensor.do_tick(world, &body);
        assert!(
            !brain.has_memory_value(&memory::VISIBLE_VILLAGER_BABIES),
            "an empty list erases the memory"
        );
    }
}
