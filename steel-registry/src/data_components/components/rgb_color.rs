//! Shared codec helpers for Vanilla RGB and ARGB colors.

use simdnbt::owned::NbtTag;
use steel_utils::nbt::{NbtNumeric as _, nbt_collection_values};

/// Alpha of the float form of `RGB_COLOR_CODEC`, which is always opaque.
const OPAQUE_ALPHA: f32 = 1.0;
/// Scale from a `[0, 1]` float channel to an 8-bit channel (`ARGB.as8BitChannel`).
const CHANNEL_SCALE: f32 = 255.0;

/// Decodes vanilla `ExtraCodecs.RGB_COLOR_CODEC`: an int, or three float
/// channels with opaque alpha.
pub(crate) fn decode_rgb_color(tag: &NbtTag) -> Option<i32> {
    if let Some(color) = tag.codec_i32() {
        return Some(color);
    }
    let channels = nbt_collection_values(tag)?;
    let [red, green, blue] = channels.as_slice() else {
        return None;
    };
    Some(color_from_floats(
        OPAQUE_ALPHA,
        red.codec_f32()?,
        green.codec_f32()?,
        blue.codec_f32()?,
    ))
}

/// Decodes vanilla `ExtraCodecs.ARGB_COLOR_CODEC`: an int, or
/// `[red, green, blue, alpha]` float channels.
pub(crate) fn decode_argb_color(tag: &NbtTag) -> Option<i32> {
    if let Some(color) = tag.codec_i32() {
        return Some(color);
    }
    let channels = nbt_collection_values(tag)?;
    let [red, green, blue, alpha] = channels.as_slice() else {
        return None;
    };
    Some(color_from_floats(
        alpha.codec_f32()?,
        red.codec_f32()?,
        green.codec_f32()?,
        blue.codec_f32()?,
    ))
}

/// Vanilla `ARGB.colorFromFloat`.
fn color_from_floats(alpha: f32, red: f32, green: f32, blue: f32) -> i32 {
    let channel = |value: f32| (java_floor(value * CHANNEL_SCALE) & 0xff) as u32;
    ((channel(alpha) << 24) | (channel(red) << 16) | (channel(green) << 8) | channel(blue)) as i32
}

/// Java `(int) Math.floor(value)`: the cast saturates and maps NaN to zero, as `as` does.
const fn java_floor(value: f32) -> i32 {
    value.floor() as i32
}

#[cfg(test)]
mod tests {
    use super::color_from_floats;

    #[test]
    fn channels_below_the_int_range_saturate_like_java_floor() {
        // `(int) Math.floor(-1e10F * 255)` saturates to `Integer.MIN_VALUE`, whose low byte is 0.
        assert_eq!(color_from_floats(0.0, -1e10, 0.0, 0.0), 0);
        // And `Integer.MAX_VALUE` saturates the other way, giving a low byte of 255.
        assert_eq!(color_from_floats(0.0, 1e10, 0.0, 0.0), 0x00ff_0000);
    }
}
