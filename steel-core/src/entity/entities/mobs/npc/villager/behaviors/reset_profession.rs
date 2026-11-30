//! Vanilla `ResetProfession`.

use steel_registry::vanilla_villager_professions;

use super::super::{MIN_VILLAGER_LEVEL, VillagerEntity};
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, absent,
};
use crate::entity::ai::brain::memory;

/// Takes the profession of a villager that lost its job site before ever trading
/// (vanilla `ResetProfession`).
pub struct ResetProfession;

impl ResetProfession {
    /// The behavior.
    #[must_use]
    pub fn create() -> impl BehaviorControl<VillagerEntity> {
        BehaviorBuilder::create(
            (absent(&memory::JOB_SITE),),
            |ctx: &BehaviorContext<'_, VillagerEntity>, (_job_site,)| {
                let body = ctx.body;
                let body_data = body.villager_data();
                let profession = &body_data.profession().key;
                let can_be_fired = *profession != vanilla_villager_professions::NONE.key
                    && *profession != vanilla_villager_professions::NITWIT.key;
                if !can_be_fired
                    || body.villager_xp() != 0
                    || body_data.level() > MIN_VILLAGER_LEVEL
                {
                    return false;
                }
                body.set_villager_data(
                    body_data.with_profession(&vanilla_villager_professions::NONE),
                );
                body.refresh_brain(ctx.world);
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_villager_professions;
    use steel_registry::villager_profession::VillagerProfessionRef;
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, TestVillager, on_floor};
    use super::ResetProfession;
    use crate::entity::ai::brain::memory;

    fn employ(villager: &TestVillager, profession: VillagerProfessionRef, level: i32, xp: i32) {
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(profession).with_level(level));
        villager.villager.set_villager_xp(xp);
    }

    fn profession(villager: &TestVillager) -> &'static steel_utils::Identifier {
        &villager.villager.villager_data().profession().key
    }

    #[test]
    fn a_new_hire_without_a_job_site_is_fired() {
        let fixture = Fixture::new("reset_profession_fired");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        employ(&villager, &vanilla_villager_professions::FARMER, 1, 0);

        assert!(fixture.try_start(&villager, &mut ResetProfession::create()));

        assert_eq!(
            profession(&villager),
            &vanilla_villager_professions::NONE.key
        );
    }

    #[test]
    fn experience_a_job_site_and_nitwits_keep_the_profession() {
        let fixture = Fixture::new("reset_profession_kept");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let mut behavior = ResetProfession::create();
        let cases = [
            (&vanilla_villager_professions::FARMER, 1, 1, "has traded"),
            (
                &vanilla_villager_professions::FARMER,
                2,
                0,
                "has leveled up",
            ),
            (
                &vanilla_villager_professions::NITWIT,
                1,
                0,
                "cannot be fired",
            ),
            (&vanilla_villager_professions::NONE, 1, 0, "has no job"),
        ];
        for (job, level, xp, reason) in cases {
            employ(&villager, job, level, xp);
            assert!(!fixture.try_start(&villager, &mut behavior), "{reason}");
            assert_eq!(profession(&villager), &job.key, "{reason}");
        }

        employ(&villager, &vanilla_villager_professions::FARMER, 1, 0);
        villager.brain().set_memory(
            &memory::JOB_SITE,
            fixture.here(BlockPos::new(8, FLOOR_Y + 1, 8)),
        );
        assert!(
            !fixture.try_start(&villager, &mut behavior),
            "holds a job site"
        );
    }
}
