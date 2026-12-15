//! Vanilla `ServerLevel.save`: a world's saved data and loaded chunks, snapshotted at the
//! tick safe point and written afterwards.

use crate::chunk::chunk_map::LoadedChunkSave;
use crate::chunk::chunk_ticket_storage::PersistentChunkTickets;
use crate::entity::entities::{WanderingTraderData, WanderingTraderSpawner};
use crate::entity::raid::{Raids, SavedRaids};
use crate::level_data::LevelDataSave;
use crate::world::World;
use crate::world::dragon_fight::{EnderDragonFight, SavedFight};
use steel_utils::saved_data::names as saved_data_names;

/// A world's saved data, snapshotted together.
pub(crate) struct WorldDataSave {
    level_data: Option<LevelDataSave>,
    chunk_tickets: PersistentChunkTickets,
    wandering_trader: Option<WanderingTraderData>,
    raids: SavedRaids,
    builds: Option<crate::heritage::builds::SavedBuilds>,
    dragon_fight: Option<SavedFight>,
}

/// A world's saved data and the loaded chunks that need saving.
pub(crate) struct WorldSave {
    data: WorldDataSave,
    chunks: Vec<LoadedChunkSave>,
}

/// What writing a [`WorldSave`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorldSaveOutcome {
    /// How many chunks were written.
    pub(crate) chunks: usize,
    /// Whether every write succeeded.
    pub(crate) success: bool,
}

impl World {
    /// Snapshots this world's saved data. Call at the tick safe point.
    pub(crate) fn prepare_data_save(&self) -> WorldDataSave {
        self.sync_world_border_to_level_data();
        let prepared = self.level_data.write().prepare_save();
        let level_data = match prepared {
            Ok(save) => save,
            Err(error) => {
                log::error!("Failed to serialize world {} level data: {error}", self.key);
                None
            }
        };
        WorldDataSave {
            level_data,
            chunk_tickets: self.chunk_map.persistent_chunk_tickets(),
            wandering_trader: self
                .wandering_trader_spawner
                .lock()
                .as_ref()
                .map(WanderingTraderSpawner::data),
            raids: self.raids.to_saved(),
            builds: self.builds.snapshot(),
            dragon_fight: self.dragon_fight().map(EnderDragonFight::to_saved),
        }
    }

    /// Snapshots this world's saved data and the loaded chunks that need saving (vanilla
    /// `ServerLevel.save` without flush). Call at the tick safe point.
    pub(crate) fn prepare_save(&self) -> WorldSave {
        WorldSave {
            data: self.prepare_data_save(),
            chunks: self.chunk_map.prepare_loaded_chunk_saves(),
        }
    }
}

impl WorldDataSave {
    /// Writes the snapshot, returning whether every write succeeded.
    pub(crate) async fn write(self, world: &World) -> bool {
        let mut success = true;
        if let Some(level_data) = self.level_data
            && let Err(error) = level_data.write().await
        {
            log::error!("Failed to save world {} level data: {error}", world.key);
            world.level_data.write().mark_dirty();
            success = false;
        }
        if let Err(error) = world
            .saved_data
            .save(saved_data_names::CHUNK_TICKETS, &self.chunk_tickets)
            .await
        {
            log::error!(
                "Failed to save world {} chunk ticket data: {error}",
                world.key
            );
            success = false;
        }
        if let Some(data) = &self.wandering_trader {
            success &= WanderingTraderSpawner::write(&world.saved_data, data).await;
        }
        success &= Raids::write(&world.saved_data, &self.raids).await;
        if let Some(builds) = self.builds {
            success &= builds.write(&world.saved_data).await;
        }
        if let Some(fight) = &self.dragon_fight {
            success &= EnderDragonFight::write(&world.saved_data, fight).await;
        }
        success
    }
}

impl WorldSave {
    /// Writes the snapshot. Each chunk stays held against unload until its write lands.
    pub(crate) async fn write(self, world: &World) -> WorldSaveOutcome {
        let data_saved = self.data.write(world).await;
        match world.chunk_map.write_loaded_chunk_saves(self.chunks).await {
            Ok(chunks) => WorldSaveOutcome {
                chunks,
                success: data_saved,
            },
            Err(error) => {
                log::error!("Failed to flush world {} region files: {error}", world.key);
                WorldSaveOutcome {
                    chunks: 0,
                    success: false,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::ChunkPos;

    use crate::chunk::status::ChunkStatus;
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    #[test]
    fn a_world_save_writes_its_dirty_loaded_chunks() {
        let fixture = fresh_test_world("world_save_chunks");
        let world = &fixture.world;
        let pos = ChunkPos::new(0, 0);
        let holder = insert_ready_full_chunk(world, pos);
        let Some(chunk) = holder.try_chunk(ChunkStatus::Full) else {
            panic!("the inserted test chunk is Full");
        };
        chunk.mark_dirty();

        let save = world.prepare_save();
        let runtime = &world.chunk_map.chunk_runtime;
        let outcome = runtime.block_on(save.write(world));

        assert_eq!(outcome.chunks, 1);
        assert!(outcome.success);
        assert!(matches!(
            runtime.block_on(world.chunk_map.storage.chunk_exists(pos)),
            Ok(true)
        ));
    }
}
