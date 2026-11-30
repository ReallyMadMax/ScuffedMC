use std::sync::Arc;

use steel_macros::block_behavior;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_mob_effects;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use crate::behavior::block::BlockBehavior;
use crate::behavior::context::BlockPlaceContext;
use crate::entity::entities::BeeEntity;
use crate::entity::{Entity, InsideBlockEffectCollector, LivingEntity as _, MobEffectInstance};
use crate::world::{LevelReader, World};

use super::{BlockRef, default_surviving_state, survives_on_tag};

#[derive(Clone, Copy)]
/// Vanilla open/closed eyeblossom type from `classes.json`.
pub enum EyeblossomType {
    /// Emits open-eyeblossom effects and transforms closed at daytime.
    Open,
    /// Emits closed-eyeblossom effects and transforms open at nighttime.
    Closed,
}

/// Vanilla `EyeblossomBlock` survival, ticking shape and bee effects.
// TODO: Implement eyeblossom day/night transforms, sounds and particles once Steel samples
// the `EYEBLOSSOM_OPEN` environment attribute.
#[block_behavior]
pub struct EyeblossomBlock {
    block: BlockRef,
    #[json_arg(r#enum = "EyeblossomType", json = "type")]
    eyeblossom_type: EyeblossomType,
}

impl EyeblossomBlock {
    /// Creates a new eyeblossom behavior.
    #[must_use]
    pub const fn new(block: BlockRef, eyeblossom_type: EyeblossomType) -> Self {
        Self {
            block,
            eyeblossom_type,
        }
    }
}

/// Vanilla `getBeeInteractionEffect`: a bee feeding on or flying through an eyeblossom
/// is poisoned this long.
const BEE_POISON_TICKS: i32 = 25;

impl EyeblossomBlock {
    const fn bee_poison() -> MobEffectInstance {
        MobEffectInstance::with_duration(vanilla_mob_effects::POISON, BEE_POISON_TICKS, 0)
    }
}

impl BlockBehavior for EyeblossomBlock {
    fn bee_interaction_effect(&self) -> Option<MobEffectInstance> {
        Some(Self::bee_poison())
    }

    /// Vanilla `entityInside`: a bee in a flower that attracts it is poisoned, unless it
    /// already is.
    fn entity_inside(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        _pos: BlockPos,
        entity: &dyn Entity,
        _effect_collector: &mut InsideBlockEffectCollector,
        _is_precise: bool,
    ) {
        if world.difficulty() == Difficulty::Peaceful || !BeeEntity::attracts_bees(state) {
            return;
        }
        let Some(bee) = entity.downcast_ref::<BeeEntity>() else {
            return;
        };
        if !bee.has_mob_effect(vanilla_mob_effects::POISON) {
            bee.add_mob_effect(Self::bee_poison());
        }
    }

    fn can_survive(&self, _state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        survives_on_tag(world, pos, &BlockTag::SUPPORTS_VEGETATION)
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        default_surviving_state(self.block, self, context)
    }

    fn random_tick(&self, _state: BlockStateId, _world: &Arc<World>, _pos: BlockPos) {
        let _ = self.eyeblossom_type;
    }

    fn tick(&self, _state: BlockStateId, _world: &Arc<World>, _pos: BlockPos) {
        let _ = self.eyeblossom_type;
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{init_vanilla_registry, vanilla_blocks};
    use steel_utils::BlockPos;

    use crate::test_support::TestLevel;

    use super::*;

    fn level_with_support(support: BlockRef) -> TestLevel {
        TestLevel::default().with_block(BlockPos::new(0, 63, 0), support.default_state())
    }

    #[test]
    fn eyeblossom_requires_vegetation_support() {
        init_vanilla_registry();
        let behavior =
            EyeblossomBlock::new(&vanilla_blocks::CLOSED_EYEBLOSSOM, EyeblossomType::Closed);
        let pos = BlockPos::new(0, 64, 0);
        let state = vanilla_blocks::CLOSED_EYEBLOSSOM.default_state();

        assert!(behavior.can_survive(state, &level_with_support(&vanilla_blocks::DIRT), pos));
        assert!(!behavior.can_survive(state, &level_with_support(&vanilla_blocks::AIR), pos));
    }
}
