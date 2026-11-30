//! NBT form of the spreader's cursors, vanilla `ChargeCursor.CODEC` in a `cursors` list.
//!
//! The codec's int ranges only report problems in vanilla: the decoder keeps the
//! out-of-range value as its partial result, so values are kept as read here. Fields
//! equal to their default are omitted on save, as `optionalFieldOf` does.

use simdnbt::Mutf8String;
use simdnbt::borrow::{NbtCompound as NbtCompoundView, NbtList as NbtListView};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::nbt::NbtNumeric as _;
use steel_utils::{BlockPos, Direction};

use super::{ChargeCursor, SculkSpreader};

const CURSORS_KEY: &str = "cursors";
const POS_KEY: &str = "pos";
const CHARGE_KEY: &str = "charge";
const DECAY_DELAY_KEY: &str = "decay_delay";
const UPDATE_DELAY_KEY: &str = "update_delay";
const FACINGS_KEY: &str = "facings";
const DEFAULT_CHARGE: i32 = 0;
const DEFAULT_UPDATE_DELAY: i32 = 0;
/// `BlockPos.CODEC` reads this many leading ints.
const POS_COMPONENTS: usize = 3;

impl SculkSpreader {
    /// Replaces the cursors with those stored in `nbt`.
    pub fn load(&mut self, nbt: &NbtCompoundView<'_, '_>) {
        self.cursors.clear();
        let Some(cursors) = nbt.list(CURSORS_KEY).and_then(|list| list.compounds()) else {
            return;
        };
        // `sizeLimitedListOf` decodes only the first entries; `addCursor` caps the rest.
        for cursor in cursors.into_iter().take(Self::MAX_CURSORS) {
            if let Some(cursor) = ChargeCursor::load(&cursor) {
                self.add_cursor(cursor);
            }
        }
    }

    /// Stores the cursors into `nbt`.
    pub fn save(&self, nbt: &mut NbtCompound) {
        let cursors = self
            .cursors
            .iter()
            .map(ChargeCursor::save)
            .collect::<Vec<_>>();
        let list = if cursors.is_empty() {
            NbtList::Empty
        } else {
            NbtList::Compound(cursors)
        };
        nbt.insert(CURSORS_KEY, list);
    }
}

impl ChargeCursor {
    /// Decodes one cursor; `None` when a field vanilla requires has the wrong type.
    fn load(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let pos = nbt.int_array(POS_KEY)?;
        let [x, y, z] = *pos.get(..POS_COMPONENTS)? else {
            return None;
        };
        Some(Self {
            pos: BlockPos::new(x, y, z),
            charge: Self::load_int(nbt, CHARGE_KEY, DEFAULT_CHARGE)?,
            decay_delay: Self::load_int(nbt, DECAY_DELAY_KEY, Self::MAX_CURSOR_DECAY_DELAY)?,
            update_delay: Self::load_int(nbt, UPDATE_DELAY_KEY, DEFAULT_UPDATE_DELAY)?,
            facings: nbt
                .list(FACINGS_KEY)
                .and_then(|list| Self::load_facings(&list)),
        })
    }

    /// An optional int field: absent reads `default`, a non-number fails the cursor.
    fn load_int(nbt: &NbtCompoundView<'_, '_>, key: &str, default: i32) -> Option<i32> {
        match nbt.get(key) {
            None => Some(default),
            Some(tag) => tag.codec_i32(),
        }
    }

    /// The lenient `facings` set: any malformed entry drops the whole field.
    fn load_facings(list: &NbtListView<'_, '_>) -> Option<Vec<Direction>> {
        if list.empty() {
            return Some(Vec::new());
        }
        let mut facings = Vec::new();
        for name in list.strings()? {
            let name = name.to_str();
            let direction = Direction::ALL
                .into_iter()
                .find(|direction| direction.as_str() == name)?;
            if !facings.contains(&direction) {
                facings.push(direction);
            }
        }
        facings.sort_by_key(|direction| direction.get_3d_data_value());
        Some(facings)
    }

    fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert(
            POS_KEY,
            NbtTag::IntArray(vec![self.pos.x(), self.pos.y(), self.pos.z()]),
        );
        if self.charge != DEFAULT_CHARGE {
            nbt.insert(CHARGE_KEY, self.charge);
        }
        if self.decay_delay != Self::MAX_CURSOR_DECAY_DELAY {
            nbt.insert(DECAY_DELAY_KEY, self.decay_delay);
        }
        if self.update_delay != DEFAULT_UPDATE_DELAY {
            nbt.insert(UPDATE_DELAY_KEY, self.update_delay);
        }
        if let Some(facings) = &self.facings {
            let list = if facings.is_empty() {
                NbtList::Empty
            } else {
                NbtList::String(
                    facings
                        .iter()
                        .map(|direction| Mutf8String::from(direction.as_str()))
                        .collect(),
                )
            };
            nbt.insert(FACINGS_KEY, list);
        }
        nbt
    }
}
