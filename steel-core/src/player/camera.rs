//! Spectator camera (vanilla `ServerPlayer.camera`, `getCamera`, `setCamera`).

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_protocol::packets::game::{CSetCamera, RelativeMovement};

use super::Player;
use crate::{
    entity::{Entity, LivingEntity as _, SharedEntity, change_entity_world},
    portal::{TeleportPostTransition, TeleportTransition},
};

impl Player {
    /// The entity this player is viewing through, or `None` when the player views from
    /// their own body (vanilla `getCamera() == this`).
    ///
    /// A camera whose entity has been dropped still counts as set until
    /// [`Self::tick_camera`] resets it.
    #[must_use]
    pub fn camera(&self) -> Option<SharedEntity> {
        self.camera.lock().as_ref().and_then(Weak::upgrade)
    }

    /// Whether the player views from a body other than their own.
    #[must_use]
    pub fn has_other_camera(&self) -> bool {
        self.camera.lock().is_some()
    }

    /// Views through `new_camera`, or through the player's own body for `None` or the
    /// player themself.
    ///
    /// Like vanilla, a changed camera teleports the player to the camera's position,
    /// including into the camera's world, then tells the client to switch.
    pub fn set_camera(&self, new_camera: Option<&SharedEntity>) {
        let new_camera = new_camera.filter(|camera| camera.id() != self.id());
        let changed = {
            let mut slot = self.camera.lock();
            let unchanged = match (slot.as_ref().map(Weak::upgrade), new_camera) {
                (None, None) => true,
                (Some(Some(old)), Some(new)) => old.id() == new.id(),
                _ => false,
            };
            if !unchanged {
                *slot = new_camera.map(Arc::downgrade);
            }
            !unchanged
        };
        if !changed {
            return;
        }

        let camera_id = new_camera.map_or_else(|| self.id(), |camera| camera.id());
        match new_camera {
            Some(camera) => self.teleport_to_entity_position(camera.as_ref()),
            None => self.teleport_to_entity_position(self),
        }
        if new_camera.is_some() {
            self.get_world().chunk_map.update_player_status(self);
        }
        self.send_packet(CSetCamera { camera_id });
        // Vanilla `connection.resetPosition()`.
        let position = self.position();
        self.movement.lock().reset_for_position_sync(position);
    }

    /// Vanilla `ServerPlayer.teleportTo(level, x, y, z, relatives = {}, ..., false)` to
    /// where `entity` stands.
    fn teleport_to_entity_position(&self, entity: &dyn Entity) {
        if self.is_sleeping() {
            self.stop_sleep_in_bed(true, true);
        }
        let Some(target_world) = entity.level() else {
            return;
        };
        let Some(player) = self.get_world().get_entity_by_id(self.id()) else {
            return;
        };
        let transition = TeleportTransition {
            target_world,
            position: entity.position(),
            rotation: self.rotation(),
            velocity: DVec3::ZERO,
            relatives: RelativeMovement::NONE,
            portal_cooldown: 0,
            as_passenger: false,
            post_transition: TeleportPostTransition::do_nothing(),
        };
        change_entity_world(player, &transition);
    }

    /// Follows a live camera entity and resets a dead or removed one, or one the player
    /// sneaks away from.
    pub(crate) fn tick_camera(&self) {
        let Some(slot) = self.camera.lock().clone() else {
            return;
        };
        let Some(camera) = slot.upgrade().filter(|camera| camera.is_alive()) else {
            self.set_camera(None);
            return;
        };

        let position = camera.position();
        if let Err(error) = self.try_set_position(position) {
            tracing::warn!(
                player = self.id(),
                camera = camera.id(),
                "Failed to snap player to camera position: {error}"
            );
        }
        self.set_rotation(camera.rotation());
        self.get_world().chunk_map.update_player_status(self);
        if self.wants_to_stop_riding() {
            self.set_camera(None);
        }
    }
}

#[cfg(test)]
mod tests;
