//! Vanilla `VillagerMakeLove`.

use std::sync::Arc;

use steel_registry::{REGISTRY, RegistryExt as _, vanilla_entities, vanilla_poi_types};
use steel_utils::entity_events::EntityStatus;
use steel_utils::{BlockPos, Downcast as _, GlobalPos};

use super::super::VillagerEntity;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::{
    AgeableMob as _, Entity as _, LivingEntity as _, PathfinderMob as _, SharedEntity,
};
use crate::poi::OccupationStatus;
use crate::world::World;

/// Vanilla's time limit, in ticks.
const DURATION: i32 = 350;
/// Vanilla `lockGazeAndWalkToEachOther` arguments.
const SPEED_MODIFIER: f32 = 0.5;
const CLOSE_ENOUGH_DISTANCE: i32 = 2;
/// Vanilla `start`: the baby comes `275 + nextInt(50)` ticks after starting.
const MIN_BIRTH_DELAY: i64 = 275;
const BIRTH_DELAY_SPREAD: i64 = 50;
/// Vanilla `tick`: the couple only courts within this squared distance, in blocks.
const COURTING_DISTANCE_SQR: f64 = 5.0;
/// Vanilla `tick`: one tick in this many shows hearts.
const HEARTS_CHANCE: i32 = 35;
/// Vanilla `takeVacantBed`: how far, in blocks, a bed for the baby is searched for.
const BED_SEARCH_RADIUS: i32 = 48;
/// Vanilla `breed`: the parents' age afterwards, in ticks until they may breed again.
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;

/// Two well-fed villagers walk together and have a baby, which gets a free bed nearby
/// (vanilla `VillagerMakeLove`).
pub struct VillagerMakeLove {
    birth_timestamp: i64,
}

impl VillagerMakeLove {
    /// The behavior, which gives up after [`DURATION`] ticks.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::BREED_TARGET.key(), MemoryStatus::ValuePresent),
                (
                    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
                    MemoryStatus::ValuePresent,
                ),
            ],
            DURATION,
            Self { birth_timestamp: 0 },
        )
    }

    /// The remembered partner, as a villager.
    fn breed_target(body: &VillagerEntity) -> Option<SharedEntity> {
        let target = body
            .living_base()
            .brain()
            .get_memory(&memory::BREED_TARGET)?;
        let target = Arc::clone(target.entity());
        target
            .downcast_ref::<VillagerEntity>()
            .is_some()
            .then_some(target)
    }

    fn is_breeding_possible(body: &VillagerEntity) -> bool {
        let Some(target) = Self::breed_target(body) else {
            return false;
        };
        BehaviorUtils::target_is_valid(body, &memory::BREED_TARGET, &vanilla_entities::VILLAGER)
            && body.villager_can_breed()
            && target
                .downcast_ref::<VillagerEntity>()
                .is_some_and(VillagerEntity::villager_can_breed)
    }

    fn try_to_give_birth(world: &Arc<World>, body: &VillagerEntity, target: &VillagerEntity) {
        let Some(child_bed) = Self::take_vacant_bed(world, body) else {
            target.broadcast_entity_event(EntityStatus::VillagerAngry);
            body.broadcast_entity_event(EntityStatus::VillagerAngry);
            return;
        };
        match Self::breed(world, body, target) {
            Some(child) => Self::give_bed_to_child(world, &child, child_bed),
            // Vanilla's `debugSynchronizers().updatePoi` only feeds debug renderers.
            None => {
                let _ = world.poi_storage.lock().release_ticket(child_bed);
            }
        }
    }

    /// Vanilla `PoiManager.take` of the first free home within reach.
    fn take_vacant_bed(world: &World, body: &VillagerEntity) -> Option<BlockPos> {
        let is_home = |type_id: usize| {
            REGISTRY
                .poi_types
                .by_id(type_id)
                .is_some_and(|poi_type| poi_type.key == vanilla_poi_types::HOME.key)
        };
        // Collected first: pathfinding must not run under the POI storage lock.
        let candidates = world.poi_storage.lock().get_in_range(
            &is_home,
            body.block_position(),
            BED_SEARCH_RADIUS,
            OccupationStatus::Free,
        );
        let (bed, _) = candidates
            .into_iter()
            .find(|&(pos, type_id)| Self::can_reach(body, pos, type_id))?;
        world.poi_storage.lock().reserve_ticket(bed).then_some(bed)
    }

    fn can_reach(body: &VillagerEntity, poi_pos: BlockPos, poi_type_id: usize) -> bool {
        let Some(poi_type) = REGISTRY.poi_types.by_id(poi_type_id) else {
            return false;
        };
        body.create_path_to(poi_pos, poi_type.search_distance as i32)
            .is_some_and(|path| path.can_reach())
    }

    fn breed(
        world: &Arc<World>,
        source: &VillagerEntity,
        target: &VillagerEntity,
    ) -> Option<Arc<VillagerEntity>> {
        let child = source.breed_offspring(world, target);
        source.set_age(PARENT_AGE_AFTER_BREEDING);
        target.set_age(PARENT_AGE_AFTER_BREEDING);
        child.set_age(child.get_baby_start_age());
        child.snap_to(source.position(), 0.0, 0.0);
        let child_entity: SharedEntity = Arc::<VillagerEntity>::clone(&child);
        if let Err(error) = world.try_add_entity(child_entity) {
            log::error!(
                "failed to add the baby of villager {}: {error}",
                source.id()
            );
            // Vanilla's add cannot fail; a baby that never joined the world needs no bed.
            return None;
        }
        child.broadcast_entity_event(EntityStatus::LoveHearts);
        Some(child)
    }

    fn give_bed_to_child(world: &World, child: &VillagerEntity, bed_pos: BlockPos) {
        child
            .living_base()
            .brain()
            .set_memory(&memory::HOME, GlobalPos::new(world.key.clone(), bed_pos));
    }
}

impl BehaviorHooks<VillagerEntity> for VillagerMakeLove {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        Self::is_breeding_possible(ctx.body)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        ctx.game_time <= self.birth_timestamp && Self::is_breeding_possible(ctx.body)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(breed_target) = ctx.brain().get_memory(&memory::BREED_TARGET) else {
            return;
        };
        BehaviorUtils::lock_gaze_and_walk_to_each_other(
            ctx.entity,
            breed_target.entity(),
            SPEED_MODIFIER,
            CLOSE_ENOUGH_DISTANCE,
        );
        breed_target.broadcast_entity_event(EntityStatus::InLoveHearts);
        ctx.body.broadcast_entity_event(EntityStatus::InLoveHearts);
        let duration = MIN_BIRTH_DELAY + rand::random_range(0..BIRTH_DELAY_SPREAD);
        self.birth_timestamp = ctx.game_time + duration;
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(target_entity) = Self::breed_target(ctx.body) else {
            return;
        };
        let Some(target) = target_entity.downcast_ref::<VillagerEntity>() else {
            return;
        };
        if ctx.body.distance_to_sqr(target.position()) > COURTING_DISTANCE_SQR {
            return;
        }
        BehaviorUtils::lock_gaze_and_walk_to_each_other(
            ctx.entity,
            &target_entity,
            SPEED_MODIFIER,
            CLOSE_ENOUGH_DISTANCE,
        );
        if ctx.game_time >= self.birth_timestamp {
            ctx.body.eat_and_digest_food();
            target.eat_and_digest_food();
            Self::try_to_give_birth(ctx.world, ctx.body, target);
        } else if rand::random_range(0..HEARTS_CHANCE) == 0 {
            target.broadcast_entity_event(EntityStatus::LoveHearts);
            ctx.body.broadcast_entity_event(EntityStatus::LoveHearts);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        ctx.brain().erase_memory(&memory::BREED_TARGET);
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{vanilla_entities, vanilla_items, vanilla_poi_types};
    use steel_utils::{BlockPos, Downcast as _};

    use super::super::super::VillagerEntity;
    use super::super::test_fixture::{FLOOR_Y, Fixture, TestVillager, on_floor};
    use super::VillagerMakeLove;
    use crate::entity::ai::brain::behavior::{BehaviorControl as _, BehaviorStatus};
    use crate::entity::ai::brain::memory;
    use crate::entity::{AgeableMob, LivingEntity, SharedEntity};

    /// Three loaves are twelve food points, just enough to breed.
    const BREAD_TO_BREED: i32 = 3;
    const BED: BlockPos = BlockPos::new(11, FLOOR_Y + 1, 8);
    /// Vanilla breeds 275 to 324 ticks after starting; the behavior runs at most 350.
    const BEHAVIOR_TICKS: i32 = 351;

    struct Couple {
        fixture: Fixture,
        body: TestVillager,
        partner: TestVillager,
    }

    fn couple(key: &'static str) -> Couple {
        couple_fed(key, BREAD_TO_BREED)
    }

    fn couple_fed(key: &'static str, partner_bread: i32) -> Couple {
        let fixture = Fixture::new(key);
        let body = fixture.spawn_villager(on_floor(4.5, 8.5));
        let partner = fixture.spawn_villager(on_floor(5.5, 8.5));
        body.give(ItemStack::with_count(&vanilla_items::BREAD, BREAD_TO_BREED));
        partner.give(ItemStack::with_count(&vanilla_items::BREAD, partner_bread));
        body.brain()
            .set_memory(&memory::BREED_TARGET, partner.handle());
        partner
            .brain()
            .set_memory(&memory::BREED_TARGET, body.handle());
        body.sees(&[&partner.entity]);
        Couple {
            fixture,
            body,
            partner,
        }
    }

    impl Couple {
        /// Runs the behavior from start to stop.
        fn make_love(&self) {
            let mut behavior = VillagerMakeLove::new();
            assert!(self.fixture.try_start(&self.body, &mut behavior));
            for _ in 0..BEHAVIOR_TICKS {
                self.fixture.tick(&self.body, &mut behavior);
                if behavior.status() == BehaviorStatus::Stopped {
                    return;
                }
            }
            panic!("the behavior never stopped");
        }

        fn babies(&self) -> Vec<SharedEntity> {
            self.fixture
                .entities_of(&vanilla_entities::VILLAGER)
                .into_iter()
                .filter(|villager| {
                    villager
                        .downcast_ref::<VillagerEntity>()
                        .is_some_and(AgeableMob::is_baby)
                })
                .collect()
        }
    }

    #[test]
    fn a_well_fed_couple_with_a_free_bed_has_a_baby_that_owns_the_bed() {
        let couple = couple("villager_make_love_bed");
        couple.fixture.add_poi(BED, &vanilla_poi_types::HOME);

        couple.make_love();

        let babies = couple.babies();
        assert_eq!(babies.len(), 1);
        let baby = babies[0]
            .downcast_ref::<VillagerEntity>()
            .expect("babies are villagers");
        assert_eq!(baby.get_age(), baby.get_baby_start_age());
        assert_eq!(
            LivingEntity::living_base(baby)
                .brain()
                .get_memory(&memory::HOME),
            Some(couple.fixture.here(BED))
        );
        assert!(couple.fixture.world().poi_storage.lock().is_occupied(BED));
        for parent in [&couple.body, &couple.partner] {
            assert_eq!(parent.villager.get_age(), 6000);
            assert_eq!(
                parent.count(&vanilla_items::BREAD),
                0,
                "the bread was eaten"
            );
            assert_eq!(parent.villager.food_level(), 0, "and digested");
        }
        assert!(!couple.body.brain().has_memory_value(&memory::BREED_TARGET));
    }

    #[test]
    fn without_a_free_bed_the_food_is_eaten_but_no_baby_comes() {
        let couple = couple("villager_make_love_no_bed");

        couple.make_love();

        assert!(couple.babies().is_empty());
        for parent in [&couple.body, &couple.partner] {
            assert_eq!(parent.villager.get_age(), 0);
            assert_eq!(parent.count(&vanilla_items::BREAD), 0);
        }
        assert!(!couple.body.brain().has_memory_value(&memory::BREED_TARGET));
    }

    #[test]
    fn a_hungry_partner_cannot_breed() {
        let couple = couple_fed("villager_make_love_hungry", BREAD_TO_BREED - 1);

        assert!(
            !couple
                .fixture
                .try_start(&couple.body, &mut VillagerMakeLove::new())
        );
    }
}
