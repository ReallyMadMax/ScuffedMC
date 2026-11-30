//! On-disk layout of a domain's maps, usable without a live world or server.
//!
//! Vanilla 26.3 `SavedDataStorage` keeps maps at `data/minecraft/maps/<id>.dat`
//! and the id counter at `data/minecraft/maps/last_id.dat`. Steel keeps the same
//! layout under the domain default world's `data/` directory as
//! `data/maps/<id>.bin` (wincode with a magic and version header) and
//! `data/maps/last_id.toml`.

use std::io::{self, Cursor};
use std::path::Path;

use serde::{Deserialize, Serialize};
use simdnbt::owned::read_tag;
use steel_registry::data_components::components::MapId;
use steel_utils::saved_data::{SavedDataManager, SavedDataName, WincodeSavedDataName};
use text_components::TextComponent;
use wincode::{SchemaRead, SchemaWrite};

/// Magic header of a Steel map file.
const MAP_DATA_MAGIC: [u8; 4] = *b"STLM";
/// Format version of a Steel map file.
const MAP_DATA_FORMAT_VERSION: u16 = 1;
/// Vanilla `MapIndex.TYPE` id, relative to `data/`.
const MAP_INDEX_NAME: &str = "maps/last_id";
/// Vanilla `MapIndex.NO_MAP_ID`: the counter before any map was created.
const NO_MAP_ID: i32 = -1;

/// Vanilla `MapIndex`: the last map id handed out in a domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MapIndex {
    /// Vanilla's codec field name.
    #[serde(rename = "map")]
    last_map_id: i32,
}

impl Default for MapIndex {
    fn default() -> Self {
        Self::new(NO_MAP_ID)
    }
}

impl MapIndex {
    /// Creates an index whose next map id is `last_map_id + 1`.
    #[must_use]
    pub const fn new(last_map_id: i32) -> Self {
        Self { last_map_id }
    }

    /// The last map id handed out, or `-1` before the first map.
    #[must_use]
    pub const fn last_map_id(self) -> i32 {
        self.last_map_id
    }

    /// Advances the counter and returns the new id.
    pub const fn get_next_map_id(&mut self) -> MapId {
        self.last_map_id = self.last_map_id.wrapping_add(1);
        MapId::new(self.last_map_id)
    }
}

/// One saved map, field for field with vanilla's `MapItemSavedData.CODEC`.
#[derive(Debug, Clone, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct PersistentMapData {
    /// The world key the map shows.
    pub dimension: String,
    /// Block x of the map center.
    pub x_center: i32,
    /// Block z of the map center.
    pub z_center: i32,
    /// Vanilla clamps this to `0..=4` on load.
    pub scale: i8,
    /// Packed colors row by row; anything but `128 * 128` bytes loads as blank.
    pub colors: Vec<u8>,
    /// Whether player markers are shown.
    pub tracking_position: bool,
    /// Whether markers stay on the edge however far away they are.
    pub unlimited_tracking: bool,
    /// Whether the map stopped updating its colors.
    pub locked: bool,
    /// Banner markers added by using the map on banners.
    pub banners: Vec<PersistentMapBanner>,
    /// Markers for item frames holding this map.
    pub frames: Vec<PersistentMapFrame>,
}

/// A banner marker, as vanilla `MapBanner.CODEC` stores it.
#[derive(Debug, Clone, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct PersistentMapBanner {
    /// Banner block position.
    pub pos: [i32; 3],
    /// The serialized dye color name; unknown names load as white.
    pub color: String,
    /// The banner's custom name as an NBT-encoded text component.
    pub name: Option<Vec<u8>>,
}

impl PersistentMapBanner {
    /// Encodes a banner name the way map files store it.
    #[must_use]
    pub fn encode_name(name: &TextComponent) -> Vec<u8> {
        let mut bytes = Vec::new();
        name.to_codec_nbt().write(&mut bytes);
        bytes
    }

    /// Decodes a stored banner name.
    ///
    /// Vanilla reads banner names leniently: a malformed name is dropped.
    #[must_use]
    pub fn decode_name(bytes: &[u8]) -> Option<TextComponent> {
        let tag = read_tag(&mut Cursor::new(bytes)).ok()?;
        TextComponent::from_nbt(&tag)
    }
}

/// An item-frame marker, as vanilla `MapFrame.CODEC` stores it.
#[derive(Debug, Clone, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct PersistentMapFrame {
    /// Block position the frame hangs in.
    pub pos: [i32; 3],
    /// Frame facing in degrees.
    pub rotation: i32,
    /// Session entity id of the frame.
    pub entity_id: i32,
}

/// Reads and writes one domain's map files.
#[derive(Debug, Clone)]
pub struct MapFiles {
    saved_data: SavedDataManager,
}

impl MapFiles {
    /// Opens the map files of the world stored at `world_dir`.
    ///
    /// `None` keeps maps in memory only: loads find nothing and saves are no-ops.
    #[must_use]
    pub fn new(world_dir: Option<&Path>) -> Self {
        Self::from_saved_data(SavedDataManager::new(world_dir))
    }

    pub(crate) const fn from_saved_data(saved_data: SavedDataManager) -> Self {
        Self { saved_data }
    }

    /// Loads map `id`, or `None` when it was never saved.
    pub fn load_map(&self, id: MapId) -> io::Result<Option<PersistentMapData>> {
        self.saved_data.sync_load_wincode(Self::map_name(id)?)
    }

    /// Replaces the saved copy of map `id`.
    pub async fn save_map(&self, id: MapId, data: &PersistentMapData) -> io::Result<()> {
        self.saved_data
            .save_wincode(Self::map_name(id)?, data)
            .await
    }

    /// Loads the id counter, or a fresh one when it was never saved.
    pub async fn load_index(&self) -> io::Result<MapIndex> {
        self.saved_data.load_or_default(Self::index_name()?).await
    }

    /// Replaces the saved id counter.
    pub async fn save_index(&self, index: &MapIndex) -> io::Result<()> {
        self.saved_data.save(Self::index_name()?, index).await
    }

    fn map_name(id: MapId) -> io::Result<WincodeSavedDataName> {
        WincodeSavedDataName::try_nested(id.key(), MAP_DATA_MAGIC, MAP_DATA_FORMAT_VERSION)
            .map_err(invalid_name)
    }

    fn index_name() -> io::Result<SavedDataName> {
        SavedDataName::try_nested(MAP_INDEX_NAME.to_owned()).map_err(invalid_name)
    }
}

fn invalid_name(error: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error)
}

#[cfg(test)]
mod tests {
    use std::env::temp_dir;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use steel_registry::data_components::components::MapId;

    use super::{MapFiles, MapIndex, PersistentMapBanner, PersistentMapData, PersistentMapFrame};

    fn temp_world(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after Unix epoch")
            .as_nanos();
        temp_dir().join(format!("steel-map-files-{name}-{unique}"))
    }

    fn sample() -> PersistentMapData {
        PersistentMapData {
            dimension: "minecraft:overworld".to_owned(),
            x_center: 64,
            z_center: -192,
            scale: 1,
            colors: vec![7; 128 * 128],
            tracking_position: true,
            unlimited_tracking: false,
            locked: true,
            banners: vec![PersistentMapBanner {
                pos: [1, 70, -2],
                color: "lime".to_owned(),
                name: Some(vec![8, 0, 2, b'H', b'i']),
            }],
            frames: vec![PersistentMapFrame {
                pos: [3, 64, 4],
                rotation: 90,
                entity_id: 12,
            }],
        }
    }

    #[test]
    fn the_index_pre_increments_from_minus_one() {
        let mut index = MapIndex::default();
        assert_eq!(index.get_next_map_id(), MapId::new(0));
        assert_eq!(index.get_next_map_id(), MapId::new(1));
        assert_eq!(index.last_map_id(), 1);
    }

    #[tokio::test]
    async fn maps_and_the_index_use_the_vanilla_layout() {
        let world = temp_world("layout");
        let files = MapFiles::new(Some(&world));

        files
            .save_map(MapId::new(3), &sample())
            .await
            .expect("map should save");
        files
            .save_index(&MapIndex::new(3))
            .await
            .expect("index should save");

        assert_eq!(
            fs::read_to_string(world.join("data/maps/last_id.toml")).expect("index file"),
            "map = 3\n"
        );
        assert!(world.join("data/maps/3.bin").exists());
        let reopened = MapFiles::new(Some(&world));
        assert_eq!(
            reopened.load_map(MapId::new(3)).expect("map should load"),
            Some(sample())
        );
        assert_eq!(reopened.load_map(MapId::new(4)).expect("absent map"), None);
        assert_eq!(
            reopened.load_index().await.expect("index should load"),
            MapIndex::new(3)
        );
        fs::remove_dir_all(world).expect("remove test world");
    }

    #[tokio::test]
    async fn a_missing_index_starts_before_the_first_id() {
        let world = temp_world("missing-index");
        let files = MapFiles::new(Some(&world));
        assert_eq!(
            files.load_index().await.expect("missing index loads"),
            MapIndex::new(-1)
        );

        let ephemeral = MapFiles::new(None);
        ephemeral
            .save_map(MapId::new(0), &sample())
            .await
            .expect("ephemeral save is a no-op");
        assert_eq!(ephemeral.load_map(MapId::new(0)).expect("no files"), None);
    }
}
