use crate::behavior::blocks::decoration::skull::abstract_skull_block::AbstractSkullBlock;
use crate::behavior::blocks::{CarvedPumpkinBlock, SkullBlock};
use crate::behavior::{
    BlockBehavior, BlockEntityCreation, BlockLootContext, BlockPlaceContext, PlacementSource,
};
use crate::block_entity::SharedBlockEntity;
use crate::block_entity::entities::SkullBlockEntity;
use crate::entity::ai::path::PathComputationType;
use crate::entity::entities::WitherBossEntity;
use crate::entity::{add_spawned_entity, create_entity_instance};
use crate::world::block_pattern::{BlockInWorld, BlockPattern, BlockPatternBuilder};
use crate::world::{LevelReader as _, World};
use glam::DVec3;
use std::sync::{Arc, LazyLock, Weak};
use steel_macros::block_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::axis::Axis;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

/// Vanilla `snapTo(x + 0.5, y + 0.55, z + 0.5, ...)`: where a built wither appears in
/// its spawn block.
const SPAWN_OFFSET: DVec3 = DVec3::new(0.5, 0.55, 0.5);
/// Vanilla's yaw for a wither built facing along the x axis, and along z.
const X_AXIS_YAW: f32 = 0.0;
const Z_AXIS_YAW: f32 = 90.0;
/// Vanilla `canSpawnMob`: the body needs two rows below the skull.
const BODY_HEIGHT_BELOW_SKULL: i32 = 2;

fn is_wither_skull(state: BlockStateId) -> bool {
    let block = state.get_block();
    block == &vanilla_blocks::WITHER_SKELETON_SKULL
        || block == &vanilla_blocks::WITHER_SKELETON_WALL_SKULL
}

fn is_summon_base(state: BlockStateId) -> bool {
    state
        .get_block()
        .has_tag(&BlockTag::WITHER_SUMMON_BASE_BLOCKS)
}

/// Vanilla `witherPatternFull`: three skulls on a soul sand T.
static WITHER_FULL: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&["^^^", "###", "~#~"])
        .where_('#', BlockInWorld::has_state(is_summon_base))
        .where_('^', BlockInWorld::has_state(is_wither_skull))
        .where_('~', BlockInWorld::has_state(|state| state.is_air()))
        .build()
});

/// Vanilla `witherPatternBase`: the soul sand T, skulls or not.
static WITHER_BASE: LazyLock<BlockPattern> = LazyLock::new(|| {
    BlockPatternBuilder::start()
        .aisle(&["   ", "###", "~#~"])
        .where_('#', BlockInWorld::has_state(is_summon_base))
        .where_('~', BlockInWorld::has_state(|state| state.is_air()))
        .build()
});

/// Behavior for wither skull blocks.
#[block_behavior]
pub struct WitherSkullBlock {
    base: SkullBlock,
}

impl WitherSkullBlock {
    /// Creates a new wither skull block behavior for the given block.
    pub const fn new(block: BlockRef) -> Self {
        Self {
            base: SkullBlock::new(block),
        }
    }

    /// Vanilla `checkSpawn`: a wither skull at `pos` that completes the wither's body
    /// brings it to life.
    pub fn check_spawn(world: &Arc<World>, pos: BlockPos) {
        let has_skull_entity = world
            .get_block_entity(pos)
            .is_some_and(|entity| entity.downcast_ref::<SkullBlockEntity>().is_some());
        if !has_skull_entity
            || !is_wither_skull(world.get_block_state(pos))
            || pos.y() < world.get_min_y()
            || world.difficulty() == Difficulty::Peaceful
        {
            return;
        }
        let Some(pattern_match) = WITHER_FULL.find(world.as_ref(), pos) else {
            return;
        };
        let wither =
            match create_entity_instance(world, &vanilla_entities::WITHER, pos.get_bottom_center())
            {
                Ok(wither) => wither,
                Err(error) => {
                    log::debug!("no wither can be built at {pos:?}: {error:?}");
                    return;
                }
            };
        CarvedPumpkinBlock::clear_pattern_blocks(world, &pattern_match);
        let spawn_pos = pattern_match.get_block(1, 2, 0).pos();
        let yaw = if pattern_match.get_forwards().get_axis() == Axis::X {
            X_AXIS_YAW
        } else {
            Z_AXIS_YAW
        };
        wither.snap_to(
            DVec3::new(
                f64::from(spawn_pos.x()),
                f64::from(spawn_pos.y()),
                f64::from(spawn_pos.z()),
            ) + SPAWN_OFFSET,
            yaw,
            0.0,
        );
        if let Some(living) = wither.as_living_entity() {
            living.set_y_body_rot(yaw);
        }
        if let Some(boss) = wither.downcast_ref::<WitherBossEntity>() {
            boss.make_invulnerable();
        }
        // TODO(advancements): trigger `CriteriaTriggers.SUMMONED_ENTITY` for players
        // within 50 blocks once advancement criteria dispatch exists.
        if let Err(error) = add_spawned_entity(world, wither) {
            log::debug!("failed to add a wither built at {spawn_pos:?}: {error:?}");
        }
        CarvedPumpkinBlock::update_pattern_blocks(world, &pattern_match);
    }

    /// Vanilla `canSpawnMob`: a wither skeleton skull at `pos` would complete a wither.
    #[must_use]
    pub fn can_spawn_mob(world: &Arc<World>, pos: BlockPos, stack: &ItemStack) -> bool {
        stack.is(&vanilla_items::WITHER_SKELETON_SKULL)
            && pos.y() >= world.get_min_y() + BODY_HEIGHT_BELOW_SKULL
            && world.difficulty() != Difficulty::Peaceful
            && WITHER_BASE.find(world.as_ref(), pos).is_some()
    }
}

impl BlockBehavior for WitherSkullBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        self.base.get_state_for_placement(context)
    }

    /// Vanilla `setPlacedBy`: the placed skull may finish a wither.
    fn set_placed_by(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _source: &PlacementSource<'_>,
    ) {
        Self::check_spawn(world, pos);
    }

    fn handle_neighbor_changed(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        source_block: BlockRef,
        moved_by_piston: bool,
    ) {
        self.base
            .handle_neighbor_changed(state, world, pos, source_block, moved_by_piston);
    }

    fn is_pathfindable(&self, state: BlockStateId, computation_type: PathComputationType) -> bool {
        self.base.is_pathfindable(state, computation_type)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        self.base.new_block_entity(level, pos, state)
    }

    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        state: BlockStateId,
        block_entity: Option<SharedBlockEntity>,
        include_data: bool,
    ) -> Option<ItemStack> {
        self.base
            .get_clone_item_stack(block, state, block_entity, include_data)
    }

    fn get_drops(
        &self,
        state: BlockStateId,
        context: &BlockLootContext<'_>,
    ) -> Option<Vec<ItemStack>> {
        self.base.get_drops(state, context)
    }
}

impl AbstractSkullBlock for WitherSkullBlock {
    fn state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        self.base.state_for_placement(context)
    }
}

#[cfg(test)]
mod tests;
