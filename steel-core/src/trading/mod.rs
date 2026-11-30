//! Vanilla `net.minecraft.world.item.trading`: merchant offers and the data-driven
//! villager trades they are rolled from.
//!
//! Offers themselves live in [`steel_registry::trading`] so the protocol can send them.
//! The `villager_trade` and `trade_set` registries are compiled from vanilla data at
//! build time next to the loot tables, since a trade's item modifier and merchant
//! predicate are loot functions and conditions.

mod merchant;
mod villager_trade;

#[cfg(test)]
mod tests;

pub use merchant::Merchant;
pub use steel_registry::trading::{
    ItemCost, MerchantOffer, MerchantOffers, exact_component, exact_components,
};
pub use villager_trade::{TradeCost, TradeResult, TradeSet, VillagerTrade};

pub use crate::loot::{vanilla_trade_sets, vanilla_villager_trades};
