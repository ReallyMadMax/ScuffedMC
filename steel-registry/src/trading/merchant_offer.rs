//! Vanilla `MerchantOffer`: one trade a merchant offers, with its stock and pricing.

use std::io::{self, Cursor, Write};

use crate::item_stack::ItemStack;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompound;
use simdnbt::owned::NbtCompound;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::serial::{ReadFrom, WriteTo};

use super::ItemCost;

const BUY_TAG: &str = "buy";
const BUY_B_TAG: &str = "buyB";
const SELL_TAG: &str = "sell";
const USES_TAG: &str = "uses";
const MAX_USES_TAG: &str = "maxUses";
const REWARD_EXP_TAG: &str = "rewardExp";
const SPECIAL_PRICE_TAG: &str = "specialPrice";
const DEMAND_TAG: &str = "demand";
const PRICE_MULTIPLIER_TAG: &str = "priceMultiplier";
const XP_TAG: &str = "xp";
/// Vanilla `MerchantOffer.CODEC` defaults.
const DEFAULT_MAX_USES: i32 = 4;
const DEFAULT_XP: i32 = 1;

/// One trade: what it costs, what it gives and how often it can be made.
#[derive(Debug, Clone, PartialEq)]
pub struct MerchantOffer {
    base_cost_a: ItemCost,
    cost_b: Option<ItemCost>,
    result: ItemStack,
    uses: i32,
    max_uses: i32,
    reward_exp: bool,
    special_price_diff: i32,
    demand: i32,
    price_multiplier: f32,
    xp: i32,
}

impl MerchantOffer {
    /// A fresh offer with no uses, demand or special price.
    #[must_use]
    pub const fn new(
        base_cost_a: ItemCost,
        cost_b: Option<ItemCost>,
        result: ItemStack,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    ) -> Self {
        Self {
            base_cost_a,
            cost_b,
            result,
            uses: 0,
            max_uses,
            reward_exp: true,
            special_price_diff: 0,
            demand: 0,
            price_multiplier,
            xp,
        }
    }

    /// The first payment before demand and special prices.
    #[must_use]
    pub const fn base_cost_a(&self) -> &ItemStack {
        self.base_cost_a.item_stack()
    }

    /// The first payment after demand and special prices.
    #[must_use]
    pub fn cost_a(&self) -> ItemStack {
        self.base_cost_a
            .item_stack()
            .copy_with_count(self.modified_cost_count(&self.base_cost_a))
    }

    /// Vanilla `getModifiedCostCount`: the base price raised by demand, shifted by the
    /// special price and kept within one stack.
    fn modified_cost_count(&self, cost: &ItemCost) -> i32 {
        let base_price = cost.count();
        // Vanilla multiplies the ints before widening to float, and `Mth.floor`
        // saturates like Rust's float-to-int cast.
        let demand_diff = 0.max(
            (base_price.wrapping_mul(self.demand) as f32 * self.price_multiplier).floor() as i32,
        );
        base_price
            .wrapping_add(demand_diff)
            .wrapping_add(self.special_price_diff)
            .clamp(1, cost.item_stack().max_stack_size())
    }

    /// The second payment, or an empty stack when there is none.
    #[must_use]
    pub fn cost_b(&self) -> ItemStack {
        self.cost_b
            .as_ref()
            .map_or_else(ItemStack::empty, |cost| cost.item_stack().clone())
    }

    /// The first payment's cost.
    #[must_use]
    pub const fn item_cost_a(&self) -> &ItemCost {
        &self.base_cost_a
    }

    /// The second payment's cost, if the offer has one.
    #[must_use]
    pub const fn item_cost_b(&self) -> Option<&ItemCost> {
        self.cost_b.as_ref()
    }

    /// What the offer gives.
    #[must_use]
    pub const fn result(&self) -> &ItemStack {
        &self.result
    }

    /// Vanilla `updateDemand`: well-used offers grow in demand, unused ones fall.
    pub const fn update_demand(&mut self) {
        self.demand = self.demand + self.uses - (self.max_uses - self.uses);
    }

    /// A copy of the result for the result slot.
    #[must_use]
    pub fn assemble(&self) -> ItemStack {
        self.result.clone()
    }

    /// Trades made since the last restock.
    #[must_use]
    pub const fn uses(&self) -> i32 {
        self.uses
    }

    /// Restocks the offer.
    pub const fn reset_uses(&mut self) {
        self.uses = 0;
    }

    /// Trades allowed between restocks.
    #[must_use]
    pub const fn max_uses(&self) -> i32 {
        self.max_uses
    }

    /// Counts one more trade.
    pub const fn increase_uses(&mut self) {
        self.uses += 1;
    }

    /// How much the price is raised by recent use.
    #[must_use]
    pub const fn demand(&self) -> i32 {
        self.demand
    }

    /// Shifts the special price, a discount when negative.
    pub const fn add_to_special_price_diff(&mut self, add: i32) {
        self.special_price_diff += add;
    }

    /// Clears the special price.
    pub const fn reset_special_price_diff(&mut self) {
        self.special_price_diff = 0;
    }

    /// The special price shift for the trading player.
    #[must_use]
    pub const fn special_price_diff(&self) -> i32 {
        self.special_price_diff
    }

    /// Sets the special price shift.
    pub const fn set_special_price_diff(&mut self, value: i32) {
        self.special_price_diff = value;
    }

    /// How strongly demand and reputation move the price.
    #[must_use]
    pub const fn price_multiplier(&self) -> f32 {
        self.price_multiplier
    }

    /// Merchant experience a trade earns.
    #[must_use]
    pub const fn xp(&self) -> i32 {
        self.xp
    }

    /// Whether every allowed trade has been made.
    #[must_use]
    pub const fn is_out_of_stock(&self) -> bool {
        self.uses >= self.max_uses
    }

    /// Uses up the offer.
    pub const fn set_to_out_of_stock(&mut self) {
        self.uses = self.max_uses;
    }

    /// Whether a restock would change anything.
    #[must_use]
    pub const fn needs_restock(&self) -> bool {
        self.uses > 0
    }

    /// Whether a trade drops experience orbs.
    #[must_use]
    pub const fn should_reward_exp(&self) -> bool {
        self.reward_exp
    }

    /// Whether `buy_a` and `buy_b` pay for this offer at its current price.
    #[must_use]
    pub fn satisfied_by(&self, buy_a: &ItemStack, buy_b: &ItemStack) -> bool {
        if !self.base_cost_a.test(buy_a)
            || buy_a.count() < self.modified_cost_count(&self.base_cost_a)
        {
            return false;
        }
        match &self.cost_b {
            None => buy_b.is_empty(),
            Some(cost_b) => cost_b.test(buy_b) && buy_b.count() >= cost_b.count(),
        }
    }

    /// Takes the payment from `buy_a` and `buy_b`, returning whether they paid.
    pub fn take(&self, buy_a: &mut ItemStack, buy_b: &mut ItemStack) -> bool {
        if !self.satisfied_by(buy_a, buy_b) {
            return false;
        }
        buy_a.shrink(self.cost_a().count());
        let cost_b = self.cost_b();
        if !cost_b.is_empty() {
            buy_b.shrink(cost_b.count());
        }
        true
    }

    /// Vanilla `MerchantOffer.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert(BUY_TAG, self.base_cost_a.to_nbt());
        if let Some(cost_b) = &self.cost_b {
            nbt.insert(BUY_B_TAG, cost_b.to_nbt());
        }
        nbt.insert(SELL_TAG, self.result.to_nbt_tag_ref());
        nbt.insert(USES_TAG, self.uses);
        nbt.insert(MAX_USES_TAG, self.max_uses);
        nbt.insert(REWARD_EXP_TAG, self.reward_exp);
        nbt.insert(SPECIAL_PRICE_TAG, self.special_price_diff);
        nbt.insert(DEMAND_TAG, self.demand);
        nbt.insert(PRICE_MULTIPLIER_TAG, self.price_multiplier);
        nbt.insert(XP_TAG, self.xp);
        nbt
    }

    /// Vanilla `MerchantOffer.CODEC` decoding; `None` without a valid `buy` or `sell`.
    /// The other fields are lenient and fall back to their defaults.
    #[must_use]
    pub fn from_nbt(nbt: &BorrowedNbtCompound<'_, '_>) -> Option<Self> {
        let base_cost_a = ItemCost::from_nbt(&nbt.compound(BUY_TAG)?)?;
        let cost_b = nbt
            .compound(BUY_B_TAG)
            .and_then(|cost| ItemCost::from_nbt(&cost));
        let result = ItemStack::from_borrowed_compound(&nbt.compound(SELL_TAG)?)?;
        Some(Self {
            base_cost_a,
            cost_b,
            result,
            uses: nbt.int_value(USES_TAG).unwrap_or(0),
            max_uses: nbt.int_value(MAX_USES_TAG).unwrap_or(DEFAULT_MAX_USES),
            reward_exp: nbt
                .byte_value(REWARD_EXP_TAG)
                .is_none_or(|value| value != 0),
            special_price_diff: nbt.int_value(SPECIAL_PRICE_TAG).unwrap_or(0),
            demand: nbt.int_value(DEMAND_TAG).unwrap_or(0),
            price_multiplier: nbt.float_value(PRICE_MULTIPLIER_TAG).unwrap_or(0.0),
            xp: nbt.int_value(XP_TAG).unwrap_or(DEFAULT_XP),
        })
    }
}

impl WriteTo for MerchantOffer {
    /// Vanilla `MerchantOffer.writeToStream`.
    fn write(&self, writer: &mut impl Write) -> io::Result<()> {
        self.base_cost_a.write(writer)?;
        self.result.write(writer)?;
        match &self.cost_b {
            Some(cost_b) => {
                true.write(writer)?;
                cost_b.write(writer)?;
            }
            None => false.write(writer)?,
        }
        self.is_out_of_stock().write(writer)?;
        self.uses.write(writer)?;
        self.max_uses.write(writer)?;
        self.xp.write(writer)?;
        self.special_price_diff.write(writer)?;
        self.price_multiplier.write(writer)?;
        self.demand.write(writer)
    }
}

impl ReadFrom for MerchantOffer {
    /// Vanilla `MerchantOffer.createFromStream`.
    fn read(data: &mut Cursor<&[u8]>) -> io::Result<Self> {
        let base_cost_a = ItemCost::read(data)?;
        let result = ItemStack::read(data)?;
        let cost_b = if bool::read(data)? {
            Some(ItemCost::read(data)?)
        } else {
            None
        };
        let is_exhausted = bool::read(data)?;
        let uses = i32::read(data)?;
        let max_uses = i32::read(data)?;
        let xp = i32::read(data)?;
        let special_price_diff = i32::read(data)?;
        let price_multiplier = f32::read(data)?;
        let demand = i32::read(data)?;
        let mut offer = Self {
            uses,
            special_price_diff,
            demand,
            ..Self::new(base_cost_a, cost_b, result, max_uses, xp, price_multiplier)
        };
        if is_exhausted {
            offer.set_to_out_of_stock();
        }
        Ok(offer)
    }
}
