//! Loaded maps of each domain, saved through the domain default world.
//!
//! Like vanilla `SavedDataStorage`, a map is read from disk the first time it is
//! asked for and stays cached, misses included, until shutdown.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

use rustc_hash::FxHashMap;
use steel_registry::data_components::components::MapId;
use steel_registry::dimension_type::DimensionTypeRef;
use steel_registry::vanilla_dimension_types;
use steel_utils::Identifier;
use steel_utils::locks::{AsyncMutex, SyncMutex};

use super::saved_data::{MapItemSavedData, SharedMapData};
use super::storage::{MapFiles, MapIndex};
use crate::server::worlds::WorldMap;
#[cfg(test)]
use crate::world::World;

#[derive(Debug)]
struct IndexState {
    index: MapIndex,
    dirty: bool,
}

/// One domain's map id counter and loaded maps (vanilla `SavedDataStorage` for maps).
pub struct MapDataStorage {
    files: MapFiles,
    /// Dimension types of the domain's worlds, keyed by world key.
    dimension_types: FxHashMap<Identifier, DimensionTypeRef>,
    index: SyncMutex<IndexState>,
    maps: SyncMutex<BTreeMap<i32, Option<SharedMapData>>>,
    save_lock: AsyncMutex<()>,
}

impl MapDataStorage {
    /// Creates storage over `files`, starting from `index`.
    #[must_use]
    pub fn new(
        files: MapFiles,
        index: MapIndex,
        dimension_types: FxHashMap<Identifier, DimensionTypeRef>,
    ) -> Self {
        Self {
            files,
            dimension_types,
            index: SyncMutex::new(IndexState {
                index,
                dirty: false,
            }),
            maps: SyncMutex::new(BTreeMap::new()),
            save_lock: AsyncMutex::new(()),
        }
    }

    /// Opens storage over `files`, reading its id counter.
    pub async fn load(
        files: MapFiles,
        dimension_types: FxHashMap<Identifier, DimensionTypeRef>,
    ) -> io::Result<Self> {
        let index = files.load_index().await?;
        Ok(Self::new(files, index, dimension_types))
    }

    /// In-memory storage for one world outside any domain binding.
    #[cfg(test)]
    pub(crate) fn standalone(world: &World) -> Self {
        Self::new(
            MapFiles::new(None),
            MapIndex::default(),
            FxHashMap::from_iter([(world.key.clone(), world.dimension_type)]),
        )
    }

    /// Whether `dimension` is one of this domain's nether worlds.
    #[must_use]
    pub fn is_nether_dimension(&self, dimension: &Identifier) -> bool {
        self.dimension_types
            .get(dimension)
            .is_some_and(|dimension_type| *dimension_type == &vanilla_dimension_types::THE_NETHER)
    }

    /// Returns map `id`, reading it on first use; `None` when it does not exist.
    pub fn get(&self, id: MapId) -> Option<SharedMapData> {
        let mut maps = self.maps.lock();
        if let Some(cached) = maps.get(&id.id()) {
            return cached.clone();
        }
        let loaded = self.read(id).map(|data| Arc::new(SyncMutex::new(data)));
        maps.insert(id.id(), loaded.clone());
        loaded
    }

    fn read(&self, id: MapId) -> Option<MapItemSavedData> {
        let persistent = match self.files.load_map(id) {
            Ok(persistent) => persistent?,
            Err(error) => {
                log::error!("Failed to load map {}: {error}", id.id());
                return None;
            }
        };
        let dimension_is_nether = persistent
            .dimension
            .parse::<Identifier>()
            .is_ok_and(|dimension| self.is_nether_dimension(&dimension));
        MapItemSavedData::from_persistent(persistent, dimension_is_nether)
            .inspect_err(|error| log::error!("Failed to parse map {}: {error}", id.id()))
            .ok()
    }

    /// Stores `data` as map `id`, replacing any loaded copy, and marks it for saving.
    pub fn set(&self, id: MapId, mut data: MapItemSavedData) -> SharedMapData {
        data.set_dirty();
        let shared = Arc::new(SyncMutex::new(data));
        self.maps.lock().insert(id.id(), Some(Arc::clone(&shared)));
        shared
    }

    /// Hands out the next unused map id.
    pub fn get_free_map_id(&self) -> MapId {
        let mut index = self.index.lock();
        index.dirty = true;
        index.index.get_next_map_id()
    }

    /// Saves the id counter and every changed map, returning how many files were written.
    pub async fn save(&self) -> io::Result<usize> {
        let _save_guard = self.save_lock.lock().await;
        let mut saved = 0;
        let mut first_error = None;

        let index = {
            let mut state = self.index.lock();
            state.dirty.then(|| {
                state.dirty = false;
                state.index
            })
        };
        if let Some(index) = index {
            match self.files.save_index(&index).await {
                Ok(()) => saved += 1,
                Err(error) => {
                    self.index.lock().dirty = true;
                    first_error.get_or_insert(error);
                }
            }
        }

        let loaded = self
            .maps
            .lock()
            .iter()
            .filter_map(|(id, map)| Some((MapId::new(*id), Arc::clone(map.as_ref()?))))
            .collect::<Vec<_>>();
        for (id, map) in loaded {
            let persistent = {
                let mut data = map.lock();
                if !data.is_dirty() {
                    continue;
                }
                data.clear_dirty();
                data.to_persistent()
            };
            match self.files.save_map(id, &persistent).await {
                Ok(()) => saved += 1,
                Err(error) => {
                    map.lock().set_dirty();
                    first_error.get_or_insert(error);
                }
            }
        }

        first_error.map_or(Ok(saved), Err)
    }
}

/// Map storage of every domain, bound to each of the domain's worlds.
pub(crate) struct DomainMaps {
    domains: BTreeMap<String, Arc<MapDataStorage>>,
}

impl DomainMaps {
    /// Opens each domain's maps through its default world and binds them to its worlds.
    pub(crate) async fn load(worlds: &WorldMap) -> io::Result<Self> {
        let mut domains = BTreeMap::new();
        for domain in worlds.domain_names() {
            let default_world = worlds.default_world(domain).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("domain '{domain}' has no loaded default world"),
                )
            })?;
            let domain_worlds = worlds.worlds_in_domain(domain);
            let dimension_types = domain_worlds
                .iter()
                .map(|world| (world.key.clone(), world.dimension_type))
                .collect();
            let storage = MapDataStorage::load(
                MapFiles::from_saved_data(default_world.saved_data.clone()),
                dimension_types,
            )
            .await
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("map I/O failed for domain '{domain}': {error}"),
                )
            })?;
            let storage = Arc::new(storage);
            for world in &domain_worlds {
                *world.maps.write() = Some(Arc::clone(&storage));
            }
            domains.insert(domain.to_owned(), storage);
        }
        Ok(Self { domains })
    }

    /// Saves every domain's changed maps, returning how many files were written.
    pub(crate) async fn save(&self) -> io::Result<usize> {
        let mut saved = 0;
        for (domain, storage) in &self.domains {
            saved += storage.save().await.map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("map I/O failed for domain '{domain}': {error}"),
                )
            })?;
        }
        Ok(saved)
    }
}
