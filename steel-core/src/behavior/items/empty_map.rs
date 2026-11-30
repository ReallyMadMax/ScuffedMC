//! Vanilla `EmptyMapItem`: using an empty map turns it into a map of the area.

use steel_macros::item_behavior;
use steel_registry::sound_events;
use steel_registry::stat::vanilla_stat_types;

use super::MapItem;
use crate::behavior::{InteractionResult, ItemBehavior, UseItemContext};
use crate::entity::Entity as _;
use crate::inventory::container::Container as _;
use crate::player::player_inventory::Prediction;

/// Volume and pitch of the map creation sound.
const CREATE_SOUND_VOLUME: f32 = 1.0;
const CREATE_SOUND_PITCH: f32 = 1.0;

/// Empty map item behavior.
#[item_behavior]
pub struct EmptyMapItem;

impl ItemBehavior for EmptyMapItem {
    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let player = context.player;
        let world = context.world;
        let block_pos = player.block_position();
        let Some(map) = MapItem::create(world, block_pos.x(), block_pos.z(), 0, true, false) else {
            log::error!(
                "Cannot create a map: world {} is not bound to its domain's maps",
                world.key
            );
            return InteractionResult::Fail;
        };

        let has_infinite_materials = player.has_infinite_materials();
        let (item, held_is_empty) = context.inv.with_item(|stack| {
            let item = stack.item();
            stack.consume(1, has_infinite_materials);
            (item, stack.is_empty())
        });
        player.award_stat(&vanilla_stat_types::ITEM_USED, item);
        world.play_sound_at(
            &sound_events::UI_CARTOGRAPHY_TABLE_TAKE_RESULT,
            player.sound_source(),
            player.position(),
            CREATE_SOUND_VOLUME,
            CREATE_SOUND_PITCH,
            None,
        );

        if held_is_empty {
            context.inv.with_item(|stack| *stack = map);
            return InteractionResult::Success;
        }
        let mut added = map.clone();
        if !context
            .inv
            .with_inventory(|inventory| inventory.add(&mut added))
        {
            let _ = player.drop_item(map, false, Prediction::ServerOnly);
        }
        InteractionResult::Success
    }
}
