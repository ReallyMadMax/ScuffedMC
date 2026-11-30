//! Vanilla `RingBell`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::vanilla_blocks;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present};
use crate::behavior::blocks::BellBlock;
use crate::entity::ai::brain::memory;
use crate::entity::{Entity, LivingEntity};

/// Vanilla `RingBell.BELL_RING_CHANCE`: rolls at or below this skip the ring.
const BELL_RING_CHANCE: f32 = 0.95;
/// Vanilla `RingBell.RING_BELL_FROM_DISTANCE`, in blocks.
const RING_BELL_FROM_DISTANCE: f64 = 3.0;

/// Now and then rings the meeting point's bell when close to it (vanilla `RingBell`).
pub struct RingBell;

impl RingBell {
    /// Rings the bell at the meeting point on one try in twenty, if the body is close.
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (present(&memory::MEETING_POINT),),
            |ctx: &BehaviorContext<'_, E>, (meeting_point,)| {
                if rand::random::<f32>() <= BELL_RING_CHANCE {
                    return false;
                }

                let pos = meeting_point.get().pos;
                if pos.closer_than(ctx.body.block_position(), RING_BELL_FROM_DISTANCE) {
                    let state = ctx.world.get_block_state(pos);
                    if state.get_block() == &vanilla_blocks::BELL {
                        let ringing_entity: &dyn Entity = ctx.body;
                        BellBlock::ring(
                            Some(ringing_entity),
                            ctx.world,
                            pos,
                            state.get_value(&BlockStateProperties::FACING),
                        );
                    }
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::RingBell;
    use crate::block_entity::init_block_entities;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;
    use steel_registry::vanilla_blocks;

    static MEMORIES: [MemoryKey; 2] = [memory::MEETING_POINT.key(), memory::HEARD_BELL_TIME.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    /// Diagonally beside the body.
    const NEAR_BELL: BlockPos = BlockPos::new(3, FLOOR_Y + 1, 9);
    /// Out of ringing reach, yet well within hearing range.
    const FAR_BELL: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

    /// A body whose meeting point is a bell at `bell`.
    fn meeting_at(key: &'static str, bell: BlockPos) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        init_block_entities();
        fixture.set_block(bell, vanilla_blocks::BELL.default_state());
        assert!(fixture.world().get_block_entity(bell).is_some());
        fixture
            .brain()
            .set_memory(&memory::MEETING_POINT, fixture.here(bell));
        fixture
    }

    #[test]
    fn now_and_then_rings_the_meeting_bell_beside_it() {
        let fixture = meeting_at("ring_bell_near", NEAR_BELL);

        fixture.run_until_started(&mut RingBell::create());
        fixture.world().run_block_events();

        // Everyone around, the ringer too, heard it.
        assert_eq!(
            fixture.brain().get_memory(&memory::HEARD_BELL_TIME),
            Some(fixture.game_time())
        );
    }

    #[test]
    fn leaves_a_bell_out_of_reach_alone() {
        let fixture = meeting_at("ring_bell_far", FAR_BELL);

        fixture.run_until_started(&mut RingBell::create());
        fixture.world().run_block_events();

        assert!(!fixture.brain().has_memory_value(&memory::HEARD_BELL_TIME));
    }
}
