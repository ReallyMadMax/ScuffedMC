//! Filled maps: vanilla `MapItemSavedData` and its per-domain storage.
//!
//! Maps belong to a Steel domain and are stored through the domain default
//! world's saved data, like the scoreboard. See [`storage`] for the file layout.

mod cache;
mod decoration;
mod holding_player;
mod saved_data;
pub mod storage;

pub(crate) use cache::DomainMaps;
pub use cache::MapDataStorage;
pub use decoration::{MapBanner, MapDecoration, MapFrame};
pub use holding_player::HoldingPlayer;
pub use saved_data::{
    HALF_MAP_SIZE, MAP_COLOR_COUNT, MAP_SIZE, MAX_SCALE, MapItemSavedData, SharedMapData,
    TRACKED_DECORATION_LIMIT,
};

#[cfg(test)]
mod tests;
