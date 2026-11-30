//! Brewing stand menu.
use std::array::from_fn;

use steel_registry::data_components::vanilla_components::BREWING_FUEL;
use steel_registry::recipe::{PotionIngredient, vanilla_recipe_property_sets};
use steel_registry::{REGISTRY, item_stack::ItemStack, vanilla_menu_types};
use steel_utils::{DowncastType, DowncastTypeKey, locks::Shared};

use crate::block_entity::entities::{
    BOTTLE_SLOTS, BrewingStandContainer, FUEL_SLOT, INGREDIENT_SLOT,
};
use crate::inventory::menu::builder::SectionKind;
use crate::inventory::prelude::*;
use crate::inventory::slots::BrewingPotionSlot;
use crate::player::player_inventory::{PlayerInventory, Prediction};

/// Vanilla `BrewingStandMenu.FuelSlot.mayPlaceItem`.
fn is_fuel(stack: &ItemStack) -> bool {
    stack.has(BREWING_FUEL)
}

/// Vanilla `BrewingStandMenu.IngredientsSlot.mayPlace`.
fn is_ingredient(stack: &ItemStack) -> bool {
    REGISTRY
        .recipes
        .property_set(&vanilla_recipe_property_sets::BREWING_REAGENTS)
        .test(stack)
}

/// Builds the brewing stand menu over a brewing stand's container.
#[must_use]
pub fn brewing_stand(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    container: ContainerRef,
) -> Menu {
    let mut builder = MenuBuilder::new(&vanilla_menu_types::BREWING_STAND, container_id);

    let bottles = builder.section_at(
        container.clone(),
        0..BOTTLE_SLOTS,
        SectionKind::custom(|container, index| {
            Box::new(BrewingPotionSlot::new(container.clone(), index))
        }),
    );
    let ingredient = builder.section_at(
        container.clone(),
        [INGREDIENT_SLOT],
        SectionKind::restricted(|_index, stack| is_ingredient(stack)),
    );
    let fuel = builder.section_at(
        container.clone(),
        [FUEL_SLOT],
        SectionKind::restricted(|_index, stack| is_fuel(stack)),
    );
    let data = from_fn(|_| builder.data_slot(0));
    let player = builder.player_inventory(&inventory);

    builder.build(BrewingStandKind {
        container,
        bottles,
        ingredient,
        fuel,
        player,
        data,
    })
}

/// Per-menu brewing stand state: its sections and progress data slots.
pub struct BrewingStandKind {
    container: ContainerRef,
    bottles: Section,
    ingredient: Section,
    fuel: Section,
    player: PlayerInventorySections,
    /// Brew time, fuel, total brew time, total fuel.
    data: [DataSlot; 4],
}

// SAFETY: This Steel-owned key uniquely identifies brewing stand menu behavior.
unsafe impl DowncastType for BrewingStandKind {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:menu/brewing_stand");
}

/// Outcome of vanilla `quickMoveStack`'s routing for player-inventory slots.
enum QuickMove {
    /// Vanilla returns `ItemStack.EMPTY` straight away, skipping the shared tail.
    StopAfter,
    /// Vanilla continues to the shared tail (`setChanged`, count check, `onTake`).
    Continue,
}

impl BrewingStandKind {
    fn update_data(&self, behavior: &mut MenuBehavior, guard: &ContainerLockGuard) {
        let Some(container) =
            guard.get_typed::<BrewingStandContainer>(self.container.container_id())
        else {
            return;
        };
        for (slot, value) in self.data.into_iter().zip(container.data()) {
            slot.set(behavior, value);
        }
    }

    fn move_to(
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        remaining: &mut ItemStack,
        target: Section,
        direction: FillDirection,
    ) -> bool {
        behavior.move_item_stack_to(
            guard,
            slot_index,
            remaining,
            target.start(),
            target.end(),
            direction,
        )
    }

    /// Vanilla's routing for a click on a player-inventory slot.
    fn route_from_player(
        &self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        clicked: &ItemStack,
        remaining: &mut ItemStack,
    ) -> QuickMove {
        if is_fuel(clicked) {
            if Self::move_to(
                behavior,
                guard,
                slot_index,
                remaining,
                self.fuel,
                FillDirection::Forward,
            ) {
                // Vanilla returns early after moving fuel, without the shared tail.
                return QuickMove::StopAfter;
            }
            if is_ingredient(remaining)
                && !Self::move_to(
                    behavior,
                    guard,
                    slot_index,
                    remaining,
                    self.ingredient,
                    FillDirection::Forward,
                )
            {
                return QuickMove::StopAfter;
            }
            return QuickMove::Continue;
        }
        let target = if is_ingredient(remaining) {
            self.ingredient
        } else if PotionIngredient::is_potion_input(clicked) {
            self.bottles
        } else if self.player.main().contains(slot_index) {
            self.player.hotbar()
        } else if self.player.hotbar().contains(slot_index) {
            self.player.main()
        } else {
            self.player.all()
        };
        if Self::move_to(
            behavior,
            guard,
            slot_index,
            remaining,
            target,
            FillDirection::Forward,
        ) {
            QuickMove::Continue
        } else {
            QuickMove::StopAfter
        }
    }
}

impl MenuKind for BrewingStandKind {
    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        self.container.still_valid(player)
    }

    fn on_open(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
        self.update_data(behavior, guard);
    }

    fn on_tick(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
        self.update_data(behavior, guard);
    }

    /// Vanilla `BrewingStandMenu.quickMoveStack`.
    fn quick_move(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> Option<ItemStack> {
        if slot_index >= behavior.slots().len() {
            return Some(ItemStack::empty());
        }
        let mut clicked = behavior.slots()[slot_index].get_item(guard).clone();
        if clicked.is_empty() {
            return Some(ItemStack::empty());
        }
        let mut remaining = clicked.clone();

        if self.player.all().contains(slot_index) {
            let outcome =
                self.route_from_player(behavior, guard, slot_index, &clicked, &mut remaining);
            behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
            if matches!(outcome, QuickMove::StopAfter) {
                return Some(ItemStack::empty());
            }
        } else {
            if !Self::move_to(
                behavior,
                guard,
                slot_index,
                &mut remaining,
                self.player.all(),
                FillDirection::Backward,
            ) {
                return Some(ItemStack::empty());
            }
            behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
            let taken = clicked.copy_with_count(clicked.count() - remaining.count());
            behavior.slots()[slot_index].on_quick_craft(&taken, player);
        }

        if remaining.count() == clicked.count() {
            return Some(ItemStack::empty());
        }
        // Vanilla passes the pre-move copy to `onTake`.
        if let Some(remainder) = behavior.slots()[slot_index].on_take(guard, &mut clicked, player) {
            player.add_item_or_drop_with_guard(guard, remainder, Prediction::Predicted);
        }
        Some(clicked)
    }
}
