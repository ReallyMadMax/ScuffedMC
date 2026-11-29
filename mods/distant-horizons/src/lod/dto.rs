//! The data-source DTO a DH client reassembles from splits (data format 2, zstd frames).
//!
//! Layout: `i64` section position, `i32` checksum (unused, 0), eight `i32`-length blobs (data,
//! north, south, east, west, generation steps, world compression, mapping), then format byte,
//! compression byte, three booleans (apply to parent, apply to children, regenerate) and two
//! `i64` times. Each blob is compressed on its own.

use std::io;
use std::ops::Range;

use zstd::bulk;

use super::data_point::{DataPoint, SECTION_COLUMNS, SECTION_WIDTH, SectionColumns};
use super::mapping::IdMapping;
use super::section_pos::SectionPos;
use super::varint::{write_varint_u32, zigzag_i32};
use crate::protocol::codec::DhWriter;

/// Data format 2: per-area blobs of five varint passes.
const DATA_FORMAT_VERSION: u8 = 2;
/// DH compression mode 4: one zstd frame that carries its content size.
const COMPRESSION_ZSTD_FRAME: u8 = 4;
/// zstd level DH uses.
const ZSTD_LEVEL: i32 = 3;
/// The checksum field is not read by clients.
const UNUSED_CHECKSUM: i32 = 0;
/// World compression mode 0: merge same blocks (only a tag).
const WORLD_COMPRESSION_MERGE_SAME_BLOCKS: u8 = 0;
/// Flag set on a point id when the point carries light.
const HAS_LIGHT_FLAG: u32 = 0b10;
/// Flag set on a point id when its bottom does not follow the previous point.
const DISCONTINUOUS_FLAG: u32 = 0b01;
/// Bits the two flags occupy below the point id.
const POINT_FLAG_BITS: u32 = 2;

/// Columns covered by one points blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlobArea {
    /// The interior, x and z in `[1, 63)`.
    Main,
    /// The z = 0 edge, every x.
    North,
    /// The z = 63 edge, every x.
    South,
    /// The x = 63 edge, every z.
    East,
    /// The x = 0 edge, every z.
    West,
}

impl BlobArea {
    /// Blob order in the DTO.
    const DTO_ORDER: [Self; 5] = [Self::Main, Self::North, Self::South, Self::East, Self::West];

    /// The `(x, z)` ranges this area covers.
    const fn ranges(self) -> (Range<usize>, Range<usize>) {
        const LAST: usize = SECTION_WIDTH - 1;
        match self {
            Self::Main => (1..LAST, 1..LAST),
            Self::North => (0..SECTION_WIDTH, 0..1),
            Self::South => (0..SECTION_WIDTH, LAST..SECTION_WIDTH),
            Self::East => (LAST..SECTION_WIDTH, 0..SECTION_WIDTH),
            Self::West => (0..1, 0..SECTION_WIDTH),
        }
    }
}

/// Iterates an area's columns x-major, as DH writes them.
fn area_columns(columns: &SectionColumns, area: BlobArea) -> impl Iterator<Item = &[DataPoint]> {
    let (xs, zs) = area.ranges();
    xs.flat_map(move |x| zs.clone().map(move |z| columns.column(x, z)))
}

/// Encodes one area's points blob, uncompressed: point counts, flagged ids, heights,
/// discontinuous bottoms, then packed light.
pub(crate) fn encode_points_blob(columns: &SectionColumns, area: BlobArea) -> Vec<u8> {
    let mut out = Vec::new();
    for column in area_columns(columns, area) {
        write_varint_u32(&mut out, column.len() as u32);
    }

    let mut previous_bottom = 0_i32;
    for point in area_columns(columns, area).flatten() {
        let bottom = i32::from(point.bottom_y);
        let discontinuous = bottom != previous_bottom - i32::from(point.height);
        previous_bottom = bottom;
        let mut flagged = point.id << POINT_FLAG_BITS;
        if point.has_light() {
            flagged |= HAS_LIGHT_FLAG;
        }
        if discontinuous {
            flagged |= DISCONTINUOUS_FLAG;
        }
        write_varint_u32(&mut out, flagged);
    }

    for point in area_columns(columns, area).flatten() {
        write_varint_u32(&mut out, u32::from(point.height));
    }

    let mut previous_bottom = 0_i32;
    for point in area_columns(columns, area).flatten() {
        let bottom = i32::from(point.bottom_y);
        let expected = previous_bottom - i32::from(point.height);
        if bottom != expected {
            write_varint_u32(&mut out, zigzag_i32(bottom - expected));
        }
        previous_bottom = bottom;
    }

    for point in area_columns(columns, area).flatten() {
        if point.has_light() {
            out.push(point.packed_light());
        }
    }
    out
}

fn compress(bytes: &[u8]) -> io::Result<Vec<u8>> {
    bulk::compress(bytes, ZSTD_LEVEL)
}

/// Encodes a section's DTO.
///
/// # Errors
/// Returns an error when compression fails or a blob is too long for its length prefix.
pub fn encode_dto(
    pos: SectionPos,
    columns: &SectionColumns,
    mapping: &IdMapping,
    last_modified_ms: i64,
    created_ms: i64,
    apply_to_parent: bool,
) -> io::Result<Vec<u8>> {
    let mut blobs = Vec::with_capacity(8);
    for area in BlobArea::DTO_ORDER {
        blobs.push(compress(&encode_points_blob(columns, area))?);
    }
    blobs.push(compress(columns.gen_steps())?);
    blobs.push(compress(
        &[WORLD_COMPRESSION_MERGE_SAME_BLOCKS; SECTION_COLUMNS],
    )?);
    blobs.push(compress(&mapping.serialize()?)?);

    let mut writer = DhWriter::default();
    writer.write_i64(pos.encode());
    writer.write_i32(UNUSED_CHECKSUM);
    for blob in &blobs {
        writer.write_bytes(blob).map_err(io::Error::other)?;
    }
    writer.write_u8(DATA_FORMAT_VERSION);
    writer.write_u8(COMPRESSION_ZSTD_FRAME);
    writer.write_bool(apply_to_parent);
    writer.write_bool(false);
    writer.write_bool(false);
    writer.write_i64(last_modified_ms);
    writer.write_i64(created_ms);
    Ok(writer.into_bytes().into_vec())
}

#[cfg(test)]
mod tests {
    use steel_registry::{REGISTRY, RegistryExt as _, init_vanilla_registry, vanilla_blocks};
    use steel_utils::Identifier;
    use zstd::{bulk, zstd_safe};

    use super::{BlobArea, encode_dto, encode_points_blob};
    use crate::lod::SectionPos;
    use crate::lod::data_point::{DataPoint, GEN_STEP_LIGHT, SectionColumns};
    use crate::lod::mapping::IdMapping;
    use crate::protocol::codec::DhReader;

    /// Columns in the main blob: x, z ∈ [1, 63).
    const MAIN_BLOB_COLUMNS: usize = 62 * 62;
    const LAST_MODIFIED_MS: i64 = 1_111;
    const CREATED_MS: i64 = 2_222;
    const SECTION: SectionPos = SectionPos {
        detail: 6,
        x: -2,
        z: 7,
    };

    fn mapping_with_stone() -> IdMapping {
        init_vanilla_registry();
        let Some(plains) = REGISTRY
            .biomes
            .id_from_key(&Identifier::vanilla_static("plains"))
        else {
            panic!("plains should be registered");
        };
        let mut mapping = IdMapping::default();
        mapping
            .id_for(
                u16::try_from(plains).unwrap_or_else(|error| panic!("{error}")),
                vanilla_blocks::STONE.default_state(),
            )
            .unwrap_or_else(|error| panic!("{error}"));
        mapping
    }

    fn dto(columns: &SectionColumns, apply_to_parent: bool) -> Vec<u8> {
        encode_dto(
            SECTION,
            columns,
            &mapping_with_stone(),
            LAST_MODIFIED_MS,
            CREATED_MS,
            apply_to_parent,
        )
        .unwrap_or_else(|error| panic!("dto should encode: {error}"))
    }

    /// Reads the eight blobs of an encoded DTO, checking the framing around them.
    fn blobs(bytes: &[u8], apply_to_parent: bool) -> Vec<Vec<u8>> {
        let mut reader = DhReader::new(bytes);
        assert_eq!(reader.read_i64(), Ok(SECTION.encode()));
        assert_eq!(reader.read_i32(), Ok(0), "checksum is unused");
        let blobs = (0..8)
            .map(|_| {
                reader
                    .read_bytes()
                    .unwrap_or_else(|error| panic!("blob should be framed: {error}"))
                    .to_vec()
            })
            .collect();
        assert_eq!(reader.read_u8(), Ok(2), "data format version");
        assert_eq!(reader.read_u8(), Ok(4), "zstd single-frame compression");
        assert_eq!(reader.read_bool(), Ok(apply_to_parent));
        assert_eq!(reader.read_bool(), Ok(false), "apply to children");
        assert_eq!(reader.read_bool(), Ok(false), "regenerate");
        assert_eq!(reader.read_i64(), Ok(LAST_MODIFIED_MS));
        assert_eq!(reader.read_i64(), Ok(CREATED_MS));
        assert_eq!(reader.finish(), Ok(()));
        blobs
    }

    fn decompress(blob: &[u8]) -> Vec<u8> {
        let size = zstd_safe::get_frame_content_size(blob)
            .unwrap_or_else(|error| panic!("blob should be a zstd frame: {error:?}"))
            .unwrap_or_else(|| panic!("frame should carry its content size"));
        bulk::decompress(
            blob,
            usize::try_from(size).unwrap_or_else(|error| panic!("{error}")),
        )
        .unwrap_or_else(|error| panic!("blob should decompress: {error}"))
    }

    #[test]
    fn dto_blob_order_and_trailer() {
        let bytes = dto(&SectionColumns::default(), true);

        assert_eq!(blobs(&bytes, true).len(), 8);
    }

    #[test]
    fn zstd_blobs_carry_content_size() {
        let bytes = dto(&SectionColumns::default(), false);

        for blob in blobs(&bytes, false) {
            decompress(&blob);
        }
    }

    #[test]
    fn gen_steps_blob_is_4096_bytes_before_compression() {
        let mut columns = SectionColumns::default();
        columns.set_gen_step(0, 0, GEN_STEP_LIGHT);
        let bytes = dto(&columns, false);
        let blobs = blobs(&bytes, false);

        let gen_steps = decompress(&blobs[5]);
        assert_eq!(gen_steps.len(), 4_096);
        assert_eq!(gen_steps[0], GEN_STEP_LIGHT);
        assert_eq!(
            decompress(&blobs[6]),
            vec![0; 4_096],
            "world compression: merge same blocks"
        );
    }

    #[test]
    fn format2_main_blob_skips_border_columns() {
        let mut columns = SectionColumns::default();
        columns.column_mut(0, 5).push(DataPoint {
            id: 0,
            height: 4,
            bottom_y: 0,
            sky_light: 0,
            block_light: 0,
        });

        assert_eq!(
            encode_points_blob(&columns, BlobArea::Main),
            vec![0; MAIN_BLOB_COLUMNS]
        );
        let west = encode_points_blob(&columns, BlobArea::West);
        assert_eq!(
            west.len(),
            64 + 1 + 1 + 1,
            "64 counts, one id, one height, one bottom"
        );
        assert_eq!(west[5], 1);
    }

    #[test]
    fn format2_discontinuous_point_uses_zigzag_bottom() {
        let mut columns = SectionColumns::default();
        columns.column_mut(5, 5).extend([
            DataPoint {
                id: 0,
                height: 10,
                bottom_y: 50,
                sky_light: 15,
                block_light: 0,
            },
            DataPoint {
                id: 1,
                height: 5,
                bottom_y: 40,
                sky_light: 0,
                block_light: 0,
            },
            DataPoint {
                id: 2,
                height: 40,
                bottom_y: 0,
                sky_light: 0,
                block_light: 0,
            },
        ]);
        let column_index = (5 - 1) * 62 + (5 - 1);
        let mut expected = vec![0; MAIN_BLOB_COLUMNS];
        expected[column_index] = 3;
        // Pass 2: (id << 2) | has_light << 1 | discontinuous.
        expected.extend([0b11, (1 << 2) | 1, 2 << 2]);
        // Pass 3: heights.
        expected.extend([10, 5, 40]);
        // Pass 4: zigzag(bottom - (previous bottom - height)) for discontinuous points:
        // 50 - (0 - 10) = 60 -> 120; 40 - (50 - 5) = -5 -> 9.
        expected.extend([120, 9]);
        // Pass 5: (block light << 4) | sky light for lit points.
        expected.push(15);

        assert_eq!(encode_points_blob(&columns, BlobArea::Main), expected);
    }

    #[test]
    fn corner_columns_appear_in_two_neighbour_blobs() {
        let mut columns = SectionColumns::default();
        columns.column_mut(0, 0).push(DataPoint {
            id: 0,
            height: 1,
            bottom_y: 0,
            sky_light: 0,
            block_light: 0,
        });

        assert_eq!(encode_points_blob(&columns, BlobArea::North)[0], 1);
        assert_eq!(encode_points_blob(&columns, BlobArea::West)[0], 1);
        assert_eq!(encode_points_blob(&columns, BlobArea::South)[0], 0);
        assert_eq!(encode_points_blob(&columns, BlobArea::East)[0], 0);
    }
}
