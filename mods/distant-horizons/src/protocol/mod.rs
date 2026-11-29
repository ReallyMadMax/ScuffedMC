//! The Distant Horizons network protocol (version 16, DH 3.3.x).

pub mod codec;

/// Protocol version this server speaks; every message header carries it.
pub const PROTOCOL_VERSION: i16 = 16;
