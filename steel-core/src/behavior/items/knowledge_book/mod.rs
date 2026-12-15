//! Vanilla `KnowledgeBookItem`: unlocks the recipes it lists.

use steel_macros::item_behavior;
use steel_registry::REGISTRY;
use steel_registry::data_components::vanilla_components::RECIPES;
use steel_registry::stat::vanilla_stat_types;

use crate::behavior::{InteractionResult, ItemBehavior, UseItemContext};

/// Behavior for the knowledge book.
#[item_behavior]
pub struct KnowledgeBookItem;

impl ItemBehavior for KnowledgeBookItem {
    /// Vanilla `KnowledgeBookItem.use`: consumes the book, then awards every recipe it
    /// lists; an empty book, or one naming an unknown recipe, fails.
    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let player = context.player;
        let has_infinite_materials = player.has_infinite_materials();
        let (item, keys) = context.inv.with_item(|stack| {
            let item = stack.item();
            let keys = stack
                .get(RECIPES)
                .map_or_else(Vec::new, |recipes| recipes.keys().to_vec());
            stack.consume(1, has_infinite_materials);
            (item, keys)
        });
        if keys.is_empty() {
            return InteractionResult::Fail;
        }
        let mut recipes = Vec::with_capacity(keys.len());
        for key in &keys {
            let Some(recipe) = REGISTRY.recipes.by_key(key) else {
                log::error!("Invalid recipe: {key}");
                return InteractionResult::Fail;
            };
            recipes.push(recipe);
        }
        player.award_recipes(&recipes);
        player.award_stat(&vanilla_stat_types::ITEM_USED, item);
        InteractionResult::Success
    }
}

#[cfg(test)]
mod tests;
