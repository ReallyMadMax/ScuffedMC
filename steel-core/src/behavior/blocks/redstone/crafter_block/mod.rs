//! Crafter block behavior.

#[cfg(test)]
mod tests;

use std::mem;
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, Direction, EnumProperty, FrontAndTop,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::recipe::vanilla_recipe_types;
use steel_registry::{REGISTRY, level_events, sound_events, vanilla_block_entity_types};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, translations};

use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::block::{BlockBehavior, BlockEntityCreation};
use crate::behavior::dispense::spawn_item;
use crate::behavior::{
    BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess, PlacementSource,
};
use crate::block_entity::entities::{CrafterBlockEntity, with_container_at};
use crate::block_entity::{BLOCK_ENTITIES, BlockEntityTicker, RandomizableContainer as _};
use crate::entity::Entity as _;
use crate::inventory::menu::kinds::crafter_menu;
use crate::inventory::recipe_manager::{remaining_items_for, with_saved_map_data};
use crate::nameable::Nameable as _;
use crate::player::Player;
use crate::world::{SignalGetter as _, World};

const CRAFTING: &BoolProperty = &BlockStateProperties::CRAFTING;
const TRIGGERED: &BoolProperty = &BlockStateProperties::TRIGGERED;
const ORIENTATION: &EnumProperty<FrontAndTop> = &BlockStateProperties::ORIENTATION;
/// Vanilla `CrafterBlock.MAX_CRAFTING_TICKS`: how long the crafting texture shows.
const MAX_CRAFTING_TICKS: i32 = 6;
/// Vanilla `CrafterBlock.CRAFTING_TICK_DELAY`.
const CRAFTING_TICK_DELAY: i32 = 4;
/// How far in front of the crafter's center ejected items appear.
const ITEM_SPAWN_OFFSET: f64 = 0.7;
/// Vanilla `DefaultDispenseItemBehavior.spawnItem` accuracy used by crafters.
const ITEM_SPAWN_ACCURACY: f64 = 6.0;
const NO_EVENT_DATA: i32 = 0;
const LOCKED_SOUND_VOLUME: f32 = 1.0;
const LOCKED_SOUND_PITCH: f32 = 1.0;

/// Vanilla `CrafterBlock`: crafts its grid's recipe on a redstone pulse.
///
/// Vanilla looks recipes up through a ten-entry `RecipeCache`; that cache only avoids
/// repeated searches, so Steel matches directly with the same result. (A cached miss
/// for a map whose saved data is created later is the one case it could differ.)
#[block_behavior]
pub struct CrafterBlock {
    block: BlockRef,
}

impl CrafterBlock {
    /// Creates crafter behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    fn with_crafter<R>(
        world: &World,
        pos: BlockPos,
        f: impl FnOnce(&CrafterBlockEntity) -> R,
    ) -> Option<R> {
        let block_entity = world.get_block_entity(pos)?;
        block_entity.downcast_ref::<CrafterBlockEntity>().map(f)
    }

    /// Vanilla `dispenseFrom`.
    fn dispense_from(state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        Self::with_crafter(world, pos, |crafter| {
            let input = with_saved_map_data(crafter.craft_input(), world);
            let recipe = REGISTRY
                .recipes
                .find_match(&vanilla_recipe_types::CRAFTING, &input);
            let Some(recipe) = recipe else {
                world.level_event(level_events::SOUND_CRAFTER_FAIL, pos, NO_EVENT_DATA, None);
                return;
            };
            let mut results = recipe.data().assemble(&input);
            if results.is_empty() {
                world.level_event(level_events::SOUND_CRAFTER_FAIL, pos, NO_EVENT_DATA, None);
                return;
            }

            crafter.set_crafting_ticks_remaining(MAX_CRAFTING_TICKS);
            world.set_block(
                pos,
                state.set_value(CRAFTING, true),
                UpdateFlags::UPDATE_CLIENTS,
            );
            ITEM_BEHAVIORS
                .get_behavior(results.item())
                .on_crafted_post_process(&mut results, world);
            Self::dispense_item(world, pos, crafter, results, state);
            for remaining in remaining_items_for(recipe, &input) {
                if !remaining.is_empty() {
                    Self::dispense_item(world, pos, crafter, remaining, state);
                }
            }
            crafter.consume_ingredients();
        });
    }

    /// Vanilla `dispenseItem`: fills the container in front, then ejects the rest.
    fn dispense_item(
        world: &Arc<World>,
        pos: BlockPos,
        crafter: &CrafterBlockEntity,
        results: ItemStack,
        state: BlockStateId,
    ) {
        let direction = state.get_value(ORIENTATION).front();
        let into_pos = pos.relative(direction);
        let into_is_crafter = Self::with_crafter(world, into_pos, |_| ()).is_some();
        let mut remaining = results;
        with_container_at(
            world,
            into_pos,
            &crafter.container(),
            direction.opposite(),
            |into| {
                if into_is_crafter || remaining.count() > into.max_stack_size_for(&remaining) {
                    while !remaining.is_empty() {
                        if !into.add_item(remaining.copy_with_count(1)).is_empty() {
                            break;
                        }
                        remaining.shrink(1);
                    }
                } else {
                    while !remaining.is_empty() {
                        let old_size = remaining.count();
                        remaining = into.add_item(mem::take(&mut remaining));
                        if old_size == remaining.count() {
                            break;
                        }
                    }
                }
            },
        );

        if remaining.is_empty() {
            return;
        }
        let spawn_pos = pos.get_center() + DVec3::from(direction.offset_vec()) * ITEM_SPAWN_OFFSET;
        spawn_item(world, remaining, ITEM_SPAWN_ACCURACY, direction, spawn_pos);
        // TODO: Trigger `CriteriaTriggers.CRAFTER_RECIPE_CRAFTED` for players within
        // vanilla's 17-block box once advancement criteria exist.
        world.level_event(level_events::SOUND_CRAFTER_CRAFT, pos, NO_EVENT_DATA, None);
        world.level_event(
            level_events::PARTICLES_SHOOT_WHITE_SMOKE,
            pos,
            direction.get_3d_data_value(),
            None,
        );
    }

    fn open(world: &Arc<World>, pos: BlockPos, player: &Player) {
        let Some(block_entity) = world.get_block_entity(pos) else {
            return;
        };
        let Some(crafter) = block_entity.downcast_ref::<CrafterBlockEntity>() else {
            return;
        };
        let title = crafter.name();
        if !crafter.can_open(player) {
            if !player.is_spectator() {
                player.send_overlay_message(
                    &translations::CONTAINER_IS_LOCKED
                        .message([title])
                        .component(),
                );
                world.play_sound_at(
                    &sound_events::BLOCK_CHEST_LOCKED,
                    SoundSource::Blocks,
                    pos.get_center(),
                    LOCKED_SOUND_VOLUME,
                    LOCKED_SOUND_PITCH,
                    None,
                );
            }
            return;
        }
        if let Err(error) = crafter.unpack_loot_table(Some(player)) {
            log::error!("Could not unpack crafter loot at {pos:?}: {error}");
            return;
        }
        let container = crafter.container();
        let data = crafter.data();
        let inventory = Arc::clone(&player.inventory);
        let crafter = Arc::clone(&block_entity);
        player.open_menu(title, move |context| {
            crafter_menu(inventory, context.container_id, crafter, container, data)
        });
    }
}

impl BlockBehavior for CrafterBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        let front = context.get_nearest_looking_direction().opposite();
        let top = match front {
            Direction::Down => context.horizontal_direction().opposite(),
            Direction::Up => context.horizontal_direction(),
            Direction::North | Direction::South | Direction::West | Direction::East => {
                Direction::Up
            }
        };
        Some(
            self.block
                .default_state()
                .set_value(ORIENTATION, FrontAndTop::from_front_and_top(front, top)?)
                .set_value(
                    TRIGGERED,
                    context.world.has_neighbor_signal(context.place_pos()),
                ),
        )
    }

    fn set_placed_by(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _source: &PlacementSource<'_>,
    ) {
        if state.get_value(TRIGGERED) {
            world.schedule_block_tick_default(pos, self.block, CRAFTING_TICK_DELAY);
        }
    }

    fn handle_neighbor_changed(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _source_block: BlockRef,
        _moved_by_piston: bool,
    ) {
        let should_trigger = world.has_neighbor_signal(pos);
        let is_triggered = state.get_value(TRIGGERED);
        if should_trigger && !is_triggered {
            world.schedule_block_tick_default(pos, self.block, CRAFTING_TICK_DELAY);
            world.set_block(
                pos,
                state.set_value(TRIGGERED, true),
                UpdateFlags::UPDATE_CLIENTS,
            );
            Self::with_crafter(world, pos, |crafter| crafter.set_triggered(true));
        } else if !should_trigger && is_triggered {
            world.set_block(
                pos,
                state.set_value(TRIGGERED, false).set_value(CRAFTING, false),
                UpdateFlags::UPDATE_CLIENTS,
            );
            Self::with_crafter(world, pos, |crafter| crafter.set_triggered(false));
        }
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        Self::dispense_from(state, world, pos);
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::CRAFTER,
            level,
            pos,
            state,
        ))
    }

    fn get_block_entity_ticker(
        &self,
        _world: &Arc<World>,
        _state: BlockStateId,
        block_entity_type: BlockEntityTypeRef,
    ) -> Option<BlockEntityTicker> {
        BlockEntityTicker::for_matching_entity_tick(
            block_entity_type,
            &vanilla_block_entity_types::CRAFTER,
        )
    }

    fn affect_neighbors_after_removal(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved_by_piston: bool,
    ) {
        world.update_neighbor_for_output_signal(pos, self.block);
    }

    fn use_without_item(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit_result: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        Self::open(world, pos, player);
        InteractionResult::Success
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    fn get_analog_output_signal(
        &self,
        _state: BlockStateId,
        world: &World,
        pos: BlockPos,
        _direction: Direction,
    ) -> i32 {
        Self::with_crafter(world, pos, CrafterBlockEntity::redstone_signal).unwrap_or(0)
    }
}
