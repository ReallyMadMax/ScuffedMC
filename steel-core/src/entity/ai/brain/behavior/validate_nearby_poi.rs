//! Vanilla `ValidateNearbyPoi`.

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::poi::PoiTypeRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{REGISTRY, RegistryExt as _, vanilla_entities};
use steel_utils::{BlockPos, GlobalPos, WorldAabb};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::MemoryModuleType;
use crate::world::World;

/// Vanilla `MAX_DISTANCE`: how close, in blocks, a remembered POI must be to be checked.
const MAX_DISTANCE: f64 = 16.0;

/// Forgets a nearby remembered POI that is gone, or a bed someone else sleeps in
/// (vanilla `ValidateNearbyPoi`).
///
/// Like [`AcquirePoi`](super::AcquirePoi), the POI type predicate also receives the body.
pub struct ValidateNearbyPoi;

impl ValidateNearbyPoi {
    /// Checks the POI `memory_type` remembers whenever it is within 16 blocks, forgetting
    /// it unless `poi_type` still accepts the POI there.
    pub fn create<E: LivingEntity>(
        poi_type: impl Fn(&E, PoiTypeRef) -> bool + Send + Sync,
        memory_type: &'static MemoryModuleType<GlobalPos>,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (present(memory_type),),
            move |ctx: &BehaviorContext<'_, E>, (memory,)| {
                let global_pos = memory.get();
                let pos = global_pos.pos;
                if ctx.world.key != global_pos.dimension
                    || !pos.closer_to_center_than(ctx.body.position(), MAX_DISTANCE)
                {
                    return false;
                }

                // Vanilla looks the POI's level up by dimension, which is this level.
                let poi_level = ctx.world;
                let exists = poi_level
                    .poi_storage
                    .lock()
                    .get_type(pos)
                    .and_then(|type_id| REGISTRY.poi_types.by_id(type_id))
                    .is_some_and(|poi| poi_type(ctx.body, poi));
                if !exists {
                    memory.erase(ctx.brain());
                } else if Self::bed_is_occupied(poi_level, pos, ctx.body) {
                    memory.erase(ctx.brain());
                    if !Self::bed_is_occupied_by_villager(poi_level, pos) {
                        let _ = poi_level.poi_storage.lock().release_ticket(pos);
                        // Vanilla's `debugSynchronizers().updatePoi` only feeds debug
                        // renderers.
                    }
                }
                true
            },
        )
    }

    /// Whether `poi_pos` is a villager bed someone sleeps in while `body` is awake.
    fn bed_is_occupied(poi_level: &World, poi_pos: BlockPos, body: &impl LivingEntity) -> bool {
        let block_state = poi_level.get_block_state(poi_pos);
        block_state
            .get_block()
            .has_tag(&BlockTag::VILLAGERS_CAN_SLEEP_ON_BED)
            && block_state.try_get_value(&BlockStateProperties::OCCUPIED) == Some(true)
            && !body.is_sleeping()
    }

    /// Whether a villager sleeps in the bed at `poi_pos`.
    ///
    /// Vanilla gathers entities of class `Villager`; Steel matches the villager entity
    /// type, which only that class has.
    fn bed_is_occupied_by_villager(poi_level: &World, poi_pos: BlockPos) -> bool {
        let min = DVec3::new(
            f64::from(poi_pos.x()),
            f64::from(poi_pos.y()),
            f64::from(poi_pos.z()),
        );
        let bed = WorldAabb::from_min_max(min, min + DVec3::ONE);
        !poi_level
            .get_entities_of_class_matching(&bed, |entity| {
                entity.entity_type() == &vanilla_entities::VILLAGER
                    && entity
                        .as_living_entity()
                        .is_some_and(LivingEntity::is_sleeping)
            })
            .is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::{BedPart, BlockStateProperties};
    use steel_registry::poi::PoiTypeRef;
    use steel_registry::{RegistryEntry as _, vanilla_blocks, vanilla_entities, vanilla_poi_types};
    use steel_utils::{BlockPos, GlobalPos, Identifier};

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::ValidateNearbyPoi;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;
    use crate::entity::{LivingEntity as _, next_entity_id};

    static MEMORIES: [MemoryKey; 1] = [memory::HOME.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const BED_HEAD: BlockPos = BlockPos::new(6, FLOOR_Y + 1, 8);

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5))
    }

    fn is_home(_body: &GoatEntity, poi_type: PoiTypeRef) -> bool {
        poi_type == &vanilla_poi_types::HOME
    }

    /// Places a bed head, which registers its home POI.
    fn place_bed(fixture: &Fixture, occupied: bool) {
        let head = vanilla_blocks::WHITE_BED
            .default_state()
            .set_value(&BlockStateProperties::BED_PART, BedPart::Head)
            .set_value(&BlockStateProperties::OCCUPIED, occupied);
        fixture.set_block(BED_HEAD, head);
        assert_eq!(
            fixture.world().poi_storage.lock().get_type(BED_HEAD),
            Some(vanilla_poi_types::HOME.id())
        );
    }

    /// Claims the bed as the body's home.
    fn claim_bed(fixture: &Fixture) {
        assert!(fixture.world().poi_storage.lock().reserve_ticket(BED_HEAD));
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(BED_HEAD));
    }

    fn validate(fixture: &Fixture) -> bool {
        fixture.try_start(&mut ValidateNearbyPoi::create(is_home, &memory::HOME))
    }

    #[test]
    fn a_poi_that_is_still_there_is_kept() {
        let fixture = fixture("validate_poi_kept");
        place_bed(&fixture, false);
        claim_bed(&fixture);

        assert!(validate(&fixture));

        assert_eq!(
            fixture.brain().get_memory(&memory::HOME),
            Some(fixture.here(BED_HEAD))
        );
    }

    #[test]
    fn a_poi_that_is_gone_or_of_another_type_is_forgotten() {
        let fixture = fixture("validate_poi_gone");
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(BED_HEAD));
        assert!(validate(&fixture));
        assert!(!fixture.brain().has_memory_value(&memory::HOME));

        fixture.add_poi(BED_HEAD, &vanilla_poi_types::MEETING);
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(BED_HEAD));
        assert!(validate(&fixture));
        assert!(!fixture.brain().has_memory_value(&memory::HOME));
    }

    #[test]
    fn only_pois_within_sixteen_blocks_of_this_dimension_are_checked() {
        let fixture = fixture("validate_poi_range");
        // Sixteen blocks from the goat's feet, a little more from the block's center.
        let far = BlockPos::new(18, FLOOR_Y + 1, 8);
        fixture.brain().set_memory(&memory::HOME, fixture.here(far));
        assert!(!validate(&fixture));
        assert_eq!(
            fixture.brain().get_memory(&memory::HOME),
            Some(fixture.here(far))
        );

        let elsewhere = GlobalPos::new(Identifier::vanilla_static("the_nether"), BED_HEAD);
        fixture.brain().set_memory(&memory::HOME, elsewhere.clone());
        assert!(!validate(&fixture));
        assert_eq!(fixture.brain().get_memory(&memory::HOME), Some(elsewhere));
    }

    #[test]
    fn a_bed_someone_else_occupies_is_forgotten_and_released() {
        let fixture = fixture("validate_poi_bed_taken");
        place_bed(&fixture, true);
        claim_bed(&fixture);

        assert!(validate(&fixture));

        assert!(!fixture.brain().has_memory_value(&memory::HOME));
        assert!(
            !fixture.world().poi_storage.lock().is_occupied(BED_HEAD),
            "the bed's ticket is free again"
        );
    }

    #[test]
    fn an_occupied_bed_the_body_sleeps_in_is_kept() {
        let fixture = fixture("validate_poi_bed_own");
        place_bed(&fixture, true);
        claim_bed(&fixture);
        fixture.goat.set_sleeping_pos(BED_HEAD);

        assert!(validate(&fixture));

        assert!(fixture.brain().has_memory_value(&memory::HOME));
    }

    #[test]
    fn a_bed_a_villager_sleeps_in_is_forgotten_but_keeps_its_ticket() {
        let fixture = fixture("validate_poi_bed_villager");
        place_bed(&fixture, true);
        claim_bed(&fixture);
        // Steel has no villager entity yet; a goat body of the villager type stands in.
        let sleeper = Arc::new(GoatEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            BED_HEAD.get_bottom_center(),
            Arc::downgrade(fixture.world()),
        ));
        sleeper.set_sleeping_pos(BED_HEAD);
        fixture
            .world()
            .try_add_entity(Arc::<GoatEntity>::clone(&sleeper))
            .expect("the sleeper attaches to the loaded chunk");

        assert!(validate(&fixture));

        assert!(!fixture.brain().has_memory_value(&memory::HOME));
        assert!(fixture.world().poi_storage.lock().is_occupied(BED_HEAD));
    }
}
