//! Reading vanilla saved-data files.

use std::io::{Cursor, Read as _};

use flate2::read::MultiGzDecoder;
use simdnbt::owned::{self, Nbt, NbtCompound};
use steel_utils::nbt::normalize_nbt_compound;

use crate::java::JavaNumber;

/// First two bytes of a gzip stream, which vanilla `SavedDataStorage.isGzip` checks.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
/// `SavedDataStorage.readTagFromDisk`'s default for files saved before data versions:
/// the data version of Minecraft 1.12.2.
pub(crate) const DEFAULT_DATA_VERSION: i32 = 1343;
/// Root field holding the version a file was saved with.
const DATA_VERSION_FIELD: &str = "DataVersion";

/// Reads a saved-data file the way vanilla `SavedDataStorage.readTagFromDisk` does:
/// gzipped or plain NBT whose root is a named compound.
///
/// Duplicate compound keys keep their last value, as vanilla's `CompoundTag` map does.
pub(crate) fn read_saved_data(bytes: &[u8]) -> Result<NbtCompound, String> {
    let decompressed;
    let nbt = if bytes.starts_with(&GZIP_MAGIC) {
        let mut buffer = Vec::new();
        MultiGzDecoder::new(bytes)
            .read_to_end(&mut buffer)
            .map_err(|error| format!("not a valid gzip stream: {error}"))?;
        decompressed = buffer;
        decompressed.as_slice()
    } else {
        bytes
    };
    match owned::read(&mut Cursor::new(nbt)) {
        Ok(Nbt::Some(root)) => normalize_nbt_compound(root.as_compound()).ok_or_else(|| {
            "contains a string that is malformed modified UTF-8 or an unpaired surrogate, \
             which Steel cannot represent"
                .to_owned()
        }),
        Ok(Nbt::None) => Err("not a valid NBT file: the root tag is empty".to_owned()),
        Err(error) => Err(format!("not a valid NBT file: {error}")),
    }
}

/// Vanilla `NbtUtils.getDataVersion(tag, 1343)`: a non-numeric version counts as missing.
pub(crate) fn data_version(root: &NbtCompound) -> i32 {
    root.get(DATA_VERSION_FIELD)
        .and_then(JavaNumber::from_tag)
        .map_or(DEFAULT_DATA_VERSION, JavaNumber::int_value)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use flate2::Compression;
    use flate2::write::GzEncoder;
    use simdnbt::owned::{BaseNbt, Nbt, NbtCompound, NbtTag};

    use super::{DEFAULT_DATA_VERSION, data_version, read_saved_data};

    fn plain_file(root: NbtCompound) -> Vec<u8> {
        let mut bytes = Vec::new();
        Nbt::Some(BaseNbt::new("", root)).write(&mut bytes);
        bytes
    }

    #[test]
    fn gzipped_and_plain_files_read_alike() {
        let root = NbtCompound::from_values(vec![("DataVersion".into(), NbtTag::Int(2586))]);
        let plain = plain_file(root.clone());
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&plain).expect("gzip in memory");
        let gzipped = encoder.finish().expect("gzip in memory");

        assert_eq!(read_saved_data(&plain), Ok(root.clone()));
        assert_eq!(read_saved_data(&gzipped), Ok(root));
    }

    #[test]
    fn duplicate_keys_keep_the_last_value() {
        let root = NbtCompound::from_values(vec![
            ("map".into(), NbtTag::Int(1)),
            ("map".into(), NbtTag::Int(2)),
        ]);
        let read = read_saved_data(&plain_file(root)).expect("plain file reads");
        assert_eq!(read.len(), 1);
        assert_eq!(read.get("map"), Some(&NbtTag::Int(2)));
    }

    #[test]
    fn garbage_is_reported_instead_of_read() {
        assert!(read_saved_data(b"definitely not nbt").is_err());
        assert!(read_saved_data(&[0x1f, 0x8b, 0, 0]).is_err());
        assert!(read_saved_data(&[]).is_err());
    }

    #[test]
    fn a_missing_or_non_numeric_version_counts_as_1_12_2() {
        let with = |tag| NbtCompound::from_values(vec![("DataVersion".into(), tag)]);
        assert_eq!(data_version(&NbtCompound::new()), DEFAULT_DATA_VERSION);
        assert_eq!(
            data_version(&with(NbtTag::String("x".into()))),
            DEFAULT_DATA_VERSION
        );
        assert_eq!(data_version(&with(NbtTag::Short(1631))), 1631);
    }
}
