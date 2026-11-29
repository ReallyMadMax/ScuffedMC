//! DH's unsigned LEB128 varints and zigzag encoding.

/// Payload bits per varint byte.
const VARINT_PAYLOAD_BITS: u32 = 7;
/// Set on every varint byte except the last.
const VARINT_CONTINUATION: u8 = 0x80;

/// Appends `value` as an unsigned LEB128 varint.
pub(crate) fn write_varint_u32(out: &mut Vec<u8>, mut value: u32) {
    while value >= u32::from(VARINT_CONTINUATION) {
        out.push((value as u8) | VARINT_CONTINUATION);
        value >>= VARINT_PAYLOAD_BITS;
    }
    out.push(value as u8);
}

/// Maps small-magnitude signed values to small unsigned ones (0, -1, 1, -2 → 0, 1, 2, 3).
pub(crate) const fn zigzag_i32(value: i32) -> u32 {
    ((value << 1) ^ (value >> (i32::BITS - 1))) as u32
}

#[cfg(test)]
mod tests {
    use super::{write_varint_u32, zigzag_i32};

    fn varint(value: u32) -> Vec<u8> {
        let mut out = Vec::new();
        write_varint_u32(&mut out, value);
        out
    }

    #[test]
    fn varint_matches_leb128() {
        assert_eq!(varint(0), [0]);
        assert_eq!(varint(127), [127]);
        assert_eq!(varint(300), [0xAC, 0x02]);
        assert_eq!(varint(u32::MAX), [0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    }

    #[test]
    fn zigzag_maps_signed_to_unsigned() {
        assert_eq!(zigzag_i32(0), 0);
        assert_eq!(zigzag_i32(-1), 1);
        assert_eq!(zigzag_i32(1), 2);
        assert_eq!(zigzag_i32(-5), 9);
        assert_eq!(zigzag_i32(i32::MIN), u32::MAX);
    }
}
