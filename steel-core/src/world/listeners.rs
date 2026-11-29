//! World change listeners registered by compile-in mods.

use std::sync::Arc;

use steel_utils::{BlockPos, ChunkPos};

use super::World;

/// Observes world changes. Registered at startup through
/// [`ServerExtensions`](crate::extensions::ServerExtensions).
///
/// Callbacks may run on any thread: `block_changed` in the world-mutation phase,
/// `chunk_generated` while Full publications are reconciled. They must be O(1) and must not
/// block (record what changed and return). Steel does not catch listener panics.
pub trait WorldListener: Send + Sync + 'static {
    /// A block state in a Full chunk changed through the live block-update path. Worldgen
    /// writes do not report here.
    fn block_changed(&self, _world: &Arc<World>, _pos: BlockPos) {}

    /// A newly generated chunk reached Full. Chunks loaded from storage do not report here.
    fn chunk_generated(&self, _world: &Arc<World>, _pos: ChunkPos) {}
}

/// World listeners declared before server startup.
#[derive(Default)]
pub struct WorldListenerRegistry {
    listeners: Vec<Arc<dyn WorldListener>>,
}

impl WorldListenerRegistry {
    /// Adds a listener; every listener receives every event, in registration order.
    pub fn register(&mut self, listener: Arc<dyn WorldListener>) -> &mut Self {
        self.listeners.push(listener);
        self
    }

    /// Freezes the registry into the list every world dispatches through.
    pub(crate) fn freeze(self) -> WorldListeners {
        WorldListeners(self.listeners.into())
    }
}

/// Immutable listener list shared by every world.
#[derive(Clone, Default)]
pub(crate) struct WorldListeners(Arc<[Arc<dyn WorldListener>]>);

impl WorldListeners {
    /// Reports a live block-state change to every listener.
    pub(crate) fn block_changed(&self, world: &Arc<World>, pos: BlockPos) {
        for listener in self.0.iter() {
            listener.block_changed(world, pos);
        }
    }

    /// Reports a newly generated Full chunk to every listener.
    pub(crate) fn chunk_generated(&self, world: &Arc<World>, pos: ChunkPos) {
        for listener in self.0.iter() {
            listener.chunk_generated(world, pos);
        }
    }
}
