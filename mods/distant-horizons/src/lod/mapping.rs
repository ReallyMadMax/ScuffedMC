//! The per-section table mapping data-point ids to (biome, block state) strings.
//!
//! Entry format: `<biome>_DH-BSW_<block>`, where `<block>` is `AIR` for every air block and
//! otherwise `<block id>_STATE_` followed by `{name:value}` for each property, sorted by name.

use std::io;

use rustc_hash::FxHashMap;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{REGISTRY, RegistryExt as _};
use steel_utils::BlockStateId;

use crate::protocol::codec::DhWriter;

/// Separates the biome from the block in an entry.
const BIOME_BLOCK_SEPARATOR: &str = "_DH-BSW_";
/// Separates the block id from its properties.
const STATE_SEPARATOR: &str = "_STATE_";
/// Block part of every air entry.
const AIR_ENTRY: &str = "AIR";

/// Assigns ids to (biome, block state) pairs in first-seen order.
#[derive(Default)]
pub struct IdMapping {
    ids: FxHashMap<(u16, BlockStateId), u32>,
    entries: Vec<String>,
}

impl IdMapping {
    /// Returns the id for a (biome palette id, block state) pair, adding it when new.
    ///
    /// # Errors
    /// Returns `InvalidData` for an unregistered biome id or block state.
    pub fn id_for(&mut self, biome: u16, state: BlockStateId) -> io::Result<u32> {
        if let Some(&id) = self.ids.get(&(biome, state)) {
            return Ok(id);
        }
        let entry = mapping_entry(biome, state)?;
        let id = u32::try_from(self.entries.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "too many mapping entries"))?;
        self.entries.push(entry);
        self.ids.insert((biome, state), id);
        Ok(id)
    }

    /// Serializes the table: `i32` count, then one `u16`-length string per id.
    ///
    /// # Errors
    /// Returns `InvalidData` when an entry is too long for its length prefix.
    pub fn serialize(&self) -> io::Result<Vec<u8>> {
        let count = i32::try_from(self.entries.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "too many mapping entries"))?;
        let mut writer = DhWriter::default();
        writer.write_i32(count);
        for entry in &self.entries {
            writer.write_string(entry).map_err(io::Error::other)?;
        }
        Ok(writer.into_bytes().into_vec())
    }
}

/// Builds the entry string for a (biome palette id, block state) pair.
fn mapping_entry(biome: u16, state: BlockStateId) -> io::Result<String> {
    let biome = REGISTRY.biomes.by_id(usize::from(biome)).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown biome id {biome}"),
        )
    })?;
    let mut entry = format!("{}{BIOME_BLOCK_SEPARATOR}", biome.key);
    if state.is_air() {
        entry.push_str(AIR_ENTRY);
        return Ok(entry);
    }
    let block = REGISTRY.blocks.by_state_id(state).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown block state {}", state.0),
        )
    })?;
    entry.push_str(&block.key.to_string());
    entry.push_str(STATE_SEPARATOR);
    let mut properties: Vec<(&str, &str)> = REGISTRY.blocks.properties(state).collect();
    properties.sort_unstable_by_key(|&(name, _)| name);
    for (name, value) in properties {
        entry.push('{');
        entry.push_str(name);
        entry.push(':');
        entry.push_str(value);
        entry.push('}');
    }
    if !entry.is_ascii() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("mapping entry {entry} is not ASCII"),
        ));
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use steel_registry::{REGISTRY, RegistryExt as _, init_vanilla_registry, vanilla_blocks};
    use steel_utils::{BlockStateId, Identifier};

    use super::IdMapping;
    use crate::protocol::codec::DhReader;

    fn plains_id() -> u16 {
        init_vanilla_registry();
        let Some(id) = REGISTRY
            .biomes
            .id_from_key(&Identifier::vanilla_static("plains"))
        else {
            panic!("plains should be registered");
        };
        u16::try_from(id).unwrap_or_else(|error| panic!("biome id should fit: {error}"))
    }

    fn entry(state: BlockStateId) -> String {
        let mut mapping = IdMapping::default();
        mapping
            .id_for(plains_id(), state)
            .unwrap_or_else(|error| panic!("mapping should accept a vanilla state: {error}"));
        let bytes = mapping
            .serialize()
            .unwrap_or_else(|error| panic!("mapping should serialize: {error}"));
        let mut reader = DhReader::new(&bytes);
        assert_eq!(reader.read_i32(), Ok(1));
        let entry = reader
            .read_string()
            .unwrap_or_else(|error| panic!("entry should decode: {error}"));
        assert_eq!(reader.finish(), Ok(()));
        entry
    }

    #[test]
    fn mapping_entry_for_air_and_properties() {
        init_vanilla_registry();

        assert_eq!(
            entry(vanilla_blocks::AIR.default_state()),
            "minecraft:plains_DH-BSW_AIR"
        );
        assert_eq!(
            entry(vanilla_blocks::CAVE_AIR.default_state()),
            "minecraft:plains_DH-BSW_AIR"
        );
        assert_eq!(
            entry(vanilla_blocks::OAK_LOG.default_state()),
            "minecraft:plains_DH-BSW_minecraft:oak_log_STATE_{axis:y}"
        );
        assert_eq!(
            entry(vanilla_blocks::STONE.default_state()),
            "minecraft:plains_DH-BSW_minecraft:stone_STATE_"
        );
    }

    #[test]
    fn mapping_entry_sorts_properties_by_name() {
        init_vanilla_registry();
        let entry = entry(vanilla_blocks::OAK_STAIRS.default_state());

        let names: Vec<&str> = entry
            .split('{')
            .skip(1)
            .filter_map(|property| property.split(':').next())
            .collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names.len(), 4);
        assert_eq!(names, sorted);
    }

    #[test]
    fn mapping_dedups_ids() {
        let biome = plains_id();
        let stone = vanilla_blocks::STONE.default_state();
        let dirt = vanilla_blocks::DIRT.default_state();
        let mut mapping = IdMapping::default();

        let first = mapping
            .id_for(biome, stone)
            .unwrap_or_else(|error| panic!("{error}"));
        let second = mapping
            .id_for(biome, dirt)
            .unwrap_or_else(|error| panic!("{error}"));
        let again = mapping
            .id_for(biome, stone)
            .unwrap_or_else(|error| panic!("{error}"));

        assert_eq!((first, second, again), (0, 1, 0));
        let bytes = mapping
            .serialize()
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(DhReader::new(&bytes).read_i32(), Ok(2));
    }

    #[test]
    fn unknown_biome_id_is_an_error() {
        init_vanilla_registry();

        assert!(
            IdMapping::default()
                .id_for(u16::MAX, vanilla_blocks::STONE.default_state())
                .is_err()
        );
    }
}
