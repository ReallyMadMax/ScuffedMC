//! Shelf block behavior.

mod side_chain;
#[cfg(test)]
mod tests;

use std::mem;
use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, Direction, EnumProperty, SideChainPart,
};
use steel_registry::data_components::vanilla_components::USE_EFFECTS;
use steel_registry::game_events::GameEventRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{sound_events, vanilla_block_entity_types, vanilla_game_events};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use self::side_chain::SideChainPartBlock;
use crate::behavior::block::schedule_water_tick_if_waterlogged;
use crate::behavior::blocks::container::selectable_slot_container::SelectableSlotContainer;
use crate::behavior::{
    BlockBehavior, BlockEntityCreation, BlockHitResult, BlockPlaceContext, InteractionResult,
    InventoryAccess,
};
use crate::block_entity::BLOCK_ENTITIES;
use crate::block_entity::entities::{SHELF_SLOTS, ShelfBlockEntity};
use crate::entity::ai::path::PathComputationType;
use crate::fluid::is_water_fluid;
use crate::inventory::container::Container;
use crate::player::Player;
use crate::player::player_inventory::PlayerInventory;
use crate::world::game_event::GameEventContext;
use crate::world::{ScheduledTickAccess, SignalGetter as _, World};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const POWERED: &BoolProperty = &BlockStateProperties::POWERED;
const SIDE_CHAIN_PART: &EnumProperty<SideChainPart> = &BlockStateProperties::SIDE_CHAIN_PART;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const NO_ANALOG_OUTPUT: i32 = 0;

/// Vanilla `ShelfBlock`: shows three stacks, swapped one at a time by hand or,
/// while powered, a whole row against the hotbar.
#[block_behavior]
pub struct ShelfBlock {
    block: BlockRef,
}

impl ShelfBlock {
    /// Creates shelf behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    fn play_sound(world: &World, pos: BlockPos, sound: SoundEventRef) {
        world.play_block_sound(sound, pos, SOUND_VOLUME, SOUND_PITCH, None);
    }

    fn with_shelf<R>(
        world: &World,
        pos: BlockPos,
        f: impl FnOnce(&ShelfBlockEntity) -> R,
    ) -> Option<R> {
        let block_entity = world.get_block_entity(pos)?;
        block_entity.downcast_ref::<ShelfBlockEntity>().map(f)
    }

    /// Vanilla `swapSingleItem`: returns whether the shelf slot held anything.
    fn swap_single_item(
        player: &Player,
        shelf: &ShelfBlockEntity,
        hit_slot: usize,
        inv: &InventoryAccess,
    ) -> bool {
        let held = inv.with_item(mem::take);
        let creative_copy = player.has_infinite_materials().then(|| held.clone());
        let removed = shelf.swap_item_no_update(hit_slot, held);
        let removed_anything = !removed.is_empty();
        let new_inventory_item = match creative_copy {
            Some(copy) if !removed_anything => copy,
            _ => removed,
        };
        let event: Option<GameEventRef> = if new_inventory_item
            .get(USE_EFFECTS)
            .is_some_and(|effects| !effects.interact_vibrations)
        {
            None
        } else {
            Some(&vanilla_game_events::ITEM_INTERACT_FINISH)
        };
        inv.with_item(|item| *item = new_inventory_item);
        shelf.set_changed_with_event(event);
        removed_anything
    }

    /// Vanilla `swapHotbar`: swaps every slot of the powered row through `pos` with
    /// the rightmost hotbar slots.
    fn swap_hotbar(&self, world: &Arc<World>, pos: BlockPos, inv: &InventoryAccess) -> bool {
        let connected_blocks = self.all_blocks_connected_to(world, pos);
        let mut any_swapped = false;
        for (shelf_part_index, part_pos) in connected_blocks.iter().enumerate() {
            let parts_from_here = connected_blocks.len() - shelf_part_index;
            Self::with_shelf(world, *part_pos, |shelf_part| {
                for slot in 0..SHELF_SLOTS {
                    let Some(inventory_slot) = (usize::from(PlayerInventory::SELECTION_SIZE)
                        + slot)
                        .checked_sub(parts_from_here * SHELF_SLOTS)
                    else {
                        continue;
                    };
                    let placed = inv.with_inventory(|inventory| {
                        inventory.remove_item_no_update(inventory_slot)
                    });
                    let placed_anything = !placed.is_empty();
                    let removed = shelf_part.swap_item_no_update(slot, placed);
                    if placed_anything || !removed.is_empty() {
                        inv.with_inventory(|inventory| inventory.set_item(inventory_slot, removed));
                        any_swapped = true;
                    }
                }
                inv.with_inventory(Container::set_changed);
                shelf_part.set_changed_with_event(Some(&vanilla_game_events::ENTITY_INTERACT));
            });
        }
        any_swapped
    }
}

impl SelectableSlotContainer for ShelfBlock {
    const ROWS: i32 = 1;
    const COLUMNS: i32 = SHELF_SLOTS as i32;
}

impl SideChainPartBlock for ShelfBlock {
    const MAX_CHAIN_LENGTH: usize = 3;

    fn side_chain_part(&self, state: BlockStateId) -> SideChainPart {
        state.get_value(SIDE_CHAIN_PART)
    }

    fn set_side_chain_part(&self, state: BlockStateId, part: SideChainPart) -> BlockStateId {
        state.set_value(SIDE_CHAIN_PART, part)
    }

    fn facing(&self, state: BlockStateId) -> Direction {
        state.get_value(FACING)
    }

    fn is_connectable(&self, state: BlockStateId) -> bool {
        state.get_block().has_tag(&BlockTag::WOODEN_SHELVES)
            && state.try_get_value(POWERED).unwrap_or(false)
    }
}

impl BlockBehavior for ShelfBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(FACING, context.horizontal_direction().opposite())
                .set_value(
                    POWERED,
                    context.world.has_neighbor_signal(context.place_pos()),
                )
                .set_value(WATERLOGGED, context.is_water_source()),
        )
    }

    fn is_pathfindable(&self, state: BlockStateId, computation_type: PathComputationType) -> bool {
        computation_type == PathComputationType::Water
            && is_water_fluid(state.get_fluid_state().fluid_id)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::SHELF,
            level,
            pos,
            state,
        ))
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved_by_piston: bool,
    ) {
        world.update_neighbor_for_output_signal(pos, state.get_block());
        self.update_neighbors_after_powering_down(world, pos, state);
    }

    fn handle_neighbor_changed(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _source_block: BlockRef,
        _moved_by_piston: bool,
    ) {
        let signal = world.has_neighbor_signal(pos);
        if state.get_value(POWERED) == signal {
            return;
        }
        let mut new_state = state.set_value(POWERED, signal);
        if !signal {
            new_state = new_state.set_value(SIDE_CHAIN_PART, SideChainPart::Unconnected);
        }
        world.set_block(pos, new_state, UpdateFlags::UPDATE_ALL);
        let (sound, event) = if signal {
            (
                &sound_events::BLOCK_SHELF_ACTIVATE,
                &vanilla_game_events::BLOCK_ACTIVATE,
            )
        } else {
            (
                &sound_events::BLOCK_SHELF_DEACTIVATE,
                &vanilla_game_events::BLOCK_DEACTIVATE,
            )
        };
        Self::play_sound(world, pos, sound);
        world.game_event(event, pos, &GameEventContext::new(None, Some(new_state)));
    }

    fn on_place(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        old_state: BlockStateId,
        _moved_by_piston: bool,
    ) {
        if state.get_value(POWERED) {
            self.update_self_and_neighbors_on_powering_up(world, pos, state, old_state);
        } else {
            self.update_neighbors_after_powering_down(world, pos, state);
        }
    }

    fn use_item_on(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        hand: InteractionHand,
        hit_result: &BlockHitResult,
        inv: &mut InventoryAccess,
    ) -> InteractionResult {
        let has_shelf = Self::with_shelf(world, pos, |_| ()).is_some();
        if !has_shelf || hand == InteractionHand::OffHand {
            return InteractionResult::Pass;
        }
        let Some(hit_slot) = Self::hit_slot(hit_result, state.get_value(FACING)) else {
            return InteractionResult::Pass;
        };

        if state.get_value(POWERED) {
            let any_swapped = self.swap_hotbar(world, pos, inv);
            if !any_swapped {
                return InteractionResult::Consume;
            }
            Self::play_sound(world, pos, &sound_events::BLOCK_SHELF_MULTI_SWAP);
            return InteractionResult::SuccessServer;
        }

        let held_was_empty = inv.with_item(|item| item.is_empty());
        let Some(item_removed) = Self::with_shelf(world, pos, |shelf| {
            Self::swap_single_item(player, shelf, hit_slot, inv)
        }) else {
            return InteractionResult::Pass;
        };
        let sound = match (item_removed, held_was_empty) {
            (true, true) => &sound_events::BLOCK_SHELF_TAKE_ITEM,
            (true, false) => &sound_events::BLOCK_SHELF_SINGLE_SWAP,
            (false, true) => return InteractionResult::Pass,
            (false, false) => &sound_events::BLOCK_SHELF_PLACE_ITEM,
        };
        Self::play_sound(world, pos, sound);
        InteractionResult::SuccessServer
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        _direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        schedule_water_tick_if_waterlogged(state, world, pos);
        state
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
        direction: Direction,
    ) -> i32 {
        if direction != state.get_value(FACING).opposite() {
            return NO_ANALOG_OUTPUT;
        }
        Self::with_shelf(world, pos, |shelf| {
            (0..SHELF_SLOTS)
                .filter(|&slot| !shelf.item(slot).is_empty())
                .fold(NO_ANALOG_OUTPUT, |bits, slot| bits | 1 << slot)
        })
        .unwrap_or(NO_ANALOG_OUTPUT)
    }
}
