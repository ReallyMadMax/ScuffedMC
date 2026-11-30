use glam::DVec3;
use steel_utils::{BlockPos, WorldAabb, locks::SyncMutex};

use crate::{
    entity::{ContainerUser, SharedEntity},
    inventory::lock::ContainerId,
    world::World,
};

const OPENERS_SCAN_MARGIN: f64 = 4.0;

#[derive(Default)]
struct OpenersState {
    count: i32,
    max_interaction_range: f64,
}

pub(crate) struct OpenersChange {
    pub(crate) previous: i32,
    pub(crate) current: i32,
}

/// Counts container users without holding the counter lock during world callbacks.
#[derive(Default)]
pub(crate) struct ContainerOpenersCounter {
    state: SyncMutex<OpenersState>,
}

impl ContainerOpenersCounter {
    pub(crate) const CHECK_TICK_DELAY: i32 = 5;

    /// Vanilla `getOpenerCount`.
    pub(crate) fn opener_count(&self) -> i32 {
        self.state.lock().count
    }

    pub(crate) fn increment(&self, user: &dyn ContainerUser) -> OpenersChange {
        let interaction_range = user.container_interaction_range();
        let mut state = self.state.lock();
        let previous = state.count;
        state.count += 1;
        state.max_interaction_range = state.max_interaction_range.max(interaction_range);
        OpenersChange {
            previous,
            current: state.count,
        }
    }

    pub(crate) fn decrement(&self) -> OpenersChange {
        let mut state = self.state.lock();
        let previous = state.count;
        state.count -= 1;
        if state.count == 0 {
            state.max_interaction_range = 0.0;
        }
        OpenersChange {
            previous,
            current: state.count,
        }
    }

    /// Vanilla `getEntitiesWithContainerOpen`: the non-spectator container users near
    /// `pos` that have the half owning `container` open.
    pub(crate) fn entities_with_container_open(
        &self,
        world: &World,
        pos: BlockPos,
        container: ContainerId,
    ) -> Vec<SharedEntity> {
        let range = self.state.lock().max_interaction_range + OPENERS_SCAN_MARGIN;
        let min = DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()));
        let bounds = WorldAabb::new(min.x, min.y, min.z, min.x + 1.0, min.y + 1.0, min.z + 1.0)
            .inflate(range);
        world
            .get_entities_in_aabb(&bounds)
            .into_iter()
            .filter(|entity| {
                entity.as_container_user().is_some_and(|user| {
                    !user.is_spectator() && user.has_container_open_for(container, pos)
                })
            })
            .collect()
    }

    pub(crate) fn recheck(
        &self,
        world: &World,
        pos: BlockPos,
        container: ContainerId,
    ) -> OpenersChange {
        let users = self.entities_with_container_open(world, pos, container);
        let count = users.len() as i32;
        let max_range = users
            .iter()
            .filter_map(|entity| entity.as_container_user())
            .map(ContainerUser::container_interaction_range)
            .fold(0.0, f64::max);
        let mut state = self.state.lock();
        let previous = state.count;
        state.count = count;
        state.max_interaction_range = max_range;
        OpenersChange {
            previous,
            current: count,
        }
    }
}

#[cfg(test)]
mod tests;
