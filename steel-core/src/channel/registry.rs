//! Startup registry of channel handlers and its frozen lookup table.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use steel_protocol::packets::common::{
    CCustomPayload, CustomPayloadError, MAX_CHANNEL_IDENTIFIER_LENGTH, REGISTER_CHANNEL,
    encode_channel_list,
};
use steel_utils::Identifier;
use thiserror::Error;

use super::CustomPayloadHandler;

/// Namespace of the cross-loader common networking channels (`c:version`, `c:register`).
const COMMON_NETWORKING_NAMESPACE: &str = "c";
/// Namespaces whose channels belong to vanilla or to loader protocols, not to mods.
const RESERVED_NAMESPACES: [&str; 2] = [Identifier::VANILLA_NAMESPACE, COMMON_NETWORKING_NAMESPACE];

/// A channel registration was rejected at startup.
#[derive(Debug, Error)]
pub enum ChannelRegistrationError {
    /// Another handler already owns this channel.
    #[error("channel {0} is already registered")]
    Duplicate(Identifier),
    /// The channel uses a namespace reserved for vanilla or loader protocols.
    #[error("channel {0} uses a reserved namespace")]
    ReservedNamespace(Identifier),
    /// The identifier is not a valid, non-empty, encodable resource location.
    #[error("channel {0} is not a valid identifier")]
    InvalidIdentifier(Identifier),
    /// The `minecraft:register` announcement for every channel exceeds the payload limit.
    #[error("channel announcement is too large: {0}")]
    AnnouncementTooLarge(#[source] CustomPayloadError),
}

/// Channel handlers declared before server startup.
#[derive(Default)]
pub struct ChannelRegistry {
    handlers: FxHashMap<Identifier, Arc<dyn CustomPayloadHandler>>,
    /// Registration order, so the announcement is deterministic.
    order: Vec<Identifier>,
}

impl ChannelRegistry {
    /// Registers `handler` for play-phase payloads on `id`.
    ///
    /// # Errors
    /// Returns an error when `id` is invalid, already registered, or uses a reserved namespace.
    pub fn register(
        &mut self,
        id: Identifier,
        handler: impl CustomPayloadHandler,
    ) -> Result<&mut Self, ChannelRegistrationError> {
        if !is_valid_channel(&id) {
            return Err(ChannelRegistrationError::InvalidIdentifier(id));
        }
        if RESERVED_NAMESPACES.contains(&id.namespace.as_ref()) {
            return Err(ChannelRegistrationError::ReservedNamespace(id));
        }
        if self.handlers.contains_key(&id) {
            return Err(ChannelRegistrationError::Duplicate(id));
        }
        self.order.push(id.clone());
        self.handlers.insert(id, Arc::new(handler));
        Ok(self)
    }

    /// Freezes the registry into the lookup table the server dispatches through.
    ///
    /// # Errors
    /// Returns an error when the channel announcement exceeds the clientbound payload limit.
    pub fn freeze(self) -> Result<ChannelHandlers, ChannelRegistrationError> {
        let announcement = if self.order.is_empty() {
            None
        } else {
            let body = encode_channel_list(&self.order);
            Some(
                CCustomPayload::new(REGISTER_CHANNEL, body)
                    .map_err(ChannelRegistrationError::AnnouncementTooLarge)?,
            )
        };
        Ok(ChannelHandlers {
            handlers: self.handlers,
            announcement,
        })
    }
}

/// Returns whether `id` can be announced and sent on.
///
/// `Identifier::new` does not validate, and an empty namespace would serialize as `:path`,
/// which clients read as `minecraft:path`.
fn is_valid_channel(id: &Identifier) -> bool {
    !id.namespace.is_empty()
        && !id.path.is_empty()
        && Identifier::validate(&id.namespace, &id.path)
        && id.namespace.len() + 1 + id.path.len() <= MAX_CHANNEL_IDENTIFIER_LENGTH
}

/// Immutable channel lookup table owned by the server.
#[derive(Default)]
pub struct ChannelHandlers {
    handlers: FxHashMap<Identifier, Arc<dyn CustomPayloadHandler>>,
    announcement: Option<CCustomPayload>,
}

impl ChannelHandlers {
    /// Returns the handler registered for `id`.
    #[must_use]
    pub fn handler(&self, id: &Identifier) -> Option<&Arc<dyn CustomPayloadHandler>> {
        self.handlers.get(id)
    }

    /// Returns the `minecraft:register` payload listing every channel, or `None` when no
    /// channel is registered.
    #[must_use]
    pub const fn announcement(&self) -> Option<&CCustomPayload> {
        self.announcement.as_ref()
    }
}
