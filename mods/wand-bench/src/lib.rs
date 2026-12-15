//! Ancestry's directional crafting station.
#![recursion_limit = "256"]

use std::sync::Arc;
use steel_core::behavior::{
    BlockBehavior, BlockBehaviorRegistry, BlockHitResult, BlockPlaceContext, InteractionResult,
    InventoryAccess,
};
use steel_core::content::ContentMod;
use steel_core::inventory::menu::kinds::crafting_at;
use steel_core::player::Player;
use steel_core::world::World;
use steel_registry::blocks::{
    block_state_ext::BlockStateExt as _, properties::BlockStateProperties,
};
use steel_utils::{BlockPos, BlockStateId};
use text_components::TextComponent;

include!(concat!(env!("OUT_DIR"), "/content.rs"));
use steel_heritage_blocks::WAND_CRAFTING_BENCH;

/// Registry, item behavior and loot are generated from the Fabric jar.
pub const CONTENT: ContentMod = ContentMod::new(NAMESPACE, register_steel_heritage_entries)
    .with_block_behaviors(register_blocks)
    .with_item_behaviors(steel_heritage_item_behaviors::register_steel_heritage_item_behaviors)
    .with_loot_tables(register_steel_heritage_loot_tables);

fn register_blocks(registry: &mut BlockBehaviorRegistry) {
    registry.set_behavior(&WAND_CRAFTING_BENCH, Box::new(WandBench));
}

struct WandBench;
impl BlockBehavior for WandBench {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(WAND_CRAFTING_BENCH.default_state().set_value(
            &BlockStateProperties::HORIZONTAL_FACING,
            context.horizontal_direction().opposite(),
        ))
    }

    fn use_without_item(
        &self,
        _state: BlockStateId,
        _world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        let inventory = Arc::clone(&player.inventory);
        player.open_menu(
            TextComponent::translated(text_components::translation::TranslatedMessage {
                key: "block.steel_heritage.wand_crafting_bench".into(),
                fallback: None,
                args: None,
            }),
            move |context| crafting_at(inventory, context.container_id, pos, &WAND_CRAFTING_BENCH),
        );
        InteractionResult::Success
    }
}
