//! Vanilla `CustomSpawner`s: the spawners outside natural spawning that the overworld ticks
//! after its chunks while mobs spawn.

mod cat_spawner;
mod patrol_spawner;
mod phantom_spawner;

use std::sync::Arc;

use steel_registry::vanilla_dimension_types;

pub(crate) use cat_spawner::CatSpawner;
pub(crate) use patrol_spawner::PatrolSpawner;
pub(crate) use phantom_spawner::PhantomSpawner;

use super::World;

/// Vanilla `CustomSpawner`.
pub(crate) trait CustomSpawner: Send {
    /// Vanilla `tick`: one tick of the spawner in `world`, `spawn_enemies` while hostile
    /// mobs may spawn.
    fn tick(&mut self, world: &Arc<World>, spawn_enemies: bool);
}

/// Vanilla `ServerLevel.customSpawners`: only the overworld has them.
pub(crate) struct CustomSpawners {
    spawners: Vec<Box<dyn CustomSpawner>>,
}

impl CustomSpawners {
    /// Vanilla `MinecraftServer.createLevels`' overworld spawners.
    // TODO(zombie): vanilla also ticks `VillageSiege` between the patrols and the cats.
    // `WanderingTraderSpawner`, which vanilla ticks after the cats, keeps its saved state
    // on the world and is ticked right after these.
    pub(crate) fn new() -> Self {
        Self {
            spawners: vec![
                Box::new(PhantomSpawner::new()),
                Box::new(PatrolSpawner::new()),
                Box::new(CatSpawner::new()),
            ],
        }
    }

    /// Vanilla `ServerLevel.tickCustomSpawners`, for the worlds of the overworld's dimension
    /// type.
    pub(crate) fn tick(&mut self, world: &Arc<World>, spawn_enemies: bool) {
        if world.dimension_type.key != vanilla_dimension_types::OVERWORLD.key {
            return;
        }
        for spawner in &mut self.spawners {
            spawner.tick(world, spawn_enemies);
        }
    }
}
