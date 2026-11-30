//! Vanilla `MapItem`: filled maps and the explorer maps sharing its class.

mod update;

use std::sync::Arc;

use steel_macros::item_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::components::{MapId, MapPostProcessing};
use steel_registry::data_components::vanilla_components::{MAP_ID, MAP_POST_PROCESSING};
use steel_registry::equipment::EquipmentSlotType;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_dimension_types, vanilla_items};
use steel_utils::Identifier;

use crate::behavior::items::block_transformer;
use crate::behavior::{InteractionResult, InventoryTickContext, ItemBehavior, UseOnContext};
use crate::entity::Entity as _;
use crate::map::{MapItemSavedData, SharedMapData};
use crate::world::World;

/// Filled map item behavior.
#[item_behavior]
pub struct MapItem;

impl MapItem {
    /// Creates a filled map showing a new map of `world` around (`origin_x`, `origin_z`).
    ///
    /// Returns `None` when the world is not bound to its domain's maps.
    #[must_use]
    pub fn create(
        world: &World,
        origin_x: i32,
        origin_z: i32,
        scale: u8,
        track_position: bool,
        unlimited_tracking: bool,
    ) -> Option<ItemStack> {
        let mut map = ItemStack::new(&vanilla_items::FILLED_MAP);
        Self::apply_new_saved_data(
            world,
            &mut map,
            origin_x,
            origin_z,
            scale,
            track_position,
            unlimited_tracking,
        )?;
        Some(map)
    }

    /// Points `map` at a new map of `world` around (`origin_x`, `origin_z`).
    ///
    /// Returns `None`, leaving `map` unchanged, when the world is not bound to its
    /// domain's maps.
    pub fn apply_new_saved_data(
        world: &World,
        map: &mut ItemStack,
        origin_x: i32,
        origin_z: i32,
        scale: u8,
        track_position: bool,
        unlimited_tracking: bool,
    ) -> Option<()> {
        let new_id = Self::create_new_saved_data(
            world,
            origin_x,
            origin_z,
            scale,
            track_position,
            unlimited_tracking,
            world.key.clone(),
        )?;
        map.set(MAP_ID, new_id);
        Some(())
    }

    fn create_new_saved_data(
        world: &World,
        x_spawn: i32,
        z_spawn: i32,
        scale: u8,
        tracking_position: bool,
        unlimited_tracking: bool,
        dimension: Identifier,
    ) -> Option<MapId> {
        let storage = world.map_data_storage()?;
        let new_data = MapItemSavedData::create_fresh(
            f64::from(x_spawn),
            f64::from(z_spawn),
            scale,
            tracking_position,
            unlimited_tracking,
            dimension,
            world.dimension_type == &vanilla_dimension_types::THE_NETHER,
        );
        let id = storage.get_free_map_id();
        storage.set(id, new_data);
        Some(id)
    }

    /// The map `item_stack` shows, if it exists.
    #[must_use]
    pub fn get_saved_data(item_stack: &ItemStack, world: &World) -> Option<SharedMapData> {
        world.get_map_data(*item_stack.get(MAP_ID)?)
    }

    fn scale_map(item_stack: &mut ItemStack, world: &World) {
        Self::replace_with_copy(item_stack, world, MapItemSavedData::scaled);
    }

    fn lock_map(item_stack: &mut ItemStack, world: &World) {
        Self::replace_with_copy(item_stack, world, MapItemSavedData::locked);
    }

    /// Points `item_stack` at a new map made from the one it shows.
    fn replace_with_copy(
        item_stack: &mut ItemStack,
        world: &World,
        copy: impl FnOnce(&MapItemSavedData) -> MapItemSavedData,
    ) {
        let Some(original) = Self::get_saved_data(item_stack, world) else {
            return;
        };
        let Some(storage) = world.map_data_storage() else {
            return;
        };
        let id = storage.get_free_map_id();
        let new_data = copy(&original.lock());
        storage.set(id, new_data);
        item_stack.set(MAP_ID, id);
    }
}

impl ItemBehavior for MapItem {
    fn inventory_tick(&self, context: &mut InventoryTickContext<'_>) {
        let Some(item_stack) = context.with_item(|stack| stack.clone()) else {
            return;
        };
        let Some(data) = Self::get_saved_data(&item_stack, context.world) else {
            return;
        };
        let Some(player) = context
            .owner
            .as_player()
            .and_then(|player| context.world.players.get_by_entity_id(player.id()))
        else {
            return;
        };

        let mut data = data.lock();
        data.tick_carried_by(&player, &item_stack, None);
        if !data.is_locked()
            && context
                .slot
                .is_some_and(|slot| slot.slot_type() == EquipmentSlotType::Hand)
        {
            Self::update(context.world, &player, &mut data);
        }
    }

    fn on_crafted_post_process(&self, item_stack: &mut ItemStack, world: &Arc<World>) {
        let Some(post_processing) = item_stack.get(MAP_POST_PROCESSING).copied() else {
            return;
        };
        item_stack.remove(MAP_POST_PROCESSING);
        match post_processing {
            MapPostProcessing::Lock => Self::lock_map(item_stack, world),
            MapPostProcessing::Scale => Self::scale_map(item_stack, world),
        }
    }

    fn use_on(&self, context: &mut UseOnContext) -> InteractionResult {
        let pos = context.hit_result.block_pos;
        let clicked = context.world.get_block_state(pos);
        if !clicked.get_block().has_tag(&BlockTag::BANNERS) {
            return block_transformer::use_on(context);
        }

        let item_stack = context.inv.with_item(|stack| stack.clone());
        if let Some(data) = Self::get_saved_data(&item_stack, context.world)
            && !data.lock().toggle_banner(context.world, pos)
        {
            return InteractionResult::Fail;
        }
        InteractionResult::Success
    }

    fn as_map_item(&self) -> Option<&MapItem> {
        Some(self)
    }
}
