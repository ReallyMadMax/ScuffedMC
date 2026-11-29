//! The tick-polled job that sends queued DH messages at each session's bandwidth limit.

use std::sync::Arc;
use std::time::Instant;

use steel_core::player::Player;
use steel_core::server::jobs::{JobPoll, ServerJob, ServerJobContext};

use super::DhService;
use crate::DH_CHANNEL;
use crate::session::DhSession;
use crate::session::outgoing::tick_budget_bytes;

/// One player's encoded messages for this tick.
pub(crate) type PlayerSends = (Arc<Player>, Vec<Box<[u8]>>);

/// Polled once per tick: prunes sessions and sends each one's share of queued messages.
pub(crate) struct DhServiceJob {
    service: Arc<DhService>,
}

impl DhServiceJob {
    pub(crate) const fn new(service: Arc<DhService>) -> Self {
        Self { service }
    }
}

impl ServerJob for DhServiceJob {
    fn poll(&mut self, context: &mut ServerJobContext) -> JobPoll {
        if context.server().is_none() {
            return JobPoll::Finished;
        }
        self.service.push_due_updates(Instant::now());
        for (player, bodies) in take_sends(&self.service) {
            for body in bodies {
                if let Err(error) = player.send_custom_payload(DH_CHANNEL, body) {
                    log::warn!("Dropping oversized Distant Horizons message: {error}");
                }
            }
        }
        JobPoll::Pending
    }
}

/// Takes this tick's messages from a session, up to its bandwidth budget.
pub(crate) fn drain_session(session: &mut DhSession) -> Vec<Box<[u8]>> {
    let budget = session
        .merged
        .and_then(|merged| tick_budget_bytes(merged.player_bandwidth_limit));
    session.outgoing.drain_budget(budget)
}

/// Prunes finished sessions and takes every live player's messages for this tick, so they are
/// sent without holding the session lock.
pub(crate) fn take_sends(service: &DhService) -> Vec<PlayerSends> {
    service.sessions.prune();
    let mut sends = Vec::new();
    service.sessions.for_each(|_, session| {
        let Some(player) = session.player.upgrade() else {
            return;
        };
        let bodies = drain_session(session);
        if !bodies.is_empty() {
            sends.push((player, bodies));
        }
    });
    sends
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use uuid::Uuid;

    use super::{drain_session, take_sends};
    use crate::config::DhConfig;
    use crate::protocol::messages::{FullDataPayload, ServerMessage};
    use crate::protocol::session_config::SessionConfig;
    use crate::service::DhService;
    use crate::session::DhSession;
    use crate::session::outgoing::MAX_SPLIT_BYTES;

    const QUEUED_BYTES: usize = 100 * 1024;
    const BANDWIDTH_KBPS: i32 = 500;

    fn queued_session() -> DhSession {
        let mut session = DhSession::new(Weak::new());
        session.merged = Some(SessionConfig {
            player_bandwidth_limit: BANDWIDTH_KBPS,
            ..SessionConfig::from_config(&DhConfig::default())
        });
        session
            .outgoing
            .push_payload(
                0,
                &vec![0; QUEUED_BYTES],
                &ServerMessage::FullDataSourceResponse {
                    request_id: 1,
                    payload: Some(FullDataPayload { dto_buffer_id: 0 }),
                },
            )
            .unwrap_or_else(|error| panic!("{error}"));
        session
    }

    #[test]
    fn job_respects_bandwidth_budget() {
        let mut session = queued_session();

        let sent: usize = drain_session(&mut session)
            .iter()
            .map(|body| body.len())
            .sum();

        assert!(sent > 0);
        assert!(
            sent <= 25_001 + MAX_SPLIT_BYTES + 64,
            "sent {sent} bytes in one tick"
        );
        assert!(!session.outgoing.is_empty());
    }

    #[test]
    fn disconnect_mid_build_drops_output() {
        let service = DhService::new(DhConfig::default());
        service
            .sessions
            .insert(Uuid::from_u128(1), queued_session());

        let sends = take_sends(&service);

        assert!(sends.is_empty(), "a dropped player is sent nothing");
        assert!(
            service
                .sessions
                .with_session(Uuid::from_u128(1), |_| ())
                .is_none(),
            "and its session is pruned"
        );
    }
}
