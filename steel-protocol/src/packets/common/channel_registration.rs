//! Body codec for the loader `minecraft:register` / `minecraft:unregister` payloads.
//!
//! Vanilla has no such channels. Fabric, `NeoForge` and Paper use them to announce which custom
//! payload channels each side accepts. The body is a list of identifiers separated by NUL
//! bytes, with no length prefix or count.

use std::str::FromStr as _;

use steel_utils::Identifier;
use thiserror::Error;

/// Channel on which a peer announces custom payload channels it accepts.
pub const REGISTER_CHANNEL: Identifier = Identifier::vanilla_static("register");
/// Channel on which a peer withdraws previously announced channels.
pub const UNREGISTER_CHANNEL: Identifier = Identifier::vanilla_static("unregister");

const SEPARATOR: u8 = b'\0';

/// A name in a channel list was not a valid identifier.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("invalid channel name {0:?}")]
pub struct InvalidChannelName(pub Box<[u8]>);

/// Encodes a channel list, writing a NUL after every name as `NeoForge` and Paper do.
#[must_use]
pub fn encode_channel_list<'a>(channels: impl IntoIterator<Item = &'a Identifier>) -> Box<[u8]> {
    let mut body = Vec::new();
    for channel in channels {
        body.extend_from_slice(channel.to_string().as_bytes());
        body.push(SEPARATOR);
    }
    body.into_boxed_slice()
}

/// Decodes a channel list, accepting names with or without a trailing NUL.
///
/// Empty names are skipped. An invalid name yields an error item without ending the list.
pub fn decode_channel_list(
    body: &[u8],
) -> impl Iterator<Item = Result<Identifier, InvalidChannelName>> + '_ {
    body.split(|&byte| byte == SEPARATOR)
        .filter(|name| !name.is_empty())
        .map(|name| {
            str::from_utf8(name)
                .ok()
                .and_then(|name| Identifier::from_str(name).ok())
                .ok_or_else(|| InvalidChannelName(name.into()))
        })
}

#[cfg(test)]
mod tests {
    use steel_utils::Identifier;

    use super::{decode_channel_list, encode_channel_list};

    fn decoded(body: &[u8]) -> Vec<Option<Identifier>> {
        decode_channel_list(body).map(Result::ok).collect()
    }

    fn id(namespace: &'static str, path: &'static str) -> Identifier {
        Identifier::new_static(namespace, path)
    }

    #[test]
    fn round_trips_channel_list() {
        let channels = [id("a", "x"), id("distant_horizons", "msg")];

        let body = encode_channel_list(&channels);

        assert_eq!(&*body, b"a:x\0distant_horizons:msg\0");
        assert_eq!(
            decoded(&body),
            vec![Some(id("a", "x")), Some(id("distant_horizons", "msg"))]
        );
    }

    #[test]
    fn decodes_list_without_trailing_nul() {
        assert_eq!(
            decoded(b"a:x\0b:y"),
            vec![Some(id("a", "x")), Some(id("b", "y"))]
        );
    }

    #[test]
    fn decodes_list_with_trailing_nul() {
        assert_eq!(
            decoded(b"a:x\0b:y\0"),
            vec![Some(id("a", "x")), Some(id("b", "y"))]
        );
    }

    #[test]
    fn skips_empty_names() {
        assert_eq!(decoded(b"\0\0a:x\0"), vec![Some(id("a", "x"))]);
    }

    #[test]
    fn reports_invalid_names_without_stopping() {
        assert_eq!(
            decoded(b"a:x\0Bad Name\0b:y"),
            vec![Some(id("a", "x")), None, Some(id("b", "y"))]
        );
    }
}
