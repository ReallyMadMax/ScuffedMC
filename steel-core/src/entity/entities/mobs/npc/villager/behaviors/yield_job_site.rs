//! Vanilla `YieldJobSite`.

use steel_registry::poi::PoiTypeRef;
use steel_registry::{REGISTRY, RegistryExt as _, vanilla_villager_professions};
use steel_utils::{BlockPos, Downcast as _, GlobalPos};

use super::super::VillagerEntity;
use super::super::ai::VillagerAi;
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, BlockPosTracker, absent,
    present, registered,
};
use crate::entity::ai::brain::memory;
use crate::entity::{AgeableMob, LivingEntity, PathfinderMob as _};

/// Vanilla `setWalkAndLookTargetMemories`' close-enough distance, in blocks.
const CLOSE_ENOUGH_DISTANCE: i32 = 1;

/// A jobless villager hands its potential job site to a nearby villager whose
/// profession works there (vanilla `YieldJobSite`).
pub struct YieldJobSite;

impl YieldJobSite {
    /// The behavior; the receiving villager walks over at `speed_modifier`.
    #[must_use]
    pub fn create(speed_modifier: f32) -> impl BehaviorControl<VillagerEntity> {
        BehaviorBuilder::create(
            (
                present(&memory::POTENTIAL_JOB_SITE),
                absent(&memory::JOB_SITE),
                present(&memory::NEAREST_LIVING_ENTITIES),
                registered(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, VillagerEntity>,
                  (potential_job, _job_site, nearest_entities, walk_target, look_target)| {
                let body = ctx.body;
                if AgeableMob::is_baby(body) {
                    return false;
                }
                if body.villager_data().profession().key != vanilla_villager_professions::NONE.key {
                    return false;
                }

                let poi_pos = potential_job.get().pos;
                let Some(poi_type) = ctx
                    .world
                    .poi_storage
                    .lock()
                    .get_type(poi_pos)
                    .and_then(|type_id| REGISTRY.poi_types.by_id(type_id))
                else {
                    return true;
                };

                let Some(nearby_villager) = nearest_entities
                    .get()
                    .iter()
                    .filter(|entity| !entity.is(body))
                    .filter_map(|entity| entity.entity().downcast_ref::<VillagerEntity>())
                    .filter(|villager| LivingEntity::is_alive(*villager))
                    .find(|villager| Self::nearby_wants_jobsite(poi_type, villager, poi_pos))
                else {
                    return true;
                };

                let brain = ctx.brain();
                walk_target.erase(brain);
                look_target.erase(brain);
                potential_job.erase(brain);
                let nearby_brain = nearby_villager.living_base().brain();
                if !nearby_brain.has_memory_value(&memory::JOB_SITE) {
                    BehaviorUtils::set_walk_and_look_target_memories(
                        nearby_villager,
                        BlockPosTracker::new(poi_pos).into(),
                        speed_modifier,
                        CLOSE_ENOUGH_DISTANCE,
                    );
                    nearby_brain.set_memory(
                        &memory::POTENTIAL_JOB_SITE,
                        GlobalPos::new(ctx.world.key.clone(), poi_pos),
                    );
                    // Vanilla's `debugSynchronizers().updatePoi` only feeds debug renderers.
                }
                true
            },
        )
    }

    fn nearby_wants_jobsite(
        poi_type: PoiTypeRef,
        nearby_villager: &VillagerEntity,
        poi_pos: BlockPos,
    ) -> bool {
        let brain = nearby_villager.living_base().brain();
        if brain.has_memory_value(&memory::POTENTIAL_JOB_SITE) {
            return false;
        }
        let nearby_profession = nearby_villager.villager_data().profession();
        if !VillagerAi::held_job_site(nearby_profession, poi_type) {
            return false;
        }
        match brain.get_memory(&memory::JOB_SITE) {
            None => Self::can_reach_pos(nearby_villager, poi_pos, poi_type),
            Some(job_site) => job_site.pos == poi_pos,
        }
    }

    fn can_reach_pos(
        nearby_villager: &VillagerEntity,
        poi_pos: BlockPos,
        poi_type: PoiTypeRef,
    ) -> bool {
        nearby_villager
            .create_path_to(poi_pos, poi_type.search_distance as i32)
            .is_some_and(|path| path.can_reach())
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{vanilla_poi_types, vanilla_villager_professions};
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, on_floor};
    use super::YieldJobSite;
    use crate::entity::AgeableMob as _;
    use crate::entity::ai::brain::memory;

    const SPEED_MODIFIER: f32 = 0.5;
    const LECTERN: BlockPos = BlockPos::new(10, FLOOR_Y + 1, 8);

    #[test]
    fn only_jobless_adults_hand_on_a_potential_job_site() {
        let fixture = Fixture::new("yield_job_site_jobless");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let nearby = fixture.spawn_villager(on_floor(6.5, 8.5));
        let mut behavior = YieldJobSite::create(SPEED_MODIFIER);
        let prepare = || {
            villager
                .brain()
                .set_memory(&memory::POTENTIAL_JOB_SITE, fixture.here(LECTERN));
            villager.senses(&[&nearby.entity]);
        };

        villager
            .villager
            .set_age(villager.villager.get_baby_start_age());
        prepare();
        assert!(!fixture.try_start(&villager, &mut behavior), "a baby");

        villager.villager.set_age(0);
        prepare();
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::FARMER));
        assert!(!fixture.try_start(&villager, &mut behavior), "employed");

        villager.villager.set_villager_data(data);
        assert!(fixture.try_start(&villager, &mut behavior));
    }

    #[test]
    fn a_job_site_nobody_nearby_can_hold_is_kept() {
        let fixture = Fixture::new("yield_job_site_kept");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let nearby = fixture.spawn_villager(on_floor(6.5, 8.5));
        fixture.add_poi(LECTERN, &vanilla_poi_types::LIBRARIAN);
        villager
            .brain()
            .set_memory(&memory::POTENTIAL_JOB_SITE, fixture.here(LECTERN));
        villager.senses(&[&nearby.entity]);

        assert!(fixture.try_start(&villager, &mut YieldJobSite::create(SPEED_MODIFIER)));

        assert_eq!(
            villager.brain().get_memory(&memory::POTENTIAL_JOB_SITE),
            Some(fixture.here(LECTERN))
        );
        assert!(!nearby.brain().has_memory_value(&memory::POTENTIAL_JOB_SITE));
    }
}
