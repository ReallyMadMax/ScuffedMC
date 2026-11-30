//! Vanilla `UpdateActivityFromSchedule`.

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl};
use crate::entity::LivingEntity;

/// Switches the brain to the activity its schedule names now (vanilla
/// `UpdateActivityFromSchedule`).
pub struct UpdateActivityFromSchedule;

impl UpdateActivityFromSchedule {
    /// Asks the brain to follow its schedule on every run; the brain itself limits how
    /// often the schedule is sampled.
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create((), |ctx: &BehaviorContext<'_, E>, ()| {
            ctx.brain()
                .update_activity_from_schedule(ctx.world, ctx.world.game_time());
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities, vanilla_world_clocks};

    use super::UpdateActivityFromSchedule;
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl};
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::{advance_test_game_time_to, fresh_test_world};
    use crate::world::World;

    const VILLAGER_SCHEDULE: &str = "minecraft:gameplay/villager_activity";
    /// Overworld clock times of day the villager schedule spends resting and meeting.
    const REST_TIME: i64 = 13_000;
    const MEET_TIME: i64 = 10_000;
    /// More than the brain's one-second wait between schedule samples.
    const PAST_SCHEDULE_UPDATE_INTERVAL: i64 = 21;

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![
            ActivityData::create(
                Activity::CORE,
                0,
                vec![Box::new(UpdateActivityFromSchedule::create())],
            ),
            ActivityData::create(Activity::IDLE, 0, Vec::new()),
            ActivityData::create(Activity::REST, 0, Vec::new()),
            ActivityData::create(Activity::MEET, 0, Vec::new()),
        ]
    }

    static PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], activities);

    fn set_time_of_day(world: &World, ticks: i64) {
        assert_eq!(
            world
                .level_data
                .write()
                .world_clocks_mut()
                .set_total_ticks(&vanilla_world_clocks::OVERWORLD, ticks),
            Some(())
        );
    }

    fn run(
        behavior: &mut impl BehaviorControl<CowEntity>,
        world: &Arc<World>,
        cow: &Arc<CowEntity>,
    ) {
        let entity: SharedEntity = Arc::<CowEntity>::clone(cow);
        let ctx = BehaviorContext {
            world,
            body: cow.as_ref(),
            entity: &entity,
            game_time: world.game_time(),
        };
        assert!(behavior.try_start(&ctx), "the behavior always runs");
        behavior.do_stop(&ctx);
    }

    #[test]
    fn the_brain_follows_its_schedule_at_most_once_a_second() {
        init_vanilla_registry();
        let fixture = fresh_test_world("update_activity_from_schedule");
        let world = &fixture.world;
        let cow = Arc::new(CowEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            DVec3::new(8.5, 64.0, 8.5),
            Arc::downgrade(world),
        ));
        PROVIDER.make_brain(cow.living_base().brain());
        let brain = cow.living_base().brain();
        brain.set_schedule(VILLAGER_SCHEDULE);
        let mut behavior = UpdateActivityFromSchedule::create();

        set_time_of_day(world, REST_TIME);
        run(&mut behavior, world, &cow);
        assert!(brain.is_active(Activity::REST));

        set_time_of_day(world, MEET_TIME);
        run(&mut behavior, world, &cow);
        assert!(
            brain.is_active(Activity::REST),
            "the schedule was sampled less than a second ago"
        );

        advance_test_game_time_to(world, world.game_time() + PAST_SCHEDULE_UPDATE_INTERVAL);
        run(&mut behavior, world, &cow);
        assert!(brain.is_active(Activity::MEET));
    }
}
