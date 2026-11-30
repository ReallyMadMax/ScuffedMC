//! Vanilla `Silverfish.SilverfishMergeWithStoneGoal`: an idle silverfish either
//! hides inside an adjacent host block or strolls like `RandomStrollGoal`.

use glam::DVec3;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Direction};

use super::random_stroll::RandomStrollGoal;
use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::behavior::blocks::InfestedBlock;
use crate::entity::{PathfinderMob, RemovalReason};

const STROLL_SPEED_MODIFIER: f64 = 1.0;
const STROLL_INTERVAL: i32 = 10;
/// Vanilla rolls `nextInt(reducedTickDelay(10))` before trying to merge.
const MERGE_CHANCE_INTERVAL: i32 = 10;
/// The merge target is offset from the block half a block above the silverfish's feet.
const MERGE_ORIGIN_Y_OFFSET: f64 = 0.5;

/// Hides an idle silverfish inside an adjacent host block, or strolls when it can't.
pub(crate) struct SilverfishMergeWithStoneGoal {
    stroll: RandomStrollGoal,
    selected_direction: Option<Direction>,
    do_merge: bool,
}

impl SilverfishMergeWithStoneGoal {
    /// Creates the goal with vanilla's stroll speed and interval.
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            stroll: RandomStrollGoal::with_interval(STROLL_SPEED_MODIFIER, STROLL_INTERVAL),
            selected_direction: None,
            do_merge: false,
        }
    }

    /// The block in `direction` from the block containing the silverfish's body center.
    fn merge_pos(mob: &dyn PathfinderMob, direction: Direction) -> BlockPos {
        let position = mob.position();
        BlockPos::from(DVec3::new(
            position.x,
            position.y + MERGE_ORIGIN_Y_OFFSET,
            position.z,
        ))
        .relative(direction)
    }
}

impl Goal for SilverfishMergeWithStoneGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if mob.target().is_some() {
            return false;
        }
        if !mob.mob_base().navigation().lock().is_done() {
            return false;
        }

        if let Some(world) = mob.level()
            && world.get_game_rule(&MOB_GRIEFING)
            && rand::random_range(0..reduced_tick_delay(MERGE_CHANCE_INTERVAL)) == 0
        {
            let direction = Direction::random();
            self.selected_direction = Some(direction);
            let pos = Self::merge_pos(mob, direction);
            if InfestedBlock::is_compatible_host_block(world.get_block_state(pos)) {
                self.do_merge = true;
                return true;
            }
        }

        self.do_merge = false;
        self.stroll.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !self.do_merge && self.stroll.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if !self.do_merge {
            self.stroll.start(mob);
            return;
        }

        let (Some(world), Some(direction)) = (mob.level(), self.selected_direction) else {
            return;
        };
        let pos = Self::merge_pos(mob, direction);
        let Some(infested_state) =
            InfestedBlock::infested_state_by_host(world.get_block_state(pos))
        else {
            return;
        };
        world.set_block(pos, infested_state, UpdateFlags::UPDATE_ALL);
        mob.spawn_anim();
        mob.set_removed(RemovalReason::Discarded);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.stroll.stop(mob);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::{
        init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_game_rules,
    };
    use steel_utils::ChunkPos;
    use steel_utils::axis::Axis;

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::SilverfishEntity;
    use crate::entity::{Entity as _, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    /// Enough attempts that missing vanilla's 1-in-5 merge roll every time is negligible.
    const MERGE_ATTEMPTS: usize = 1000;
    const SILVERFISH_BLOCK: BlockPos = BlockPos::new(8, 64, 8);

    /// A silverfish whose body block is enclosed by sideways deepslate on all six sides.
    fn enclosed_silverfish(name: &'static str) -> (TestWorld, Arc<SilverfishEntity>) {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(name);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let deepslate = vanilla_blocks::DEEPSLATE
            .default_state()
            .set_value(&BlockStateProperties::AXIS, Axis::Z);
        for direction in Direction::ALL {
            assert!(world.set_block(
                SILVERFISH_BLOCK.relative(direction),
                deepslate,
                UpdateFlags::UPDATE_ALL,
            ));
        }

        let silverfish = Arc::new(SilverfishEntity::new(
            &vanilla_entities::SILVERFISH,
            next_entity_id(),
            SILVERFISH_BLOCK.get_bottom_center(),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<SilverfishEntity>::clone(&silverfish))
            .expect("silverfish should attach to the loaded chunk");
        (fixture, silverfish)
    }

    #[test]
    fn merging_turns_the_host_into_its_infested_variant_and_removes_the_silverfish() {
        let (fixture, silverfish) = enclosed_silverfish("silverfish_merge_with_stone");
        let world = &fixture.world;
        let mut goal = SilverfishMergeWithStoneGoal::new();

        let merged =
            (0..MERGE_ATTEMPTS).any(|_| goal.can_use(silverfish.as_ref()) && goal.do_merge);
        assert!(
            merged,
            "the merge roll should succeed within {MERGE_ATTEMPTS} attempts"
        );
        let direction = goal
            .selected_direction
            .expect("a merge selects a direction");
        goal.start(silverfish.as_ref());

        let merged_state = world.get_block_state(SILVERFISH_BLOCK.relative(direction));
        assert_eq!(
            merged_state.get_block(),
            &vanilla_blocks::INFESTED_DEEPSLATE
        );
        assert_eq!(merged_state.get_value(&BlockStateProperties::AXIS), Axis::Z);
        assert!(silverfish.is_removed());
        assert!(!goal.can_continue_to_use(silverfish.as_ref()));
    }

    #[test]
    fn mob_griefing_disabled_never_merges() {
        let (fixture, silverfish) = enclosed_silverfish("silverfish_merge_without_griefing");
        assert!(
            fixture
                .world
                .set_game_rule(&vanilla_game_rules::MOB_GRIEFING, false)
        );
        let mut goal = SilverfishMergeWithStoneGoal::new();

        for _ in 0..MERGE_ATTEMPTS {
            let _ = goal.can_use(silverfish.as_ref());
            assert!(!goal.do_merge);
        }
    }
}
