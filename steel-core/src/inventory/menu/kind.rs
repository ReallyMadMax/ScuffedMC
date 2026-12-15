//! Per-menu behavior hooks.

use smallvec::SmallVec;
use steel_registry::blocks::{BlockRef, block_state_ext::BlockStateExt as _};
use steel_registry::item_stack::ItemStack;
use steel_registry::mob_effect::MobEffectRef;
use steel_utils::{BlockPos, ErasedType};

use crate::inventory::container::DEFAULT_DISTANCE_BUFFER;
use crate::inventory::menu::behavior::MenuBehavior;
use crate::recipe_book::place::{PostPlaceAction, RecipePlacement};
use crate::world::World;
use crate::{
    inventory::lock::{ContainerId, ContainerLockGuard},
    player::Player,
};

use crate::inventory::click::{Click, ClickOutcome, QuickCraft};

/// Per-menu behavior that isn't shared: recompute-on-change, validity, close
/// cleanup, and the optional shift-click override.
///
/// Like vanilla, a kind recomputes only when told a container changed: the
/// containers it listens to report their changes (see
/// [`Container::menu_change_count`](crate::inventory::container::Container::menu_change_count)),
/// and the menu hands each reported change to [`Self::slots_changed`] once the
/// operation that made it is done, before anything reads the result again.
///
/// Menu transitions requested while a hook owns mutable access to the current
/// menu are applied after that hook returns.
///
/// Concrete implementations must claim a unique
/// [`steel_utils::DowncastTypeKey`] through [`steel_utils::DowncastType`].
pub trait MenuKind: ErasedType + Send + Sync {
    /// Chest inventories counted as open by this menu's container users.
    /// This identity-only query runs under the player's menu-transition lock.
    fn opened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        SmallVec::new()
    }
    /// The containers whose reported changes reach [`Self::slots_changed`], like the
    /// containers vanilla builds to call back their menu's `slotsChanged`. Each must
    /// be one of the menu's containers.
    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        SmallVec::new()
    }

    /// Vanilla `slotsChanged(container)`: `container` reported a change, either one
    /// of [`Self::listened_containers`] or the one a direct
    /// [`Menu::slots_changed`](crate::inventory::menu::Menu::slots_changed) call names.
    ///
    /// It may change results but not the listened inputs, as vanilla menus do.
    fn slots_changed(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _container: ContainerId,
        _player: &Player,
    ) {
    }

    /// Vanilla `ContainerListener.slotChanged` for a menu listening to its own slots
    /// (`CrafterMenu`): runs whenever the menu broadcasts, before changed slots are
    /// synced, so the kind can react to any slot that differs from the last broadcast.
    fn on_broadcast(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
    }

    /// Runs after every click, once its container changes reached
    /// [`Self::slots_changed`]. Steel-only; vanilla menus have no such hook.
    fn after_click(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
    }

    /// Finish an in-progress edit before the remaining inputs are returned.
    /// Implementations must consume the inputs belonging to the returned item.
    fn finish_edit(&mut self) -> Option<ItemStack> {
        None
    }

    /// Extra cleanup on close beyond [`Menu::removed`].
    fn removed(&mut self, _behavior: &mut MenuBehavior, _player: &Player) {}

    /// Applies a rename from the client (anvil-style text input) and recomputes
    /// any result. No-op for kinds without a rename input.
    fn on_rename(&mut self, _behavior: &mut MenuBehavior, _name: String, _player: &Player) {}

    /// Handles a client button press (vanilla `clickMenuButton`). Returns true
    /// when the press was handled, whether or not it changed anything; the
    /// caller then re-syncs the menu. No-op for kinds without buttons.
    fn click_menu_button(
        &mut self,
        _behavior: &mut MenuBehavior,
        _button_id: i32,
        _player: &Player,
    ) -> bool {
        false
    }

    /// Runs after initial contents are built but before they're sent, so
    /// anything populated here appears in the first render.
    fn on_open(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
    }

    /// Runs once per tick per viewer while open, before changes are synced.
    fn on_tick(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _player: &Player,
    ) {
    }

    /// Runs for every non-drag click before default handling. Return
    /// [`ClickOutcome::Consume`] to treat the slot as a button, or
    /// [`ClickOutcome::Fallthrough`] for default handling.
    fn on_slot_clicked(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _click: Click,
        _player: &Player,
    ) -> ClickOutcome {
        ClickOutcome::Fallthrough
    }

    /// Runs for each drag phase before default handling. Return
    /// [`ClickOutcome::Consume`] to cancel the drag.
    fn on_drag(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _action: QuickCraft,
        _player: &Player,
    ) -> ClickOutcome {
        ClickOutcome::Fallthrough
    }

    /// Returns true if a drag may distribute items into `slot_index`.
    fn can_drag_to(&self, _slot_index: usize) -> bool {
        true
    }

    /// Returns true if this menu is still valid for the player.
    fn still_valid(&self, _behavior: &MenuBehavior, _player: &Player) -> bool {
        true
    }

    /// Returns true if an item may be taken from `slot_index` during pickup-all.
    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, _slot_index: usize) -> bool {
        true
    }

    /// Handles a beacon effect update from the client's set-beacon packet.
    /// Returns `false` when the selection or payment is invalid.
    fn on_update_effects(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _primary: Option<MobEffectRef>,
        _secondary: Option<MobEffectRef>,
    ) -> bool {
        true
    }

    /// Shift-click override. Return `Some` to fully handle the quick-move, or
    /// `None` to fall back to the route table.
    fn quick_move(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        _slot_index: usize,
        _player: &Player,
    ) -> Option<ItemStack> {
        None
    }

    /// Vanilla `RecipeBookMenu.handlePlacement`: moves `request`'s ingredients into the
    /// grid. `None` for menus without a recipe book.
    fn handle_recipe_placement(
        &mut self,
        _behavior: &mut MenuBehavior,
        _request: RecipePlacement,
        _player: &Player,
    ) -> Option<PostPlaceAction> {
        None
    }
}

/// Vanilla's static `AbstractContainerMenu.stillValid(access, player, block)`, renamed
/// so it does not read as [`MenuKind::still_valid`]: the block at `pos` is still
/// `block` and the player is within reach.
#[must_use]
pub fn still_valid_block(world: &World, pos: BlockPos, block: BlockRef, player: &Player) -> bool {
    world.get_block_state(pos).get_block() == block
        && player
            .is_within_block_interaction_range_with_buffer(pos, f64::from(DEFAULT_DISTANCE_BUFFER))
}
