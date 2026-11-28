//! Body codec for the vanilla `minecraft:brand` custom payload.

use std::io::{self, Cursor};

use steel_utils::{
    Identifier,
    codec::VarInt,
    serial::{PrefixedRead as _, PrefixedWrite as _},
};

/// Channel on which client and server exchange their brand names.
pub const BRAND_CHANNEL: Identifier = Identifier::vanilla_static("brand");

/// Decodes a brand body: one UTF string with nothing after it.
///
/// # Errors
/// Returns an error when the string is malformed or followed by extra bytes, which vanilla's
/// `BrandPayload` codec also rejects.
pub fn decode_brand(body: &[u8]) -> io::Result<String> {
    let mut cursor = Cursor::new(body);
    let brand = String::read_prefixed::<VarInt>(&mut cursor)?;
    if cursor.position() != body.len() as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "brand payload has trailing bytes",
        ));
    }
    Ok(brand)
}

/// Encodes a brand body the way vanilla's `BrandPayload` writes it.
///
/// # Errors
/// Returns an error when the brand is longer than a protocol string allows.
pub fn encode_brand(brand: &str) -> io::Result<Box<[u8]>> {
    let mut body = Vec::with_capacity(VarInt::written_size(brand.len() as i32) + brand.len());
    brand.write_prefixed::<VarInt>(&mut body)?;
    Ok(body.into_boxed_slice())
}

#[cfg(test)]
mod tests {
    use super::decode_brand;

    #[test]
    fn decodes_vanilla_brand() {
        let body = [6, b'f', b'a', b'b', b'r', b'i', b'c'];

        let brand = decode_brand(&body)
            .unwrap_or_else(|error| panic!("well-formed brand should decode: {error}"));

        assert_eq!(brand, "fabric");
    }

    #[test]
    fn rejects_brand_with_trailing_bytes() {
        let body = [6, b'f', b'a', b'b', b'r', b'i', b'c', 0];

        assert!(decode_brand(&body).is_err());
    }

    #[test]
    fn rejects_brand_with_invalid_utf8() {
        let body = [1, 0xff];

        assert!(decode_brand(&body).is_err());
    }
}
