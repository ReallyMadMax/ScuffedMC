//! Vanilla `DynamicGameEventListener`: a game event listener that follows a moving entity
//! from one chunk section's registry to the next.

use std::sync::Arc;

use steel_utils::SectionPos;
use steel_utils::locks::SyncMutex;

use super::SharedGameEventListener;
use crate::world::World;

/// A listener registered in the section its position falls in, moved along as that changes.
///
/// Entities hand theirs to `Entity::update_dynamic_game_event_listener`, which the world
/// calls with [`Self::add`] when it starts tracking the entity, [`Self::move_listener`] when
/// the entity changes section and [`Self::remove`] when it stops tracking it.
pub struct DynamicGameEventListener {
    listener: SharedGameEventListener,
    last_section: SyncMutex<Option<SectionPos>>,
}

impl DynamicGameEventListener {
    /// Wraps `listener`, which is not registered anywhere yet.
    #[must_use]
    pub const fn new(listener: SharedGameEventListener) -> Self {
        Self {
            listener,
            last_section: SyncMutex::new(None),
        }
    }

    /// The wrapped listener.
    #[must_use]
    pub const fn listener(&self) -> &SharedGameEventListener {
        &self.listener
    }

    /// Registers the listener in the section it is in.
    pub fn add(&self, world: &World) {
        self.move_listener(world);
    }

    /// Unregisters the listener from the section it was last registered in.
    ///
    /// Like vanilla, the section is remembered, so a later [`Self::add`] in the same
    /// section does not register it again.
    pub fn remove(&self, world: &World) {
        let last_section = *self.last_section.lock();
        if let Some(section) = last_section {
            world.unregister_game_event_listener(section, &self.listener);
        }
    }

    /// Moves the listener's registration to the section it is in now (vanilla `move`).
    pub fn move_listener(&self, world: &World) {
        let Some(position) = self.listener.listener_pos() else {
            return;
        };
        let current_section = SectionPos::from_entity_pos(position);
        let mut last_section = self.last_section.lock();
        if *last_section == Some(current_section) {
            return;
        }
        if let Some(section) = *last_section {
            world.unregister_game_event_listener(section, &self.listener);
        }
        *last_section = Some(current_section);
        world.register_game_event_listener(current_section, Arc::clone(&self.listener));
    }
}
