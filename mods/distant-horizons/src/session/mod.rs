//! Per-player Distant Horizons session state.

pub mod limiter;
pub mod outgoing;

use std::sync::Weak;

use rustc_hash::{FxHashMap, FxHashSet};
use steel_core::player::Player;
use steel_core::player::connection::NetworkConnection as _;
use steel_utils::Identifier;
use steel_utils::locks::SyncMutex;
use uuid::Uuid;

use self::limiter::RequestLimiter;
use self::outgoing::{OutgoingQueue, RequestSlot, tick_budget_bytes};
use crate::protocol::session_config::SessionConfig;

/// One player's DH session.
pub struct DhSession {
    /// The player; sessions whose player is gone are pruned.
    pub player: Weak<Player>,
    /// Merged config, set once the client sent its own.
    pub merged: Option<SessionConfig>,
    /// Level keys issued to this client, mapped to their worlds.
    pub level_keys: FxHashMap<String, Identifier>,
    /// Caps fetch requests (no client timestamp).
    pub fetch_limiter: RequestLimiter,
    /// Caps sync-on-load requests (with a client timestamp).
    pub sync_limiter: RequestLimiter,
    /// Requests that passed their checks and have no reply queued yet.
    pub in_flight: FxHashSet<i32>,
    /// In-flight requests the client cancelled; always a subset of `in_flight`.
    pub cancelled: FxHashSet<i32>,
    /// Next split buffer id.
    pub next_buffer_id: i32,
    /// Messages waiting to be sent.
    pub outgoing: OutgoingQueue,
    /// Set when the DH session was closed; later messages are ignored.
    pub closed: bool,
}

impl DhSession {
    /// A new session for `player`, not ready until its config arrives.
    #[must_use]
    pub fn new(player: Weak<Player>) -> Self {
        Self {
            player,
            merged: None,
            level_keys: FxHashMap::default(),
            fetch_limiter: RequestLimiter::new(1),
            sync_limiter: RequestLimiter::new(1),
            in_flight: FxHashSet::default(),
            cancelled: FxHashSet::default(),
            next_buffer_id: 0,
            outgoing: OutgoingQueue::default(),
            closed: false,
        }
    }

    /// Whether requests may be served.
    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.merged.is_some() && !self.closed
    }

    /// Returns a fresh split buffer id.
    pub const fn take_buffer_id(&mut self) -> i32 {
        let id = self.next_buffer_id;
        self.next_buffer_id = self.next_buffer_id.wrapping_add(1);
        id
    }

    /// Takes this tick's messages within the session's bandwidth budget, freeing the rate-limit
    /// slots of responses that were sent.
    pub fn drain(&mut self) -> Vec<Box<[u8]>> {
        let budget = self
            .merged
            .and_then(|merged| tick_budget_bytes(merged.player_bandwidth_limit));
        let drained = self.outgoing.drain(budget);
        for slot in drained.released {
            self.release(slot);
        }
        drained.bodies
    }

    /// Frees a request's rate-limit slot.
    pub const fn release(&mut self, slot: RequestSlot) {
        match slot {
            RequestSlot::Fetch => self.fetch_limiter.release(),
            RequestSlot::Sync => self.sync_limiter.release(),
        }
    }

    /// Whether the session can be dropped: its player left, or it was closed and its last
    /// messages were sent.
    fn is_finished(&self) -> bool {
        self.player_gone() || (self.closed && self.outgoing.is_empty())
    }

    /// Whether the player is gone or disconnected.
    fn player_gone(&self) -> bool {
        self.player
            .upgrade()
            .is_none_or(|player| player.connection.closed())
    }
}

/// Every player's DH session.
#[derive(Default)]
pub struct DhSessions(SyncMutex<FxHashMap<Uuid, DhSession>>);

impl DhSessions {
    /// Adds or replaces a player's session.
    pub fn insert(&self, uuid: Uuid, session: DhSession) {
        self.0.lock().insert(uuid, session);
    }

    /// Runs `f` on a player's session, if any.
    pub fn with_session<R>(&self, uuid: Uuid, f: impl FnOnce(&mut DhSession) -> R) -> Option<R> {
        self.0.lock().get_mut(&uuid).map(f)
    }

    /// Runs `f` on a player's session, creating it with `create` first when missing.
    pub fn with_or_insert<R>(
        &self,
        uuid: Uuid,
        create: impl FnOnce() -> DhSession,
        f: impl FnOnce(&mut DhSession) -> R,
    ) -> R {
        f(self.0.lock().entry(uuid).or_insert_with(create))
    }

    /// Runs `f` on every session.
    pub fn for_each(&self, mut f: impl FnMut(Uuid, &mut DhSession)) {
        for (&uuid, session) in self.0.lock().iter_mut() {
            f(uuid, session);
        }
    }

    /// Whether any session is ready and wants real-time updates.
    pub fn any_real_time_ready(&self) -> bool {
        self.0.lock().values().any(|session| {
            session.is_ready()
                && session
                    .merged
                    .is_some_and(|merged| merged.real_time_updates_enabled)
        })
    }

    /// Removes a player's session.
    pub fn remove(&self, uuid: Uuid) -> Option<DhSession> {
        self.0.lock().remove(&uuid)
    }

    /// Removes sessions whose player is gone or disconnected, and closed sessions whose last
    /// messages were sent; returns how many.
    pub fn prune(&self) -> usize {
        let mut sessions = self.0.lock();
        let before = sessions.len();
        sessions.retain(|_, session| !session.is_finished());
        before - sessions.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use uuid::Uuid;

    use std::time::{Duration, Instant};

    use super::limiter::RequestLimiter;
    use super::outgoing::RequestSlot;
    use super::{DhSession, DhSessions};
    use crate::protocol::messages::ServerMessage;

    #[test]
    fn prune_removes_sessions_of_dropped_players() {
        let sessions = DhSessions::default();
        let uuid = Uuid::new_v4();
        sessions.insert(uuid, DhSession::new(Weak::new()));

        assert_eq!(sessions.prune(), 1);
        assert!(sessions.with_session(uuid, |_| ()).is_none());
    }

    #[test]
    fn buffer_ids_are_unique_and_wrap() {
        let mut session = DhSession::new(Weak::new());
        session.next_buffer_id = i32::MAX;

        assert_eq!(session.take_buffer_id(), i32::MAX);
        assert_eq!(session.take_buffer_id(), i32::MIN);
    }

    #[test]
    fn drain_releases_slots_of_sent_responses() {
        let mut session = DhSession::new(Weak::new());
        session.fetch_limiter = RequestLimiter::new(1);
        let start = Instant::now();
        assert!(session.fetch_limiter.try_acquire(start));
        session
            .outgoing
            .push_payload(
                0,
                vec![1, 2, 3],
                &ServerMessage::CloseReason(String::new()),
                Some(RequestSlot::Fetch),
            )
            .unwrap_or_else(|error| panic!("{error}"));

        assert_eq!(session.drain().len(), 2);
        assert!(
            session
                .fetch_limiter
                .try_acquire(start + Duration::from_millis(1_001))
        );
    }

    #[test]
    fn session_is_not_ready_before_config() {
        let session = DhSession::new(Weak::new());

        assert!(session.merged.is_none());
        assert!(!session.is_ready());
    }
}
