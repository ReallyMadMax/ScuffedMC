//! Vanilla `ReactToBell`.

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::memory;

/// Goes into hiding after hearing the bell (vanilla `ReactToBell`).
pub struct ReactToBell;

impl ReactToBell {
    /// Switches to the hide activity while the bell's ring is remembered.
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (present(&memory::HEARD_BELL_TIME),),
            |ctx: &BehaviorContext<'_, E>, _heard_bell_time| {
                // Vanilla hides only when no raid is going on; in a raid, the raid package
                // sends the villager to cover.
                if ctx.world.raids.raid_at(ctx.body.block_position()).is_none() {
                    ctx.brain().set_active_activity_if_possible(Activity::HIDE);
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::poi_walk_test_fixture::{Fixture, on_floor};
    use super::ReactToBell;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 1] = [memory::HEARD_BELL_TIME.key()];

    fn activities() -> Vec<ActivityData<GoatEntity>> {
        vec![
            ActivityData::create(Activity::IDLE, 0, Vec::new()),
            ActivityData::create(Activity::HIDE, 0, Vec::new()),
        ]
    }

    static PROVIDER: BrainProvider<GoatEntity> =
        BrainProvider::with_memories(&MEMORIES, &[], activities);

    fn fixture(key: &'static str) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        fixture.brain().use_default_activity();
        fixture
    }

    #[test]
    fn hearing_the_bell_sends_the_body_into_hiding() {
        let fixture = fixture("react_to_bell_heard");
        fixture
            .brain()
            .set_memory(&memory::HEARD_BELL_TIME, fixture.game_time());

        assert!(fixture.try_start(&mut ReactToBell::create()));

        assert!(fixture.brain().is_active(Activity::HIDE));
    }

    #[test]
    fn without_a_ring_the_body_keeps_its_activity() {
        let fixture = fixture("react_to_bell_silent");

        assert!(!fixture.try_start(&mut ReactToBell::create()));

        assert!(fixture.brain().is_active(Activity::IDLE));
        assert!(!fixture.brain().is_active(Activity::HIDE));
    }
}
