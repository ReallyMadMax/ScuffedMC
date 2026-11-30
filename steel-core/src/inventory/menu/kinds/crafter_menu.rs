//! Crafter menu (vanilla `CrafterMenu`, menu type `crafter_3x3`).
//!
//! Layout: slots 0-8 are the crafter grid, 9-35 the main inventory, 36-44 the
//! hotbar, and 45 the display-only recipe result.

use std::array::from_fn;
use std::sync::Arc;

use steel_registry::recipe::{CraftingInput, vanilla_recipe_types};
use steel_registry::{REGISTRY, vanilla_menu_types};
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};

use crate::block_entity::SharedBlockEntity;
use crate::block_entity::entities::{
    CRAFTER_DATA_COUNT, CRAFTER_HEIGHT, CRAFTER_SLOTS, CRAFTER_WIDTH, CrafterBlockEntity,
    CrafterData,
};
use crate::inventory::container::ResultContainer;
use crate::inventory::prelude::*;
use crate::inventory::recipe_manager::with_saved_map_data;
use crate::inventory::slots::{CrafterSlot, NonInteractiveResultSlot};
use crate::player::player_inventory::PlayerInventory;

/// Builds the crafter menu over `crafter`, which must be a [`CrafterBlockEntity`].
#[must_use]
pub fn crafter_menu(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    crafter: SharedBlockEntity,
    container: ContainerRef,
    data: Arc<CrafterData>,
) -> Menu {
    let mut builder = MenuBuilder::new(&vanilla_menu_types::CRAFTER_3X3, container_id);
    let slot_data = Arc::clone(&data);
    let grid = builder.section_at(
        container.clone(),
        0..CRAFTER_SLOTS,
        SectionKind::custom(move |container, index| {
            Box::new(CrafterSlot::new(
                container.clone(),
                index,
                Arc::clone(&slot_data),
            ))
        }),
    );
    let player = builder.player_inventory(&inventory);
    let result_container = ResultContainer::new().into_shared();
    builder.section_at(
        ContainerRef::from(Arc::clone(&result_container)),
        [0],
        SectionKind::custom(|container, index| {
            Box::new(NonInteractiveResultSlot::new(container.clone(), index))
        }),
    );
    let data_slots = from_fn(|index| builder.data_slot(data_slot_value(&data, index)));
    let last_slots = vec![ItemStack::empty(); builder.slot_count()];

    // Vanilla `CrafterMenu.quickMoveStack`.
    builder.route(grid, player.all(), FillDirection::Backward);
    builder.route(player.all(), grid, FillDirection::Forward);

    builder.build(CrafterKind {
        crafter,
        container,
        result_container,
        data,
        data_slots,
        last_slots,
    })
}

fn data_slot_value(data: &CrafterData, index: usize) -> i16 {
    i16::try_from(data.get(index)).unwrap_or_default()
}

/// Per-menu crafter state: the grid, the previewed result, and the synced slot states.
pub struct CrafterKind {
    crafter: SharedBlockEntity,
    container: ContainerRef,
    result_container: Shared<ResultContainer>,
    data: Arc<CrafterData>,
    data_slots: [DataSlot; CRAFTER_DATA_COUNT],
    /// Vanilla `lastSlots`: every menu slot as of the last broadcast.
    last_slots: Vec<ItemStack>,
}

// SAFETY: This Steel-owned key uniquely identifies crafter menu behavior.
unsafe impl DowncastType for CrafterKind {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:menu/crafter");
}

impl CrafterKind {
    /// The crafter this menu shows (vanilla `getContainer`).
    #[must_use]
    pub fn crafter(&self) -> Option<&CrafterBlockEntity> {
        self.crafter.downcast_ref::<CrafterBlockEntity>()
    }

    /// Vanilla `refreshRecipeResult` in `player`'s world.
    fn refresh_recipe_result(&self, guard: &mut ContainerLockGuard, player: &Player) {
        let Some(grid) = guard.get(self.container.container_id()) else {
            return;
        };
        let input = with_saved_map_data(
            CraftingInput::positioned(CRAFTER_WIDTH, CRAFTER_HEIGHT, grid.items().to_vec()).input,
            &player.get_world(),
        );
        let result = REGISTRY
            .recipes
            .find_match(&vanilla_recipe_types::CRAFTING, &input)
            .map_or_else(ItemStack::empty, |recipe| recipe.data().assemble(&input));
        guard.set_item(ContainerId::from_arc(&self.result_container), 0, result);
    }

    fn snapshot_slots(&mut self, behavior: &MenuBehavior, guard: &ContainerLockGuard) {
        self.last_slots = behavior
            .slots()
            .iter()
            .map(|slot| slot.get_item(guard).clone())
            .collect();
    }

    fn update_data(&self, behavior: &mut MenuBehavior) {
        for (index, slot) in self.data_slots.into_iter().enumerate() {
            slot.set(behavior, data_slot_value(&self.data, index));
        }
    }
}

impl MenuKind for CrafterKind {
    fn opened_containers(&self) -> smallvec::SmallVec<[ContainerId; 2]> {
        smallvec::smallvec![self.container.container_id()]
    }

    /// Vanilla's constructor sets the result up, then adding the menu as its own
    /// listener records every slot.
    fn on_open(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        player: &Player,
    ) {
        self.update_data(behavior);
        self.refresh_recipe_result(guard, player);
        self.snapshot_slots(behavior, guard);
    }

    /// Vanilla `CrafterMenu.slotChanged`: any slot that differs from the last
    /// broadcast, a player slot or automation filling the grid included, sets the
    /// result up again.
    fn on_broadcast(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        player: &Player,
    ) {
        let changed = behavior
            .slots()
            .iter()
            .zip(&self.last_slots)
            .any(|(slot, last)| !ItemStack::matches(slot.get_item(guard), last));
        if !changed {
            return;
        }
        self.refresh_recipe_result(guard, player);
        self.snapshot_slots(behavior, guard);
    }

    fn on_tick(
        &mut self,
        behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
        self.update_data(behavior);
    }

    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        self.container.still_valid(player)
    }
}

#[cfg(test)]
mod tests;
