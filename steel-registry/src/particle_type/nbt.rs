//! Field decoders for the particle options' vanilla NBT map codecs.
//!
//! Each helper reads one field the way the matching vanilla codec does, so the
//! per-type [`ParticleOptions::read_nbt`](super::ParticleOptions::read_nbt)
//! implementations stay one line per field.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr as _;

use glam::DVec3;
use simdnbt::FromNbtTag as _;
use simdnbt::borrow::{NbtCompound as BorrowedNbtCompound, NbtTag as BorrowedNbtTag};
use simdnbt::owned::NbtTag;
use steel_utils::nbt::{NbtNumeric, nbt_collection_values};
use steel_utils::{ArgbColor, BlockPos, BlockStateId, Identifier, RgbColor, java};

use super::{MAX_SCALE, MIN_SCALE};
use crate::REGISTRY;
use crate::blocks::block_state_codec::BlockStateNbtError;
use crate::data_components::components::rgb_color::{decode_argb_color, decode_rgb_color};
use crate::item_stack_template::ItemStackTemplate;
use crate::position_source::{BlockPositionSource, PositionSource};
use crate::vanilla_position_source_types;

/// Components in a `Vec3.CODEC` or `BlockPos.CODEC` list.
const VECTOR_COMPONENTS: usize = 3;

/// Why particle options could not be decoded from their NBT map codec.
///
/// Messages follow vanilla's codec errors in substance; the exact `DataFixerUpper`
/// wording is not reproduced.
#[derive(Debug, Clone, PartialEq)]
pub enum ParticleOptionsNbtError {
    /// A required field is absent.
    MissingField(&'static str),
    /// A field holds a value its codec cannot read.
    InvalidField {
        field: &'static str,
        expected: &'static str,
    },
    /// A dust `scale` outside `[MIN_SCALE, MAX_SCALE]`.
    ScaleOutOfRange(f32),
    /// An `ExtraCodecs.POSITIVE_INT` field holding zero or less.
    NotPositive { field: &'static str, value: i32 },
    /// A `block_state` field rejected by `BlockState.CODEC`.
    InvalidBlockState(BlockStateNbtError),
    /// A vibration destination that is not a `minecraft:block` position source.
    UnsupportedPositionSource(Identifier),
    /// The options could not be re-read as NBT.
    UnreadableNbt,
}

impl Display for ParticleOptionsNbtError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingField(field) => write!(formatter, "No key {field}"),
            Self::InvalidField { field, expected } => {
                write!(formatter, "Invalid {field}: expected {expected}")
            }
            Self::ScaleOutOfRange(value) => write!(
                formatter,
                "Value must be within range [{};{}]: {}",
                java::float_to_string(MIN_SCALE),
                java::float_to_string(MAX_SCALE),
                java::float_to_string(*value)
            ),
            Self::NotPositive { field, value } => {
                write!(
                    formatter,
                    "Invalid {field}: Value must be positive: {value}"
                )
            }
            Self::InvalidBlockState(error) => write!(formatter, "Invalid block_state: {error}"),
            Self::UnsupportedPositionSource(source_type) => write!(
                formatter,
                "Only block position sources are allowed: {source_type}"
            ),
            Self::UnreadableNbt => formatter.write_str("Particle options are not readable NBT"),
        }
    }
}

impl std::error::Error for ParticleOptionsNbtError {}

pub(super) type DecodeResult<T> = Result<T, ParticleOptionsNbtError>;

fn required<'a, 'tape>(
    options: BorrowedNbtCompound<'a, 'tape>,
    field: &'static str,
) -> DecodeResult<BorrowedNbtTag<'a, 'tape>> {
    options
        .get(field)
        .ok_or(ParticleOptionsNbtError::MissingField(field))
}

const fn invalid(field: &'static str, expected: &'static str) -> ParticleOptionsNbtError {
    ParticleOptionsNbtError::InvalidField { field, expected }
}

/// `Codec.FLOAT.fieldOf(field)`.
pub(super) fn float(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<f32> {
    required(options, field)?
        .codec_f32()
        .ok_or(invalid(field, "a number"))
}

/// `Codec.FLOAT.optionalFieldOf(field, default)`: absent means `default`, but
/// a present malformed value is still an error.
pub(super) fn optional_float(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
    default: f32,
) -> DecodeResult<f32> {
    if options.get(field).is_none() {
        return Ok(default);
    }
    float(options, field)
}

/// `Codec.INT.fieldOf(field)`.
pub(super) fn int(options: BorrowedNbtCompound<'_, '_>, field: &'static str) -> DecodeResult<i32> {
    required(options, field)?
        .codec_i32()
        .ok_or(invalid(field, "an integer"))
}

/// `ExtraCodecs.POSITIVE_INT.fieldOf(field)`.
pub(super) fn positive_int(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<i32> {
    let value = int(options, field)?;
    if value < 1 {
        return Err(ParticleOptionsNbtError::NotPositive { field, value });
    }
    Ok(value)
}

/// `ScalableParticleOptionsBase.SCALE.fieldOf("scale")`, which rejects rather
/// than clamps out-of-range values.
pub(super) fn scale(options: BorrowedNbtCompound<'_, '_>) -> DecodeResult<f32> {
    let value = float(options, "scale")?;
    if !(MIN_SCALE..=MAX_SCALE).contains(&value) {
        return Err(ParticleOptionsNbtError::ScaleOutOfRange(value));
    }
    Ok(value)
}

/// `ExtraCodecs.RGB_COLOR_CODEC.fieldOf(field)`.
pub(super) fn rgb_color(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<RgbColor> {
    decode_rgb_color(&required(options, field)?.to_owned())
        .map(RgbColor::new)
        .ok_or(invalid(field, "an RGB color"))
}

/// `ExtraCodecs.RGB_COLOR_CODEC.optionalFieldOf(field, default)`.
pub(super) fn optional_rgb_color(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
    default: RgbColor,
) -> DecodeResult<RgbColor> {
    if options.get(field).is_none() {
        return Ok(default);
    }
    rgb_color(options, field)
}

/// `ExtraCodecs.ARGB_COLOR_CODEC.fieldOf(field)`.
pub(super) fn argb_color(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<ArgbColor> {
    decode_argb_color(&required(options, field)?.to_owned())
        .map(ArgbColor::new)
        .ok_or(invalid(field, "an ARGB color"))
}

/// `Vec3.CODEC.fieldOf(field)`: a list of exactly three numbers.
pub(super) fn vec3(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<DVec3> {
    let [x, y, z] = triple(options, field, "a list of 3 numbers", NbtTag::codec_f64)?;
    Ok(DVec3::new(x, y, z))
}

/// `BlockState.CODEC.fieldOf(field)`.
pub(super) fn block_state(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<BlockStateId> {
    REGISTRY
        .blocks
        .state_from_nbt(required(options, field)?)
        .map_err(ParticleOptionsNbtError::InvalidBlockState)
}

/// `ItemStackTemplate.CODEC.fieldOf(field)`.
pub(super) fn item(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<ItemStackTemplate> {
    ItemStackTemplate::from_nbt_tag(required(options, field)?)
        .ok_or(invalid(field, "a non-empty item stack"))
}

/// The vibration particle's `destination`, decoded only as a `minecraft:block`
/// position source: vanilla rejects entity sources here, and Steel has no
/// general position-source NBT codec.
pub(super) fn block_position_source(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
) -> DecodeResult<PositionSource> {
    let destination = required(options, field)?
        .compound()
        .ok_or(invalid(field, "a position source"))?;
    let source_type = required(destination, "type")?
        .string()
        .and_then(|source_type| Identifier::from_str(&source_type.to_str()).ok())
        .ok_or(invalid("type", "a position source type id"))?;
    if source_type != vanilla_position_source_types::BLOCK.key {
        return Err(ParticleOptionsNbtError::UnsupportedPositionSource(
            source_type,
        ));
    }
    let pos = block_pos(destination, "pos")?;
    Ok(PositionSource::new(
        &vanilla_position_source_types::BLOCK,
        BlockPositionSource::new(pos),
    ))
}

/// `BlockPos.CODEC.fieldOf(field)`: an int stream of exactly three values.
fn block_pos(options: BorrowedNbtCompound<'_, '_>, field: &'static str) -> DecodeResult<BlockPos> {
    let [x, y, z] = triple(options, field, "a list of 3 integers", NbtTag::codec_i32)?;
    Ok(BlockPos::new(x, y, z))
}

/// A collection of exactly three numeric components, as `Util.fixedSize`
/// requires for vanilla's vector codecs.
fn triple<T>(
    options: BorrowedNbtCompound<'_, '_>,
    field: &'static str,
    expected: &'static str,
    component: fn(&NbtTag) -> Option<T>,
) -> DecodeResult<[T; VECTOR_COMPONENTS]> {
    nbt_collection_values(&required(options, field)?.to_owned())
        .and_then(|components| components.iter().map(component).collect::<Option<Vec<_>>>())
        .and_then(|components| <[T; VECTOR_COMPONENTS]>::try_from(components).ok())
        .ok_or(invalid(field, expected))
}

#[cfg(test)]
mod tests;
