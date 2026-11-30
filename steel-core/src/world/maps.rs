//! Map access for a world, through its domain's map storage.

use std::sync::Arc;

use steel_registry::data_components::components::MapId;
use steel_registry::data_components::vanilla_components::MAP_ID;

use super::World;
use crate::behavior::ITEM_BEHAVIORS;
use crate::entity::ItemFrame;
use crate::map::{MapDataStorage, SharedMapData};

impl World {
    /// The map storage of this world's domain, once it is bound.
    #[must_use]
    pub fn map_data_storage(&self) -> Option<Arc<MapDataStorage>> {
        self.maps.read().clone()
    }

    /// Returns map `id` of this world's domain, or `None` when it does not exist.
    #[must_use]
    pub fn get_map_data(&self, id: MapId) -> Option<SharedMapData> {
        self.map_data_storage()?.get(id)
    }

    /// Shows the map in `frame` to every player in this world.
    ///
    /// Vanilla `ServerEntity.sendChanges` runs this for each tracked item frame every
    /// tenth tracker tick, for all of the level's players.
    pub(crate) fn send_framed_map_updates(&self, frame: &dyn ItemFrame) {
        let item_stack = frame.get_item();
        if ITEM_BEHAVIORS
            .get_behavior(item_stack.item())
            .as_map_item()
            .is_none()
        {
            return;
        }
        let Some(id) = item_stack.get(MAP_ID).copied() else {
            return;
        };
        let Some(data) = self.get_map_data(id) else {
            return;
        };
        self.players.iter_players(|_, player| {
            let packet = {
                let mut data = data.lock();
                data.tick_carried_by(player, &item_stack, Some(frame));
                data.get_update_packet(id, player)
            };
            if let Some(packet) = packet {
                player.send_packet(packet);
            }
            true
        });
    }
}
