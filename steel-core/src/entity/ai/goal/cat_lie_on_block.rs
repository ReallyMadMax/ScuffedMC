//! Vanilla `CatLieOnBlockGoal`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::{BlockPos, Downcast as _};

use super::move_to_block::MoveToBlockGoal;
use super::selector::{Goal, GoalControls};
use crate::entity::entities::CatEntity;
use crate::entity::{PathfinderMob, SharedEntity, TamableAnimal as _};
use crate::world::World;

/// Vanilla `super(cat, speedModifier, searchRange, 6)`: beds up to this many blocks...
const VERTICAL_SEARCH_RANGE: i32 = 6;
/// ...and down from this far below.
const VERTICAL_SEARCH_START: i32 = -2;
/// Vanilla `nextStartTick`: a cat looks for a bed this often, in goal checks.
const NEXT_START_TICK: i32 = 40;

/// Vanilla `CatLieOnBlockGoal`: a tamed cat that is free to roam lies down on a nearby bed.
pub struct CatLieOnBlockGoal {
    inner: MoveToBlockGoal,
}

impl CatLieOnBlockGoal {
    #[must_use]
    pub(crate) fn new(speed_modifier: f64, search_range: i32) -> Self {
        Self {
            inner: MoveToBlockGoal::with_vertical_search_range(
                speed_modifier,
                search_range,
                VERTICAL_SEARCH_RANGE,
                Self::is_valid_target,
            )
            .with_vertical_search_start(VERTICAL_SEARCH_START),
        }
    }

    /// Vanilla `isValidTarget`: a block cats lie on with room above.
    fn is_valid_target(world: &World, pos: BlockPos) -> bool {
        world.get_block_state(pos.above()).is_air()
            && world
                .get_block_state(pos)
                .get_block()
                .has_tag(&BlockTag::CATS_CAN_LIE_ON)
    }

    fn cat(mob: &dyn PathfinderMob) -> Option<&CatEntity> {
        mob.downcast_ref::<CatEntity>()
    }
}

impl Goal for CatLieOnBlockGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::JUMP | GoalControls::MOVE
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(cat) = Self::cat(mob) else {
            return false;
        };
        if !cat.is_tame() || cat.is_ordered_to_sit() || cat.is_lying() {
            return false;
        }
        let searches = self.inner.start_cooldown() <= 0;
        let found = self.inner.can_use(mob);
        if searches {
            self.inner.set_start_cooldown(NEXT_START_TICK);
        }
        found
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        if let Some(cat) = Self::cat(mob) {
            cat.set_in_sitting_pose(false);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        if let Some(cat) = Self::cat(mob) {
            cat.set_lying(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
        let Some(cat) = Self::cat(mob) else {
            return;
        };
        cat.set_in_sitting_pose(false);
        if !self.inner.is_reached_target() {
            cat.set_lying(false);
        } else if !cat.is_lying() {
            cat.set_lying(true);
        }
    }
}
