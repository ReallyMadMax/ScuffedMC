//! Verifies the plugin channel extension surface from outside the `steel-core` crate.

use std::sync::Arc;

use steel_core::channel::{ChannelRegistrationError, ChannelRegistry, CustomPayloadHandler};
use steel_core::player::Player;
use steel_core::server::Server;
use steel_protocol::packets::common::{REGISTER_CHANNEL, decode_channel_list};
use steel_utils::Identifier;

struct IgnoringHandler;

impl CustomPayloadHandler for IgnoringHandler {
    fn handle(&self, _player: &Arc<Player>, _server: &Arc<Server>, _payload: Box<[u8]>) {}
}

const fn mod_channel(path: &'static str) -> Identifier {
    Identifier::new_static("steel_test", path)
}

#[test]
fn registers_mod_channel() {
    let mut registry = ChannelRegistry::default();

    assert!(registry.register(mod_channel("a"), IgnoringHandler).is_ok());
}

#[test]
fn rejects_duplicate_channel() {
    let mut registry = ChannelRegistry::default();
    assert!(registry.register(mod_channel("a"), IgnoringHandler).is_ok());

    let result = registry.register(mod_channel("a"), IgnoringHandler);

    assert!(matches!(
        result,
        Err(ChannelRegistrationError::Duplicate(id)) if id == mod_channel("a")
    ));
}

#[test]
fn rejects_minecraft_namespace() {
    let mut registry = ChannelRegistry::default();

    let result = registry.register(Identifier::vanilla_static("brand"), IgnoringHandler);

    assert!(matches!(
        result,
        Err(ChannelRegistrationError::ReservedNamespace(_))
    ));
}

#[test]
fn rejects_common_namespace() {
    let mut registry = ChannelRegistry::default();

    let result = registry.register(Identifier::new_static("c", "register"), IgnoringHandler);

    assert!(matches!(
        result,
        Err(ChannelRegistrationError::ReservedNamespace(_))
    ));
}

#[test]
fn rejects_invalid_identifier() {
    let mut registry = ChannelRegistry::default();

    let result = registry.register(
        Identifier::new("steel_test".to_owned(), "Upper Case".to_owned()),
        IgnoringHandler,
    );

    assert!(matches!(
        result,
        Err(ChannelRegistrationError::InvalidIdentifier(_))
    ));
}

#[test]
fn rejects_empty_namespace() {
    let mut registry = ChannelRegistry::default();

    // `:register` parses as `minecraft:register` on the client.
    let result = registry.register(
        Identifier::new(String::new(), "register".to_owned()),
        IgnoringHandler,
    );

    assert!(matches!(
        result,
        Err(ChannelRegistrationError::InvalidIdentifier(_))
    ));
}

#[test]
fn empty_registry_has_no_announcement() {
    let Ok(handlers) = ChannelRegistry::default().freeze() else {
        panic!("empty registry should freeze");
    };

    assert!(handlers.announcement().is_none());
}

#[test]
fn announcement_lists_registered_channels() {
    let mut registry = ChannelRegistry::default();
    assert!(registry.register(mod_channel("a"), IgnoringHandler).is_ok());
    assert!(registry.register(mod_channel("b"), IgnoringHandler).is_ok());
    let Ok(handlers) = registry.freeze() else {
        panic!("registry should freeze");
    };

    let Some(announcement) = handlers.announcement() else {
        panic!("non-empty registry should announce its channels");
    };

    assert_eq!(announcement.identifier(), &REGISTER_CHANNEL);
    let announced: Vec<_> = decode_channel_list(announcement.payload())
        .filter_map(Result::ok)
        .collect();
    assert_eq!(announced, vec![mod_channel("a"), mod_channel("b")]);
}
