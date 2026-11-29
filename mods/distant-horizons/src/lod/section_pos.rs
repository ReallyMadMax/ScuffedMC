//! DH section positions: a detail level plus x/z, packed into one `i64`.
//!
//! Layout: detail in bits 0–7, x in bits 8–35 and z in bits 36–63, each coordinate a signed
//! 28-bit value. Detail 6 is a 64×64-block (4×4-chunk) section with one column per block.

use std::array;

use steel_utils::ChunkPos;

/// Mask of the detail-level field.
const DETAIL_MASK: i64 = 0xFF;
/// Bits per packed coordinate.
const COORDINATE_BITS: u32 = 28;
/// Mask of one packed coordinate.
const COORDINATE_MASK: i64 = (1 << COORDINATE_BITS) - 1;
/// Bit offset of the x coordinate.
const X_SHIFT: u32 = 8;
/// Bit offset of the z coordinate.
const Z_SHIFT: u32 = X_SHIFT + COORDINATE_BITS;
/// Chunks along one side of a detail-6 section.
pub const CHUNKS_PER_SECTION_SIDE: i32 = 4;
/// Chunks in a detail-6 section.
pub const CHUNKS_PER_SECTION: usize = (CHUNKS_PER_SECTION_SIDE * CHUNKS_PER_SECTION_SIDE) as usize;

/// A DH section position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SectionPos {
    /// Detail level; 6 means one column per block.
    pub detail: u8,
    /// Section x.
    pub x: i32,
    /// Section z.
    pub z: i32,
}

impl SectionPos {
    /// The only detail level this server serves: 64×64 blocks, one column per block.
    pub const BLOCK_DETAIL_LEVEL: u8 = 6;

    /// Packs this position into DH's `i64` form.
    #[must_use]
    pub const fn encode(self) -> i64 {
        (self.detail as i64 & DETAIL_MASK)
            | ((self.x as i64 & COORDINATE_MASK) << X_SHIFT)
            | ((self.z as i64 & COORDINATE_MASK) << Z_SHIFT)
    }

    /// Unpacks DH's `i64` form.
    #[must_use]
    pub const fn decode(packed: i64) -> Self {
        Self {
            detail: (packed & DETAIL_MASK) as u8,
            x: Self::sign_extend((packed >> X_SHIFT) & COORDINATE_MASK),
            z: Self::sign_extend((packed >> Z_SHIFT) & COORDINATE_MASK),
        }
    }

    const fn sign_extend(coordinate: i64) -> i32 {
        const UNUSED_BITS: u32 = i64::BITS - COORDINATE_BITS;
        ((coordinate << UNUSED_BITS) >> UNUSED_BITS) as i32
    }

    /// The detail-6 section containing `chunk`.
    #[must_use]
    pub const fn from_chunk(chunk: ChunkPos) -> Self {
        Self {
            detail: Self::BLOCK_DETAIL_LEVEL,
            x: chunk.0.x.div_euclid(CHUNKS_PER_SECTION_SIDE),
            z: chunk.0.y.div_euclid(CHUNKS_PER_SECTION_SIDE),
        }
    }

    /// The 16 chunks of this detail-6 section, x-major (`index = rel_x * 4 + rel_z`).
    #[must_use]
    pub fn chunk_positions(self) -> [ChunkPos; CHUNKS_PER_SECTION] {
        let base_x = self.x * CHUNKS_PER_SECTION_SIDE;
        let base_z = self.z * CHUNKS_PER_SECTION_SIDE;
        array::from_fn(|index| {
            let rel_x = index as i32 / CHUNKS_PER_SECTION_SIDE;
            let rel_z = index as i32 % CHUNKS_PER_SECTION_SIDE;
            ChunkPos::new(base_x + rel_x, base_z + rel_z)
        })
    }

    /// Whether `chunk` lies in this detail-6 section.
    #[must_use]
    pub const fn contains_chunk(self, chunk: ChunkPos) -> bool {
        let section = Self::from_chunk(chunk);
        self.detail == Self::BLOCK_DETAIL_LEVEL && section.x == self.x && section.z == self.z
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::ChunkPos;

    use super::SectionPos;

    #[test]
    fn section_pos_packs_negative_coordinates() {
        let pos = SectionPos {
            detail: 6,
            x: -1,
            z: -2,
        };
        // 28-bit two's complement: x = -1 -> 0x0FFF_FFFF, z = -2 -> 0x0FFF_FFFE.
        let expected = 6_i64 | (0x0FFF_FFFF_i64 << 8) | (0x0FFF_FFFE_i64 << 36);

        assert_eq!(pos.encode(), expected);
        assert_eq!(SectionPos::decode(expected), pos);
    }

    #[test]
    fn section_round_trips_extreme_coordinates() {
        let pos = SectionPos {
            detail: 14,
            x: (1 << 27) - 1,
            z: -(1 << 27),
        };

        assert_eq!(SectionPos::decode(pos.encode()), pos);
    }

    #[test]
    fn section_from_negative_chunk_floors() {
        let section = SectionPos::from_chunk(ChunkPos::new(-1, -5));

        assert_eq!(
            section,
            SectionPos {
                detail: SectionPos::BLOCK_DETAIL_LEVEL,
                x: -1,
                z: -2,
            }
        );
    }

    #[test]
    fn chunk_positions_cover_the_four_by_four_square() {
        let section = SectionPos::from_chunk(ChunkPos::new(-1, 0));
        let chunks = section.chunk_positions();

        assert_eq!(chunks[0], ChunkPos::new(-4, 0));
        assert_eq!(chunks[15], ChunkPos::new(-1, 3));
        assert!(chunks.iter().all(|&chunk| section.contains_chunk(chunk)));
        assert!(!section.contains_chunk(ChunkPos::new(0, 0)));
    }
}
