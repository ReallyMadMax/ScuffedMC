//! Vanilla `AssignProfessionFromJobSite`.

use steel_registry::{REGISTRY, RegistryExt as _, vanilla_villager_professions};
use steel_utils::entity_events::EntityStatus;

use super::super::VillagerEntity;
use super::super::ai::VillagerAi;
use crate::entity::Entity as _;
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered,
};
use crate::entity::ai::brain::memory;

/// Vanilla `closerToCenterThan(body.position(), 2.0)`: the villager takes the job site
/// from closer than this, in blocks.
const ASSIGN_DISTANCE: f64 = 2.0;

/// Takes the potential job site once next to it, and a jobless villager the first
/// profession that works there (vanilla `AssignProfessionFromJobSite`).
pub struct AssignProfessionFromJobSite;

impl AssignProfessionFromJobSite {
    /// The behavior.
    #[must_use]
    pub fn create() -> impl BehaviorControl<VillagerEntity> {
        BehaviorBuilder::create(
            (
                present(&memory::POTENTIAL_JOB_SITE),
                registered(&memory::JOB_SITE),
            ),
            |ctx: &BehaviorContext<'_, VillagerEntity>, (potential_job_site, job_site)| {
                let pos = potential_job_site.get().clone();
                let body = ctx.body;
                if !pos
                    .pos
                    .closer_to_center_than(body.position(), ASSIGN_DISTANCE)
                {
                    return false;
                }

                let brain = ctx.brain();
                potential_job_site.erase(brain);
                job_site.set(brain, pos.clone());
                body.broadcast_entity_event(EntityStatus::VillagerHappy);
                if body.villager_data().profession().key != vanilla_villager_professions::NONE.key {
                    return true;
                }

                // TODO(world lookup): vanilla reads the job site's POI type in that
                // dimension's level; Steel worlds cannot reach each other yet.
                if pos.dimension != ctx.world.key {
                    return true;
                }
                let poi_type = ctx
                    .world
                    .poi_storage
                    .lock()
                    .get_type(pos.pos)
                    .and_then(|type_id| REGISTRY.poi_types.by_id(type_id));
                let profession = poi_type.and_then(|poi_type| {
                    REGISTRY
                        .villager_professions
                        .iter()
                        .map(|(_, profession)| profession)
                        .find(|profession| VillagerAi::held_job_site(profession, poi_type))
                });
                if let Some(profession) = profession {
                    body.set_villager_data(body.villager_data().with_profession(profession));
                    body.refresh_brain(ctx.world);
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_villager_professions;
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, on_floor};
    use super::AssignProfessionFromJobSite;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::memory;

    const LECTERN: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

    #[test]
    fn the_potential_job_site_becomes_the_job_site_within_two_blocks() {
        let fixture = Fixture::new("assign_profession_reach");
        let villager = fixture.spawn_villager(on_floor(5.5, 8.5));
        villager
            .brain()
            .set_memory(&memory::POTENTIAL_JOB_SITE, fixture.here(LECTERN));
        let mut behavior = AssignProfessionFromJobSite::create();
        assert!(
            !fixture.try_start(&villager, &mut behavior),
            "three blocks away"
        );

        assert!(
            villager
                .villager
                .try_set_position(on_floor(7.5, 8.5))
                .is_ok()
        );
        assert!(fixture.try_start(&villager, &mut behavior));

        assert!(
            !villager
                .brain()
                .has_memory_value(&memory::POTENTIAL_JOB_SITE)
        );
        assert_eq!(
            villager.brain().get_memory(&memory::JOB_SITE),
            Some(fixture.here(LECTERN))
        );
    }

    #[test]
    fn an_employed_villager_keeps_its_profession() {
        let fixture = Fixture::new("assign_profession_employed");
        let villager = fixture.spawn_villager(on_floor(8.5, 8.5));
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::LIBRARIAN));
        villager
            .brain()
            .set_memory(&memory::POTENTIAL_JOB_SITE, fixture.here(LECTERN));

        assert!(fixture.try_start(&villager, &mut AssignProfessionFromJobSite::create()));

        assert_eq!(
            villager.villager.villager_data().profession().key,
            vanilla_villager_professions::LIBRARIAN.key
        );
        assert!(villager.brain().has_memory_value(&memory::JOB_SITE));
    }
}
