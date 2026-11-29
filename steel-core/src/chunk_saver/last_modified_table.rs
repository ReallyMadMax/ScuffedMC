//! Per-region sidecar table of chunk last-modified times.
//!
//! Stored next to each `r.{x}.{z}.srg` as `r.{x}.{z}.lmt`, so the region format itself does not
//! change. An entry is written before its chunk data, so the table is never older than the data
//! on disk; a missing or unknown entry falls back to the region file's modification time.

use std::time::UNIX_EPOCH;

use super::format::CHUNKS_PER_REGION;
use crate::chunk::last_modified::UNKNOWN_LAST_MODIFIED_MS;

/// Magic bytes identifying a last-modified sidecar file.
pub const LAST_MODIFIED_MAGIC: [u8; 4] = *b"STLM";
/// Current sidecar layout version.
pub const LAST_MODIFIED_VERSION: u16 = 1;
/// Bytes before the first entry: magic, version, padding.
const LAST_MODIFIED_HEADER_SIZE: usize = 8;
/// Bytes per entry: Unix milliseconds as little-endian `u64`.
const LAST_MODIFIED_ENTRY_SIZE: usize = size_of::<u64>();
/// Total sidecar size in bytes.
pub const LAST_MODIFIED_TABLE_SIZE: usize =
    LAST_MODIFIED_HEADER_SIZE + CHUNKS_PER_REGION * LAST_MODIFIED_ENTRY_SIZE;

/// Last-modified times for every chunk slot of one region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastModifiedTable {
    entries: Box<[u64; CHUNKS_PER_REGION]>,
}

impl Default for LastModifiedTable {
    fn default() -> Self {
        Self {
            entries: Box::new([UNKNOWN_LAST_MODIFIED_MS; CHUNKS_PER_REGION]),
        }
    }
}

impl LastModifiedTable {
    /// Parses a sidecar file, returning `None` for a bad magic, version or length.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != LAST_MODIFIED_TABLE_SIZE || bytes[0..4] != LAST_MODIFIED_MAGIC {
            return None;
        }
        if u16::from_le_bytes([bytes[4], bytes[5]]) != LAST_MODIFIED_VERSION {
            return None;
        }
        let mut table = Self::default();
        for (entry, chunk) in table
            .entries
            .iter_mut()
            .zip(bytes[LAST_MODIFIED_HEADER_SIZE..].chunks_exact(LAST_MODIFIED_ENTRY_SIZE))
        {
            let mut raw = [0; LAST_MODIFIED_ENTRY_SIZE];
            raw.copy_from_slice(chunk);
            *entry = u64::from_le_bytes(raw);
        }
        Some(table)
    }

    /// Serializes the whole sidecar file.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(LAST_MODIFIED_TABLE_SIZE);
        bytes.extend_from_slice(&LAST_MODIFIED_MAGIC);
        bytes.extend_from_slice(&LAST_MODIFIED_VERSION.to_le_bytes());
        bytes.resize(LAST_MODIFIED_HEADER_SIZE, 0);
        for entry in self.entries.iter() {
            bytes.extend_from_slice(&entry.to_le_bytes());
        }
        bytes
    }

    /// Returns the entry for a chunk index, or `None` when it is unknown or out of range.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<u64> {
        self.entries
            .get(index)
            .copied()
            .filter(|&modified| modified != UNKNOWN_LAST_MODIFIED_MS)
    }

    /// Sets the entry for a chunk index; out-of-range indices are ignored.
    pub fn set(&mut self, index: usize, modified_ms: u64) {
        if let Some(entry) = self.entries.get_mut(index) {
            *entry = modified_ms;
        }
    }

    /// Byte offset of an entry inside the sidecar file.
    #[must_use]
    pub const fn entry_offset(index: usize) -> u64 {
        (LAST_MODIFIED_HEADER_SIZE + index * LAST_MODIFIED_ENTRY_SIZE) as u64
    }
}

/// Returns a chunk's effective last-modified time: its table entry, else the region file's
/// modification time, which is never earlier than the chunk's real save time.
#[must_use]
pub(crate) fn effective_last_modified(
    table: Option<&LastModifiedTable>,
    index: usize,
    region_mtime_ms: u64,
) -> u64 {
    table
        .and_then(|table| table.get(index))
        .unwrap_or(region_mtime_ms)
}

/// Converts file metadata's modification time to Unix milliseconds, or the unknown marker.
#[must_use]
pub(crate) fn modified_millis(metadata: &std::fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(UNKNOWN_LAST_MODIFIED_MS, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAST_INDEX: usize = CHUNKS_PER_REGION - 1;

    #[test]
    fn table_round_trips_entries() {
        let mut table = LastModifiedTable::default();
        table.set(0, 11);
        table.set(LAST_INDEX, 22);

        let Some(parsed) = LastModifiedTable::from_bytes(&table.to_bytes()) else {
            panic!("a serialized table should parse");
        };

        assert_eq!(parsed.get(0), Some(11));
        assert_eq!(parsed.get(LAST_INDEX), Some(22));
        assert_eq!(parsed.get(1), None);
    }

    #[test]
    fn table_rejects_bad_magic_and_truncation() {
        let mut bytes = LastModifiedTable::default().to_bytes();
        bytes[0] = b'X';
        assert_eq!(LastModifiedTable::from_bytes(&bytes), None);

        assert_eq!(LastModifiedTable::from_bytes(&[0; 100]), None);
    }

    #[test]
    fn effective_time_prefers_entry_over_region_mtime() {
        const REGION_MTIME_MS: u64 = 500;
        let mut table = LastModifiedTable::default();
        table.set(3, 40);

        assert_eq!(effective_last_modified(Some(&table), 3, REGION_MTIME_MS), 40);
        assert_eq!(
            effective_last_modified(Some(&table), 4, REGION_MTIME_MS),
            REGION_MTIME_MS
        );
        assert_eq!(effective_last_modified(None, 3, REGION_MTIME_MS), REGION_MTIME_MS);
    }
}
