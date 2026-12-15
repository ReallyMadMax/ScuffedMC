//! Contains the Menu API

mod behavior;
mod builder;
mod grid;
mod kind;
pub mod kinds;
mod layout;

use crate::player::player_inventory::Prediction;
use std::sync::Arc;

use smallvec::SmallVec;

use crate::inventory::container::Container;
pub use behavior::MenuBehavior;
pub use builder::{
    ContainerSlots, DataSlot, FakeResultRemainderPolicy, FillDirection, IntoSections, MenuBuilder,
    PlayerInventorySections, Section, SectionKind, SectionSource, SlotFactory,
};
pub(crate) use grid::GRID_WIDTH;
pub use grid::{ColSpan, GridPlacer, PlacementBuilder, Rect, Region, RowSpan, SpanBounds};
pub use kind::{MenuKind, still_valid_block};
pub(crate) use layout::MenuLayout;
#[cfg(test)]
use steel_utils::locks::Shared;

use std::fmt;
use std::mem;

use steel_registry::recipe::UntypedRecipeRef;
use steel_registry::{
    equipment::EquipmentSlot, item_stack::ItemStack, menu_type::MenuTypeRef,
    mob_effect::MobEffectRef,
};
use steel_utils::{Downcast as _, types::GameType};

use crate::recipe_book::place::{PostPlaceAction, RecipePlacement};

use crate::inventory::container::CraftingContainer;
use crate::inventory::menu::kinds::InventoryKind;
use crate::loot::LootResult;
use crate::{
    entity::{LivingEntity, SharedEntity},
    inventory::lock::{ContainerId, ContainerLockGuard, ContainerRef},
    inventory::slots::{ArmorSlot, Slot},
    player::{Player, advancement::triggers},
};

use crate::inventory::click::{Click, ClickOutcome, SwapTarget, can_item_quick_replace};

/// A menu opened by a player: the shared click machinery plus one
/// [`MenuKind`].
///
/// The single concrete menu type. It owns the [`MenuBehavior`], the
/// `MenuLayout`, and a boxed [`MenuKind`]. Click handlers are inherent methods.
///
/// Vanilla containers call `slotsChanged` while they change. Steel's listened
/// containers count their changes instead (see [`Container::menu_change_count`]),
/// and the menu hands them to [`MenuKind::slots_changed`] after each operation and
/// between the repeated takes of one shift-click, Ctrl+Q or double-click, the only
/// places where vanilla reads a result again within one operation.
pub struct Menu {
    behavior: MenuBehavior,
    layout: MenuLayout,
    kind: Box<dyn MenuKind>,
    overrides_player_slots: bool,
    /// Each container the kind listens to, with the change count it last handled.
    listened: SmallVec<[(ContainerId, u32); 2]>,
}

impl fmt::Debug for Menu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Menu")
            .field("behavior", &self.behavior)
            .field("kind", &self.kind.downcast_type_key())
            .finish_non_exhaustive()
    }
}

impl Menu {
    /// Assembles a menu from its parts.
    pub(super) fn from_parts(
        behavior: MenuBehavior,
        layout: MenuLayout,
        kind: Box<dyn MenuKind>,
        overrides_player_slots: bool,
    ) -> Self {
        let listened = {
            let guard = behavior.lock_storage();
            kind.listened_containers()
                .into_iter()
                .map(|container| {
                    let Some(locked) = guard.get(container) else {
                        panic!(
                            "listened container {container:?} is not one of the menu's containers"
                        );
                    };
                    (container, locked.menu_change_count())
                })
                .collect()
        };
        Self {
            behavior,
            layout,
            kind,
            overrides_player_slots,
            listened,
        }
    }

    /// Returns a reference to the shared menu behavior.
    #[must_use]
    pub const fn behavior(&self) -> &MenuBehavior {
        &self.behavior
    }

    /// Returns a mutable reference to the shared menu behavior.
    pub const fn behavior_mut(&mut self) -> &mut MenuBehavior {
        &mut self.behavior
    }

    /// Returns a reference to this menu's kind.
    #[must_use]
    pub fn kind(&self) -> &dyn MenuKind {
        self.kind.as_ref()
    }

    /// Returns a mutable reference to this menu's kind.
    pub fn kind_mut(&mut self) -> &mut dyn MenuKind {
        self.kind.as_mut()
    }

    /// The container ID for this menu (0 for the player inventory).
    #[must_use]
    pub const fn container_id(&self) -> u8 {
        self.behavior.container_id()
    }

    /// The menu type for the open-screen packet, or `None` for the player's own
    /// inventory.
    #[must_use]
    pub const fn menu_type(&self) -> Option<MenuTypeRef> {
        self.behavior.menu_type()
    }

    /// Returns whether this menu paints over the client's standard player slots.
    #[must_use]
    pub const fn overrides_player_slots(&self) -> bool {
        self.overrides_player_slots
    }

    /// Returns true if this menu is still valid for the player.
    #[must_use]
    pub fn still_valid(&self, player: &Player) -> bool {
        self.kind.still_valid(&self.behavior, player)
    }

    /// Returns true if the item can be taken from the slot during pickup all.
    #[must_use]
    pub fn can_take_item_for_pick_all(&self, carried: &ItemStack, slot_index: usize) -> bool {
        self.kind.can_take_item_for_pick_all(carried, slot_index)
    }

    /// Vanilla `broadcastChanges`: runs the kind's slot listener, then syncs changed
    /// slots, the carried item and data slots to `player`.
    pub fn broadcast_changes(&mut self, player: &Player) {
        let Ok(mut guard) = self.behavior.lock_all_containers() else {
            return;
        };
        let Self { behavior, kind, .. } = self;
        kind.on_broadcast(behavior, &mut guard, player);
        let changed = behavior
            .take_changed_player_inventory_slots(&guard, ContainerId::from_arc(&player.inventory));
        behavior.broadcast_locked_changes(guard, &player.connection);
        // The trigger reads the inventory, so it runs once the containers are unlocked.
        for stack in &changed {
            triggers::inventory_changed(player, stack);
        }
    }

    /// Vanilla `broadcastFullState`: runs the kind's slot listener, then resends
    /// every slot, the carried item and all data slots to `player`.
    pub(crate) fn broadcast_full_state(&mut self, player: &Player) {
        let changed = {
            let Ok(mut guard) = self.behavior.lock_all_containers() else {
                return;
            };
            let Self { behavior, kind, .. } = self;
            kind.on_broadcast(behavior, &mut guard, player);
            behavior.take_changed_player_inventory_slots(
                &guard,
                ContainerId::from_arc(&player.inventory),
            )
        };
        for stack in &changed {
            triggers::inventory_changed(player, stack);
        }
        self.behavior.send_all_data_to_remote(&player.connection);
    }

    /// Vanilla `slotsChanged(container)` called directly, as `/clear` does with the
    /// player inventory. Changes the listened containers reported are handled first.
    pub(crate) fn slots_changed(&mut self, container: ContainerId, player: &Player) {
        let Ok(mut guard) = self.behavior.lock_all_containers() else {
            return;
        };
        self.handle_container_changes(&mut guard, player);
        let Self { behavior, kind, .. } = self;
        kind.slots_changed(behavior, &mut guard, container, player);
    }

    /// Hands each listened container that reported a change since it was last
    /// handled to [`MenuKind::slots_changed`], in the kind's listening order.
    fn handle_container_changes(&mut self, guard: &mut ContainerLockGuard, player: &Player) {
        let Self {
            behavior,
            kind,
            listened,
            ..
        } = self;
        for (container, handled) in listened.iter_mut() {
            let Some(reported) = guard.get(*container).map(Container::menu_change_count) else {
                continue;
            };
            if reported == *handled {
                continue;
            }
            *handled = reported;
            kind.slots_changed(behavior, guard, *container, player);
        }
    }

    /// Forwards a beacon effect selection from the set-beacon packet.
    pub fn update_effects(
        &mut self,
        primary: Option<MobEffectRef>,
        secondary: Option<MobEffectRef>,
        player: &Player,
    ) -> bool {
        let accepted = {
            let Ok(mut guard) = self.behavior.lock_all_containers() else {
                return false;
            };
            let accepted =
                self.kind
                    .on_update_effects(&mut self.behavior, &mut guard, primary, secondary);
            self.handle_container_changes(&mut guard, player);
            accepted
        };
        self.broadcast_changes(player);
        accepted
    }

    /// Called when the menu is closed. Hands the carried item and input sections
    /// back to the player, then runs the kind's cleanup. Items drop into the
    /// world if the player can't take them (see
    /// [`Player::returns_menu_items_to_inventory`]).
    pub fn removed(&mut self, player: &Player) {
        let return_to_inventory = player.returns_menu_items_to_inventory();

        let carried = mem::take(self.behavior.carried_mut());
        for item in self
            .kind
            .finish_edit()
            .into_iter()
            .chain(std::iter::once(carried))
        {
            if item.is_empty() {
                continue;
            }
            if return_to_inventory {
                player.add_item_or_drop(item, Prediction::ServerOnly);
            } else {
                let _ = player.drop_item(item, false, Prediction::ServerOnly);
            }
        }
        self.layout
            .return_drained_items(&self.behavior, player, return_to_inventory);

        let Self { behavior, kind, .. } = self;
        kind.removed(behavior, player);
    }

    /// Applies a client rename to the menu's kind. A no-op for kinds without a
    /// rename input.
    pub fn set_item_name(&mut self, name: impl Into<String>, player: &Player) {
        let Self { behavior, kind, .. } = self;
        kind.on_rename(behavior, name.into(), player);
        if let Ok(mut guard) = self.behavior.lock_all_containers() {
            self.handle_container_changes(&mut guard, player);
        }
    }

    /// Runs `f` on the kind with every container locked, then hands the kind the
    /// container changes `f` made. `None` when the containers cannot be locked.
    pub(crate) fn with_locked_kind<R>(
        &mut self,
        player: &Player,
        f: impl FnOnce(&mut dyn MenuKind, &mut MenuBehavior, &mut ContainerLockGuard) -> R,
    ) -> Option<R> {
        let Ok(mut guard) = self.behavior.lock_all_containers() else {
            return None;
        };
        let result = f(self.kind.as_mut(), &mut self.behavior, &mut guard);
        self.handle_container_changes(&mut guard, player);
        Some(result)
    }

    /// Forwards a client button press to the menu's kind and reports whether
    /// the kind handled it. Always false for kinds without buttons.
    pub fn click_menu_button(&mut self, button_id: i32, player: &Player) -> bool {
        let Self { behavior, kind, .. } = self;
        let handled = kind.click_menu_button(behavior, button_id, player);
        if let Ok(mut guard) = self.behavior.lock_all_containers() {
            self.handle_container_changes(&mut guard, player);
        }
        handled
    }

    /// Vanilla `handlePlaceRecipe`'s call into `RecipeBookMenu.handlePlacement`, then the
    /// grid's changes reach the menu (recomputing a crafting result). `None` for menus
    /// without a recipe book.
    pub(crate) fn place_recipe(
        &mut self,
        use_max_items: bool,
        allow_dropping: bool,
        recipe: UntypedRecipeRef,
        player: &Player,
    ) -> Option<PostPlaceAction> {
        let request = RecipePlacement {
            recipe,
            use_max_items,
            allow_dropping,
        };
        let Self { behavior, kind, .. } = self;
        let action = kind.handle_recipe_placement(behavior, request, player)?;
        if let Ok(mut guard) = self.behavior.lock_all_containers() {
            self.handle_container_changes(&mut guard, player);
        }
        Some(action)
    }

    /// Clears or counts crafting-grid items in the base inventory menu,
    /// returning the number cleared or counted. Returns 0 for any other menu.
    pub(crate) fn clear_or_count_crafting_items(
        &mut self,
        predicate: &dyn Fn(&ItemStack) -> bool,
        amount_to_remove: i32,
        counting_only: bool,
    ) -> i32 {
        let Some(kind) = self.kind.downcast_ref::<InventoryKind>() else {
            return 0;
        };
        let crafting_id = kind.crafting_id();
        let Ok(mut guard) = self.behavior.lock_all_containers() else {
            return 0;
        };
        let Some(crafting) = guard.get_typed_mut::<CraftingContainer>(crafting_id) else {
            return 0;
        };

        crafting.clear_or_count_matching_items(predicate, amount_to_remove, counting_only)
    }

    /// A shared handle to the base inventory menu's 2x2 crafting grid, or `None`
    /// for any other menu.
    #[cfg(test)]
    pub(crate) fn crafting_container(&self) -> Option<Shared<CraftingContainer>> {
        let kind = self.kind.downcast_ref::<InventoryKind>()?;
        Some(kind.crafting_container())
    }

    /// Runs the kind's `on_open` hook, after contents are built but before they
    /// are sent to the client.
    pub fn on_open(&mut self, player: &Player) {
        let Ok(mut guard) = self.behavior().lock_all_containers() else {
            return;
        };
        let Self { behavior, kind, .. } = self;
        kind.on_open(behavior, &mut guard, player);
    }

    /// Handles the changes other menus or automation reported to the listened
    /// containers, then runs the kind's `on_tick` hook. Called once per server tick
    /// while open.
    pub fn on_tick(&mut self, player: &Player) {
        let Ok(mut guard) = self.behavior().lock_all_containers() else {
            return;
        };
        self.handle_container_changes(&mut guard, player);
        let Self { behavior, kind, .. } = self;
        kind.on_tick(behavior, &mut guard, player);
    }

    /// Shift-click (quick move) for a slot: the kind's override if any, else the
    /// declarative route table. Returns the item originally in the slot, or
    /// empty if nothing moved.
    fn quick_move_stack(
        &mut self,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> ItemStack {
        let Self {
            behavior,
            layout,
            kind,
            ..
        } = self;
        if let Some(result) = kind.quick_move(behavior, guard, slot_index, player) {
            result
        } else {
            layout.quick_move(behavior, guard, slot_index, player)
        }
    }

    /// Handles a click action in this menu. Packet clicks are validated via
    /// [`Click::parse`]; invalid programmatically constructed clicks are ignored.
    ///
    /// TODO: Add `tryItemClickBehaviorOverride` for bundle item support.
    pub fn clicked(&mut self, click: Click, player: &Player) {
        if !click.is_valid_for(self.behavior().slot_count()) {
            log::debug!(
                "Ignoring programmatic container click that violates parsed-click invariants: \
                 {click:?}"
            );
            return;
        }

        let Ok(armor_before) = self.armor_items() else {
            return;
        };
        let has_infinite_materials = player.game_mode() == GameType::Creative;
        if let Click::QuickCraft(action) = click {
            let outcome = {
                let Ok(mut guard) = self.behavior().lock_all_containers() else {
                    return;
                };
                let Self { behavior, kind, .. } = self;
                kind.on_drag(behavior, &mut guard, action, player)
            };
            if outcome == ClickOutcome::Consume {
                self.behavior_mut().reset_quick_craft();
            } else {
                let Self { behavior, kind, .. } = self;
                behavior.do_quick_craft(action, has_infinite_materials, player, &|slot| {
                    kind.can_drag_to(slot)
                });
            }
        } else {
            // Any non-quickcraft click resets an in-progress quickcraft.
            if self.behavior().quickcraft().is_some() {
                self.behavior_mut().reset_quick_craft();
            }

            // Menu-defined click hook. A consumed click skips default handling.
            // The guard is dropped before the default arms re-lock the same containers.
            let outcome = {
                let Ok(mut guard) = self.behavior().lock_all_containers() else {
                    return;
                };
                let Self { behavior, kind, .. } = self;
                kind.on_slot_clicked(behavior, &mut guard, click, player)
            };

            if outcome == ClickOutcome::Fallthrough {
                match click {
                    Click::Pickup { slot, button } => {
                        self.behavior_mut().do_pickup(slot, button, player);
                    }
                    Click::DropCarried { button } => {
                        self.behavior_mut().drop_carried(button, player);
                    }
                    Click::QuickMove { slot } => {
                        self.do_quick_move(slot, player);
                    }
                    Click::Swap { slot, with } => {
                        self.do_swap(slot, with, player);
                    }
                    Click::Clone { slot } => {
                        self.behavior_mut()
                            .do_clone(slot, has_infinite_materials, player);
                    }
                    Click::Throw { slot, whole_stack } => {
                        self.do_throw(slot, whole_stack, player);
                    }
                    Click::PickupAll { slot, direction } => {
                        self.do_pickup_all(slot, direction, player);
                    }
                    Click::QuickCraft(_) => unreachable!(),
                }
            }
        }
        {
            let Ok(mut guard) = self.behavior().lock_all_containers() else {
                return;
            };
            self.handle_container_changes(&mut guard, player);
            let Self { behavior, kind, .. } = self;
            kind.after_click(behavior, &mut guard, player);
        }
        self.notify_armor_equipment_changes(player, armor_before);
    }

    /// Sets a slot on behalf of a direct player action, such as a creative mode
    /// slot packet. Reports the resulting equipment changes like [`Self::clicked`].
    pub(crate) fn set_slot_by_player(
        &mut self,
        slot_index: usize,
        stack: ItemStack,
        player: &Player,
    ) {
        let Ok(armor_before) = self.armor_items() else {
            return;
        };
        {
            let Ok(mut guard) = self.behavior().lock_all_containers() else {
                return;
            };
            let Some(slot) = self.behavior().slots().get(slot_index) else {
                return;
            };
            if !stack.is_empty() && !slot.fits_player_inventory(&guard, &stack) {
                return;
            }
            let previous = slot.get_item(&guard).clone();
            slot.set_by_player(&mut guard, stack, &previous);
            self.handle_container_changes(&mut guard, player);
        }
        self.notify_armor_equipment_changes(player, armor_before);
    }

    fn armor_items(&self) -> LootResult<Vec<(EquipmentSlot, ItemStack, Option<SharedEntity>)>> {
        let guard = self.behavior().lock_all_containers()?;
        Ok(self
            .behavior()
            .slots()
            .iter()
            .filter_map(|slot| {
                let armor_slot = slot.downcast_ref::<ArmorSlot>()?;
                Some((
                    armor_slot.equipment_slot(),
                    armor_slot.get_item(&guard).clone(),
                    armor_slot.owner(),
                ))
            })
            .collect())
    }

    fn notify_armor_equipment_changes(
        &self,
        player: &Player,
        armor_before: Vec<(EquipmentSlot, ItemStack, Option<SharedEntity>)>,
    ) {
        let Ok(armor_after) = self.armor_items() else {
            return;
        };
        for ((slot, previous, owner), (_, current, _)) in armor_before.into_iter().zip(armor_after)
        {
            let Some(owner) = owner else {
                player.on_equip_item(slot, &previous, &current);
                continue;
            };
            notify_owner_equipment_change(&owner, slot, &previous, &current);
        }
    }

    /// Handles quick move (shift-click).
    fn do_quick_move(&mut self, slot_index: usize, player: &Player) {
        let Ok(mut guard) = self.behavior().lock_all_containers() else {
            return;
        };

        if !self.behavior().slots()[slot_index].may_pickup(&guard, player) {
            return;
        }

        let initial_item = self.behavior().slots()[slot_index].get_item(&guard).clone();
        if initial_item.is_empty() {
            return;
        }

        // Loop while the slot still holds the same item type, which a result slot
        // does when the change of its inputs sets the next result up.
        let mut result = self.quick_move_stack(&mut guard, slot_index, player);
        self.handle_container_changes(&mut guard, player);

        while !result.is_empty() {
            let current_item = self.behavior().slots()[slot_index].get_item(&guard).clone();
            if !ItemStack::is_same_item(&current_item, &result) {
                break;
            }
            result = self.quick_move_stack(&mut guard, slot_index, player);
            self.handle_container_changes(&mut guard, player);
        }
    }

    /// Handles throw (drop key). Q drops one item, Ctrl+Q (`whole_stack`) drops the
    /// whole stack, repeating while the slot refills with the same item, as a result
    /// slot does when its inputs' change sets the next result up.
    fn do_throw(&mut self, slot_index: usize, whole_stack: bool, player: &Player) {
        if !self.behavior.carried().is_empty() {
            return;
        }

        let Ok(mut guard) = self.behavior.lock_all_containers() else {
            return;
        };
        let slot = &self.behavior.slots()[slot_index];

        if !slot.may_pickup(&guard, player) {
            return;
        }

        if !player.can_drop_items() {
            return;
        }

        // Like vanilla, every repeat takes the first stack's count.
        let amount = if whole_stack {
            slot.get_item(&guard).count
        } else {
            1
        };

        let dropped = slot.safe_take(&mut guard, amount, i32::MAX, player);
        self.handle_container_changes(&mut guard, player);
        if !dropped.is_empty() {
            let _ = guard
                .run_unlocked(|| player.drop_item(dropped.clone(), true, Prediction::Predicted));
        }

        if !whole_stack {
            return;
        }
        loop {
            let slot = &self.behavior.slots()[slot_index];
            if !slot.may_pickup(&guard, player) || !player.can_drop_items() {
                break;
            }
            let current_item = slot.get_item(&guard);
            if current_item.is_empty() || !ItemStack::is_same_item(current_item, &dropped) {
                break;
            }
            let more_dropped = slot.safe_take(&mut guard, amount, i32::MAX, player);
            self.handle_container_changes(&mut guard, player);
            if more_dropped.is_empty() {
                break;
            }
            let _ =
                guard.run_unlocked(|| player.drop_item(more_dropped, true, Prediction::Predicted));
        }
    }

    /// Handles swap (number keys for a hotbar slot, or swap-hands for the
    /// offhand).
    fn do_swap(&mut self, slot_index: usize, with: SwapTarget, player: &Player) {
        let player_inventory = ContainerRef::from(Arc::clone(&player.inventory));
        let player_inv_id = ContainerId::from_arc(&player.inventory);
        let Ok(mut guard) = self.behavior().lock_all_containers_with(player_inventory) else {
            return;
        };

        let behavior = self.behavior();
        let target_slot = &behavior.slots()[slot_index];
        let inventory_slot = with.inventory_slot();

        let target_item = target_slot.get_item(&guard).clone();
        let Some(inventory) = guard.get(player_inv_id) else {
            unreachable!("the explicitly locked player inventory must be present");
        };
        let source_item = inventory.get_item(inventory_slot).clone();

        if !inventory.can_place_item(inventory_slot, &target_item)
            || !target_slot.fits_player_inventory(&guard, &source_item)
        {
            return;
        }
        if source_item.is_empty() && target_item.is_empty() {
            return;
        }

        if source_item.is_empty() {
            // Move target -> inventory.
            if target_slot.may_pickup(&guard, player) {
                let Some(inventory) = guard.get_mut(player_inv_id) else {
                    unreachable!("the explicitly locked player inventory must be present");
                };
                inventory.set_item(inventory_slot, target_item.clone());
                target_slot.on_swap_craft(target_item.count);
                target_slot.set_by_player(&mut guard, ItemStack::empty(), &target_item);
                let mut taken = target_item;
                let remainder = target_slot.on_take(&mut guard, &mut taken, player);
                store_swapped_stack(&mut guard, player_inv_id, inventory_slot, taken);
                if let Some(remainder) = remainder {
                    player.add_item_or_drop_with_guard(
                        &mut guard,
                        remainder,
                        Prediction::Predicted,
                    );
                }
            }
        } else if target_item.is_empty() {
            // Move inventory -> target.
            if target_slot.may_place(&source_item) {
                let max_size = target_slot.get_max_stack_size_for_item(&guard, &source_item);
                if source_item.count > max_size {
                    let Some(inv) = guard.get_mut(player_inv_id) else {
                        unreachable!("the explicitly locked player inventory must be present");
                    };
                    let to_place = inv.get_item_mut(inventory_slot).split(max_size);
                    target_slot.set_by_player(&mut guard, to_place, &ItemStack::empty());
                } else {
                    let Some(inventory) = guard.get_mut(player_inv_id) else {
                        unreachable!("the explicitly locked player inventory must be present");
                    };
                    inventory.set_item(inventory_slot, ItemStack::empty());
                    target_slot.set_by_player(&mut guard, source_item, &ItemStack::empty());
                }
            }
        } else {
            // Swap target <-> inventory.
            if target_slot.may_pickup(&guard, player) && target_slot.may_place(&source_item) {
                let max_size = target_slot.get_max_stack_size_for_item(&guard, &source_item);
                if source_item.count > max_size {
                    // Source too big: place a partial stack, return target to inventory.
                    let Some(inv) = guard.get_mut(player_inv_id) else {
                        unreachable!("the explicitly locked player inventory must be present");
                    };
                    let to_place = inv.get_item_mut(inventory_slot).split(max_size);
                    target_slot.set_by_player(&mut guard, to_place, &target_item);
                    let mut displaced = target_item;
                    if let Some(remainder) = target_slot.on_take(&mut guard, &mut displaced, player)
                    {
                        player.add_item_or_drop_with_guard(
                            &mut guard,
                            remainder,
                            Prediction::Predicted,
                        );
                    }
                    let Some(inventory) = guard.get_mut(player_inv_id) else {
                        unreachable!("the explicitly locked player inventory must be present");
                    };
                    let added = inventory.add(&mut displaced);
                    // Vanilla's Inventory::add consumes uninserted stacks in creative mode.
                    if !added && !player.has_infinite_materials() {
                        let _ = guard.run_unlocked(|| {
                            player.drop_item(displaced, true, Prediction::Predicted)
                        });
                    }
                } else {
                    let Some(inventory) = guard.get_mut(player_inv_id) else {
                        unreachable!("the explicitly locked player inventory must be present");
                    };
                    inventory.set_item(inventory_slot, target_item.clone());
                    target_slot.set_by_player(&mut guard, source_item, &target_item);
                    let mut taken = target_item;
                    let remainder = target_slot.on_take(&mut guard, &mut taken, player);
                    store_swapped_stack(&mut guard, player_inv_id, inventory_slot, taken);
                    if let Some(remainder) = remainder {
                        player.add_item_or_drop_with_guard(
                            &mut guard,
                            remainder,
                            Prediction::Predicted,
                        );
                    }
                }
            }
        }
    }

    /// Handles pickup all (double-click): collects matching items from all slots
    /// into the carried stack.
    fn do_pickup_all(&mut self, slot_index: usize, direction: FillDirection, player: &Player) {
        let Ok(mut guard) = self.behavior().lock_all_containers() else {
            return;
        };

        let behavior = self.behavior();
        let slot = &behavior.slots()[slot_index];
        let slot_has_item = !slot.get_item(&guard).is_empty();
        let slot_may_pickup = slot.may_pickup(&guard, player);

        if behavior.carried().is_empty() || (slot_has_item && slot_may_pickup) {
            return;
        }

        let max_stack = behavior.carried().max_stack_size();
        let carried_item = behavior.carried().clone();
        let slot_count = behavior.slots().len();

        let (start, step): (i32, i32) = match direction {
            FillDirection::Forward => (0, 1),
            FillDirection::Backward => (slot_count as i32 - 1, -1),
        };

        // First pass collects non-full stacks, second pass the full ones.
        for pass in 0..2 {
            let mut i = start;
            while i >= 0 && i < slot_count as i32 && self.behavior().carried().count < max_stack {
                let target_slot = &self.behavior().slots()[i as usize];
                let target_item = target_slot.get_item(&guard).clone();

                if !target_item.is_empty()
                    && can_item_quick_replace(&target_item, &carried_item, true)
                    && target_slot.may_pickup(&guard, player)
                    && self.can_take_item_for_pick_all(&carried_item, i as usize)
                {
                    // First pass skips full stacks, second pass includes them.
                    if pass != 0 || target_item.count != target_item.max_stack_size() {
                        let can_take = max_stack - self.behavior().carried().count;
                        let to_take = target_item.count.min(can_take);
                        let removed = target_slot.safe_take(&mut guard, to_take, can_take, player);
                        self.behavior_mut()
                            .carried_mut()
                            .grow(removed.count.min(can_take));
                        // Vanilla's input changes update results before later slots are checked.
                        self.handle_container_changes(&mut guard, player);
                    }
                }

                i += step;
            }
        }
    }
}

/// Carries `on_take`'s changes to a stack a swap already stored in the player inventory.
///
/// Vanilla stores the very stack `onTake` then changes, so the stored copy takes
/// on the change while keeping any count a same-item remainder added to it.
fn store_swapped_stack(
    guard: &mut ContainerLockGuard,
    inventory_id: ContainerId,
    inventory_slot: usize,
    mut taken: ItemStack,
) {
    let Some(inventory) = guard.get_mut(inventory_id) else {
        unreachable!("the explicitly locked player inventory must be present");
    };
    let stored = inventory.get_item(inventory_slot);
    if ItemStack::is_same_item_same_components(stored, &taken) {
        return;
    }
    taken.set_count(stored.count());
    inventory.set_item(inventory_slot, taken);
}

/// Vanilla `ArmorSlot.setByPlayer` and `Mob.createEquipmentSlotContainer.setTheItem`
/// for equipment a menu edits on another entity: the owner hears the change, and a
/// mob keeps what it was given (a guaranteed drop, and it no longer despawns).
fn notify_owner_equipment_change(
    owner: &SharedEntity,
    slot: EquipmentSlot,
    previous: &ItemStack,
    current: &ItemStack,
) {
    if ItemStack::matches(previous, current) {
        return;
    }
    if let Some(living) = owner.as_living_entity() {
        living.on_equip_item(slot, previous, current);
    }
    if !current.is_empty()
        && let Some(mob) = owner.as_mob()
    {
        mob.set_guaranteed_drop(slot);
        mob.set_persistence_required();
    }
}

#[cfg(test)]
mod inventory_trigger_tests;
#[cfg(test)]
mod tests;
