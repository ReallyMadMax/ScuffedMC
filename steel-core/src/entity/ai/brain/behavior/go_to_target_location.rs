use steel_utils::BlockPos;

use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, BlockPosTracker, absent,
    present, registered,
};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, MemoryModuleType};

/// Vanilla `getRandomOffset`: `nextInt(3) - 1`.
const MIN_OFFSET: i32 = -1;
const MAX_OFFSET: i32 = 1;

/// Walks to a spot next to the position a memory holds (vanilla `GoToTargetLocation`).
pub struct GoToTargetLocation;

impl GoToTargetLocation {
    /// Walks at `speed_modifier` until within `close_enough_dist` of `location_memory`.
    pub fn create<E: Mob>(
        location_memory: &'static MemoryModuleType<BlockPos>,
        close_enough_dist: i32,
        speed_modifier: f32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(location_memory),
                absent(&memory::ATTACK_TARGET),
                absent(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>, (location, _, _, _)| {
                let target_pos = *location.get();
                let close_enough =
                    target_pos.closer_than(ctx.body.block_position(), f64::from(close_enough_dist));
                if !close_enough {
                    BehaviorUtils::set_walk_and_look_target_memories(
                        ctx.body,
                        BlockPosTracker::new(Self::nearby_pos(target_pos)).into(),
                        speed_modifier,
                        close_enough_dist,
                    );
                }
                true
            },
        )
    }

    /// Vanilla `getNearbyPos`: a block beside `pos`, at the same height.
    fn nearby_pos(pos: BlockPos) -> BlockPos {
        pos.offset(
            rand::random_range(MIN_OFFSET..=MAX_OFFSET),
            0,
            rand::random_range(MIN_OFFSET..=MAX_OFFSET),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::GoToTargetLocation;
    use steel_utils::BlockPos;

    #[test]
    fn a_nearby_pos_stays_beside_the_target_at_its_height() {
        let pos = BlockPos::new(10, 64, -3);
        for _ in 0..32 {
            let nearby = GoToTargetLocation::nearby_pos(pos);
            assert_eq!(nearby.y(), pos.y());
            assert!((nearby.x() - pos.x()).abs() <= 1);
            assert!((nearby.z() - pos.z()).abs() <= 1);
        }
    }
}
