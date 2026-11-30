//! Vanilla `CatSitOnBlockGoal`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BedPart, BlockStateProperties};
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_blocks;
use steel_utils::BlockPos;

use super::move_to_block::MoveToBlockGoal;
use super::selector::{Goal, GoalControls};
use crate::block_entity::entities::ChestBlockEntity;
use crate::entity::{PathfinderMob, SharedEntity, TamableAnimal};
use crate::world::World;

/// Vanilla `CatSitOnBlockGoal(this, 0.8)`'s `super(cat, speedModifier, 8)`.
const SEARCH_RANGE: i32 = 8;

/// Vanilla `CatSitOnBlockGoal`: a tamed cat that is free to roam settles on a nearby closed
/// chest, lit furnace or bed foot.
pub struct CatSitOnBlockGoal {
    inner: MoveToBlockGoal,
}

impl CatSitOnBlockGoal {
    #[must_use]
    pub(crate) fn new(speed_modifier: f64) -> Self {
        Self {
            inner: MoveToBlockGoal::new(speed_modifier, SEARCH_RANGE, Self::is_valid_target),
        }
    }

    /// Vanilla `isValidTarget`: room above a block cats sit on, and of those a chest
    /// nobody has open, a lit furnace or a bed's foot.
    pub(crate) fn is_valid_target(world: &World, pos: BlockPos) -> bool {
        if !world.get_block_state(pos.above()).is_air() {
            return false;
        }
        let state = world.get_block_state(pos);
        let block = state.get_block();
        if !block.has_tag(&BlockTag::CATS_CAN_SIT_ON) {
            return false;
        }
        if block == &vanilla_blocks::CHEST {
            return ChestBlockEntity::get_open_count(world, pos) < 1;
        }
        if block == &vanilla_blocks::FURNACE {
            return state.get_value(&BlockStateProperties::LIT);
        }
        if block.has_tag(&BlockTag::BEDS) {
            return state
                .try_get_value(&BlockStateProperties::BED_PART)
                .is_none_or(|part| part != BedPart::Head);
        }
        true
    }

    fn tamable(mob: &dyn PathfinderMob) -> Option<&dyn TamableAnimal> {
        mob.as_tamable_animal()
    }
}

impl Goal for CatSitOnBlockGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::tamable(mob).is_some_and(|cat| cat.is_tame() && !cat.is_ordered_to_sit())
            && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        if let Some(cat) = Self::tamable(mob) {
            cat.set_in_sitting_pose(false);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        if let Some(cat) = Self::tamable(mob) {
            cat.set_in_sitting_pose(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
        if let Some(cat) = Self::tamable(mob) {
            cat.set_in_sitting_pose(self.inner.is_reached_target());
        }
    }
}
