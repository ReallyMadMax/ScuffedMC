use std::io::{self, Cursor, Read};

use steel_macros::{ReadFrom, ServerPacket};
use steel_utils::Identifier;

use steel_utils::serial::ReadFrom;

/// Largest serverbound custom payload body vanilla accepts, in bytes.
pub const MAX_SERVERBOUND_PAYLOAD_SIZE: usize = 32_767;

/// Serverbound custom payload: a channel identifier followed by the raw body.
#[derive(ReadFrom, ServerPacket, Clone, Debug)]
pub struct SCustomPayload {
    /// Channel the client sent this payload on.
    pub identifier: Identifier,
    /// Raw body bytes.
    pub payload: Payload,
}

/// Raw serverbound custom payload body, bounded by [`MAX_SERVERBOUND_PAYLOAD_SIZE`].
#[derive(Clone, Debug)]
pub struct Payload(pub Vec<u8>);

impl ReadFrom for Payload {
    fn read(data: &mut Cursor<&[u8]>) -> Result<Self, io::Error> {
        let mut buf = vec![];
        data.read_to_end(&mut buf)?;
        if buf.len() > MAX_SERVERBOUND_PAYLOAD_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Payload may not be larger than {MAX_SERVERBOUND_PAYLOAD_SIZE} bytes"),
            ));
        }
        Ok(Self(buf))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use steel_utils::{
        Identifier,
        serial::{ReadFrom as _, WriteTo as _},
    };

    use super::SCustomPayload;

    /// `ServerboundCustomPayloadPacket.MAX_PAYLOAD_SIZE` in vanilla.
    const VANILLA_SERVERBOUND_LIMIT: usize = 32_767;

    fn packet_bytes(body_len: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        Identifier::new_static("steel_test", "body")
            .write(&mut bytes)
            .unwrap_or_else(|error| panic!("identifier should encode: {error}"));
        bytes.resize(bytes.len() + body_len, 0);
        bytes
    }

    #[test]
    fn accepts_serverbound_payload_at_vanilla_limit() {
        let bytes = packet_bytes(VANILLA_SERVERBOUND_LIMIT);

        let packet = SCustomPayload::read(&mut Cursor::new(bytes.as_slice()))
            .unwrap_or_else(|error| panic!("payload at the vanilla limit should decode: {error}"));

        assert_eq!(packet.payload.0.len(), VANILLA_SERVERBOUND_LIMIT);
    }

    #[test]
    fn rejects_serverbound_payload_over_vanilla_limit() {
        let bytes = packet_bytes(VANILLA_SERVERBOUND_LIMIT + 1);

        assert!(SCustomPayload::read(&mut Cursor::new(bytes.as_slice())).is_err());
    }
}
