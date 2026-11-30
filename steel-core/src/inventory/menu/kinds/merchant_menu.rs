//! Vanilla `MerchantMenu`: trading with a villager or wandering trader.
//!
//! Vanilla keeps both payments and the result in one `MerchantContainer`; Steel splits
//! them into a two-slot payment container and a result container, so the payment
//! container's change reports drive vanilla's `updateSellItem`.

use std::sync::Arc;

use smallvec::{SmallVec, smallvec};
use steel_protocol::packets::game::CMerchantOffers;
use steel_registry::vanilla_menu_types;
use steel_utils::locks::SyncMutex;

use crate::inventory::container::{ResultContainer, SimpleContainer};
use crate::inventory::prelude::*;
use crate::inventory::slots::MerchantResultHandler;
use crate::player::player_inventory::PlayerInventory;
use crate::trading::{ItemCost, Merchant};

/// Vanilla `MerchantMenu.PAYMENT1_SLOT` and `PAYMENT2_SLOT`, as payment container indices.
pub(crate) const PAYMENT1_SLOT: usize = 0;
pub(crate) const PAYMENT2_SLOT: usize = 1;

/// Vanilla `MerchantContainer`'s trade state, shared with the result slot.
#[derive(Debug, Default)]
pub(crate) struct MerchantTradeState {
    /// Vanilla `activeOffer`, as an index into the merchant's offers.
    pub(crate) active_offer: Option<usize>,
    /// Vanilla `selectionHint`: the offer the player last clicked.
    pub(crate) selection_hint: i32,
    /// Vanilla `futureXp`: the experience the shown result would earn.
    pub(crate) future_xp: i32,
}

/// Builds the merchant menu for trading with `merchant`.
#[must_use]
pub fn merchant(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    merchant: Arc<dyn Merchant>,
) -> Menu {
    let payment_container = SimpleContainer::new(2).into_shared();
    let result_container = ResultContainer::new().into_shared();
    let state = Arc::new(SyncMutex::new(MerchantTradeState::default()));

    let mut builder = MenuBuilder::new(&vanilla_menu_types::MERCHANT, container_id);
    let payments = builder.section_all(&payment_container);
    let result = builder.crafting_result_slot(MerchantResultHandler::new(
        Arc::clone(&payment_container),
        Arc::clone(&result_container),
        Arc::clone(&state),
        Arc::clone(&merchant),
    ));
    let player = builder.player_inventory(&inventory);

    builder.route(result, player.all(), FillDirection::Backward);
    builder.route(payments, player.all(), FillDirection::Forward);
    builder.route(player.main(), player.hotbar(), FillDirection::Forward);
    builder.route(player.hotbar(), player.main(), FillDirection::Forward);
    builder.drain(payments);

    builder.build(MerchantKind {
        payment_container,
        result_container,
        state,
        merchant,
        payments,
        player,
    })
}

/// Per-menu merchant state: the payments, the shown result and the merchant.
pub struct MerchantKind {
    payment_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    state: Arc<SyncMutex<MerchantTradeState>>,
    merchant: Arc<dyn Merchant>,
    payments: Section,
    player: PlayerInventorySections,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for MerchantKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/merchant");
}

impl MerchantKind {
    /// The merchant this menu trades with.
    #[must_use]
    pub fn merchant(&self) -> &Arc<dyn Merchant> {
        &self.merchant
    }

    /// Vanilla `getFutureTraderXp`.
    #[must_use]
    pub fn future_xp(&self) -> i32 {
        self.state.lock().future_xp
    }

    /// Vanilla `MerchantContainer.updateSellItem`: shows the result of the offer the
    /// payments pay for, preferring the selected one.
    pub fn update_sell_item(&self, guard: &mut ContainerLockGuard) {
        let ids = [
            ContainerId::from_arc(&self.payment_container),
            ContainerId::from_arc(&self.result_container),
        ];
        let Some([payments, result]) = guard.get_disjoint_mut(ids) else {
            log::warn!("merchant payments and result are not locked for an update");
            return;
        };
        let mut state = self.state.lock();
        state.active_offer = None;
        let (buy_a, buy_b) = if payments.get_item(PAYMENT1_SLOT).is_empty() {
            (payments.get_item(PAYMENT2_SLOT).clone(), ItemStack::empty())
        } else {
            (
                payments.get_item(PAYMENT1_SLOT).clone(),
                payments.get_item(PAYMENT2_SLOT).clone(),
            )
        };

        if buy_a.is_empty() {
            result.set_item(0, ItemStack::empty());
            state.future_xp = 0;
            return;
        }

        let hint = state.selection_hint;
        self.merchant.with_offers(&mut |offers| {
            if offers.is_empty() {
                return;
            }
            let mut offer = offers.get_recipe_for(&buy_a, &buy_b, hint);
            if offer.is_none_or(|index| offers[index].is_out_of_stock()) {
                state.active_offer = offer;
                offer = offers.get_recipe_for(&buy_b, &buy_a, hint);
            }
            if let Some(index) = offer.filter(|&index| !offers[index].is_out_of_stock()) {
                state.active_offer = Some(index);
                result.set_item(0, offers[index].assemble());
                state.future_xp = offers[index].xp();
            } else {
                result.set_item(0, ItemStack::empty());
                state.future_xp = 0;
            }
        });
        drop(state);
        self.merchant.notify_trade_updated(result.get_item(0));
    }

    /// Vanilla `setSelectionHint` followed by `tryMoveItems`: selects the clicked
    /// offer and fills the payment slots for it from the player's inventory.
    pub fn select_trade(
        &self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        trade_index: i32,
    ) {
        self.state.lock().selection_hint = trade_index;
        self.update_sell_item(guard);
        self.try_move_items(behavior, guard, trade_index);
    }

    /// Vanilla `tryMoveItems`: returns the current payments to the inventory, then
    /// pulls the selected offer's payments out of it.
    fn try_move_items(
        &self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        trade_index: i32,
    ) {
        let Ok(index) = usize::try_from(trade_index) else {
            return;
        };
        let mut costs = None;
        self.merchant.with_offers(&mut |offers| {
            costs = offers
                .get(index)
                .map(|offer| (offer.item_cost_a().clone(), offer.item_cost_b().cloned()));
        });
        let Some((cost_a, cost_b)) = costs else {
            return;
        };

        let payments_id = ContainerId::from_arc(&self.payment_container);
        for slot in [PAYMENT1_SLOT, PAYMENT2_SLOT] {
            let Some(payments) = guard.get_mut(payments_id) else {
                return;
            };
            let mut old_cost = payments.get_item(slot).clone();
            if old_cost.is_empty() {
                continue;
            }
            let all = self.player.all();
            if !behavior.move_item_stack_to(
                guard,
                self.payments.start() + slot,
                &mut old_cost,
                all.start(),
                all.end(),
                FillDirection::Backward,
            ) {
                return;
            }
            if let Some(payments) = guard.get_mut(payments_id) {
                payments.set_item(slot, old_cost);
            }
        }

        let payments_empty = guard.get(payments_id).is_some_and(|payments| {
            payments.get_item(PAYMENT1_SLOT).is_empty()
                && payments.get_item(PAYMENT2_SLOT).is_empty()
        });
        if payments_empty {
            self.move_from_inventory_to_payment_slot(behavior, guard, PAYMENT1_SLOT, &cost_a);
            if let Some(cost_b) = &cost_b {
                self.move_from_inventory_to_payment_slot(behavior, guard, PAYMENT2_SLOT, cost_b);
            }
        }
    }

    /// Vanilla `moveFromInventoryToPaymentSlot`: stacks matching inventory items into
    /// the payment slot, up to a full stack.
    fn move_from_inventory_to_payment_slot(
        &self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        payment_slot: usize,
        cost: &ItemCost,
    ) {
        let payments_id = ContainerId::from_arc(&self.payment_container);
        for slot_index in self.player.all().start()..self.player.all().end() {
            let inventory_item = behavior.slots()[slot_index].get_item(guard).clone();
            if inventory_item.is_empty() || !cost.test(&inventory_item) {
                continue;
            }
            let Some(current_payment) = guard
                .get(payments_id)
                .map(|payments| payments.get_item(payment_slot).clone())
            else {
                return;
            };
            if !current_payment.is_empty()
                && !ItemStack::is_same_item_same_components(&inventory_item, &current_payment)
            {
                continue;
            }
            let max_stack_size = inventory_item.max_stack_size();
            let move_count = (max_stack_size - current_payment.count()).min(inventory_item.count());
            let new_payment = inventory_item.copy_with_count(current_payment.count() + move_count);
            let mut remaining = inventory_item;
            remaining.shrink(move_count);
            behavior.slots()[slot_index].set_item(guard, remaining);
            if let Some(payments) = guard.get_mut(payments_id) {
                payments.set_item(payment_slot, new_payment.clone());
            }
            if new_payment.count() >= max_stack_size {
                break;
            }
        }
    }

    /// Sends the merchant's offers to `player` for this menu (vanilla
    /// `Player.sendMerchantOffers`).
    pub fn send_offers(&self, container_id: u8, player: &Player) {
        let mut offers = None;
        self.merchant
            .with_offers(&mut |current| offers = Some(current.clone()));
        let Some(offers) = offers.filter(|offers| !offers.is_empty()) else {
            return;
        };
        player.send_packet(CMerchantOffers {
            container_id: i32::from(container_id),
            offers,
            villager_level: self.merchant.merchant_level(),
            villager_xp: self.merchant.villager_xp(),
            show_progress: self.merchant.show_progress_bar(),
            can_restock: self.merchant.can_restock(),
        });
    }
}

impl MenuKind for MerchantKind {
    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![ContainerId::from_arc(&self.payment_container)]
    }

    fn slots_changed(
        &mut self,
        _behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _container: ContainerId,
        _player: &Player,
    ) {
        self.update_sell_item(guard);
    }

    /// Vanilla `Merchant.openTradingScreen` sends the offers once the menu is open.
    fn on_open(
        &mut self,
        behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        player: &Player,
    ) {
        self.send_offers(behavior.container_id(), player);
    }

    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        self.merchant.still_valid(player)
    }

    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, _slot_index: usize) -> bool {
        false
    }

    /// Payments go back through [`Menu::removed`]'s drain; this ends the session.
    fn removed(&mut self, _behavior: &mut MenuBehavior, _player: &Player) {
        self.result_container.lock().set_item(0, ItemStack::empty());
        self.merchant.set_trading_player(None);
    }
}

#[cfg(test)]
mod tests;
