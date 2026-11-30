//! Region helpers shared by the block-region commands (`/fill`, `/clone`).

use steel_registry::vanilla_game_rules::MAX_BLOCK_MODIFICATIONS;
use steel_utils::BoundingBox;
use text_components::{TextComponent, translation::Translation};

use super::super::brigadier::CommandSyntaxError;
use crate::world::World;

/// Returns the number of blocks in `region`, saturating instead of overflowing.
pub(super) fn block_region_volume(region: BoundingBox) -> i64 {
    i64::from(region.width())
        .saturating_mul(i64::from(region.height()))
        .saturating_mul(i64::from(region.depth()))
}

/// Fails with `too_big` when `region` exceeds the world's `commandModificationBlockLimit`.
pub(super) fn ensure_within_block_limit(
    world: &World,
    region: BoundingBox,
    too_big: &Translation<2>,
) -> Result<(), CommandSyntaxError> {
    let area = block_region_volume(region);
    let limit = world.get_game_rule(&MAX_BLOCK_MODIFICATIONS);
    if area <= i64::from(limit) {
        return Ok(());
    }
    let message = too_big
        .message([
            TextComponent::from(limit.to_string()),
            TextComponent::from(area.to_string()),
        ])
        .component();
    Err(CommandSyntaxError::dynamic(message))
}
