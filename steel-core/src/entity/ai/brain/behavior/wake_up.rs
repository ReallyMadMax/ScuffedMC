//! Vanilla `WakeUp`.

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::Activity;

/// Gets a sleeping body out of bed once it stops resting (vanilla `WakeUp`).
pub struct WakeUp;

impl WakeUp {
    /// Wakes the body whenever it sleeps outside the rest activity.
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create((), |ctx: &BehaviorContext<'_, E>, ()| {
            if ctx.brain().is_active(Activity::REST) || !ctx.body.is_sleeping() {
                return false;
            }
            ctx.body.stop_sleeping();
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::BlockPos;

    use super::WakeUp;
    use crate::behavior::init_behaviors;
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl};
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::fresh_test_world;

    const BED: BlockPos = BlockPos::new(8, 64, 8);

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![
            ActivityData::create(Activity::CORE, 0, vec![Box::new(WakeUp::create())]),
            ActivityData::create(Activity::IDLE, 0, Vec::new()),
            ActivityData::create(Activity::REST, 0, Vec::new()),
        ]
    }

    static PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], activities);

    #[test]
    fn a_sleeper_wakes_up_once_it_stops_resting() {
        init_vanilla_registry();
        // Waking up updates the bed's block state, which needs block behaviors.
        init_behaviors();
        let fixture = fresh_test_world("wake_up");
        let world = &fixture.world;
        let body = Arc::new(CowEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            DVec3::new(8.5, 64.0, 8.5),
            Arc::downgrade(world),
        ));
        PROVIDER.make_brain(body.living_base().brain());
        let brain = body.living_base().brain();
        let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
        let ctx = BehaviorContext {
            world,
            body: body.as_ref(),
            entity: &entity,
            game_time: world.game_time(),
        };
        let mut behavior = WakeUp::create();

        assert!(!behavior.try_start(&ctx), "an awake body has nothing to do");

        body.set_sleeping_pos(BED);
        brain.set_active_activity_if_possible(Activity::REST);
        assert!(!behavior.try_start(&ctx), "resting bodies keep sleeping");
        assert!(body.is_sleeping());

        brain.use_default_activity();
        assert!(behavior.try_start(&ctx));
        assert!(!body.is_sleeping());
    }
}
