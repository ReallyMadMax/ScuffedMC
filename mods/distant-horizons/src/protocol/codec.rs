//! Big-endian primitives used by every DH message.
//!
//! Strings are a `u16` byte length followed by UTF-8; booleans are one byte, 0 or 1. Decoding is
//! strict: DH closes its session on leftover bytes, so the reader rejects them too.

use thiserror::Error;

/// A DH message could not be decoded.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum DhDecodeError {
    /// The body ended before a value was complete.
    #[error("message ended early")]
    UnexpectedEnd,
    /// Bytes remained after the last field.
    #[error("{0} bytes left over after the message")]
    LeftoverBytes(usize),
    /// A string was not UTF-8.
    #[error("string is not valid UTF-8")]
    InvalidUtf8,
    /// A boolean byte was neither 0 nor 1.
    #[error("invalid boolean byte {0}")]
    InvalidBool(u8),
    /// An enum value was out of range.
    #[error("invalid {field} value {value}")]
    InvalidEnum {
        /// Field name.
        field: &'static str,
        /// Received value.
        value: i64,
    },
    /// The header carried another protocol version.
    #[error("incompatible protocol version {0}")]
    IncompatibleVersion(i16),
    /// The header carried a message id this server does not accept.
    #[error("unknown message id {0}")]
    UnknownMessage(u16),
}

/// A DH message could not be encoded.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum DhEncodeError {
    /// A string's UTF-8 length does not fit the `u16` prefix.
    #[error("string of {0} bytes is too long for a DH message")]
    StringTooLong(usize),
    /// A byte array's length does not fit the `i32` prefix.
    #[error("byte array of {0} bytes is too long for a DH message")]
    BytesTooLong(usize),
}

/// Reads big-endian primitives from a message body.
pub struct DhReader<'a> {
    remaining: &'a [u8],
}

impl<'a> DhReader<'a> {
    /// Reads from `bytes`.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    const fn take<const N: usize>(&mut self) -> Result<[u8; N], DhDecodeError> {
        let Some((head, rest)) = self.remaining.split_first_chunk::<N>() else {
            return Err(DhDecodeError::UnexpectedEnd);
        };
        self.remaining = rest;
        Ok(*head)
    }

    /// Reads one byte.
    pub fn read_u8(&mut self) -> Result<u8, DhDecodeError> {
        self.take::<1>().map(|[byte]| byte)
    }

    /// Reads a boolean byte (0 or 1).
    pub fn read_bool(&mut self) -> Result<bool, DhDecodeError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(DhDecodeError::InvalidBool(other)),
        }
    }

    /// Reads a big-endian `i16`.
    pub fn read_i16(&mut self) -> Result<i16, DhDecodeError> {
        self.take().map(i16::from_be_bytes)
    }

    /// Reads a big-endian `u16`.
    pub fn read_u16(&mut self) -> Result<u16, DhDecodeError> {
        self.take().map(u16::from_be_bytes)
    }

    /// Reads a big-endian `i32`.
    pub fn read_i32(&mut self) -> Result<i32, DhDecodeError> {
        self.take().map(i32::from_be_bytes)
    }

    /// Reads a big-endian `i64`.
    pub fn read_i64(&mut self) -> Result<i64, DhDecodeError> {
        self.take().map(i64::from_be_bytes)
    }

    /// Reads a `u16`-length-prefixed UTF-8 string.
    pub fn read_string(&mut self) -> Result<String, DhDecodeError> {
        let length = usize::from(self.read_u16()?);
        let Some((bytes, rest)) = self.remaining.split_at_checked(length) else {
            return Err(DhDecodeError::UnexpectedEnd);
        };
        self.remaining = rest;
        String::from_utf8(bytes.to_vec()).map_err(|_| DhDecodeError::InvalidUtf8)
    }

    /// Reads an `i32`-length-prefixed byte array.
    pub fn read_bytes(&mut self) -> Result<&'a [u8], DhDecodeError> {
        let length = usize::try_from(self.read_i32()?).map_err(|_| DhDecodeError::UnexpectedEnd)?;
        let Some((bytes, rest)) = self.remaining.split_at_checked(length) else {
            return Err(DhDecodeError::UnexpectedEnd);
        };
        self.remaining = rest;
        Ok(bytes)
    }

    /// Succeeds only when every byte was consumed.
    pub const fn finish(self) -> Result<(), DhDecodeError> {
        if self.remaining.is_empty() {
            Ok(())
        } else {
            Err(DhDecodeError::LeftoverBytes(self.remaining.len()))
        }
    }
}

/// Writes big-endian primitives into a message body.
#[derive(Default)]
pub struct DhWriter(Vec<u8>);

impl DhWriter {
    /// Writes one byte.
    pub fn write_u8(&mut self, value: u8) {
        self.0.push(value);
    }

    /// Writes a boolean byte.
    pub fn write_bool(&mut self, value: bool) {
        self.write_u8(u8::from(value));
    }

    /// Writes a big-endian `i16`.
    pub fn write_i16(&mut self, value: i16) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `u16`.
    pub fn write_u16(&mut self, value: u16) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `i32`.
    pub fn write_i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `i64`.
    pub fn write_i64(&mut self, value: i64) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a `u16`-length-prefixed UTF-8 string.
    pub fn write_string(&mut self, value: &str) -> Result<(), DhEncodeError> {
        let length =
            u16::try_from(value.len()).map_err(|_| DhEncodeError::StringTooLong(value.len()))?;
        self.write_u16(length);
        self.0.extend_from_slice(value.as_bytes());
        Ok(())
    }

    /// Writes an `i32`-length-prefixed byte array.
    pub fn write_bytes(&mut self, value: &[u8]) -> Result<(), DhEncodeError> {
        let length =
            i32::try_from(value.len()).map_err(|_| DhEncodeError::BytesTooLong(value.len()))?;
        self.write_i32(length);
        self.0.extend_from_slice(value);
        Ok(())
    }

    /// Returns the encoded body.
    #[must_use]
    pub fn into_bytes(self) -> Box<[u8]> {
        self.0.into_boxed_slice()
    }
}

#[cfg(test)]
mod tests {
    use super::{DhDecodeError, DhReader, DhWriter};

    #[test]
    fn string_is_u16_length_prefixed_utf8() {
        let mut writer = DhWriter::default();
        writer
            .write_string("ab")
            .unwrap_or_else(|error| panic!("short string should encode: {error}"));

        assert_eq!(&*writer.into_bytes(), &[0x00, 0x02, b'a', b'b']);
    }

    #[test]
    fn integers_are_big_endian() {
        let mut writer = DhWriter::default();
        writer.write_i32(1);
        writer.write_i16(-2);

        assert_eq!(&*writer.into_bytes(), &[0, 0, 0, 1, 0xFF, 0xFE]);
    }

    #[test]
    fn round_trips_every_primitive() {
        let mut writer = DhWriter::default();
        writer.write_u8(7);
        writer.write_bool(true);
        writer.write_i16(-3);
        writer.write_u16(65_000);
        writer.write_i32(-70_000);
        writer.write_i64(i64::MIN);
        writer
            .write_string("héllo")
            .unwrap_or_else(|error| panic!("string should encode: {error}"));
        let bytes = writer.into_bytes();

        let mut reader = DhReader::new(&bytes);
        assert_eq!(reader.read_u8(), Ok(7));
        assert_eq!(reader.read_bool(), Ok(true));
        assert_eq!(reader.read_i16(), Ok(-3));
        assert_eq!(reader.read_u16(), Ok(65_000));
        assert_eq!(reader.read_i32(), Ok(-70_000));
        assert_eq!(reader.read_i64(), Ok(i64::MIN));
        assert_eq!(reader.read_string().as_deref(), Ok("héllo"));
        assert_eq!(reader.finish(), Ok(()));
    }

    #[test]
    fn finish_rejects_leftover_bytes() {
        let bytes = [1, 2];
        let mut reader = DhReader::new(&bytes);
        assert_eq!(reader.read_u8(), Ok(1));

        assert_eq!(reader.finish(), Err(DhDecodeError::LeftoverBytes(1)));
    }

    #[test]
    fn truncated_input_is_unexpected_end() {
        let bytes = [0, 0, 0];

        assert_eq!(
            DhReader::new(&bytes).read_i64(),
            Err(DhDecodeError::UnexpectedEnd)
        );
    }

    #[test]
    fn bool_rejects_values_above_one() {
        assert_eq!(
            DhReader::new(&[2]).read_bool(),
            Err(DhDecodeError::InvalidBool(2))
        );
    }

    #[test]
    fn string_rejects_invalid_utf8() {
        assert_eq!(
            DhReader::new(&[0x00, 0x01, 0xFF]).read_string(),
            Err(DhDecodeError::InvalidUtf8)
        );
    }

    #[test]
    fn string_over_u16_length_is_an_encode_error() {
        let long = "a".repeat(usize::from(u16::MAX) + 1);

        assert!(DhWriter::default().write_string(&long).is_err());
    }
}
