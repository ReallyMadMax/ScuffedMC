//! The Distant Horizons service: message handling, LOD builds and update pushes.

pub mod build;
pub(crate) mod handler;
pub mod job;
pub mod level_key;
pub mod requests;
pub mod updates;

use std::sync::Weak;
use std::time::Instant;

use steel_core::chunk::last_modified::unix_millis_now;
use steel_core::player::Player;
use steel_utils::{ChunkPos, Identifier};
use uuid::Uuid;

use self::requests::{RequestView, precheck};
use crate::config::DhConfig;
use crate::lod::SectionPos;
use crate::protocol::codec::DhDecodeError;
use crate::protocol::messages::{ClientMessage, ServerMessage, decode_client};
use crate::protocol::session_config::SessionConfig;
use crate::session::limiter::RequestLimiter;
use crate::session::{DhSession, DhSessions};

/// Close reason DH's own server sends for another protocol version.
const INCOMPATIBLE_VERSION_REASON: &str = "Incompatible protocol version";
/// Close reason DH sends when it cannot decode the other side's message.
const INTERNAL_ERROR_REASON: &str = "Internal error on other side";
/// DH servers without a server key send an empty one.
const NO_SERVER_KEY: &str = "";

/// What the handler knows about the sending player.
pub struct MessageContext {
    /// Player UUID, the session key.
    pub player_uuid: Uuid,
    /// The player.
    pub player: Weak<Player>,
    /// Key of the player's current world.
    pub player_world: Identifier,
    /// Chunk the player is in.
    pub player_chunk: ChunkPos,
    /// Level key of the player's current world.
    pub level_key: String,
}

/// A data-source request that passed every check and started its rate-limit slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedRequest {
    /// Request id echoed by the reply.
    pub request_id: i32,
    /// World the section belongs to.
    pub world: Identifier,
    /// Requested section.
    pub section: SectionPos,
    /// The client's copy's time; present for sync requests.
    pub client_timestamp_ms: Option<i64>,
    /// Whether this is a sync-on-load request (uses the sync limiter).
    pub is_sync: bool,
}

/// Shared Distant Horizons state.
pub struct DhService {
    /// Server settings.
    pub(crate) config: DhConfig,
    /// The server's side of every session.
    server_session: SessionConfig,
    /// Every player's session.
    pub(crate) sessions: DhSessions,
    /// Sections changed since their last pushed update.
    pub(crate) dirty: updates::DirtySections,
    /// Caps concurrent section builds.
    pub(crate) build_gate: build::BuildGate,
}

impl DhService {
    /// A service for `config`.
    #[must_use]
    pub fn new(config: DhConfig) -> Self {
        Self {
            server_session: SessionConfig::from_config(&config),
            config,
            sessions: DhSessions::default(),
            dirty: updates::DirtySections::default(),
            build_gate: build::BuildGate::for_this_machine(),
        }
    }

    /// Handles one message body from a player. Replies are queued on the player's session; a
    /// request that passed every check is returned for building.
    pub fn process(&self, ctx: &MessageContext, body: &[u8]) -> Option<ValidatedRequest> {
        let decoded = decode_client(body);
        self.sessions.with_or_insert(
            ctx.player_uuid,
            || DhSession::new(Weak::clone(&ctx.player)),
            |session| {
                if session.closed {
                    return None;
                }
                match decoded {
                    Ok(message) => self.handle_message(session, ctx, message),
                    Err(DhDecodeError::IncompatibleVersion(version)) => {
                        log::info!(
                            "Distant Horizons client {} speaks protocol {version}; closing its session",
                            ctx.player_uuid
                        );
                        close(session, INCOMPATIBLE_VERSION_REASON);
                        None
                    }
                    Err(error) => {
                        log::warn!(
                            "Malformed Distant Horizons message from {}: {error}; closing its session",
                            ctx.player_uuid
                        );
                        close(session, INTERNAL_ERROR_REASON);
                        None
                    }
                }
            },
        )
    }

    fn handle_message(
        &self,
        session: &mut DhSession,
        ctx: &MessageContext,
        message: ClientMessage,
    ) -> Option<ValidatedRequest> {
        match message {
            ClientMessage::SessionConfig(client) => {
                let merged = SessionConfig::merge(&self.server_session, &client);
                session.fetch_limiter = RequestLimiter::new(merged.generation_request_rate_limit);
                session.sync_limiter = RequestLimiter::new(merged.sync_on_load_rate_limit);
                session.merged = Some(merged);
                queue(session, &ServerMessage::SessionConfig(merged));
                None
            }
            ClientMessage::RequestLevelInit { dimension } => {
                session
                    .level_keys
                    .insert(ctx.level_key.clone(), ctx.player_world.clone());
                let server_time_ms = i64::try_from(unix_millis_now()).unwrap_or(i64::MAX);
                queue(
                    session,
                    &ServerMessage::LevelInit {
                        dimension,
                        server_key: NO_SERVER_KEY.to_owned(),
                        level_key: ctx.level_key.clone(),
                        server_time_ms,
                    },
                );
                None
            }
            ClientMessage::Cancel { request_id } => {
                if session.in_flight.contains(&request_id) {
                    session.cancelled.insert(request_id);
                }
                None
            }
            ClientMessage::CloseReason(reason) => {
                log::debug!(
                    "Distant Horizons client {} closed its session: {reason}",
                    ctx.player_uuid
                );
                session.closed = true;
                None
            }
            ClientMessage::FullDataSourceRequest {
                request_id,
                level_name,
                section,
                client_timestamp_ms,
            } => {
                let view = RequestView {
                    level_name: &level_name,
                    section,
                    client_timestamp_ms,
                };
                match precheck(
                    session,
                    &view,
                    &ctx.player_world,
                    ctx.player_chunk,
                    &self.config,
                    Instant::now(),
                ) {
                    Ok(()) => {
                        session.in_flight.insert(request_id);
                        Some(ValidatedRequest {
                            request_id,
                            world: ctx.player_world.clone(),
                            section,
                            client_timestamp_ms,
                            is_sync: client_timestamp_ms.is_some(),
                        })
                    }
                    Err(kind) => {
                        queue(
                            session,
                            &ServerMessage::Exception {
                                request_id,
                                kind,
                                message: String::new(),
                            },
                        );
                        None
                    }
                }
            }
        }
    }
}

/// Queues a message, logging the (string-length) encode failures that cannot reach the client.
pub(crate) fn queue(session: &mut DhSession, message: &ServerMessage) {
    if let Err(error) = session.outgoing.push(message) {
        log::warn!("Dropping unencodable Distant Horizons message: {error}");
    }
}

/// Sends a close reason and ignores the session from now on; it is removed once drained.
fn close(session: &mut DhSession, reason: &str) {
    queue(session, &ServerMessage::CloseReason(reason.to_owned()));
    session.closed = true;
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use steel_utils::{ChunkPos, Identifier};
    use uuid::Uuid;

    use super::{DhService, MessageContext};
    use crate::config::DhConfig;
    use crate::lod::SectionPos;
    use crate::protocol::PROTOCOL_VERSION;
    use crate::protocol::codec::DhWriter;
    use crate::protocol::messages::{DhExceptionKind, ServerMessage};
    use crate::protocol::session_config::SessionConfig;

    const LEVEL_KEY: &str = "seed@minecraft:overworld";
    const REQUEST_ID: i32 = 11;

    fn context() -> MessageContext {
        MessageContext {
            player_uuid: Uuid::from_u128(1),
            player: Weak::new(),
            player_world: Identifier::vanilla_static("overworld"),
            player_chunk: ChunkPos::new(0, 0),
            level_key: LEVEL_KEY.to_owned(),
        }
    }

    fn message(id: u16, body: impl FnOnce(&mut DhWriter)) -> Box<[u8]> {
        let mut writer = DhWriter::default();
        writer.write_i16(PROTOCOL_VERSION);
        writer.write_u16(id);
        body(&mut writer);
        writer.into_bytes()
    }

    fn session_config() -> Box<[u8]> {
        message(4, |writer| {
            SessionConfig::from_config(&DhConfig::default()).encode(writer);
        })
    }

    fn level_init_request() -> Box<[u8]> {
        message(3, |writer| {
            writer
                .write_string("minecraft:overworld")
                .unwrap_or_else(|error| panic!("{error}"));
        })
    }

    fn fetch(section: SectionPos) -> Box<[u8]> {
        message(7, |writer| {
            writer.write_i32(REQUEST_ID);
            writer
                .write_string(LEVEL_KEY)
                .unwrap_or_else(|error| panic!("{error}"));
            writer.write_i64(section.encode());
            writer.write_bool(false);
        })
    }

    fn queued(service: &DhService) -> Vec<Box<[u8]>> {
        service
            .sessions
            .with_session(context().player_uuid, |session| {
                session.outgoing.drain(None).bodies
            })
            .unwrap_or_default()
    }

    fn encoded(message: &ServerMessage) -> Box<[u8]> {
        message.encode().unwrap_or_else(|error| panic!("{error}"))
    }

    fn ready_service() -> DhService {
        let service = DhService::new(DhConfig::default());
        let ctx = context();
        assert!(service.process(&ctx, &session_config()).is_none());
        assert!(service.process(&ctx, &level_init_request()).is_none());
        queued(&service);
        service
    }

    #[test]
    fn session_config_is_answered_with_merged_config() {
        let service = DhService::new(DhConfig::default());

        assert!(service.process(&context(), &session_config()).is_none());

        let config = SessionConfig::from_config(&DhConfig::default());
        assert_eq!(
            queued(&service),
            vec![encoded(&ServerMessage::SessionConfig(
                SessionConfig::merge(&config, &config)
            ))]
        );
    }

    #[test]
    fn level_init_reports_the_players_level_key() {
        let service = DhService::new(DhConfig::default());
        let ctx = context();
        service.process(&ctx, &session_config());
        queued(&service);

        service.process(&ctx, &level_init_request());

        let replies = queued(&service);
        assert_eq!(replies.len(), 1);
        let expected_prefix = encoded(&ServerMessage::LevelInit {
            dimension: "minecraft:overworld".to_owned(),
            server_key: String::new(),
            level_key: LEVEL_KEY.to_owned(),
            server_time_ms: 0,
        });
        let time_bytes = size_of::<i64>();
        assert_eq!(
            replies[0][..replies[0].len() - time_bytes],
            expected_prefix[..expected_prefix.len() - time_bytes]
        );
    }

    #[test]
    fn valid_request_is_handed_to_the_pipeline() {
        let service = ready_service();
        let section = SectionPos {
            detail: 6,
            x: 0,
            z: 0,
        };

        let Some(request) = service.process(&context(), &fetch(section)) else {
            panic!("a valid request should be returned for building");
        };

        assert_eq!(request.request_id, REQUEST_ID);
        assert_eq!(request.section, section);
        assert!(!request.is_sync);
        assert!(queued(&service).is_empty());
    }

    #[test]
    fn cancel_is_ignored_for_requests_not_in_flight() {
        let service = ready_service();
        let ctx = context();
        let cancel = |request_id: i32| message(5, |writer| writer.write_i32(request_id));

        service.process(&ctx, &cancel(999));
        let request = service.process(
            &ctx,
            &fetch(SectionPos {
                detail: 6,
                x: 0,
                z: 0,
            }),
        );
        service.process(&ctx, &cancel(REQUEST_ID));

        assert!(request.is_some());
        let cancelled = service
            .sessions
            .with_session(ctx.player_uuid, |session| {
                let mut ids: Vec<i32> = session.cancelled.iter().copied().collect();
                ids.sort_unstable();
                ids
            })
            .unwrap_or_default();
        assert_eq!(
            cancelled,
            vec![REQUEST_ID],
            "only the in-flight request is cancelled"
        );
    }

    #[test]
    fn declined_request_gets_exception() {
        let service = ready_service();

        let request = service.process(
            &context(),
            &fetch(SectionPos {
                detail: 8,
                x: 0,
                z: 0,
            }),
        );

        assert!(request.is_none());
        let replies = queued(&service);
        assert_eq!(replies.len(), 1);
        let expected = encoded(&ServerMessage::Exception {
            request_id: REQUEST_ID,
            kind: DhExceptionKind::SectionRequiresSplitting,
            message: String::new(),
        });
        assert_eq!(&replies[0][..12], &expected[..12], "header, id and kind");
    }

    #[test]
    fn malformed_message_closes_dh_session_only() {
        let service = ready_service();
        let mut truncated = fetch(SectionPos {
            detail: 6,
            x: 0,
            z: 0,
        })
        .into_vec();
        truncated.truncate(truncated.len() - 3);

        assert!(service.process(&context(), &truncated).is_none());

        assert_eq!(
            queued(&service),
            vec![encoded(&ServerMessage::CloseReason(
                "Internal error on other side".to_owned()
            ))]
        );
        let closed = service
            .sessions
            .with_session(context().player_uuid, |session| session.closed);
        assert_eq!(closed, Some(true));
        assert!(
            service.process(&context(), &session_config()).is_none(),
            "a closed session ignores later messages"
        );
        assert!(queued(&service).is_empty());
    }

    #[test]
    fn other_protocol_version_gets_incompatible_close() {
        let service = DhService::new(DhConfig::default());
        let mut writer = DhWriter::default();
        writer.write_i16(PROTOCOL_VERSION - 1);
        writer.write_u16(4);

        service.process(&context(), &writer.into_bytes());

        assert_eq!(
            queued(&service),
            vec![encoded(&ServerMessage::CloseReason(
                "Incompatible protocol version".to_owned()
            ))]
        );
    }
}
