//! Java numeric semantics that vanilla codecs and datafixers rely on.

use simdnbt::owned::NbtTag;

/// A numeric tag, boxed the way vanilla `NbtOps.getNumberValue` hands it to codecs.
///
/// Codecs then narrow it with `Number.intValue()` or `byteValue()`, which wrap
/// integers and truncate floating-point values toward zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum JavaNumber {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

impl JavaNumber {
    /// The number held by a numeric tag, or `None` for any other tag.
    pub(crate) const fn from_tag(tag: &NbtTag) -> Option<Self> {
        Some(match *tag {
            NbtTag::Byte(value) => Self::Byte(value),
            NbtTag::Short(value) => Self::Short(value),
            NbtTag::Int(value) => Self::Int(value),
            NbtTag::Long(value) => Self::Long(value),
            NbtTag::Float(value) => Self::Float(value),
            NbtTag::Double(value) => Self::Double(value),
            _ => return None,
        })
    }

    /// Java `Number.intValue()`.
    pub(crate) fn int_value(self) -> i32 {
        match self {
            Self::Byte(value) => i32::from(value),
            Self::Short(value) => i32::from(value),
            Self::Int(value) => value,
            Self::Long(value) => value as i32,
            Self::Float(value) => value as i32,
            Self::Double(value) => value as i32,
        }
    }

    /// Java `Number.byteValue()`; floating-point values narrow through `int` first.
    pub(crate) const fn byte_value(self) -> i8 {
        match self {
            Self::Byte(value) => value,
            Self::Short(value) => value as i8,
            Self::Int(value) => value as i8,
            Self::Long(value) => value as i8,
            Self::Float(value) => (value as i32) as i8,
            Self::Double(value) => (value as i32) as i8,
        }
    }

    /// Java `Number.doubleValue()`.
    pub(crate) fn double_value(self) -> f64 {
        match self {
            Self::Byte(value) => f64::from(value),
            Self::Short(value) => f64::from(value),
            Self::Int(value) => f64::from(value),
            Self::Long(value) => value as f64,
            Self::Float(value) => f64::from(value),
            Self::Double(value) => value,
        }
    }
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::JavaNumber;

    #[test]
    fn narrowing_wraps_integers_and_truncates_floats_like_java() {
        let int = |tag| JavaNumber::from_tag(&tag).map(JavaNumber::int_value);
        assert_eq!(
            int(NbtTag::Long(i64::from(i32::MAX) + 2)),
            Some(i32::MIN + 1)
        );
        assert_eq!(int(NbtTag::Double(-1.9)), Some(-1));
        assert_eq!(int(NbtTag::Float(f32::NAN)), Some(0));
        assert_eq!(int(NbtTag::Double(1e20)), Some(i32::MAX));

        let byte = |tag| JavaNumber::from_tag(&tag).map(JavaNumber::byte_value);
        assert_eq!(byte(NbtTag::Int(300)), Some(44));
        assert_eq!(byte(NbtTag::Float(3.9)), Some(3));
        assert_eq!(byte(NbtTag::Double(300.5)), Some(44));
        assert_eq!(byte(NbtTag::String("1".into())), None);
    }
}
