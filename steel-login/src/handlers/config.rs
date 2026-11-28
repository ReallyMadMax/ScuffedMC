//! Configuration state packet handlers.

use std::{mem, sync::Arc};

use steel_core::entity::next_entity_id;
use steel_core::player::PlayerConnection;
use steel_core::player::connection::JavaConnection;
use steel_core::player::{ClientInformation, Player, PlayerSession};
use steel_protocol::packets::common::{
    BRAND_CHANNEL, CCustomPayload, SClientInformation, SCustomPayload, decode_brand,
};
use steel_protocol::packets::config::CFinishConfiguration;
use steel_protocol::packets::config::CSelectKnownPacks;
use steel_protocol::packets::config::SSelectKnownPacks;
use steel_protocol::packets::shared_implementation::KnownPack;
use steel_protocol::utils::{ConnectionProtocol, PacketError};
use steel_utils::translations;
use text_components::TextComponent;

use crate::tcp_client::{ConnectionAction, ConnectionUpdate, JavaTcpClient};

/// Brand reported to clients, as vanilla's `MinecraftServer.getServerModName`.
const SERVER_MOD_NAME: &str = "Steel";

impl JavaTcpClient {
    /// Handles a custom payload packet during the configuration state.
    ///
    /// Brand is validated like vanilla and channel registrations are recorded; everything else
    /// is ignored, since plugin channel handlers only receive play-phase payloads.
    ///
    /// # Errors
    /// Returns an error for a malformed brand, which vanilla rejects as a decode failure.
    pub fn handle_config_custom_payload(&self, packet: SCustomPayload) -> Result<(), PacketError> {
        if packet.identifier == BRAND_CHANNEL {
            decode_brand(&packet.payload.0)?;
            return Ok(());
        }
        if !self
            .client_channels
            .lock()
            .apply(&packet.identifier, &packet.payload.0)
        {
            log::debug!(
                "Ignoring configuration custom payload on {}",
                packet.identifier
            );
        }
        Ok(())
    }

    /// Handles the client information packet during the configuration state.
    pub async fn handle_client_information(&self, packet: SClientInformation) {
        log::debug!("Client information packet: {packet:?}");

        // TODO: Centralize the minimum with config validation when zero view distance is supported.
        let info = ClientInformation {
            language: packet.language,
            view_distance: packet
                .view_distance
                .max(2)
                .cast_unsigned()
                .min(self.server.config.view_distance.max(2)),
            chat_visibility: packet.chat_visibility,
            chat_colors: packet.chat_colors,
            model_customization: packet.model_customization,
            main_hand: packet.main_hand,
            text_filtering_enabled: packet.text_filtering_enabled,
            allows_listing: packet.allows_listing,
            particle_status: packet.particle_status,
        };

        *self.client_information.lock().await = info;
    }

    /// Starts the configuration process by sending initial packets.
    pub async fn start_configuration(&self) {
        match CCustomPayload::brand(SERVER_MOD_NAME) {
            Ok(brand) => self.send_bare_packet_now(brand).await,
            Err(error) => log::warn!("Failed to encode server brand payload: {error}"),
        }

        // Announce plugin channels before configuration finishes: NeoForge clients refuse to
        // send on channels the server has not registered, and keep this set into play.
        if let Some(announcement) = self.server.channels().announcement() {
            self.send_bare_packet_now(announcement.clone()).await;
        }

        // Send server links if enabled and configured
        if let Some(server_links) = self.server.config.server_links_packet() {
            self.send_bare_packet_now(server_links).await;
        }

        self.send_bare_packet_now(CSelectKnownPacks::new(vec![KnownPack::new(
            "minecraft".to_string(),
            "core".to_string(),
            steel_utils::MC_VERSION.to_string(),
        )]))
        .await;
    }

    /// Handles the select known packs packet during the configuration state.
    pub async fn handle_select_known_packs(&self, packet: SSelectKnownPacks) {
        let sequence_result = self.pre_play_state.lock().select_known_packs();
        if let Err(error) = sequence_result {
            self.reject_unexpected_packet(error).await;
            return;
        }
        log::debug!("Select known packs packet: {packet:?}");

        let registry_cache = Arc::clone(&self.server.registry_cache.registry_packets);
        for encoded_packet in registry_cache.iter() {
            self.send_packet_now(encoded_packet).await;
        }

        // Send the packet for tags
        self.send_packet_now(&self.server.registry_cache.tags_packet)
            .await;

        // Finish configuration with CFinishConfigurationPacket
        self.send_bare_packet_now(CFinishConfiguration {}).await;
    }

    /// Finishes the configuration process and transitions to the play state.
    pub(crate) async fn finish_configuration(&self) -> ConnectionAction {
        let sequence_result = self.pre_play_state.lock().finish_configuration();
        let gameprofile = match sequence_result {
            Ok(gameprofile) => gameprofile,
            Err(error) => return self.reject_unexpected_packet(error).await,
        };
        // Admission can reject the join; the client already expects Play disconnect packets.
        self.protocol.store(ConnectionProtocol::Play);
        let Some(reservation) = self.server.try_reserve_player_join(gameprofile.id()) else {
            self.kick(TextComponent::translated(
                translations::MULTIPLAYER_DISCONNECT_DUPLICATE_LOGIN.msg(),
            ))
            .await;
            return ConnectionAction::none();
        };

        let client_info = self.client_information.lock().await.clone();

        let world = Arc::clone(self.server.overworld());
        let entity_id = next_entity_id();

        let session = Arc::new(PlayerSession::new(
            self.server.config.chat_spam_threshold_seconds,
            self.server.config.command_spam_threshold_seconds,
        ));
        session.set_initial_client_channels(mem::take(&mut *self.client_channels.lock()));
        let java_connection = JavaConnection::new(
            self.outgoing_queue.clone(),
            self.cancel_token.clone(),
            self.compression.load(),
            Arc::clone(&self.network_writer),
            self.id,
            Arc::clone(&session),
        );
        let connection = Arc::new(PlayerConnection::Java(java_connection));
        let player = Arc::new(Player::new(
            gameprofile,
            connection,
            Arc::clone(&session),
            world,
            Arc::downgrade(&self.server),
            Arc::clone(&self.server.config),
            entity_id,
            client_info,
        ));
        assert!(
            session.bind_initial_player(&player),
            "new client session was already bound to a player"
        );

        let connection = Arc::clone(&player.connection);
        if self
            .connection_updates
            .send(ConnectionUpdate::Upgrade(Arc::clone(&connection)))
            .is_err()
        {
            self.kick("Failed to update connection state".into()).await;
            return ConnectionAction::none();
        }

        tokio::select! {
            () = self.connection_updated.notified() => {}
            () = self.cancel_token.cancelled() => return ConnectionAction::none(),
        }
        reservation.queue_player_join(player);

        ConnectionAction::upgrade(connection)
    }
}
