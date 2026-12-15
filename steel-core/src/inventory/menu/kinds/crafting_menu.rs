//! Crafting table menu (3x3 grid).
//!
//! Slot layout (46 total):
//! - Slot 0: Result
//! - Slots 1-9: 3x3 grid
//! - Slots 10-36: Main inventory (27)
//! - Slots 37-45: Hotbar (9)

use crate::recipe_book::place::{self, PostPlaceAction, RecipePlacement};
use std::sync::Arc;

use smallvec::{SmallVec, smallvec};

use crate::heritage::powers::wand;
use crate::inventory::container::{CraftingContainer, ResultContainer};
use crate::inventory::prelude::*;
use crate::inventory::slots::CraftingHandler;
use crate::player::player_inventory::{PlayerInventory, Prediction};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_blocks;
use steel_registry::vanilla_menu_types;
use steel_utils::BlockPos;
use steel_utils::locks::IntoShared;
use steel_utils::locks::Shared;

/// Builds the crafting table menu with a 3x3 grid.
#[must_use]
pub fn crafting(inventory: Shared<PlayerInventory>, container_id: u8, block_pos: BlockPos) -> Menu {
    let crafting_container = CraftingContainer::new(3, 3).into_shared();
    let result_container = ResultContainer::new().into_shared();

    let handler = CraftingHandler::new(
        Arc::clone(&crafting_container),
        Arc::clone(&result_container),
        3,
    );

    let mut builder = MenuBuilder::new(&vanilla_menu_types::CRAFTING, container_id);
    let result = builder.crafting_result_slot(handler.clone());
    let grid = builder.section_all(crafting_container);
    let player = builder.player_inventory(&inventory);

    // The result slot shift-clicks through `CraftingKind::quick_move`.
    builder.route(grid, player.all(), FillDirection::Forward);
    builder.route(
        player.main(),
        [grid, player.hotbar()],
        FillDirection::Forward,
    );
    builder.route(
        player.hotbar(),
        [grid, player.main()],
        FillDirection::Forward,
    );
    builder.drain(grid);

    builder.build(CraftingKind {
        editing: None,
        result_container,
        result,
        player,
        block_pos,
        handler,
    })
}

/// Per-menu crafting state: result container, table position, and recipe handler.
pub struct CraftingKind {
    /// Snapshot for preserving a name, mana and other data on an unchanged wand.
    /// The real ingredients live in the grid until consumed or returned.
    editing: Option<ItemStack>,
    /// The result container.
    result_container: Shared<ResultContainer>,
    /// The result (slot 0).
    result: Section,
    player: PlayerInventorySections,
    /// The crafting table block position.
    block_pos: BlockPos,
    handler: CraftingHandler,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for CraftingKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/crafting");
}

impl MenuKind for CraftingKind {
    /// Vanilla `handlePlacement`.
    fn handle_recipe_placement(
        &mut self,
        behavior: &mut MenuBehavior,
        request: RecipePlacement,
        player: &Player,
    ) -> Option<PostPlaceAction> {
        Some(place::place_crafting_recipe(
            behavior,
            player,
            &self.handler,
            request,
        ))
    }

    /// Prevents taking from the result slot during pickup-all.
    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, slot_index: usize) -> bool {
        !self.result.contains(slot_index)
    }

    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        still_valid_block(
            &player.get_world(),
            self.block_pos,
            &vanilla_blocks::CRAFTING_TABLE,
            player,
        )
    }

    fn finish_edit(&mut self) -> Option<ItemStack> {
        let original = self.editing.take()?;
        let preview = self.result_container.lock().get_item(0).clone();
        let grid = self.handler.crafting_container();
        let mut table = grid.lock();
        // The preview alone cannot authorize a return. Check the live inputs
        // again so a taken result or a partial edit cannot duplicate the wand.
        let result = wand::craft(table.items())?;
        if !wand::is_wand(&result) || !ItemStack::matches(&result, &preview) {
            return None;
        }
        let mut saved = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        saved[4] = original;
        let unchanged = wand::unpack(&saved)?
            .iter()
            .zip(table.items())
            .all(|(a, b)| {
                (a.is_empty() && b.is_empty()) || ItemStack::is_same_item_same_components(a, b)
            });
        for i in 0..9 {
            table.remove_item(i, 1);
        }
        Some(if unchanged {
            std::mem::take(&mut saved[4])
        } else {
            result
        })
    }

    /// Clears the virtual result on close. The grid is drained by [`Menu::removed`].
    fn removed(&mut self, _behavior: &mut MenuBehavior, _player: &Player) {
        self.result_container.lock().set_item(0, ItemStack::empty());
    }

    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![self.handler.crafting_id()]
    }

    fn slots_changed(
        &mut self,
        _behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _container: ContainerId,
        player: &Player,
    ) {
        if player
            .server
            .upgrade()
            .is_some_and(|s| s.heritage.is_some())
            && let Some(table) =
                guard.get_typed_mut::<CraftingContainer>(self.handler.crafting_id())
        {
            if let Some(inputs) = wand::unpack(table.items()) {
                self.editing = Some(table.get_item(4).clone());
                for (slot, item) in inputs.into_iter().enumerate() {
                    table.set_item(slot, item);
                }
            } else if table.get_item(4).is_empty() {
                self.editing = None;
            }
        }
        self.handler.update_result(guard, player);
    }

    /// Vanilla `CraftingMenu.quickMoveStack` for the result slot, which drops
    /// what does not fit. Other slots use the route table.
    fn quick_move(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> Option<ItemStack> {
        if !self.result.contains(slot_index) {
            return None;
        }
        let Some((clicked, remaining)) =
            behavior.quick_move_crafted_result(guard, slot_index, self.player.all(), player)
        else {
            return Some(ItemStack::empty());
        };
        if !remaining.is_empty() {
            let _ =
                guard.run_unlocked(|| player.drop_item(remaining, false, Prediction::Predicted));
        }
        Some(clicked)
    }
}

#[cfg(test)]
mod tests;
