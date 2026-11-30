//! Vanilla `VillagerTrade`, `TradeCost` and `TradeSet`: the data-driven listings a
//! merchant's offers are rolled from.

use std::sync::LazyLock;

use steel_registry::data_component_predicate::DataComponentExactPredicate;
use steel_registry::data_components::vanilla_components::{
    ADDITIONAL_TRADE_COST, MAX_STACK_SIZE, STORED_ENCHANTMENTS,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::items::{Item, ItemRef};
use steel_utils::Identifier;
use steel_utils::random::Random as _;

use super::{ItemCost, MerchantOffer, MerchantOffers};
use crate::loot::{LootContext, LootResult};

/// A compiled context int provider.
pub type TradeInt = fn(&mut LootContext<'_>) -> i32;
/// A compiled context float provider.
pub type TradeFloat = fn(&mut LootContext<'_>) -> f32;

/// Vanilla `TradeCost`: an item and a count rolled when the offer is made.
pub struct TradeCost {
    /// The required item.
    pub item: &'static LazyLock<Item>,
    /// The base count, rolled per offer.
    pub count: TradeInt,
    /// Builds the exact components a payment must carry, if any.
    pub components: Option<fn() -> DataComponentExactPredicate>,
}

impl TradeCost {
    /// The required item.
    #[must_use]
    pub fn item(&self) -> ItemRef {
        self.item
    }

    /// Vanilla `toItemCost`: the rolled count plus `additional_cost`, within one stack.
    pub fn to_item_cost(&self, ctx: &mut LootContext<'_>, additional_cost: i32) -> ItemCost {
        let item = self.item();
        // Vanilla `Item.getDefaultMaxStackSize`.
        let default_max_stack_size = item.components.get(MAX_STACK_SIZE).unwrap_or(1);
        let count = (self.count)(ctx)
            .wrapping_add(additional_cost)
            .clamp(0, default_max_stack_size);
        let components = self
            .components
            .map_or(DataComponentExactPredicate::EMPTY, |components| {
                components()
            });
        ItemCost::new(item, count, components)
    }
}

/// Vanilla `ItemStackTemplate` without components, which no vanilla trade gives.
pub struct TradeResult {
    /// The given item.
    pub item: &'static LazyLock<Item>,
    /// How many are given.
    pub count: i32,
}

impl TradeResult {
    /// The stack the offer gives, before item modifiers.
    #[must_use]
    pub fn create(&self) -> ItemStack {
        ItemStack::with_count(self.item, self.count)
    }
}

/// Vanilla `VillagerTrade`: one listing a merchant can offer.
pub struct VillagerTrade {
    /// The registry key, e.g. `armorer/1/emerald_iron_leggings`.
    pub key: Identifier,
    /// The first payment.
    pub wants: TradeCost,
    /// The second payment, if any.
    pub additional_wants: Option<TradeCost>,
    /// What the offer gives before the item modifier.
    pub gives: TradeResult,
    /// Trades allowed between restocks.
    pub max_uses: TradeInt,
    /// Merchant experience per trade.
    pub xp: TradeInt,
    /// The offer's price multiplier.
    pub reputation_discount: TradeFloat,
    /// Whether the merchant may offer this trade at all.
    pub merchant_predicate: Option<fn(&mut LootContext<'_>) -> LootResult<bool>>,
    /// Modifies the given item, discarding the offer by emptying it.
    pub given_item_modifier: Option<fn(&mut LootContext<'_>, &mut ItemStack) -> LootResult<()>>,
    /// Whether an enchantment, by key, doubles the additional trade cost on a book.
    pub double_trade_price_enchantments: Option<fn(&Identifier) -> bool>,
}

impl VillagerTrade {
    /// Vanilla `getOffer`: rolls an offer, or `None` when the merchant does not qualify or
    /// the rolled item or price is unusable.
    ///
    /// # Errors
    /// Fails when the trade uses a loot operation Steel does not implement.
    pub fn get_offer(&self, ctx: &mut LootContext<'_>) -> LootResult<Option<MerchantOffer>> {
        if let Some(predicate) = self.merchant_predicate
            && !predicate(ctx)?
        {
            return Ok(None);
        }

        let mut result = self.gives.create();
        let mut additional_cost = 0;
        if let Some(modifier) = self.given_item_modifier {
            modifier(ctx, &mut result)?;
            if result.is_empty() {
                return Ok(None);
            }
        }

        if let Some(additional_trade_cost) = result.get(ADDITIONAL_TRADE_COST).copied() {
            result.remove(ADDITIONAL_TRADE_COST);
            additional_cost += additional_trade_cost;
        }

        if let Some(doubles_price) = self.double_trade_price_enchantments
            && result
                .get(STORED_ENCHANTMENTS)
                .is_some_and(|enchantments| enchantments.iter().any(|(key, _)| doubles_price(key)))
        {
            additional_cost *= 2;
        }

        let item_cost = self.wants.to_item_cost(ctx, additional_cost);
        if item_cost.count() < 1 {
            return Ok(None);
        }

        let additional_item_cost = self
            .additional_wants
            .as_ref()
            .map(|cost| cost.to_item_cost(ctx, 0));
        if additional_item_cost
            .as_ref()
            .is_some_and(|cost| cost.count() < 1)
        {
            return Ok(None);
        }

        let max_uses = (self.max_uses)(ctx).max(1);
        let xp = (self.xp)(ctx).max(0);
        let reputation_discount = (self.reputation_discount)(ctx).max(0.0);
        Ok(Some(MerchantOffer::new(
            item_cost,
            additional_item_cost,
            result,
            max_uses,
            xp,
            reputation_discount,
        )))
    }

    /// Rolls an offer; a trade needing a loot operation Steel lacks yields none, as
    /// vanilla's does when that operation produces nothing (an exploration map with no
    /// structure in range).
    fn roll_offer(&self, ctx: &mut LootContext<'_>) -> Option<MerchantOffer> {
        self.get_offer(ctx).unwrap_or_else(|error| {
            log::debug!("villager trade {} skipped: {error}", self.key);
            None
        })
    }
}

/// Vanilla `TradeSet`: how many offers to roll from a list of trades.
pub struct TradeSet {
    /// The registry key, e.g. `armorer/level_1`.
    pub key: Identifier,
    /// The listings to draw from, in tag order.
    pub trades: &'static [&'static VillagerTrade],
    /// How many offers to roll.
    pub amount: TradeInt,
    /// Whether a listing may be rolled more than once.
    pub allow_duplicates: bool,
    /// The world random sequence the rolls draw from.
    pub random_sequence: Option<Identifier>,
}

impl TradeSet {
    /// Vanilla `calculateNumberOfTrades`.
    pub fn calculate_number_of_trades(&self, ctx: &mut LootContext<'_>) -> i32 {
        (self.amount)(ctx)
    }

    /// Vanilla `AbstractVillager.addOffersFromTradeSet` after the context is built:
    /// rolls this set's offers into `offers`. `ctx` must use the set's random sequence.
    pub fn add_offers(&self, ctx: &mut LootContext<'_>, offers: &mut MerchantOffers) {
        let number_of_offers = self.calculate_number_of_trades(ctx);
        if self.allow_duplicates {
            Self::add_offers_from_item_listings(ctx, offers, self.trades, number_of_offers);
        } else {
            Self::add_offers_from_item_listings_without_duplicates(
                ctx,
                offers,
                self.trades,
                number_of_offers,
            );
        }
    }

    /// Vanilla `addOffersFromItemListings`: a listing may be picked again; one that
    /// yields nothing is dropped.
    fn add_offers_from_item_listings(
        ctx: &mut LootContext<'_>,
        offers: &mut MerchantOffers,
        trades: &[&VillagerTrade],
        number_of_offers: i32,
    ) {
        let mut potential_offers = trades.to_vec();
        let mut offers_found = 0;
        while offers_found < number_of_offers && !potential_offers.is_empty() {
            let roll = ctx.rng.next_i32_bounded(potential_offers.len() as i32) as usize;
            match potential_offers[roll].roll_offer(ctx) {
                Some(offer) => {
                    offers.push(offer);
                    offers_found += 1;
                }
                None => {
                    potential_offers.remove(roll);
                }
            }
        }
    }

    /// Vanilla `addOffersFromItemListingsWithoutDuplicates`: every listing is tried once.
    fn add_offers_from_item_listings_without_duplicates(
        ctx: &mut LootContext<'_>,
        offers: &mut MerchantOffers,
        trades: &[&VillagerTrade],
        number_of_offers: i32,
    ) {
        let mut leftover_offers = trades.to_vec();
        let mut offers_found = 0;
        while offers_found < number_of_offers && !leftover_offers.is_empty() {
            let roll = ctx.rng.next_i32_bounded(leftover_offers.len() as i32) as usize;
            let trade = leftover_offers.remove(roll);
            if let Some(offer) = trade.roll_offer(ctx) {
                offers.push(offer);
                offers_found += 1;
            }
        }
    }
}
