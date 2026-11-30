use simdnbt::borrow::{NbtCompound as BorrowedNbtCompound, NbtTag as BorrowedNbtTag};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::nbt::NbtNumeric as _;
use steel_utils::{BlockPos, GlobalPos, Identifier, UuidExt as _};
use uuid::Uuid;

use super::global_pos_list::GlobalPosList;
use super::global_pos_set::GlobalPosSet;
use super::value::MemoryValue;

type Encoder<T> = fn(&T) -> NbtTag;
type Decoder<T> = for<'a, 'tape> fn(&BorrowedNbtTag<'a, 'tape>) -> Option<T>;

/// How a serializable memory value is written to and read from NBT, like the vanilla
/// `Codec` passed to `MemoryModuleType.register`.
pub struct MemoryCodec<T: MemoryValue> {
    pub(super) encode: Encoder<T>,
    pub(super) decode: Decoder<T>,
}

impl<T: MemoryValue> MemoryCodec<T> {
    /// A codec from explicit encode and decode functions.
    #[must_use]
    pub const fn new(encode: Encoder<T>, decode: Decoder<T>) -> Self {
        Self { encode, decode }
    }
}

impl MemoryCodec<()> {
    /// Vanilla `Unit.CODEC`: an empty compound.
    pub const UNIT: Self = Self::new(
        |()| NbtTag::Compound(NbtCompound::new()),
        |tag| tag.compound().map(|_| ()),
    );
}

impl MemoryCodec<bool> {
    /// Vanilla `Codec.BOOL`.
    pub const BOOL: Self = Self::new(
        |value| NbtTag::Byte(i8::from(*value)),
        |tag| tag.codec_bool(),
    );
}

impl MemoryCodec<i32> {
    /// Vanilla `Codec.INT`.
    pub const INT: Self = Self::new(|value| NbtTag::Int(*value), |tag| tag.codec_i32());
}

impl MemoryCodec<i64> {
    /// Vanilla `Codec.LONG`.
    pub const LONG: Self = Self::new(|value| NbtTag::Long(*value), |tag| tag.codec_i64());
}

impl MemoryCodec<Uuid> {
    /// Vanilla `UUIDUtil.CODEC`: four big-endian ints.
    pub const UUID: Self = Self::new(
        |value| NbtTag::IntArray(value.to_int_array().to_vec()),
        |tag| Uuid::from_int_array(&tag.int_array()?),
    );
}

impl MemoryCodec<BlockPos> {
    /// Vanilla `BlockPos.CODEC`: an `[x, y, z]` int array.
    pub const BLOCK_POS: Self = Self::new(
        |pos| NbtTag::IntArray(vec![pos.x(), pos.y(), pos.z()]),
        |tag| {
            let [x, y, z] = <[i32; 3]>::try_from(tag.int_array()?).ok()?;
            Some(BlockPos::new(x, y, z))
        },
    );
}

impl MemoryCodec<GlobalPos> {
    /// Vanilla `GlobalPos.CODEC`: a `{dimension, pos}` compound.
    pub const GLOBAL_POS: Self = Self::new(
        |position| NbtTag::Compound(encode_global_pos(position)),
        |tag| decode_global_pos(&tag.compound()?),
    );
}

impl MemoryCodec<GlobalPosList> {
    /// Vanilla `Codec.list(GlobalPos.CODEC)`: `{dimension, pos}` compounds.
    pub const GLOBAL_POS_LIST: Self = Self::new(
        |positions| encode_global_pos_list(positions.iter()),
        |tag| decode_global_pos_list(tag).map(GlobalPosList::new),
    );
}

impl MemoryCodec<GlobalPosSet> {
    /// Vanilla `GlobalPos.CODEC.listOf().xmap(Sets::newHashSet, Lists::newArrayList)`.
    pub const GLOBAL_POS_SET: Self = Self::new(
        |positions| encode_global_pos_list(positions.iter()),
        |tag| decode_global_pos_list(tag).map(|positions| positions.into_iter().collect()),
    );
}

fn encode_global_pos_list<'a>(positions: impl Iterator<Item = &'a GlobalPos>) -> NbtTag {
    let compounds: Vec<NbtCompound> = positions.map(encode_global_pos).collect();
    NbtTag::List(if compounds.is_empty() {
        NbtList::Empty
    } else {
        NbtList::Compound(compounds)
    })
}

/// Vanilla's list codec keeps the elements that decode.
fn decode_global_pos_list(tag: &BorrowedNbtTag<'_, '_>) -> Option<Vec<GlobalPos>> {
    let compounds = tag.list()?.compounds()?;
    Some(
        compounds
            .into_iter()
            .filter_map(|compound| decode_global_pos(&compound))
            .collect(),
    )
}

/// Vanilla `GlobalPos.CODEC` field names.
const DIMENSION_TAG: &str = "dimension";
const POS_TAG: &str = "pos";

fn encode_global_pos(position: &GlobalPos) -> NbtCompound {
    let mut compound = NbtCompound::new();
    compound.insert(DIMENSION_TAG, position.dimension.to_string());
    compound.insert(
        POS_TAG,
        NbtTag::IntArray(vec![position.pos.x(), position.pos.y(), position.pos.z()]),
    );
    compound
}

fn decode_global_pos(compound: &BorrowedNbtCompound<'_, '_>) -> Option<GlobalPos> {
    let dimension = compound
        .string(DIMENSION_TAG)?
        .to_str()
        .parse::<Identifier>()
        .ok()?;
    let &[x, y, z] = compound.int_array(POS_TAG)?.as_slice() else {
        return None;
    };
    Some(GlobalPos::new(dimension, BlockPos::new(x, y, z)))
}
