//! Vanilla `SetHiddenState`.

use steel_utils::TICKS_PER_SECOND;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory;

/// Vanilla `SetHiddenState.HIDE_TIMEOUT`: ticks after the bell rang that a body still
/// trying to reach its hiding place gives up.
const HIDE_TIMEOUT: i64 = 300;

/// Stays hidden for a while after hearing the bell, then goes back to the schedule
/// (vanilla `SetHiddenState`).
pub struct SetHiddenState;

impl SetHiddenState {
    /// Counts the ticks spent within `close_enough_dist` blocks of the hiding place and,
    /// after `seconds` seconds there or when hiding takes too long, forgets the bell and
    /// the hiding place.
    pub fn create<E: LivingEntity>(
        seconds: i32,
        close_enough_dist: i32,
    ) -> impl BehaviorControl<E> {
        let stay_hidden_ticks = seconds * TICKS_PER_SECOND;
        let mut ticks_hidden = 0;
        BehaviorBuilder::create(
            (
                present(&memory::HIDING_PLACE),
                present(&memory::HEARD_BELL_TIME),
            ),
            move |ctx: &BehaviorContext<'_, E>, (hiding_place, heard_bell_time)| {
                let time_triggered = *heard_bell_time.get();
                let timed_out_trying_to_hide = time_triggered + HIDE_TIMEOUT <= ctx.game_time;
                if ticks_hidden <= stay_hidden_ticks && !timed_out_trying_to_hide {
                    let hide_pos = hiding_place.get().pos;
                    if hide_pos.closer_than(ctx.body.block_position(), f64::from(close_enough_dist))
                    {
                        ticks_hidden += 1;
                    }
                    return true;
                }

                let brain = ctx.brain();
                heard_bell_time.erase(brain);
                hiding_place.erase(brain);
                brain.update_activity_from_schedule(ctx.world, ctx.world.game_time());
                ticks_hidden = 0;
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::{BlockPos, TICKS_PER_SECOND};

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, on_floor};
    use super::{HIDE_TIMEOUT, SetHiddenState};
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::behavior::BehaviorControl;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 2] = [memory::HIDING_PLACE.key(), memory::HEARD_BELL_TIME.key()];
    const SECONDS: i32 = 1;
    const CLOSE_ENOUGH: i32 = 3;
    /// Far beyond [`CLOSE_ENOUGH`] from the body.
    const FAR_HIDING_PLACE: BlockPos = BlockPos::new(14, FLOOR_Y + 1, 8);

    fn activities() -> Vec<ActivityData<GoatEntity>> {
        vec![
            ActivityData::create(Activity::IDLE, 0, Vec::new()),
            ActivityData::create(Activity::HIDE, 0, Vec::new()),
        ]
    }

    static PROVIDER: BrainProvider<GoatEntity> =
        BrainProvider::with_memories(&MEMORIES, &[], activities);

    /// A body hiding since the bell rang `rang_ticks_ago` ticks ago, at `hiding_place`.
    fn hiding(key: &'static str, hiding_place: Option<BlockPos>, rang_ticks_ago: i64) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        let brain = fixture.brain();
        brain.set_active_activity_if_possible(Activity::HIDE);
        let hiding_place = hiding_place.unwrap_or_else(|| fixture.goat.block_position());
        brain.set_memory(&memory::HIDING_PLACE, fixture.here(hiding_place));
        brain.set_memory(
            &memory::HEARD_BELL_TIME,
            fixture.game_time() - rang_ticks_ago,
        );
        fixture
    }

    fn still_hiding(fixture: &Fixture) -> bool {
        let brain = fixture.brain();
        brain.has_memory_value(&memory::HIDING_PLACE)
            && brain.has_memory_value(&memory::HEARD_BELL_TIME)
    }

    fn behavior() -> impl BehaviorControl<GoatEntity> {
        SetHiddenState::create(SECONDS, CLOSE_ENOUGH)
    }

    #[test]
    fn stays_hidden_for_its_time_then_returns_to_the_schedule() {
        let fixture = hiding("hidden_state_stays", None, 0);
        let mut behavior = behavior();
        // Vanilla counts one tick more than the stay before giving up hiding.
        for _ in 0..=SECONDS * TICKS_PER_SECOND {
            assert!(fixture.try_start(&mut behavior));
            assert!(still_hiding(&fixture));
        }

        assert!(fixture.try_start(&mut behavior));

        assert!(!still_hiding(&fixture));
        assert!(fixture.brain().is_active(Activity::IDLE));
        assert!(!fixture.brain().is_active(Activity::HIDE));
    }

    #[test]
    fn hiding_out_of_reach_waits_for_the_timeout() {
        let fixture = hiding("hidden_state_far", Some(FAR_HIDING_PLACE), 0);
        let gives_up_at = fixture.game_time() + HIDE_TIMEOUT;
        let mut behavior = behavior();
        // Never close to its hiding place, the body only gives up once the ring is old.
        while fixture.game_time() + 1 < gives_up_at {
            assert!(fixture.try_start(&mut behavior));
            assert!(still_hiding(&fixture));
        }

        assert!(fixture.try_start(&mut behavior));

        assert!(!still_hiding(&fixture));
        assert!(fixture.brain().is_active(Activity::IDLE));
    }

    #[test]
    fn an_old_ring_ends_hiding_at_once() {
        let fixture = hiding(
            "hidden_state_old_ring",
            Some(FAR_HIDING_PLACE),
            HIDE_TIMEOUT,
        );

        assert!(fixture.try_start(&mut behavior()));

        assert!(!still_hiding(&fixture));
    }
}
