//! A player's queue of DH messages, drained at the session's bandwidth limit.
//!
//! Small control messages (configs, exceptions, "unchanged" responses) go out first every tick.
//! Data-source payloads are cut into splits at drain time so each tick sends no more than its
//! budget, as DH does; a payload's response follows its last split, and only then is the
//! request's rate-limit slot freed, so request volume cannot outrun the bandwidth limit.

use std::collections::VecDeque;

use crate::protocol::codec::DhEncodeError;
use crate::protocol::messages::ServerMessage;

/// Largest DTO piece per split message, as DH sends.
pub const MAX_SPLIT_BYTES: usize = 1_048_000;
/// Bytes a split message adds around its piece: header, buffer id, length, first flag.
pub const SPLIT_OVERHEAD_BYTES: usize = 2 + 2 + 4 + 4 + 1;
/// Ticks per second the queue is drained at.
const TICKS_PER_SECOND: usize = 20;
/// Bytes per kilobyte in DH's bandwidth setting.
const BYTES_PER_KB: usize = 1_000;

/// Bytes a session may send per tick for a KB/s limit, as DH computes it; `None` = unlimited.
#[must_use]
pub fn tick_budget_bytes(limit_kbps: i32) -> Option<usize> {
    let limit = usize::try_from(limit_kbps)
        .ok()
        .filter(|&limit| limit > 0)?;
    Some(limit * BYTES_PER_KB / TICKS_PER_SECOND + 1)
}

/// The rate limiter a queued response frees once it is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestSlot {
    /// A fetch request (no client timestamp).
    Fetch,
    /// A sync-on-load request.
    Sync,
}

/// A data source still being split.
#[derive(Debug)]
struct PendingPayload {
    buffer_id: i32,
    dto: Vec<u8>,
    /// DTO bytes already sent.
    sent: usize,
    /// Whether the first split went out.
    started: bool,
    /// The encoded response or update naming the buffer, sent after the last split.
    then: Box<[u8]>,
    slot: Option<RequestSlot>,
}

/// What one drain produced.
#[derive(Debug, Default)]
pub struct Drained {
    /// Encoded message bodies, in send order.
    pub bodies: Vec<Box<[u8]>>,
    /// Rate-limit slots whose responses were sent.
    pub released: Vec<RequestSlot>,
}

/// A player's DH messages waiting to be sent.
#[derive(Debug, Default)]
pub struct OutgoingQueue {
    control: VecDeque<Box<[u8]>>,
    payloads: VecDeque<PendingPayload>,
}

impl OutgoingQueue {
    /// Queues a control message; these go out before any payload bytes.
    ///
    /// # Errors
    /// Returns an error when the message cannot be encoded.
    pub fn push(&mut self, message: &ServerMessage) -> Result<(), DhEncodeError> {
        self.control.push_back(message.encode()?);
        Ok(())
    }

    /// Queues a DTO to be split, followed by `then` (which names `buffer_id`). `slot` is freed
    /// when `then` is sent.
    ///
    /// # Errors
    /// Returns an error when `then` cannot be encoded.
    pub fn push_payload(
        &mut self,
        buffer_id: i32,
        dto: Vec<u8>,
        then: &ServerMessage,
        slot: Option<RequestSlot>,
    ) -> Result<(), DhEncodeError> {
        self.payloads.push_back(PendingPayload {
            buffer_id,
            dto,
            sent: 0,
            started: false,
            then: then.encode()?,
            slot,
        });
        Ok(())
    }

    /// Takes this tick's messages: every control message, then payload splits sized to the
    /// remaining budget (`None` = unlimited). A split that cannot be encoded drops its payload
    /// with a warning and frees its slot.
    pub fn drain(&mut self, budget_bytes: Option<usize>) -> Drained {
        let mut drained = Drained::default();
        let mut sent = 0;
        while let Some(body) = self.control.pop_front() {
            sent += body.len();
            drained.bodies.push(body);
        }
        while let Some(payload) = self.payloads.front_mut() {
            let remaining_budget =
                budget_bytes.map(|budget| budget.saturating_sub(sent + SPLIT_OVERHEAD_BYTES));
            let left = payload.dto.len() - payload.sent;
            let piece = left
                .min(MAX_SPLIT_BYTES)
                .min(remaining_budget.unwrap_or(usize::MAX));
            if piece == 0 && left != 0 {
                // No budget left this tick for another piece.
                break;
            }
            let split = ServerMessage::FullDataSplit {
                buffer_id: payload.buffer_id,
                bytes: payload.dto[payload.sent..payload.sent + piece].into(),
                is_first: !payload.started,
            };
            match split.encode() {
                Ok(body) => {
                    sent += body.len();
                    drained.bodies.push(body);
                }
                Err(error) => {
                    log::warn!("Dropping unencodable Distant Horizons split: {error}");
                    if let Some(dropped) = self.payloads.pop_front() {
                        drained.released.extend(dropped.slot);
                    }
                    continue;
                }
            }
            payload.sent += piece;
            payload.started = true;
            if payload.sent < payload.dto.len() {
                continue;
            }
            let Some(finished) = self.payloads.pop_front() else {
                break;
            };
            sent += finished.then.len();
            drained.bodies.push(finished.then);
            drained.released.extend(finished.slot);
        }
        drained
    }

    /// DTO bytes still waiting to be split.
    #[must_use]
    pub fn queued_payload_bytes(&self) -> usize {
        self.payloads
            .iter()
            .map(|payload| payload.dto.len() - payload.sent)
            .sum()
    }

    /// Whether nothing is waiting.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.control.is_empty() && self.payloads.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_SPLIT_BYTES, OutgoingQueue, RequestSlot, SPLIT_OVERHEAD_BYTES, tick_budget_bytes,
    };
    use crate::protocol::messages::{FullDataPayload, ServerMessage};

    const BUFFER_ID: i32 = 7;
    const BUDGET: usize = 25_001;

    fn response() -> ServerMessage {
        ServerMessage::FullDataSourceResponse {
            request_id: 1,
            payload: Some(FullDataPayload {
                dto_buffer_id: BUFFER_ID,
            }),
        }
    }

    fn encoded(message: &ServerMessage) -> Box<[u8]> {
        message.encode().unwrap_or_else(|error| panic!("{error}"))
    }

    fn queued(dto_len: usize, slot: Option<RequestSlot>) -> OutgoingQueue {
        let mut queue = OutgoingQueue::default();
        queue
            .push_payload(BUFFER_ID, vec![0xAB; dto_len], &response(), slot)
            .unwrap_or_else(|error| panic!("payload should queue: {error}"));
        queue
    }

    /// `(is_first, piece length)` of an encoded split body.
    fn split_shape(body: &[u8]) -> (bool, usize) {
        const LENGTH_START: usize = 8;
        let mut length = [0; 4];
        length.copy_from_slice(&body[LENGTH_START..LENGTH_START + 4]);
        let length = usize::try_from(i32::from_be_bytes(length)).unwrap_or_default();
        (body[body.len() - 1] == 1, length)
    }

    #[test]
    fn drain_never_exceeds_budget_beyond_one_header() {
        let mut queue = queued(100 * 1024, None);
        let mut ticks = 0;
        let mut last = Vec::new();

        while !queue.is_empty() {
            let drained = queue.drain(Some(BUDGET));
            let sent: usize = drained.bodies.iter().map(|body| body.len()).sum();
            ticks += 1;
            last = drained.bodies;
            if !queue.is_empty() {
                assert!(
                    sent <= BUDGET + SPLIT_OVERHEAD_BYTES,
                    "tick {ticks} sent {sent}"
                );
            }
        }

        assert!(ticks >= 4, "100 KiB at 25 KB per tick takes several ticks");
        assert_eq!(
            last.last(),
            Some(&encoded(&response())),
            "the response comes last"
        );
    }

    #[test]
    fn unlimited_drain_uses_dh_sized_splits() {
        let mut queue = queued(2 * MAX_SPLIT_BYTES + 6, None);

        let bodies = queue.drain(None).bodies;

        assert_eq!(bodies.len(), 4);
        assert_eq!(split_shape(&bodies[0]), (true, MAX_SPLIT_BYTES));
        assert_eq!(split_shape(&bodies[1]), (false, MAX_SPLIT_BYTES));
        assert_eq!(split_shape(&bodies[2]), (false, 6));
        assert_eq!(bodies[3], encoded(&response()));
    }

    #[test]
    fn empty_payload_still_sends_one_split() {
        let mut queue = queued(0, None);

        let bodies = queue.drain(None).bodies;

        assert_eq!(bodies.len(), 2);
        assert_eq!(split_shape(&bodies[0]), (true, 0));
    }

    #[test]
    fn control_messages_go_before_payloads() {
        let mut queue = queued(10_000, None);
        let close = ServerMessage::CloseReason("bye".to_owned());
        queue.push(&close).unwrap_or_else(|error| panic!("{error}"));

        let bodies = queue.drain(Some(BUDGET)).bodies;

        assert_eq!(bodies[0], encoded(&close));
    }

    #[test]
    fn slot_is_released_only_when_response_is_sent() {
        let mut queue = queued(100 * 1024, Some(RequestSlot::Fetch));

        assert!(queue.drain(Some(BUDGET)).released.is_empty());
        assert_eq!(queue.drain(None).released, vec![RequestSlot::Fetch]);
    }

    #[test]
    fn queued_payload_bytes_counts_unsent_dto() {
        let mut queue = queued(100 * 1024, None);
        assert_eq!(queue.queued_payload_bytes(), 100 * 1024);

        queue.drain(Some(BUDGET));

        assert!(queue.queued_payload_bytes() < 100 * 1024);
    }

    #[test]
    fn tick_budget_matches_dh() {
        assert_eq!(tick_budget_bytes(500), Some(25_001));
        assert_eq!(tick_budget_bytes(0), None);
        assert_eq!(tick_budget_bytes(-3), None);
    }
}
