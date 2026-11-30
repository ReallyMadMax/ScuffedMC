use std::sync::Arc;

use steel_macros::block_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, Direction, DoubleBlockHalf, EnumProperty,
};
use steel_registry::{vanilla_blocks, vanilla_fluids};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, axis::Axis, types::UpdateFlags};

use crate::behavior::BlockStateBehaviorExt;
use crate::behavior::block::BlockBehavior;
use crate::behavior::blocks::vegetation::Vegetation;
use crate::behavior::blocks::vegetation::vegetation_block::vegetation_can_survive;
use crate::behavior::context::{BlockPlaceContext, PlacementSource};
use crate::entity::Entity as _;
use crate::fluid::{FluidStateExt as _, get_fluid_state};
use crate::player::Player;
use crate::player::game_mode::block_breaking::drop_block_loot;
use crate::world::{LevelReader, ScheduledTickAccess, World};

use super::BlockRef;

/// Behavior for vanilla two-block-tall plants.
#[block_behavior]
pub struct DoublePlantBlock {
    pub(super) block: BlockRef,
}

const HALF: &EnumProperty<DoubleBlockHalf> = &BlockStateProperties::DOUBLE_BLOCK_HALF;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;

impl DoublePlantBlock {
    /// Creates a new double plant block behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    pub(super) fn copy_waterlogged_from(
        world: &Arc<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockStateId {
        if state.try_get_value(WATERLOGGED).is_some() {
            state.set_value(WATERLOGGED, get_fluid_state(world, pos).is_water())
        } else {
            state
        }
    }

    /// Runs Vanilla `DoublePlantBlock.updateShape` while preserving virtual
    /// `canSurvive` dispatch for subclasses such as small dripleaf.
    pub(super) fn update_shape_with_survival(
        &self,
        survival_behavior: &dyn BlockBehavior,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        neighbor_state: BlockStateId,
    ) -> BlockStateId {
        let half = state.get_value(HALF);
        let neighbor_is_matching_other_half =
            neighbor_state.get_block() == self.block && neighbor_state.get_value(HALF) != half;

        if direction.get_axis() == Axis::Y
            && (half == DoubleBlockHalf::Lower) == (direction == Direction::Up)
            && !neighbor_is_matching_other_half
        {
            return vanilla_blocks::AIR.default_state();
        }

        if half == DoubleBlockHalf::Lower
            && direction == Direction::Down
            && !survival_behavior.can_survive(state, world, pos)
        {
            return vanilla_blocks::AIR.default_state();
        }

        state
    }
    /// Vanilla `DoublePlantBlock.playerWillDestroy`, shared with the double plants that
    /// inherit it: drops this half's loot while the other half still stands, or in
    /// creative removes a lower half without drops.
    pub(super) fn double_plant_player_will_destroy(
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
    ) -> BlockStateId {
        if player.prevents_block_drops() {
            Self::prevent_drop_from_bottom_part(world, pos, state, player);
        } else {
            let tool = player
                .inventory
                .lock()
                .get_item_in_hand(InteractionHand::MainHand)
                .clone();
            drop_block_loot(player, world, pos, state, &tool, None);
        }
        state
    }

    /// Vanilla `DoublePlantBlock.playerDestroy`: the loot already dropped in
    /// `playerWillDestroy`, so the base break drops air's.
    pub(super) fn double_plant_player_destroy_drop_state() -> BlockStateId {
        vanilla_blocks::AIR.default_state()
    }

    /// Vanilla `DoublePlantBlock.preventDropFromBottomPart`.
    fn prevent_drop_from_bottom_part(
        world: &Arc<World>,
        pos: BlockPos,
        state: BlockStateId,
        player: &Player,
    ) {
        if state.get_value(HALF) != DoubleBlockHalf::Upper {
            return;
        }
        let bottom_pos = pos.below();
        let bottom_state = world.get_block_state(bottom_pos);
        if bottom_state.get_block() != state.get_block()
            || bottom_state.get_value(HALF) != DoubleBlockHalf::Lower
        {
            return;
        }
        let replacement = if bottom_state.get_fluid_state().fluid_id == &vanilla_fluids::WATER {
            vanilla_blocks::WATER.default_state()
        } else {
            vanilla_blocks::AIR.default_state()
        };
        world.set_block(
            bottom_pos,
            replacement,
            UpdateFlags::UPDATE_ALL | UpdateFlags::UPDATE_SUPPRESS_DROPS,
        );
        world.destroy_block_effect(bottom_pos, u32::from(bottom_state.0), Some(player.id()));
    }

    pub(super) fn place_at(
        world: &Arc<World>,
        state: BlockStateId,
        lower_pos: BlockPos,
        update_type: UpdateFlags,
    ) {
        let upper_pos = lower_pos.above();
        world.set_block(
            lower_pos,
            Self::copy_waterlogged_from(
                world,
                lower_pos,
                state.set_value(HALF, DoubleBlockHalf::Lower),
            ),
            update_type,
        );
        world.set_block(
            upper_pos,
            Self::copy_waterlogged_from(
                world,
                upper_pos,
                state.set_value(HALF, DoubleBlockHalf::Upper),
            ),
            update_type,
        );
    }
}

impl Vegetation for DoublePlantBlock {}

impl BlockBehavior for DoublePlantBlock {
    fn player_will_destroy(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
    ) -> BlockStateId {
        Self::double_plant_player_will_destroy(state, world, pos, player)
    }

    fn player_destroy_drop_state(&self, _state: BlockStateId) -> BlockStateId {
        Self::double_plant_player_destroy_drop_state()
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        _neighbor_pos: BlockPos,
        neighbor_state: BlockStateId,
    ) -> BlockStateId {
        self.update_shape_with_survival(self, state, world, pos, direction, neighbor_state)
    }

    fn can_survive(&self, state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        if state.get_value(HALF) == DoubleBlockHalf::Upper {
            let state_below = world.get_block_state(pos.below());
            state_below.get_block() == state.get_block()
                && state_below.get_value(HALF) == DoubleBlockHalf::Lower
        } else {
            vegetation_can_survive(self, state, world, pos)
        }
    }

    fn set_placed_by(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _source: &PlacementSource<'_>,
    ) {
        let upper_pos = pos.above();
        let upper_state = Self::copy_waterlogged_from(
            world,
            upper_pos,
            self.block
                .default_state()
                .set_value(HALF, DoubleBlockHalf::Upper),
        );
        world.set_block(upper_pos, upper_state, UpdateFlags::UPDATE_ALL);
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        if context.place_pos().y() >= context.world.max_y_exclusive() - 1 {
            return None;
        }
        if !context
            .world
            .get_block_state(context.place_pos().above())
            .can_be_replaced(context)
        {
            return None;
        }
        Some(self.block.default_state())
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::items::ItemRef;
    use steel_registry::{init_vanilla_registry, vanilla_items};
    use steel_utils::types::GameType;
    use steel_utils::{ChunkPos, Downcast as _};

    use super::*;
    use crate::behavior::BlockLootContext;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::ItemEntity;
    use crate::entity::next_entity_id;
    use crate::player::Player;
    use crate::player::game_mode::block_breaking::BlockBreakAction;
    use crate::test_support::{
        TestPlayerBuilder, TestWorld, dropped_items, fresh_test_world, insert_ready_full_chunk,
    };

    const LOWER: BlockPos = BlockPos::new(1, 64, 1);

    fn plant(name: &'static str, block: BlockRef) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(name);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(LOWER));
        assert!(world.set_block(
            LOWER.below(),
            vanilla_blocks::GRASS_BLOCK.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        assert!(
            world.set_block(
                LOWER,
                block
                    .default_state()
                    .set_value(HALF, DoubleBlockHalf::Lower),
                UpdateFlags::UPDATE_NONE
            )
        );
        assert!(
            world.set_block(
                LOWER.above(),
                block
                    .default_state()
                    .set_value(HALF, DoubleBlockHalf::Upper),
                UpdateFlags::UPDATE_NONE
            )
        );
        fixture
    }

    fn player_holding(world: &Arc<World>, game_mode: GameType, tool: ItemStack) -> Arc<Player> {
        let player =
            TestPlayerBuilder::new(Arc::clone(world), "Gardener", next_entity_id()).build();
        player.set_client_loaded(true);
        player.restore_game_modes(game_mode, None);
        player.abilities.lock().update_for_game_mode(game_mode);
        player
            .try_set_position(DVec3::new(2.5, f64::from(LOWER.y()), 2.5))
            .expect("the gardener stands in the loaded chunk");
        player.inventory.lock().set_selected_item(tool);
        player
    }

    fn break_block(world: &Arc<World>, player: &Arc<Player>, pos: BlockPos) {
        player.block_breaking.lock().handle_block_break_action(
            player,
            world,
            pos,
            BlockBreakAction::Start,
            Direction::Up,
        );
    }

    fn dropped(world: &World, item: ItemRef) -> i32 {
        dropped_items(world, LOWER.get_center())
            .iter()
            .filter_map(|entity| {
                entity
                    .downcast_ref::<ItemEntity>()
                    .map(ItemEntity::get_item)
            })
            .filter(|stack| stack.is(item))
            .map(|stack| stack.count())
            .sum()
    }

    #[test]
    fn shearing_either_half_of_tall_grass_drops_two_short_grass() {
        for (name, broken) in [
            ("shear_tall_grass_lower", LOWER),
            ("shear_tall_grass_upper", LOWER.above()),
        ] {
            let fixture = plant(name, &vanilla_blocks::TALL_GRASS);
            let world = &fixture.world;
            let player = player_holding(
                world,
                GameType::Survival,
                ItemStack::new(&vanilla_items::SHEARS),
            );

            break_block(world, &player, broken);

            assert!(world.get_block_state(LOWER).is_air());
            assert!(world.get_block_state(LOWER.above()).is_air());
            assert_eq!(dropped(world, &vanilla_items::SHORT_GRASS), 2, "{name}");
        }
    }

    #[test]
    fn breaking_either_half_of_a_double_plant_drops_it_once() {
        for (name, block, item, broken) in [
            (
                "break_sunflower_lower",
                &vanilla_blocks::SUNFLOWER,
                &vanilla_items::SUNFLOWER,
                LOWER,
            ),
            (
                "break_sunflower_upper",
                &vanilla_blocks::SUNFLOWER,
                &vanilla_items::SUNFLOWER,
                LOWER.above(),
            ),
            (
                "break_pitcher_plant_lower",
                &vanilla_blocks::PITCHER_PLANT,
                &vanilla_items::PITCHER_PLANT,
                LOWER,
            ),
            (
                "break_pitcher_plant_upper",
                &vanilla_blocks::PITCHER_PLANT,
                &vanilla_items::PITCHER_PLANT,
                LOWER.above(),
            ),
        ] {
            let fixture = plant(name, block);
            let world = &fixture.world;
            let player = player_holding(world, GameType::Survival, ItemStack::empty());

            break_block(world, &player, broken);

            assert_eq!(dropped(world, item), 1, "{name}");
        }
    }

    #[test]
    fn tall_grass_loot_needs_its_other_half_in_place() {
        let fixture = plant("tall_grass_location_check", &vanilla_blocks::TALL_GRASS);
        let world = &fixture.world;
        let shears = ItemStack::new(&vanilla_items::SHEARS);
        let lower = world.get_block_state(LOWER);
        let drops = |pos| {
            BlockLootContext::new(world, pos)
                .with_tool(&shears)
                .get_drops(world.get_block_state(pos))
        };

        assert_eq!(
            drops(LOWER),
            vec![ItemStack::with_count(&vanilla_items::SHORT_GRASS, 2)]
        );
        assert_eq!(
            drops(LOWER.above()),
            vec![ItemStack::with_count(&vanilla_items::SHORT_GRASS, 2)]
        );

        assert!(world.set_block(
            LOWER.above(),
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        assert!(
            BlockLootContext::new(world, LOWER)
                .with_tool(&shears)
                .get_drops(lower)
                .is_empty(),
            "a lower half without its upper half drops nothing"
        );
    }

    #[test]
    fn creative_breaking_the_top_of_a_sunflower_drops_nothing() {
        let fixture = plant("creative_sunflower_top", &vanilla_blocks::SUNFLOWER);
        let world = &fixture.world;
        let player = player_holding(world, GameType::Creative, ItemStack::empty());

        break_block(world, &player, LOWER.above());

        assert!(world.get_block_state(LOWER).is_air());
        assert_eq!(dropped(world, &vanilla_items::SUNFLOWER), 0);
    }
}
