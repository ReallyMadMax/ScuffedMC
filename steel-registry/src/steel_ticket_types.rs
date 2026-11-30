//! Steel-owned ticket types used by server internals.

use steel_utils::Identifier;

use crate::ticket_type::{TicketType, TicketTypeFlags, TicketTypeRegistry};

/// Keeps a requested chunk loading for the lifetime of its request lease.
pub static CHUNK_REQUEST: TicketType = TicketType::new(
    Identifier::new_static("steel", "chunk_request"),
    TicketType::NO_TIMEOUT,
    TicketTypeFlags::LOADING,
);

/// Ticks a held map's scan takes to come back to a column: vanilla `MapItem.update`
/// scans the columns matching `step & 15`, and the step advances once per tick.
pub const MAP_UPDATE_TIMEOUT: i64 = 16;

/// Loads a chunk a held map's scan found unloaded, until the scan comes back to it.
///
/// Vanilla loads the chunk synchronously under the 1-tick `unknown` ticket. Steel loads it
/// asynchronously, so this ticket does not count down while the chunk loads (it lacks
/// `CAN_EXPIRE_IF_UNLOADED`) and then lasts one full scan.
pub static MAP_UPDATE: TicketType = TicketType::new(
    Identifier::new_static("steel", "map_update"),
    MAP_UPDATE_TIMEOUT,
    TicketTypeFlags::LOADING,
);

pub fn register_steel_ticket_types(registry: &mut TicketTypeRegistry) {
    registry.register(&CHUNK_REQUEST);
    registry.register(&MAP_UPDATE);
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_REQUEST, MAP_UPDATE};
    use crate::vanilla_ticket_types::UNKNOWN;
    use crate::{Registry, RegistryExt};

    #[test]
    fn steel_ticket_types_are_registered_after_vanilla_types() {
        let registry = Registry::new_vanilla();

        assert_eq!(registry.ticket_types.len(), 11);
        assert_eq!(registry.ticket_types.by_id(8), Some(&UNKNOWN));
        assert_eq!(registry.ticket_types.by_id(9), Some(&CHUNK_REQUEST));
        assert_eq!(registry.ticket_types.by_id(10), Some(&MAP_UPDATE));
        assert!(CHUNK_REQUEST.does_load());
        assert!(!CHUNK_REQUEST.has_timeout());
    }
}
