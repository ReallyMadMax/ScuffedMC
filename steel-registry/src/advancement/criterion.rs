//! Vanilla advancement criteria: a trigger and its typed conditions.
//!
//! The build script turns each vanilla criterion's JSON into one of these instances.
//! Criteria of triggers Steel doesn't fire yet are [`CriterionInstance::Unsupported`]
//! and never listen.

use steel_utils::Identifier;

use crate::item_predicate::{IntBounds, ItemPredicate};
use crate::item_stack::ItemStack;
use crate::recipe::UntypedRecipeRef;

/// The triggers Steel fires; each keys a player's listeners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TriggerKind {
    /// `minecraft:inventory_changed`.
    InventoryChanged,
    /// `minecraft:recipe_unlocked`.
    RecipeUnlocked,
    /// `minecraft:recipe_crafted`.
    RecipeCrafted,
}

/// One criterion's trigger and conditions.
#[derive(Debug, Default)]
pub enum CriterionInstance {
    /// `minecraft:impossible`: only commands grant it.
    #[default]
    Impossible,
    InventoryChanged(InventoryChangeInstance),
    RecipeUnlocked(RecipeUnlockedInstance),
    RecipeCrafted(RecipeCraftedInstance),
    /// A trigger Steel does not fire yet, by its id.
    Unsupported(Identifier),
}

impl CriterionInstance {
    /// The trigger whose firing can grant this criterion; `None` when nothing fires it.
    #[must_use]
    pub const fn trigger_kind(&self) -> Option<TriggerKind> {
        match self {
            Self::InventoryChanged(_) => Some(TriggerKind::InventoryChanged),
            Self::RecipeUnlocked(_) => Some(TriggerKind::RecipeUnlocked),
            Self::RecipeCrafted(_) => Some(TriggerKind::RecipeCrafted),
            Self::Impossible | Self::Unsupported(_) => None,
        }
    }
}

/// Vanilla `InventoryChangeTrigger.TriggerInstance.Slots`.
#[derive(Debug, Clone, Copy)]
pub struct InventorySlotsPredicate {
    pub occupied: IntBounds,
    pub full: IntBounds,
    pub empty: IntBounds,
}

impl InventorySlotsPredicate {
    pub const ANY: Self = Self {
        occupied: IntBounds::ANY,
        full: IntBounds::ANY,
        empty: IntBounds::ANY,
    };

    #[must_use]
    pub fn matches(&self, full: i32, empty: i32, occupied: i32) -> bool {
        self.full.matches(full) && self.empty.matches(empty) && self.occupied.matches(occupied)
    }
}

/// Vanilla `InventoryChangeTrigger.TriggerInstance`.
#[derive(Debug)]
pub struct InventoryChangeInstance {
    pub slots: InventorySlotsPredicate,
    pub items: Vec<ItemPredicate>,
}

impl InventoryChangeInstance {
    /// Vanilla `matches`: the slot counts first; then one predicate tests only the changed
    /// stack, while several each need a distinct stack in `inventory`.
    #[must_use]
    pub fn matches(
        &self,
        inventory: &[ItemStack],
        changed: &ItemStack,
        full: i32,
        empty: i32,
        occupied: i32,
    ) -> bool {
        if !self.slots.matches(full, empty, occupied) {
            return false;
        }
        match self.items.as_slice() {
            [] => true,
            [only] => !changed.is_empty() && only.matches(changed),
            several => {
                let mut remaining: Vec<&ItemPredicate> = several.iter().collect();
                for stack in inventory {
                    if remaining.is_empty() {
                        return true;
                    }
                    if !stack.is_empty() {
                        remaining.retain(|predicate| !predicate.matches(stack));
                    }
                }
                remaining.is_empty()
            }
        }
    }
}

/// Vanilla `RecipeUnlockedTrigger.TriggerInstance`.
#[derive(Debug)]
pub struct RecipeUnlockedInstance {
    pub recipes: Vec<UntypedRecipeRef>,
}

impl RecipeUnlockedInstance {
    #[must_use]
    pub fn matches(&self, recipe: UntypedRecipeRef) -> bool {
        self.recipes
            .iter()
            .any(|candidate| candidate.key() == recipe.key())
    }
}

/// Vanilla `RecipeCraftedTrigger.TriggerInstance`.
#[derive(Debug)]
pub struct RecipeCraftedInstance {
    pub recipes: Vec<UntypedRecipeRef>,
    pub ingredients: Vec<ItemPredicate>,
}

impl RecipeCraftedInstance {
    /// Vanilla `matches`: one of the recipes, and each ingredient predicate consumes a
    /// distinct used stack.
    #[must_use]
    pub fn matches(&self, recipe: UntypedRecipeRef, used: &[ItemStack]) -> bool {
        if !self
            .recipes
            .iter()
            .any(|candidate| candidate.key() == recipe.key())
        {
            return false;
        }
        let mut remaining: Vec<&ItemStack> = used.iter().collect();
        self.ingredients.iter().all(|predicate| {
            let found = remaining.iter().position(|stack| predicate.matches(*stack));
            found.map(|index| remaining.remove(index)).is_some()
        })
    }
}

#[cfg(test)]
mod tests;
