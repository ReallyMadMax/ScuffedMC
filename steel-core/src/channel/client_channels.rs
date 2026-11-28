//! Channels a client announced through `minecraft:register`.

use rustc_hash::FxHashSet;
use steel_protocol::packets::common::{REGISTER_CHANNEL, UNREGISTER_CHANNEL, decode_channel_list};
use steel_utils::Identifier;

/// Most channels one client may register, matching Paper's per-player limit.
pub const MAX_CLIENT_CHANNELS: usize = 128;
/// Longest channel name kept, in bytes, matching Fabric's default registration limit.
///
/// Bounds what a client can pin per connection to `MAX_CLIENT_CHANNELS` short names.
pub const MAX_CHANNEL_NAME_LENGTH: usize = 128;

/// Channels one client connection registered, bounded by [`MAX_CLIENT_CHANNELS`].
#[derive(Debug, Default)]
pub struct ClientChannels {
    channels: FxHashSet<Identifier>,
    limit_warned: bool,
}

impl ClientChannels {
    /// Applies a `minecraft:register` or `minecraft:unregister` body sent on `channel`.
    ///
    /// Returns whether `channel` was one of those two. Invalid names and names beyond the
    /// limit are ignored, so a client is never kicked for them.
    pub fn apply(&mut self, channel: &Identifier, body: &[u8]) -> bool {
        if *channel == REGISTER_CHANNEL {
            self.register(body);
        } else if *channel == UNREGISTER_CHANNEL {
            self.unregister(body);
        } else {
            return false;
        }
        true
    }

    /// Returns whether the client registered `channel`.
    #[must_use]
    pub fn contains(&self, channel: &Identifier) -> bool {
        self.channels.contains(channel)
    }

    fn register(&mut self, body: &[u8]) {
        for name in decode_channel_list(body) {
            let channel = match name {
                Ok(channel) => channel,
                Err(error) => {
                    log::debug!("Ignoring client channel registration: {error}");
                    continue;
                }
            };
            if channel.namespace.len() + 1 + channel.path.len() > MAX_CHANNEL_NAME_LENGTH {
                log::debug!("Ignoring client channel {channel}: name is too long");
                continue;
            }
            if self.channels.contains(&channel) {
                continue;
            }
            if self.channels.len() >= MAX_CLIENT_CHANNELS {
                self.warn_limit_once();
                continue;
            }
            self.channels.insert(channel);
        }
    }

    fn unregister(&mut self, body: &[u8]) {
        for channel in decode_channel_list(body).filter_map(Result::ok) {
            self.channels.remove(&channel);
        }
    }

    fn warn_limit_once(&mut self) {
        if self.limit_warned {
            return;
        }
        self.limit_warned = true;
        log::warn!(
            "Client registered more than {MAX_CLIENT_CHANNELS} plugin channels; ignoring the rest"
        );
    }
}

#[cfg(test)]
mod tests {
    use steel_protocol::packets::common::{REGISTER_CHANNEL, UNREGISTER_CHANNEL};
    use steel_utils::Identifier;

    use super::{ClientChannels, MAX_CHANNEL_NAME_LENGTH, MAX_CLIENT_CHANNELS};

    fn channel(index: usize) -> Identifier {
        Identifier::new("steel_test".to_owned(), format!("channel_{index}"))
    }

    fn list(channels: impl IntoIterator<Item = Identifier>) -> Vec<u8> {
        let mut body = Vec::new();
        for channel in channels {
            body.extend_from_slice(channel.to_string().as_bytes());
            body.push(0);
        }
        body
    }

    #[test]
    fn register_then_unregister() {
        let mut channels = ClientChannels::default();

        assert!(channels.apply(&REGISTER_CHANNEL, &list([channel(0)])));
        assert!(channels.contains(&channel(0)));

        assert!(channels.apply(&UNREGISTER_CHANNEL, &list([channel(0)])));
        assert!(!channels.contains(&channel(0)));
    }

    #[test]
    fn skips_names_longer_than_cap() {
        let path_at_cap = "a".repeat(MAX_CHANNEL_NAME_LENGTH - "steel_test:".len());
        let at_cap = Identifier::new("steel_test".to_owned(), path_at_cap.clone());
        let over_cap = Identifier::new("steel_test".to_owned(), format!("{path_at_cap}a"));
        let mut channels = ClientChannels::default();

        channels.apply(&REGISTER_CHANNEL, &list([at_cap.clone(), over_cap.clone()]));

        assert!(channels.contains(&at_cap));
        assert!(!channels.contains(&over_cap));
    }

    #[test]
    fn ignores_names_beyond_limit() {
        let mut channels = ClientChannels::default();

        channels.apply(
            &REGISTER_CHANNEL,
            &list((0..=MAX_CLIENT_CHANNELS).map(channel)),
        );

        assert!(channels.contains(&channel(MAX_CLIENT_CHANNELS - 1)));
        assert!(!channels.contains(&channel(MAX_CLIENT_CHANNELS)));
    }

    #[test]
    fn re_registering_known_name_does_not_count_twice() {
        let mut channels = ClientChannels::default();
        channels.apply(
            &REGISTER_CHANNEL,
            &list((0..MAX_CLIENT_CHANNELS - 1).map(channel)),
        );

        channels.apply(&REGISTER_CHANNEL, &list([channel(0)]));
        channels.apply(&REGISTER_CHANNEL, &list([channel(MAX_CLIENT_CHANNELS)]));

        assert!(channels.contains(&channel(MAX_CLIENT_CHANNELS)));
    }

    #[test]
    fn skips_invalid_names() {
        let mut channels = ClientChannels::default();

        channels.apply(&REGISTER_CHANNEL, b"Bad Name\0steel_test:channel_0\0");

        assert!(channels.contains(&channel(0)));
    }

    #[test]
    fn non_registration_channel_is_not_applied() {
        let mut channels = ClientChannels::default();

        let applied = channels.apply(&channel(1), &list([channel(0)]));

        assert!(!applied);
        assert!(!channels.contains(&channel(0)));
    }
}
