//! Vanilla `EnchantmentProvider`: data-driven ways to enchant an item, used for mob
//! spawn gear, raid gear and enderman loot. Steel compiles the vanilla entries into
//! `vanilla_enchantment_providers`.

use steel_utils::Identifier;

use crate::enchantment::EnchantmentRef;

/// One vanilla enchantment provider. Only the forms vanilla data uses are supported;
/// the build script rejects others.
#[derive(Debug)]
pub enum EnchantmentProvider {
    /// Vanilla `EnchantmentsByCostWithDifficulty`: an enchanting-table roll from the
    /// `enchantments` tag, costing between `min_cost` and `min_cost` plus the local
    /// difficulty's share of `max_cost_span`.
    ByCostWithDifficulty {
        enchantments: Identifier,
        min_cost: i32,
        max_cost_span: i32,
    },
    /// Vanilla `SingleEnchantment` with a constant level.
    Single {
        enchantment: EnchantmentRef,
        level: i32,
    },
}
