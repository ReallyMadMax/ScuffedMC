//! DH messages: a big-endian `i16` protocol version and `u16` message id, then the body.
//!
//! Trackable messages (cancel, exception, request, response) start their body with an `i32`
//! request id that replies echo unchanged.

use super::PROTOCOL_VERSION;
use super::codec::{DhDecodeError, DhEncodeError, DhReader, DhWriter};
use super::session_config::SessionConfig;
use crate::lod::SectionPos;

/// Message ids, assigned by DH in registration order.
mod id {
    pub(super) const CLOSE_REASON: u16 = 1;
    pub(super) const LEVEL_INIT: u16 = 2;
    pub(super) const REQUEST_LEVEL_INIT: u16 = 3;
    pub(super) const SESSION_CONFIG: u16 = 4;
    pub(super) const CANCEL: u16 = 5;
    pub(super) const EXCEPTION: u16 = 6;
    pub(super) const FULL_DATA_SOURCE_REQUEST: u16 = 7;
    pub(super) const FULL_DATA_SOURCE_RESPONSE: u16 = 8;
    pub(super) const FULL_DATA_PARTIAL_UPDATE: u16 = 9;
    pub(super) const FULL_DATA_SPLIT: u16 = 10;
}

/// Beacon beams sent with every payload; this server sends none.
const BEACON_COUNT: i32 = 0;

/// A message a DH client sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientMessage {
    /// The client is closing its DH session.
    CloseReason(String),
    /// The client asks for the key of the level it just entered.
    RequestLevelInit {
        /// Dimension identifier, e.g. `minecraft:overworld`.
        dimension: String,
    },
    /// The client's session config; answered with the server's merged config.
    SessionConfig(SessionConfig),
    /// The client dropped a request.
    Cancel {
        /// Id of the cancelled request.
        request_id: i32,
    },
    /// The client asks for one section's LOD data.
    FullDataSourceRequest {
        /// Request id echoed by the reply.
        request_id: i32,
        /// Level key from `LevelInit`.
        level_name: String,
        /// Requested section.
        section: SectionPos,
        /// The client's last-modified time for this section; present for sync requests.
        client_timestamp_ms: Option<i64>,
    },
}

/// Why the server declined a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DhExceptionKind {
    /// Too many requests; the client pauses and retries.
    RateLimited = 0,
    /// Outside the served area or distance; the client retries later.
    RequestOutOfRange = 1,
    /// Not served; the client marks the section missing and retries later.
    RequestRejected = 2,
    /// Detail level not served; the client requests the four child sections.
    SectionRequiresSplitting = 3,
}

/// A reference to a reassembled data-source buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullDataPayload {
    /// Id of the buffer whose splits were sent first.
    pub dto_buffer_id: i32,
}

impl FullDataPayload {
    fn encode(self, writer: &mut DhWriter) {
        writer.write_i32(self.dto_buffer_id);
        writer.write_i32(BEACON_COUNT);
    }
}

/// A message this server sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerMessage {
    /// The server is closing the client's DH session.
    CloseReason(String),
    /// The key the client uses for a level in every later request.
    LevelInit {
        /// Dimension identifier echoed from the request.
        dimension: String,
        /// Server key; empty means none.
        server_key: String,
        /// Level key.
        level_key: String,
        /// Server clock, Unix milliseconds.
        server_time_ms: i64,
    },
    /// The merged session config.
    SessionConfig(SessionConfig),
    /// A request was declined.
    Exception {
        /// Id of the declined request.
        request_id: i32,
        /// Reason.
        kind: DhExceptionKind,
        /// Human-readable detail.
        message: String,
    },
    /// The answer to a data-source request; no payload means "unchanged".
    FullDataSourceResponse {
        /// Id of the answered request.
        request_id: i32,
        /// The data source, absent when the client's copy is current.
        payload: Option<FullDataPayload>,
    },
    /// A pushed update for a changed section.
    FullDataPartialUpdate {
        /// Level key.
        level_name: String,
        /// The changed data source.
        payload: FullDataPayload,
    },
    /// One piece of a data-source buffer.
    FullDataSplit {
        /// Buffer this piece belongs to.
        buffer_id: i32,
        /// Piece bytes.
        bytes: Box<[u8]>,
        /// Whether this is the buffer's first piece.
        is_first: bool,
    },
}

impl ServerMessage {
    const fn id(&self) -> u16 {
        match self {
            Self::CloseReason(_) => id::CLOSE_REASON,
            Self::LevelInit { .. } => id::LEVEL_INIT,
            Self::SessionConfig(_) => id::SESSION_CONFIG,
            Self::Exception { .. } => id::EXCEPTION,
            Self::FullDataSourceResponse { .. } => id::FULL_DATA_SOURCE_RESPONSE,
            Self::FullDataPartialUpdate { .. } => id::FULL_DATA_PARTIAL_UPDATE,
            Self::FullDataSplit { .. } => id::FULL_DATA_SPLIT,
        }
    }

    /// Encodes the header and body.
    ///
    /// # Errors
    /// Returns an error when a string or byte array is too long for its length prefix.
    pub fn encode(&self) -> Result<Box<[u8]>, DhEncodeError> {
        let mut writer = DhWriter::default();
        writer.write_i16(PROTOCOL_VERSION);
        writer.write_u16(self.id());
        match self {
            Self::CloseReason(reason) => writer.write_string(reason)?,
            Self::LevelInit {
                dimension,
                server_key,
                level_key,
                server_time_ms,
            } => {
                writer.write_string(dimension)?;
                writer.write_string(server_key)?;
                writer.write_string(level_key)?;
                writer.write_i64(*server_time_ms);
            }
            Self::SessionConfig(config) => config.encode(&mut writer),
            Self::Exception {
                request_id,
                kind,
                message,
            } => {
                writer.write_i32(*request_id);
                writer.write_i32(*kind as i32);
                writer.write_string(message)?;
            }
            Self::FullDataSourceResponse {
                request_id,
                payload,
            } => {
                writer.write_i32(*request_id);
                writer.write_bool(payload.is_some());
                if let Some(payload) = payload {
                    payload.encode(&mut writer);
                }
            }
            Self::FullDataPartialUpdate {
                level_name,
                payload,
            } => {
                writer.write_string(level_name)?;
                payload.encode(&mut writer);
            }
            Self::FullDataSplit {
                buffer_id,
                bytes,
                is_first,
            } => {
                writer.write_i32(*buffer_id);
                writer.write_bytes(bytes)?;
                writer.write_bool(*is_first);
            }
        }
        Ok(writer.into_bytes())
    }
}

/// Decodes a message a client sent, rejecting other protocol versions and leftover bytes.
///
/// # Errors
/// Returns why the body is not a valid client message.
pub fn decode_client(body: &[u8]) -> Result<ClientMessage, DhDecodeError> {
    let mut reader = DhReader::new(body);
    let version = reader.read_i16()?;
    if version != PROTOCOL_VERSION {
        return Err(DhDecodeError::IncompatibleVersion(version));
    }
    let message = match reader.read_u16()? {
        id::CLOSE_REASON => ClientMessage::CloseReason(reader.read_string()?),
        id::REQUEST_LEVEL_INIT => ClientMessage::RequestLevelInit {
            dimension: reader.read_string()?,
        },
        id::SESSION_CONFIG => ClientMessage::SessionConfig(SessionConfig::decode(&mut reader)?),
        id::CANCEL => ClientMessage::Cancel {
            request_id: reader.read_i32()?,
        },
        id::FULL_DATA_SOURCE_REQUEST => ClientMessage::FullDataSourceRequest {
            request_id: reader.read_i32()?,
            level_name: reader.read_string()?,
            section: SectionPos::decode(reader.read_i64()?),
            client_timestamp_ms: if reader.read_bool()? {
                Some(reader.read_i64()?)
            } else {
                None
            },
        },
        other => return Err(DhDecodeError::UnknownMessage(other)),
    };
    reader.finish()?;
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::{ClientMessage, DhExceptionKind, FullDataPayload, ServerMessage, decode_client};
    use crate::lod::SectionPos;
    use crate::protocol::PROTOCOL_VERSION;
    use crate::protocol::codec::{DhDecodeError, DhWriter};

    const REQUEST_ID: i32 = 0x0102_0304;

    fn header(writer: &mut DhWriter, version: i16, id: u16) {
        writer.write_i16(version);
        writer.write_u16(id);
    }

    fn encoded(message: &ServerMessage) -> Box<[u8]> {
        message
            .encode()
            .unwrap_or_else(|error| panic!("message should encode: {error}"))
    }

    #[test]
    fn decode_request_with_timestamp() {
        let section = SectionPos {
            detail: 6,
            x: -3,
            z: 4,
        };
        let mut writer = DhWriter::default();
        header(&mut writer, PROTOCOL_VERSION, 7);
        writer.write_i32(REQUEST_ID);
        writer
            .write_string("lvl")
            .unwrap_or_else(|error| panic!("{error}"));
        writer.write_i64(section.encode());
        writer.write_bool(true);
        writer.write_i64(1_700);

        assert_eq!(
            decode_client(&writer.into_bytes()),
            Ok(ClientMessage::FullDataSourceRequest {
                request_id: REQUEST_ID,
                level_name: "lvl".to_owned(),
                section,
                client_timestamp_ms: Some(1_700),
            })
        );
    }

    #[test]
    fn decode_request_without_timestamp() {
        let mut writer = DhWriter::default();
        header(&mut writer, PROTOCOL_VERSION, 7);
        writer.write_i32(REQUEST_ID);
        writer
            .write_string("lvl")
            .unwrap_or_else(|error| panic!("{error}"));
        writer.write_i64(6);
        writer.write_bool(false);

        let Ok(ClientMessage::FullDataSourceRequest {
            client_timestamp_ms,
            ..
        }) = decode_client(&writer.into_bytes())
        else {
            panic!("a fetch request should decode");
        };
        assert_eq!(client_timestamp_ms, None);
    }

    #[test]
    fn decode_rejects_other_protocol_version() {
        let mut writer = DhWriter::default();
        header(&mut writer, 15, 5);
        writer.write_i32(REQUEST_ID);

        assert_eq!(
            decode_client(&writer.into_bytes()),
            Err(DhDecodeError::IncompatibleVersion(15))
        );
    }

    #[test]
    fn decode_rejects_trailing_bytes() {
        let mut writer = DhWriter::default();
        header(&mut writer, PROTOCOL_VERSION, 5);
        writer.write_i32(REQUEST_ID);
        writer.write_u8(0);

        assert_eq!(
            decode_client(&writer.into_bytes()),
            Err(DhDecodeError::LeftoverBytes(1))
        );
    }

    #[test]
    fn decode_rejects_server_only_message_ids() {
        let mut writer = DhWriter::default();
        header(&mut writer, PROTOCOL_VERSION, 8);

        assert_eq!(
            decode_client(&writer.into_bytes()),
            Err(DhDecodeError::UnknownMessage(8))
        );
    }

    #[test]
    fn decode_cancel_and_level_init_request() {
        let mut cancel = DhWriter::default();
        header(&mut cancel, PROTOCOL_VERSION, 5);
        cancel.write_i32(REQUEST_ID);
        let mut level_init = DhWriter::default();
        header(&mut level_init, PROTOCOL_VERSION, 3);
        level_init
            .write_string("minecraft:the_nether")
            .unwrap_or_else(|error| panic!("{error}"));

        assert_eq!(
            decode_client(&cancel.into_bytes()),
            Ok(ClientMessage::Cancel {
                request_id: REQUEST_ID
            })
        );
        assert_eq!(
            decode_client(&level_init.into_bytes()),
            Ok(ClientMessage::RequestLevelInit {
                dimension: "minecraft:the_nether".to_owned()
            })
        );
    }

    #[test]
    fn exception_encodes_request_id_then_type_then_message() {
        let bytes = encoded(&ServerMessage::Exception {
            request_id: REQUEST_ID,
            kind: DhExceptionKind::SectionRequiresSplitting,
            message: "x".to_owned(),
        });

        assert_eq!(
            &*bytes,
            &[
                0x00, 0x10, 0x00, 0x06, 1, 2, 3, 4, 0, 0, 0, 3, 0x00, 0x01, b'x'
            ]
        );
    }

    #[test]
    fn split_encodes_length_prefixed_bytes() {
        let bytes = encoded(&ServerMessage::FullDataSplit {
            buffer_id: 9,
            bytes: Box::new([0xAA, 0xBB, 0xCC]),
            is_first: true,
        });

        assert_eq!(
            &*bytes,
            &[
                0x00, 0x10, 0x00, 0x0A, 0, 0, 0, 9, 0, 0, 0, 3, 0xAA, 0xBB, 0xCC, 1
            ]
        );
    }

    #[test]
    fn response_with_payload_has_zero_beacons() {
        let bytes = encoded(&ServerMessage::FullDataSourceResponse {
            request_id: REQUEST_ID,
            payload: Some(FullDataPayload { dto_buffer_id: 5 }),
        });

        assert_eq!(
            &*bytes,
            &[
                0x00, 0x10, 0x00, 0x08, 1, 2, 3, 4, 1, 0, 0, 0, 5, 0, 0, 0, 0
            ]
        );
    }

    #[test]
    fn level_init_encodes_three_strings_then_time() {
        let bytes = encoded(&ServerMessage::LevelInit {
            dimension: "d".to_owned(),
            server_key: String::new(),
            level_key: "k".to_owned(),
            server_time_ms: 1,
        });

        assert_eq!(
            &*bytes,
            &[
                0x00, 0x10, 0x00, 0x02, 0, 1, b'd', 0, 0, 0, 1, b'k', 0, 0, 0, 0, 0, 0, 0, 1
            ]
        );
    }
}
