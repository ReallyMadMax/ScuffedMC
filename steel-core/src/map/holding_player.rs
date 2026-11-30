//! Vanilla `MapItemSavedData.HoldingPlayer`: what one viewer of a map has not received yet.

use std::sync::{Arc, Weak};

use steel_protocol::packets::game::MapColorPatch;

use super::saved_data::{MAP_COLOR_COUNT, MAP_SIZE};
use crate::entity::Entity as _;
use crate::player::Player;

/// Ticks between decoration updates while decorations keep changing.
const DECORATION_UPDATE_INTERVAL: i32 = 5;

/// A player viewing a map, with the rectangle and decorations still to send them.
///
/// Vanilla keys viewers by `Player`, whose equality is the entity id, and keeps the
/// player object; Steel keeps the id, the name, and a weak handle.
#[derive(Debug)]
pub struct HoldingPlayer {
    player: Weak<Player>,
    entity_id: i32,
    name: String,
    dirty_data: bool,
    min_dirty_x: i32,
    min_dirty_y: i32,
    max_dirty_x: i32,
    max_dirty_y: i32,
    dirty_decorations: bool,
    tick: i32,
    /// Column phase of the next color scan; advanced by every map update.
    pub step: i32,
}

impl HoldingPlayer {
    pub(super) fn new(player: &Arc<Player>) -> Self {
        Self {
            player: Arc::downgrade(player),
            entity_id: player.id(),
            name: player.plain_text_name(),
            dirty_data: true,
            min_dirty_x: 0,
            min_dirty_y: 0,
            max_dirty_x: MAP_SIZE - 1,
            max_dirty_y: MAP_SIZE - 1,
            dirty_decorations: true,
            tick: 0,
            step: 0,
        }
    }

    /// Whether this entry belongs to `player`.
    pub(super) fn is(&self, player: &Player) -> bool {
        self.entity_id == player.id()
    }

    /// The viewing player, or `None` once it was dropped.
    pub(super) fn player(&self) -> Option<Arc<Player>> {
        self.player.upgrade()
    }

    /// The player's plain name, which keys its marker.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// Takes the dirty rectangle, if any changed since the last update.
    pub(super) fn take_color_patch(
        &mut self,
        colors: &[u8; MAP_COLOR_COUNT],
    ) -> Option<MapColorPatch> {
        if !self.dirty_data {
            return None;
        }
        self.dirty_data = false;

        let width = self.max_dirty_x + 1 - self.min_dirty_x;
        let height = self.max_dirty_y + 1 - self.min_dirty_y;
        let mut map_colors = vec![0; (width * height) as usize];
        for x in 0..width {
            for y in 0..height {
                map_colors[(x + y * width) as usize] =
                    colors[(self.min_dirty_x + x + (self.min_dirty_y + y) * MAP_SIZE) as usize];
            }
        }
        Some(MapColorPatch {
            start_x: self.min_dirty_x as u8,
            start_y: self.min_dirty_y as u8,
            width: width as u8,
            height: height as u8,
            map_colors,
        })
    }

    /// Whether this update should resend the decorations.
    pub(super) const fn take_decorations_update(&mut self) -> bool {
        if !self.dirty_decorations {
            return false;
        }
        let due = self.tick % DECORATION_UPDATE_INTERVAL == 0;
        self.tick = self.tick.wrapping_add(1);
        if due {
            self.dirty_decorations = false;
        }
        due
    }

    pub(super) fn mark_colors_dirty(&mut self, x: i32, y: i32) {
        if self.dirty_data {
            self.min_dirty_x = self.min_dirty_x.min(x);
            self.min_dirty_y = self.min_dirty_y.min(y);
            self.max_dirty_x = self.max_dirty_x.max(x);
            self.max_dirty_y = self.max_dirty_y.max(y);
        } else {
            self.dirty_data = true;
            self.min_dirty_x = x;
            self.min_dirty_y = y;
            self.max_dirty_x = x;
            self.max_dirty_y = y;
        }
    }

    pub(super) const fn mark_decorations_dirty(&mut self) {
        self.dirty_decorations = true;
    }
}
