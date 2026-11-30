//! Vanilla `Merchant`: an entity a player can trade with through the merchant menu.

use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;

use super::MerchantOffers;
use crate::player::Player;

/// A server-side merchant. Vanilla's client-side `ClientSideMerchant` has no Steel
/// counterpart, so `overrideOffers` and `overrideXp` are absent.
pub trait Merchant: Send + Sync {
    /// The player currently trading, if any.
    fn trading_player(&self) -> Option<Arc<Player>>;

    /// Starts or ends a trading session (vanilla `setTradingPlayer`).
    fn set_trading_player(&self, player: Option<&Arc<Player>>);

    /// Runs `f` on the offers, rolling the initial ones first (vanilla `getOffers`).
    fn with_offers(&self, f: &mut dyn FnMut(&mut MerchantOffers));

    /// Records a completed trade of the offer at `offer_index` (vanilla `notifyTrade`).
    fn notify_trade(&self, offer_index: usize);

    /// Vanilla `notifyTradeUpdated`: reacts to the result slot changing to `item`.
    fn notify_trade_updated(&self, item: &ItemStack);

    /// The level shown next to the merchant's name, which vanilla passes to
    /// `openTradingScreen`.
    fn merchant_level(&self) -> i32;

    /// The merchant's trading experience (vanilla `getVillagerXp`).
    fn villager_xp(&self) -> i32;

    /// Whether the menu shows the level progress bar.
    fn show_progress_bar(&self) -> bool;

    /// The sound a completed trade makes (vanilla `getNotifyTradeSound`).
    fn notify_trade_sound(&self) -> SoundEventRef;

    /// Whether this merchant restocks, shown as the menu's restock hint.
    fn can_restock(&self) -> bool {
        false
    }

    /// Whether `player` may keep trading (vanilla `stillValid`).
    fn still_valid(&self, player: &Player) -> bool;
}
