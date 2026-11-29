//! A player's queue of encoded DH messages, drained at the session's bandwidth limit.

use std::collections::VecDeque;

use crate::protocol::codec::DhEncodeError;
use crate::protocol::messages::ServerMessage;

/// Bytes of DTO per split message (DH accepts up to 1,048,000).
pub const MAX_SPLIT_BYTES: usize = 32 * 1024;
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

/// Encoded DH message bodies waiting to be sent, in order.
#[derive(Debug, Default)]
pub struct OutgoingQueue {
    pending: VecDeque<Box<[u8]>>,
}

impl OutgoingQueue {
    /// Queues one message.
    ///
    /// # Errors
    /// Returns an error when the message cannot be encoded.
    pub fn push(&mut self, message: &ServerMessage) -> Result<(), DhEncodeError> {
        self.pending.push_back(message.encode()?);
        Ok(())
    }

    /// Queues a DTO as split messages (at least one, the first flagged), then `then`, which
    /// names `buffer_id`.
    ///
    /// # Errors
    /// Returns an error when a message cannot be encoded.
    pub fn push_payload(
        &mut self,
        buffer_id: i32,
        dto: &[u8],
        then: &ServerMessage,
    ) -> Result<(), DhEncodeError> {
        let mut pieces = dto.chunks(MAX_SPLIT_BYTES).peekable();
        if pieces.peek().is_none() {
            self.push(&ServerMessage::FullDataSplit {
                buffer_id,
                bytes: Box::new([]),
                is_first: true,
            })?;
        }
        for (index, piece) in pieces.enumerate() {
            self.push(&ServerMessage::FullDataSplit {
                buffer_id,
                bytes: piece.into(),
                is_first: index == 0,
            })?;
        }
        self.push(then)
    }

    /// Takes messages until `budget_bytes` is reached (the last one may cross it); `None` takes
    /// everything.
    pub fn drain_budget(&mut self, budget_bytes: Option<usize>) -> Vec<Box<[u8]>> {
        let mut sent = 0;
        let mut bodies = Vec::new();
        while budget_bytes.is_none_or(|budget| sent < budget) {
            let Some(body) = self.pending.pop_front() else {
                break;
            };
            sent += body.len();
            bodies.push(body);
        }
        bodies
    }

    /// Whether nothing is waiting.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_SPLIT_BYTES, OutgoingQueue, tick_budget_bytes};
    use crate::protocol::messages::{FullDataPayload, ServerMessage};

    const BUFFER_ID: i32 = 7;

    fn response() -> ServerMessage {
        ServerMessage::FullDataSourceResponse {
            request_id: 1,
            payload: Some(FullDataPayload {
                dto_buffer_id: BUFFER_ID,
            }),
        }
    }

    fn queued(dto_len: usize) -> OutgoingQueue {
        let mut queue = OutgoingQueue::default();
        queue
            .push_payload(BUFFER_ID, &vec![0xAB; dto_len], &response())
            .unwrap_or_else(|error| panic!("payload should queue: {error}"));
        queue
    }

    /// `(is_first, piece length)` of a queued split body.
    fn split_shape(body: &[u8]) -> (bool, usize) {
        const HEADER: usize = 4;
        const BUFFER_ID_BYTES: usize = 4;
        const LENGTH_BYTES: usize = 4;
        let length_start = HEADER + BUFFER_ID_BYTES;
        let mut length = [0; LENGTH_BYTES];
        length.copy_from_slice(&body[length_start..length_start + LENGTH_BYTES]);
        let length = usize::try_from(i32::from_be_bytes(length)).unwrap_or_default();
        (body[body.len() - 1] == 1, length)
    }

    #[test]
    fn payload_splits_first_flag_and_order() {
        let total = 2 * MAX_SPLIT_BYTES + 6 * 1024;
        let mut queue = queued(total);

        let bodies = queue.drain_budget(None);

        assert_eq!(bodies.len(), 4);
        assert_eq!(split_shape(&bodies[0]), (true, MAX_SPLIT_BYTES));
        assert_eq!(split_shape(&bodies[1]), (false, MAX_SPLIT_BYTES));
        assert_eq!(split_shape(&bodies[2]), (false, 6 * 1024));
        let expected_response = response()
            .encode()
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            bodies[3], expected_response,
            "the response follows its splits"
        );
        assert!(queue.is_empty());
    }

    #[test]
    fn empty_payload_still_sends_one_split() {
        let mut queue = queued(0);

        let bodies = queue.drain_budget(None);

        assert_eq!(bodies.len(), 2);
        assert_eq!(split_shape(&bodies[0]), (true, 0));
    }

    #[test]
    fn budget_drain_stops_after_budget() {
        let mut queue = queued(3 * MAX_SPLIT_BYTES);

        // An encoded split is its piece plus 13 bytes of header and framing.
        let first = queue.drain_budget(Some(MAX_SPLIT_BYTES + 32));

        assert_eq!(first.len(), 2, "may exceed the budget by one message");
        assert!(!queue.is_empty());
        assert_eq!(queue.drain_budget(None).len(), 2);
    }

    #[test]
    fn tick_budget_matches_dh() {
        assert_eq!(tick_budget_bytes(500), Some(25_001));
        assert_eq!(tick_budget_bytes(0), None);
        assert_eq!(tick_budget_bytes(-3), None);
    }
}
