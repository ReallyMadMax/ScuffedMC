use std::io::{self, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::config::C_CUSTOM_PAYLOAD;
use steel_registry::packets::play::C_CUSTOM_PAYLOAD as PLAY_C_CUSTOM_PAYLOAD;
use steel_utils::Identifier;
use steel_utils::serial::WriteTo;
use thiserror::Error;

use super::brand_payload::{BRAND_CHANNEL, encode_brand};

/// Largest clientbound custom payload body vanilla accepts, in bytes.
pub const MAX_CLIENTBOUND_PAYLOAD_SIZE: usize = 1_048_576;

/// A custom payload body exceeded the vanilla size limit for its direction.
#[derive(Debug, Error)]
#[error("custom payload of {size} bytes exceeds the {max}-byte limit")]
pub struct PayloadTooLarge {
    /// Body size in bytes.
    pub size: usize,
    /// Limit in bytes.
    pub max: usize,
}

/// Clientbound custom payload: a channel identifier followed by the raw body.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Config = C_CUSTOM_PAYLOAD, Play = PLAY_C_CUSTOM_PAYLOAD)]
pub struct CCustomPayload {
    identifier: Identifier,
    payload: Box<[u8]>,
}

impl CCustomPayload {
    /// Creates a custom payload for `identifier`.
    ///
    /// # Errors
    /// Returns [`PayloadTooLarge`] when the body exceeds [`MAX_CLIENTBOUND_PAYLOAD_SIZE`].
    pub fn new(identifier: Identifier, payload: Box<[u8]>) -> Result<Self, PayloadTooLarge> {
        if payload.len() > MAX_CLIENTBOUND_PAYLOAD_SIZE {
            return Err(PayloadTooLarge {
                size: payload.len(),
                max: MAX_CLIENTBOUND_PAYLOAD_SIZE,
            });
        }
        Ok(Self {
            identifier,
            payload,
        })
    }

    /// Creates the `minecraft:brand` payload announcing `brand`.
    ///
    /// # Errors
    /// Returns an error when the brand is longer than a protocol string allows.
    pub fn brand(brand: &str) -> io::Result<Self> {
        Self::new(BRAND_CHANNEL, encode_brand(brand)?).map_err(io::Error::other)
    }

    /// Channel this payload is sent on.
    #[must_use]
    pub const fn identifier(&self) -> &Identifier {
        &self.identifier
    }

    /// Raw body bytes.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }
}

impl WriteTo for CCustomPayload {
    fn write(&self, writer: &mut impl Write) -> io::Result<()> {
        self.identifier.write(writer)?;
        writer.write_all(&self.payload)
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::{Identifier, serial::WriteTo as _};

    use super::{CCustomPayload, PayloadTooLarge};

    /// `ClientboundCustomPayloadPacket.MAX_PAYLOAD_SIZE` in vanilla.
    const VANILLA_CLIENTBOUND_LIMIT: usize = 1_048_576;

    fn written(packet: &CCustomPayload) -> Vec<u8> {
        let mut bytes = Vec::new();
        packet
            .write(&mut bytes)
            .unwrap_or_else(|error| panic!("custom payload should encode: {error}"));
        bytes
    }

    fn identifier_bytes(identifier: &Identifier) -> Vec<u8> {
        let mut bytes = Vec::new();
        identifier
            .write(&mut bytes)
            .unwrap_or_else(|error| panic!("identifier should encode: {error}"));
        bytes
    }

    #[test]
    fn raw_payload_has_no_length_prefix() {
        let identifier = Identifier::new_static("steel_test", "raw");
        let packet = CCustomPayload::new(identifier.clone(), Box::new([1, 2, 3]))
            .unwrap_or_else(|error| panic!("small payload should be accepted: {error}"));

        let bytes = written(&packet);
        let prefix = identifier_bytes(&identifier);

        assert_eq!(&bytes[..prefix.len()], prefix.as_slice());
        assert_eq!(&bytes[prefix.len()..], &[1, 2, 3]);
    }

    #[test]
    fn brand_bytes_match_previous_wire_format() {
        let packet = CCustomPayload::brand("Steel")
            .unwrap_or_else(|error| panic!("brand should be accepted: {error}"));

        let bytes = written(&packet);
        let prefix = identifier_bytes(&Identifier::vanilla_static("brand"));

        assert_eq!(&bytes[..prefix.len()], prefix.as_slice());
        assert_eq!(&bytes[prefix.len()..], &[5, b'S', b't', b'e', b'e', b'l']);
    }

    #[test]
    fn rejects_clientbound_payload_over_vanilla_limit() {
        let identifier = Identifier::new_static("steel_test", "large");

        let at_limit = vec![0; VANILLA_CLIENTBOUND_LIMIT].into_boxed_slice();
        assert!(CCustomPayload::new(identifier.clone(), at_limit).is_ok());

        let over_limit = vec![0; VANILLA_CLIENTBOUND_LIMIT + 1].into_boxed_slice();
        let Err(PayloadTooLarge { size, max }) = CCustomPayload::new(identifier, over_limit) else {
            panic!("payload over the vanilla limit should be rejected");
        };
        assert_eq!(size, VANILLA_CLIENTBOUND_LIMIT + 1);
        assert_eq!(max, VANILLA_CLIENTBOUND_LIMIT);
    }
}
