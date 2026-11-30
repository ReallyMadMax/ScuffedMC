//! Server-side resolution of vanilla `PositionSource` values.

use glam::DVec3;
use steel_registry::position_source::{BlockPositionSource, EntityPositionSource, PositionSource};

use crate::world::World;

/// Vanilla `PositionSource.getPosition` for the registered position-source payloads.
///
/// Entity sources carry the network entity id, so they resolve through the live entity with
/// that id rather than a held entity reference.
pub trait PositionSourceExt {
    /// Returns the current world position of this source, if it still resolves.
    fn get_position(&self, world: &World) -> Option<DVec3>;
}

impl PositionSourceExt for PositionSource {
    fn get_position(&self, world: &World) -> Option<DVec3> {
        if let Some(block) = self.downcast_ref::<BlockPositionSource>() {
            return Some(block.pos().get_center());
        }
        let entity = self.downcast_ref::<EntityPositionSource>()?;
        world
            .get_entity_by_id(entity.entity_id())
            .map(|source| source.position() + DVec3::Y * f64::from(entity.y_offset()))
    }
}
