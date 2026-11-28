//! Handler contract for custom payloads on a registered channel.

use std::sync::Arc;

use crate::player::Player;
use crate::player::connection::ScheduledPacketExecution;
use crate::server::Server;

/// Cross-player concurrency a channel handler permits in the play packet scheduler.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ChannelExecution {
    /// The handler may overlap handlers for other players, but never its own player's.
    ///
    /// Shared mutations must be fully linearized by their own locks, and the handler must
    /// tolerate other players' packets running in a different order than they were sent.
    PlayerLocal,
    /// The handler may overlap player-local work, but not another serialized handler.
    /// Serialized handlers start in global packet submission order.
    Serialized,
    /// The handler is a global submission-order barrier and overlaps no scheduled work.
    #[default]
    Exclusive,
}

impl ChannelExecution {
    pub(crate) const fn to_scheduled(self) -> ScheduledPacketExecution {
        match self {
            Self::PlayerLocal => ScheduledPacketExecution::PlayerLocal,
            Self::Serialized => ScheduledPacketExecution::Serialized,
            Self::Exclusive => ScheduledPacketExecution::Exclusive,
        }
    }
}

/// Receives play-phase custom payloads sent on one registered channel.
///
/// Handlers run in the server's packet phase under the [`ChannelExecution`] they declare.
/// - A handler may run before the player has joined a world: modded clients send their first
///   messages right after the login packet.
/// - Payloads that arrive while the player switches domains are dropped and never reach the
///   handler, so a handler never runs while the player is detached from every world.
pub trait CustomPayloadHandler: Send + Sync + 'static {
    /// Scheduling class for this channel's payloads.
    fn execution(&self) -> ChannelExecution {
        ChannelExecution::Exclusive
    }

    /// Handles one payload body from `player`.
    fn handle(&self, player: &Arc<Player>, server: &Arc<Server>, payload: Box<[u8]>);
}
