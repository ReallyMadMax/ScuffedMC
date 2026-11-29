//! The Distant Horizons network protocol (version 16, DH 3.3.x).

pub mod codec;
pub mod messages;
pub mod session_config;

/// Protocol version this server speaks; every message header carries it.
pub const PROTOCOL_VERSION: i16 = 16;
