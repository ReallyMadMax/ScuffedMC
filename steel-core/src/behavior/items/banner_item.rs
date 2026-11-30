//! Vanilla `BannerItem`: a standing/wall banner block item.

use steel_macros::item_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::properties::Direction;

use super::StandingAndWallBlockItem;
use crate::behavior::context::{InteractionResult, UseOnContext};
use crate::behavior::item::ItemBehavior;

/// Vanilla `BannerItem`: a `StandingAndWallBlockItem` that always attaches downward.
#[item_behavior(class = "BannerItem")]
pub struct BannerItem {
    #[json_arg(vanilla_blocks, json = "block")]
    standing_block: BlockRef,
    #[json_arg(vanilla_blocks, json = "wall_block")]
    wall_block: BlockRef,
    placement: StandingAndWallBlockItem,
}

impl BannerItem {
    /// Creates banner item behavior; vanilla hardcodes the downward attachment.
    #[must_use]
    pub const fn new(standing_block: BlockRef, wall_block: BlockRef) -> Self {
        Self {
            standing_block,
            wall_block,
            placement: StandingAndWallBlockItem::new(standing_block, wall_block, Direction::Down),
        }
    }

    /// The standing banner block.
    #[must_use]
    pub const fn standing_block(&self) -> BlockRef {
        self.standing_block
    }

    /// The wall banner block.
    #[must_use]
    pub const fn wall_block(&self) -> BlockRef {
        self.wall_block
    }
}

impl ItemBehavior for BannerItem {
    fn use_on(&self, context: &mut UseOnContext) -> InteractionResult {
        self.placement.use_on(context)
    }

    fn as_banner_item(&self) -> Option<&BannerItem> {
        Some(self)
    }
}
