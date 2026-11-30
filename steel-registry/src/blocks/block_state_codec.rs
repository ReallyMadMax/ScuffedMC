//! Vanilla `BlockState.CODEC` over NBT.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr as _;

use simdnbt::borrow::NbtTag as BorrowedNbtTag;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::{BlockStateId, Identifier};

use super::{BlockRef, BlockRegistry};
use crate::RegistryExt as _;

/// Why an NBT value is not a vanilla `BlockState.CODEC` block state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockStateNbtError {
    /// The value is neither a block id string nor an `{id, properties}` compound.
    Malformed,
    /// The compound has no string `id`.
    MissingId,
    /// The block id is not a valid identifier.
    InvalidId(String),
    /// The block id names no registered block.
    UnknownBlock(Identifier),
}

impl Display for BlockStateNbtError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => formatter.write_str("Not a block id or block state compound"),
            Self::MissingId => formatter.write_str("No key id"),
            Self::InvalidId(id) => write!(formatter, "Not a valid resource location: {id}"),
            Self::UnknownBlock(id) => {
                write!(formatter, "Unknown registry key in minecraft:block: {id}")
            }
        }
    }
}

impl std::error::Error for BlockStateNbtError {}

impl BlockRegistry {
    /// Encodes `state` with vanilla `BlockState.CODEC`: a default state is its
    /// bare block id, any other state an `{id, properties}` compound listing
    /// every property.
    ///
    /// # Panics
    /// Panics if the state ID is invalid.
    #[must_use]
    pub fn state_to_nbt(&self, state: BlockStateId) -> NbtTag {
        let Some(block) = self.by_state_id(state) else {
            panic!("Invalid state ID");
        };
        if state == self.get_default_state_id(block) {
            return NbtTag::String(block.key.to_string().into());
        }

        let mut properties = NbtCompound::new();
        for (name, value) in self.properties(state) {
            properties.insert(name, value);
        }
        let mut encoded = NbtCompound::new();
        encoded.insert("id", block.key.to_string());
        encoded.insert("properties", properties);
        NbtTag::Compound(encoded)
    }

    /// Decodes a block state with vanilla `BlockState.CODEC`.
    ///
    /// Accepts a bare block id (its default state) or an `{id, properties}`
    /// compound. Like vanilla, properties decode leniently: a property that is
    /// missing or holds an invalid value keeps its default, unknown property
    /// names are ignored, and a `properties` field that is not a compound
    /// yields the default state.
    ///
    /// # Errors
    /// Returns an error when `encoded` does not name a registered block.
    pub fn state_from_nbt(
        &self,
        encoded: BorrowedNbtTag<'_, '_>,
    ) -> Result<BlockStateId, BlockStateNbtError> {
        if let Some(name) = encoded.string() {
            let block = self.block_from_nbt_id(&name.to_str())?;
            return Ok(self.get_default_state_id(block));
        }
        let Some(encoded) = encoded.compound() else {
            return Err(BlockStateNbtError::Malformed);
        };
        let name = encoded.string("id").ok_or(BlockStateNbtError::MissingId)?;
        let block = self.block_from_nbt_id(&name.to_str())?;

        let mut state = self.get_default_state_id(block);
        let Some(properties) = encoded.compound("properties") else {
            return Ok(state);
        };
        for property in block.properties {
            let name = property.get_name();
            // A repeated key keeps its final value, as in vanilla's map-backed compound.
            let value = properties
                .iter()
                .filter(|(key, _)| key.to_str() == name)
                .last()
                .and_then(|(_, value)| value.string());
            if let Some(value) = value
                && let Some(updated) = self.try_set_property_by_name(state, name, &value.to_str())
            {
                state = updated;
            }
        }
        Ok(state)
    }

    fn block_from_nbt_id(&self, name: &str) -> Result<BlockRef, BlockStateNbtError> {
        let identifier = Identifier::from_str(name)
            .map_err(|_| BlockStateNbtError::InvalidId(name.to_owned()))?;
        self.by_key(&identifier)
            .ok_or(BlockStateNbtError::UnknownBlock(identifier))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use simdnbt::borrow::read_tag;
    use simdnbt::owned::NbtTag;
    use steel_utils::nbt::parse_snbt;
    use steel_utils::{BlockStateId, Identifier};

    use super::BlockStateNbtError;
    use crate::blocks::block_state_ext::BlockStateExt as _;
    use crate::blocks::properties::{Axis, BlockStateProperties, Direction, PistonType};
    use crate::{REGISTRY, init_vanilla_registry, vanilla_blocks};

    fn decode(tag: &NbtTag) -> Result<BlockStateId, BlockStateNbtError> {
        let mut bytes = Vec::new();
        tag.write(&mut bytes);
        let Ok(borrowed) = read_tag(&mut Cursor::new(bytes.as_slice())) else {
            panic!("test NBT should reborrow");
        };
        REGISTRY.blocks.state_from_nbt(borrowed.as_tag())
    }

    #[test]
    fn propertyful_block_state_round_trips_vanilla_nbt_shape() {
        init_vanilla_registry();
        let state = vanilla_blocks::PISTON_HEAD
            .default_state()
            .set_value(&BlockStateProperties::FACING, Direction::East)
            .set_value(&BlockStateProperties::PISTON_TYPE, PistonType::Sticky)
            .set_value(&BlockStateProperties::SHORT, true);

        let encoded = REGISTRY.blocks.state_to_nbt(state);
        let NbtTag::Compound(compound) = &encoded else {
            panic!("a non-default state should encode as a compound");
        };
        assert_eq!(
            compound.string("id").map(|name| name.to_str()),
            Some("minecraft:piston_head".into())
        );
        assert!(matches!(
            compound.get("properties"),
            Some(NbtTag::Compound(_))
        ));

        assert_eq!(decode(&encoded), Ok(state));
    }

    fn decode_snbt(snbt: &str) -> Result<BlockStateId, BlockStateNbtError> {
        let Ok(tag) = parse_snbt(snbt) else {
            panic!("test SNBT should parse: {snbt}");
        };
        decode(&tag)
    }

    fn oak_log(axis: Axis) -> BlockStateId {
        vanilla_blocks::OAK_LOG
            .default_state()
            .set_value(&BlockStateProperties::AXIS, axis)
    }

    #[test]
    fn default_states_use_the_bare_block_id_form() {
        init_vanilla_registry();

        assert_eq!(
            REGISTRY
                .blocks
                .state_to_nbt(vanilla_blocks::OAK_LOG.default_state()),
            NbtTag::String("minecraft:oak_log".into())
        );
        assert_eq!(
            REGISTRY
                .blocks
                .state_to_nbt(vanilla_blocks::STONE.default_state()),
            NbtTag::String("minecraft:stone".into())
        );
        assert_eq!(
            decode_snbt("\"oak_log\""),
            Ok(vanilla_blocks::OAK_LOG.default_state())
        );
    }

    #[test]
    fn invalid_or_missing_property_values_fall_back_per_property() {
        init_vanilla_registry();
        let expected = vanilla_blocks::PISTON_HEAD
            .default_state()
            .set_value(&BlockStateProperties::FACING, Direction::East);

        assert_eq!(
            decode_snbt(
                "{id:\"minecraft:piston_head\",properties:{facing:\"east\",type:1b,short:\"maybe\"}}"
            ),
            Ok(expected)
        );
    }

    #[test]
    fn unknown_property_names_are_ignored() {
        init_vanilla_registry();

        assert_eq!(
            decode_snbt("{id:\"minecraft:oak_log\",properties:{axis:\"x\",color:\"red\"}}"),
            Ok(oak_log(Axis::X))
        );
        assert_eq!(
            decode_snbt("{id:\"minecraft:stone\",properties:{axis:\"x\"}}"),
            Ok(vanilla_blocks::STONE.default_state())
        );
    }

    #[test]
    fn a_malformed_properties_field_yields_the_default_state() {
        init_vanilla_registry();

        assert_eq!(
            decode_snbt("{id:\"minecraft:oak_log\",properties:\"axis=x\"}"),
            Ok(vanilla_blocks::OAK_LOG.default_state())
        );
        assert_eq!(
            decode_snbt("{id:\"minecraft:oak_log\",properties:[\"axis\",\"x\"]}"),
            Ok(vanilla_blocks::OAK_LOG.default_state())
        );
    }

    #[test]
    fn unresolvable_block_ids_are_errors() {
        init_vanilla_registry();

        assert_eq!(
            decode_snbt("\"minecraft:not_a_block\""),
            Err(BlockStateNbtError::UnknownBlock(
                Identifier::vanilla_static("not_a_block")
            ))
        );
        assert_eq!(
            decode_snbt("{properties:{axis:\"x\"}}"),
            Err(BlockStateNbtError::MissingId)
        );
        assert_eq!(
            decode_snbt("{id:\"Not An Id\"}"),
            Err(BlockStateNbtError::InvalidId("Not An Id".to_owned()))
        );
        assert_eq!(decode_snbt("1"), Err(BlockStateNbtError::Malformed));
    }
}
