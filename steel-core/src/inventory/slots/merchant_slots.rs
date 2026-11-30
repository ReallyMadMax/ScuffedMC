//! Vanilla `MerchantResultSlot`: taking a trade's result pays for it.

use std::sync::Arc;

use steel_registry::vanilla_custom_stats;
use steel_utils::locks::{Shared, SyncMutex};

use crate::inventory::container::{ResultContainer, SimpleContainer};
use crate::inventory::menu::kinds::{MerchantTradeState, PAYMENT1_SLOT, PAYMENT2_SLOT};
use crate::inventory::prelude::*;
use crate::trading::Merchant;

/// The merchant menu's result handler.
pub struct MerchantResultHandler {
    payment_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    state: Arc<SyncMutex<MerchantTradeState>>,
    merchant: Arc<dyn Merchant>,
}

impl MerchantResultHandler {
    /// A handler paying from `payment_container` for the active offer in `state`.
    pub(crate) const fn new(
        payment_container: Shared<SimpleContainer>,
        result_container: Shared<ResultContainer>,
        state: Arc<SyncMutex<MerchantTradeState>>,
        merchant: Arc<dyn Merchant>,
    ) -> Self {
        Self {
            payment_container,
            result_container,
            state,
            merchant,
        }
    }

    fn payments(&self, guard: &ContainerLockGuard) -> Option<(ItemStack, ItemStack)> {
        let payments = guard.get(ContainerId::from_arc(&self.payment_container))?;
        Some((
            payments.get_item(PAYMENT1_SLOT).clone(),
            payments.get_item(PAYMENT2_SLOT).clone(),
        ))
    }
}

impl ResultHandler for MerchantResultHandler {
    fn result_container(&self) -> ContainerRef {
        ContainerRef::from(Arc::clone(&self.result_container))
    }

    fn dependencies(&self) -> Vec<ContainerRef> {
        vec![ContainerRef::from(Arc::clone(&self.payment_container))]
    }

    fn update_result(&self, _guard: &mut ContainerLockGuard, _player: &Player) {}

    /// Vanilla `MerchantResultSlot.onTake`: takes the payment in either slot order and
    /// records the trade.
    fn on_result_taken(
        &self,
        guard: &mut ContainerLockGuard,
        player: &Player,
    ) -> Option<ItemStack> {
        let active_offer = self.state.lock().active_offer?;
        let (mut buy_a, mut buy_b) = self.payments(guard)?;
        let mut paid = false;
        self.merchant.with_offers(&mut |offers| {
            if let Some(offer) = offers.get(active_offer) {
                paid = offer.take(&mut buy_a, &mut buy_b) || offer.take(&mut buy_b, &mut buy_a);
            }
        });
        if paid {
            self.merchant.notify_trade(active_offer);
            player.award_custom_stat(&vanilla_custom_stats::TRADED_WITH_VILLAGER);
            if let Some(payments) = guard.get_mut(ContainerId::from_arc(&self.payment_container)) {
                payments.set_item(PAYMENT1_SLOT, buy_a);
                payments.set_item(PAYMENT2_SLOT, buy_b);
            }
        }
        None
    }

    /// Vanilla `MerchantResultSlot.mayPickup`: the payments still cover the active offer.
    fn is_result_valid(&self, guard: &ContainerLockGuard, _player: &Player) -> bool {
        let Some(active_offer) = self.state.lock().active_offer else {
            return false;
        };
        let Some((buy_a, buy_b)) = self.payments(guard) else {
            return false;
        };
        let mut satisfied = false;
        self.merchant.with_offers(&mut |offers| {
            satisfied = offers.get(active_offer).is_some_and(|offer| {
                offer.satisfied_by(&buy_a, &buy_b) || offer.satisfied_by(&buy_b, &buy_a)
            });
        });
        satisfied
    }
}
