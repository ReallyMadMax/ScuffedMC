//! Vanilla `ServerBossEvent`: a boss bar shown to a set of players, which resends what
//! changes to them while it is visible.

use std::ptr;
use std::sync::Arc;

use steel_protocol::packets::game::{
    BossBarColor, BossBarOverlay, BossBarProperties, BossEventOperation, CBossEvent,
};
use text_components::TextComponent;
use uuid::Uuid;

use crate::player::Player;

/// Vanilla `BossEvent`'s starting progress.
const FULL_PROGRESS: f32 = 1.0;

/// Vanilla `ServerBossEvent`.
pub struct ServerBossEvent {
    id: Uuid,
    name: TextComponent,
    progress: f32,
    color: BossBarColor,
    overlay: BossBarOverlay,
    properties: BossBarProperties,
    visible: bool,
    players: Vec<Arc<Player>>,
}

impl ServerBossEvent {
    /// A visible bar at full progress that no one sees yet.
    #[must_use]
    pub const fn new(
        id: Uuid,
        name: TextComponent,
        color: BossBarColor,
        overlay: BossBarOverlay,
    ) -> Self {
        Self {
            id,
            name,
            progress: FULL_PROGRESS,
            color,
            overlay,
            properties: BossBarProperties {
                darken_screen: false,
                play_music: false,
                create_world_fog: false,
            },
            visible: true,
            players: Vec::new(),
        }
    }

    /// The bar's id.
    #[must_use]
    pub const fn id(&self) -> Uuid {
        self.id
    }

    /// The bar's name.
    #[must_use]
    pub const fn name(&self) -> &TextComponent {
        &self.name
    }

    /// The bar's progress, from `0` to `1`.
    #[must_use]
    pub const fn progress(&self) -> f32 {
        self.progress
    }

    /// Whether the bar is shown to its players.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// The players who see the bar.
    #[must_use]
    pub fn players(&self) -> &[Arc<Player>] {
        &self.players
    }

    fn add_operation(&self) -> BossEventOperation {
        BossEventOperation::Add {
            name: self.name.clone(),
            progress: self.progress,
            color: self.color,
            overlay: self.overlay,
            properties: self.properties,
        }
    }

    fn send(&self, player: &Player, operation: BossEventOperation) {
        player.send_packet(CBossEvent {
            id: self.id,
            operation,
        });
    }

    fn broadcast(&self, operation: &BossEventOperation) {
        if !self.visible {
            return;
        }
        for player in &self.players {
            self.send(player, operation.clone());
        }
    }

    /// Vanilla `setProgress`.
    #[expect(clippy::float_cmp, reason = "vanilla resends only on an exact change")]
    pub fn set_progress(&mut self, progress: f32) {
        if progress != self.progress {
            self.progress = progress;
            self.broadcast(&BossEventOperation::UpdateProgress(progress));
        }
    }

    /// Vanilla `setName`.
    pub fn set_name(&mut self, name: TextComponent) {
        if name != self.name {
            self.name = name;
            self.broadcast(&BossEventOperation::UpdateName(self.name.clone()));
        }
    }

    /// Vanilla `setColor`.
    pub fn set_color(&mut self, color: BossBarColor) {
        if color != self.color {
            self.color = color;
            self.broadcast(&BossEventOperation::UpdateStyle {
                color,
                overlay: self.overlay,
            });
        }
    }

    /// Vanilla `setOverlay`.
    pub fn set_overlay(&mut self, overlay: BossBarOverlay) {
        if overlay != self.overlay {
            self.overlay = overlay;
            self.broadcast(&BossEventOperation::UpdateStyle {
                color: self.color,
                overlay,
            });
        }
    }

    /// Vanilla `setDarkenScreen`, `setPlayBossMusic` and `setCreateWorldFog` at once.
    pub fn set_properties(&mut self, properties: BossBarProperties) {
        if properties != self.properties {
            self.properties = properties;
            self.broadcast(&BossEventOperation::UpdateProperties(properties));
        }
    }

    /// Vanilla `addPlayer`.
    pub fn add_player(&mut self, player: &Arc<Player>) {
        if self.players.iter().any(|seen| Arc::ptr_eq(seen, player)) {
            return;
        }
        self.players.push(Arc::clone(player));
        if self.visible {
            self.send(player, self.add_operation());
        }
    }

    /// Vanilla `removePlayer`.
    pub fn remove_player(&mut self, player: &Player) {
        let Some(index) = self
            .players
            .iter()
            .position(|seen| ptr::eq(Arc::as_ptr(seen), player))
        else {
            return;
        };
        let player = self.players.remove(index);
        if self.visible {
            self.send(&player, BossEventOperation::Remove);
        }
    }

    /// Vanilla `removeAllPlayers`.
    pub fn remove_all_players(&mut self) {
        for player in self.players.clone() {
            self.remove_player(&player);
        }
    }

    /// Vanilla `setVisible`: shows or hides the bar for all its players.
    pub fn set_visible(&mut self, visible: bool) {
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        for player in &self.players {
            let operation = if visible {
                self.add_operation()
            } else {
                BossEventOperation::Remove
            };
            self.send(player, operation);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_protocol::packet_traits::EncodedPacket;
    use steel_protocol::packets::game::{BossBarColor, BossBarOverlay};
    use steel_registry::packets::play::C_BOSS_EVENT;
    use steel_utils::locks::SyncMutex;
    use text_components::TextComponent;
    use uuid::Uuid;

    use super::ServerBossEvent;
    use crate::bootstrap::init_globals;
    use crate::entity::next_entity_id;
    use crate::player::Player;
    use crate::test_support::command::{packet_id, test_connection};
    use crate::test_support::{TestPlayerBuilder, fresh_test_world};

    fn bar() -> ServerBossEvent {
        ServerBossEvent::new(
            Uuid::from_u128(1),
            TextComponent::plain("raid"),
            BossBarColor::Red,
            BossBarOverlay::Notched10,
        )
    }

    fn watched_player(key: &'static str) -> (Arc<Player>, Arc<SyncMutex<Vec<EncodedPacket>>>) {
        init_globals();
        let world = fresh_test_world(key).world;
        let handles = test_connection();
        let player = TestPlayerBuilder::new(world, "Watcher", next_entity_id())
            .connection(handles.connection)
            .build();
        (player, handles.sent_packets)
    }

    fn boss_packets(sent: &SyncMutex<Vec<EncodedPacket>>) -> usize {
        sent.lock()
            .drain(..)
            .filter(|packet| packet_id(packet) == C_BOSS_EVENT)
            .count()
    }

    #[test]
    fn a_new_bar_starts_full_and_visible() {
        let bar = bar();
        assert!((bar.progress() - 1.0).abs() < f32::EPSILON);
        assert!(bar.is_visible());
    }

    #[test]
    fn adding_a_player_shows_the_bar_once() {
        let (player, sent) = watched_player("boss_event_add");
        let mut bar = bar();
        bar.add_player(&player);
        bar.add_player(&player);
        assert_eq!(bar.players().len(), 1);
        assert_eq!(boss_packets(&sent), 1);
    }

    #[test]
    fn unchanged_progress_sends_nothing() {
        let (player, sent) = watched_player("boss_event_progress");
        let mut bar = bar();
        bar.add_player(&player);
        let _ = boss_packets(&sent);
        bar.set_progress(1.0);
        assert_eq!(boss_packets(&sent), 0);
        bar.set_progress(0.5);
        assert_eq!(boss_packets(&sent), 1);
    }

    #[test]
    fn a_hidden_bar_keeps_its_players_but_sends_no_updates() {
        let (player, sent) = watched_player("boss_event_hidden");
        let mut bar = bar();
        bar.add_player(&player);
        bar.set_visible(false);
        assert_eq!(boss_packets(&sent), 2, "the add, then the remove");
        bar.set_progress(0.25);
        assert_eq!(boss_packets(&sent), 0);
        bar.set_visible(true);
        assert_eq!(boss_packets(&sent), 1, "shown again with an add");
        assert_eq!(bar.players().len(), 1);
    }

    #[test]
    fn removing_all_players_sends_each_a_remove() {
        let (player, sent) = watched_player("boss_event_remove_all");
        let mut bar = bar();
        bar.add_player(&player);
        let _ = boss_packets(&sent);
        bar.remove_all_players();
        assert!(bar.players().is_empty());
        assert_eq!(boss_packets(&sent), 1);
    }
}
