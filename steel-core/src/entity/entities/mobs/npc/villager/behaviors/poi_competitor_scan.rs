//! Vanilla `PoiCompetitorScan`.

use steel_registry::poi::PoiTypeRef;
use steel_registry::villager_profession::VillagerProfessionRef;
use steel_registry::{REGISTRY, RegistryExt as _};
use steel_utils::{Downcast as _, GlobalPos};

use super::super::VillagerEntity;
use super::super::ai::VillagerAi;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, present,
};
use crate::entity::ai::brain::memory;

/// Settles who keeps a job site that nearby villagers of the same profession share: the
/// more experienced one (vanilla `PoiCompetitorScan`).
pub struct PoiCompetitorScan;

impl PoiCompetitorScan {
    /// The behavior, which scans whenever a job site is held.
    #[must_use]
    pub fn create() -> impl BehaviorControl<VillagerEntity> {
        BehaviorBuilder::create(
            (
                present(&memory::JOB_SITE),
                present(&memory::NEAREST_LIVING_ENTITIES),
            ),
            |ctx: &BehaviorContext<'_, VillagerEntity>, (job_site, nearest_entities)| {
                let pos = job_site.get();
                let poi_type = ctx
                    .world
                    .poi_storage
                    .lock()
                    .get_type(pos.pos)
                    .and_then(|type_id| REGISTRY.poi_types.by_id(type_id));
                if let Some(poi_type) = poi_type {
                    let _ = nearest_entities
                        .get()
                        .iter()
                        .filter(|entity| !entity.is(ctx.body))
                        .filter_map(|entity| entity.entity().downcast_ref::<VillagerEntity>())
                        .filter(|villager| LivingEntity::is_alive(*villager))
                        .filter(|villager| Self::competes_for_same_jobsite(pos, poi_type, villager))
                        .fold(ctx.body, Self::select_winner);
                }
                true
            },
        )
    }

    /// The more experienced of two villagers; the other forgets its job site. On a tie
    /// `second` wins.
    fn select_winner<'a>(
        first: &'a VillagerEntity,
        second: &'a VillagerEntity,
    ) -> &'a VillagerEntity {
        let (winner, loser) = if first.villager_xp() > second.villager_xp() {
            (first, second)
        } else {
            (second, first)
        };
        loser.living_base().brain().erase_memory(&memory::JOB_SITE);
        winner
    }

    fn competes_for_same_jobsite(
        pos: &GlobalPos,
        poi_type: PoiTypeRef,
        nearby_villager: &VillagerEntity,
    ) -> bool {
        nearby_villager
            .living_base()
            .brain()
            .get_memory(&memory::JOB_SITE)
            .is_some_and(|job_site| *pos == job_site)
            && Self::has_matching_profession(poi_type, nearby_villager.villager_data().profession())
    }

    fn has_matching_profession(poi_type: PoiTypeRef, profession: VillagerProfessionRef) -> bool {
        VillagerAi::held_job_site(profession, poi_type)
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;
    use std::sync::Arc;

    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, on_floor};
    use super::PoiCompetitorScan;
    use crate::entity::ai::brain::memory;

    const JOB_SITE: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

    #[test]
    fn the_more_experienced_villager_keeps_a_shared_job_site() {
        let fixture = Fixture::new("poi_competitor_scan_experience");
        let veteran = fixture.spawn_villager(on_floor(4.5, 8.5));
        let rookie = fixture.spawn_villager(on_floor(6.5, 8.5));
        veteran.villager.set_villager_xp(10);
        rookie.villager.set_villager_xp(5);
        for villager in [&veteran, &rookie] {
            villager
                .brain()
                .set_memory(&memory::JOB_SITE, fixture.here(JOB_SITE));
        }

        let winner = PoiCompetitorScan::select_winner(&rookie.villager, &veteran.villager);

        assert!(ptr::eq(winner, Arc::as_ptr(&veteran.villager)));
        assert!(veteran.brain().has_memory_value(&memory::JOB_SITE));
        assert!(!rookie.brain().has_memory_value(&memory::JOB_SITE));
    }

    #[test]
    fn on_equal_experience_the_scanning_villager_gives_way() {
        let fixture = Fixture::new("poi_competitor_scan_tie");
        let scanning = fixture.spawn_villager(on_floor(4.5, 8.5));
        let nearby = fixture.spawn_villager(on_floor(6.5, 8.5));
        for villager in [&scanning, &nearby] {
            villager
                .brain()
                .set_memory(&memory::JOB_SITE, fixture.here(JOB_SITE));
        }

        let winner = PoiCompetitorScan::select_winner(&scanning.villager, &nearby.villager);

        assert!(ptr::eq(winner, Arc::as_ptr(&nearby.villager)));
        assert!(!scanning.brain().has_memory_value(&memory::JOB_SITE));
        assert!(nearby.brain().has_memory_value(&memory::JOB_SITE));
    }
}
