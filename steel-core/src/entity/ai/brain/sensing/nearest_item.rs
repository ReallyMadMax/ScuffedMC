use std::sync::Arc;

use steel_utils::Downcast as _;

use super::Sensor;
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, ItemEntityHandle, MemoryKey};
use crate::entity::entities::ItemEntity;
use crate::world::World;

/// Vanilla `NearestItemSensor.XZ_RANGE` and `Y_RANGE`: items are looked for this far
/// around the body's box, in blocks.
const XZ_RANGE: f64 = 32.0;
const Y_RANGE: f64 = 16.0;
/// Vanilla `NearestItemSensor.MAX_DISTANCE_TO_WANTED_ITEM`, in blocks.
pub const MAX_DISTANCE_TO_WANTED_ITEM: f64 = 32.0;

/// Remembers the closest visible item the body wants to pick up
/// (vanilla `NearestItemSensor`).
pub struct NearestItemSensor;

impl NearestItemSensor {
    pub(super) fn create<E: Mob>() -> Box<dyn Sensor<E>> {
        Box::new(Self)
    }
}

impl<E: Mob> Sensor<E> for NearestItemSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::NEAREST_VISIBLE_WANTED_ITEM.key()]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        let search_area = body.bounding_box().inflate_xyz(XZ_RANGE, Y_RANGE, XZ_RANGE);
        let mut items = world.get_entities_of_class_matching(&search_area, |entity| {
            entity.downcast_ref::<ItemEntity>().is_some()
        });
        let position = body.position();
        items.sort_by(|left, right| {
            left.distance_to_sqr(position)
                .total_cmp(&right.distance_to_sqr(position))
        });
        let nearest_visible_loved_item = items.into_iter().find(|entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .is_some_and(|item| body.wants_to_pick_up(&item.get_item()))
                && entity.distance_to_sqr(position)
                    < MAX_DISTANCE_TO_WANTED_ITEM * MAX_DISTANCE_TO_WANTED_ITEM
                && body.has_line_of_sight(entity.as_ref())
        });
        body.living_base().brain().set_memory_or_erase(
            &memory::NEAREST_VISIBLE_WANTED_ITEM,
            nearest_visible_loved_item.and_then(ItemEntityHandle::new),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::entity_type::EntityTypeRef;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items};
    use steel_utils::locks::SyncMutex;
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos};

    use super::NearestItemSensor;
    use crate::behavior::init_behaviors;
    use crate::entity::ai::brain::memory;
    use crate::entity::ai::brain::sensing::{Sensor as _, SensorType};
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::ItemEntity;
    use crate::entity::{
        Entity, EntityBase, LivingEntity, LivingEntityBase, Mob, MobBase, init_entities,
        next_entity_id,
    };
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const FLOOR_Y: i32 = 63;
    const MOB_POSITION: DVec3 = DVec3::new(8.5, 64.0, 8.5);

    /// A mob that only wants wheat.
    struct PickyMob {
        base: EntityBase,
        living_base: LivingEntityBase,
        mob_base: MobBase,
        mob_flags: SyncMutex<i8>,
        health: SyncMutex<f32>,
    }

    crate::entity::impl_test_downcast_type!(PickyMob);

    impl Entity for PickyMob {
        fn base(&self) -> &EntityBase {
            &self.base
        }

        fn entity_type(&self) -> EntityTypeRef {
            &vanilla_entities::PIG
        }
    }

    impl LivingEntity for PickyMob {
        fn living_base(&self) -> &LivingEntityBase {
            &self.living_base
        }

        fn get_health(&self) -> f32 {
            *self.health.lock()
        }

        fn set_health(&self, health: f32) {
            *self.health.lock() = health;
        }
    }

    impl Mob for PickyMob {
        fn mob_base(&self) -> &MobBase {
            &self.mob_base
        }

        fn mob_flags(&self) -> i8 {
            *self.mob_flags.lock()
        }

        fn set_mob_flags(&self, flags: i8) {
            *self.mob_flags.lock() = flags;
        }

        fn can_hold_item(&self, item_stack: &ItemStack) -> bool {
            item_stack.is(&vanilla_items::WHEAT)
        }
    }

    static SENSORS: [SensorType<PickyMob>; 1] = [SensorType::nearest_items()];
    static PROVIDER: BrainProvider<PickyMob> =
        BrainProvider::new(&SENSORS, Vec::<ActivityData<_>>::new);

    fn drop_item(world: &Arc<World>, x: f64, item: ItemStack) -> Arc<ItemEntity> {
        let entity = Arc::new(ItemEntity::with_item_and_velocity(
            &vanilla_entities::ITEM,
            next_entity_id(),
            DVec3::new(x, MOB_POSITION.y, MOB_POSITION.z),
            item,
            DVec3::ZERO,
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<ItemEntity>::clone(&entity))
            .expect("the item attaches to the loaded chunk");
        entity
    }

    #[test]
    fn the_closest_visible_item_the_mob_wants_is_remembered() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("nearest_item_sensor_wanted");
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
        let mob = PickyMob {
            base: EntityBase::new(
                next_entity_id(),
                MOB_POSITION,
                vanilla_entities::PIG.dimensions,
                Arc::downgrade(world),
            ),
            living_base: LivingEntityBase::new(&vanilla_entities::PIG),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        };
        PROVIDER.make_brain(mob.living_base().brain());
        let _stick = drop_item(world, 10.5, ItemStack::new(&vanilla_items::STICK));
        let wheat = drop_item(world, 12.5, ItemStack::new(&vanilla_items::WHEAT));
        let _far_wheat = drop_item(world, 14.5, ItemStack::new(&vanilla_items::WHEAT));

        NearestItemSensor.do_tick(world, &mob);

        let remembered = mob
            .living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_WANTED_ITEM)
            .and_then(|item| item.item().map(Entity::id));
        assert_eq!(remembered, Some(wheat.id()), "the stick is not wanted");
    }
}
