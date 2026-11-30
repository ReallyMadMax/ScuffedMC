//! Vanilla `MapItemSavedData`: one map's colors, markers, and viewers.

use std::io;
use std::sync::Arc;

use indexmap::IndexMap;
use steel_protocol::packets::game::CMapItemData;
use steel_registry::DyeColor;
use steel_registry::data_components::components::MapId;
use steel_registry::data_components::vanilla_components::{MAP_DECORATIONS, MAP_ID};
use steel_registry::equipment::EquipmentSlot;
use steel_registry::item_stack::ItemStack;
use steel_registry::map_decoration_type::MapDecorationTypeRef;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::vanilla_map_decoration_types;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, Identifier};
use text_components::TextComponent;

use super::decoration::{MapBanner, MapDecoration, MapFrame, ROTATION_MASK};
use super::holding_player::HoldingPlayer;
use super::storage::{PersistentMapBanner, PersistentMapData, PersistentMapFrame};
use crate::entity::{Entity as _, ItemFrame, LivingEntity as _};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::world::World;

/// Vanilla `MapItem.IMAGE_WIDTH`: a map is this many pixels on each side.
pub const MAP_SIZE: i32 = 128;
/// Half of [`MAP_SIZE`]; the center pixel's index.
pub const HALF_MAP_SIZE: i32 = MAP_SIZE / 2;
/// Number of color bytes in a map.
pub const MAP_COLOR_COUNT: usize = (MAP_SIZE * MAP_SIZE) as usize;
/// Largest zoom level; a map of scale `s` covers `128 << s` blocks.
pub const MAX_SCALE: u8 = 4;
/// Vanilla `TRACKED_DECORATION_LIMIT`: counted markers allowed before banners and frames are refused.
pub const TRACKED_DECORATION_LIMIT: i32 = 256;

/// Vanilla's local `halfSize`: icons outside this many pixels count as off the map.
const INSIDE_MAP_HALF_SIZE: f32 = 63.0;
/// Vanilla's local `rangeLimit`: players farther than this many pixels lose their marker
/// unless the map has unlimited tracking.
const PLAYER_OFF_MAP_RANGE_LIMIT: f32 = 320.0;
/// Decoration coordinates count half-pixels.
const HALF_PIXELS_PER_PIXEL: f32 = 2.0;
/// Coordinate of an icon pinned to the low map edge.
const MIN_DECORATION_COORDINATE: i8 = i8::MIN;
/// Coordinate of an icon pinned to the high map edge.
const MAX_DECORATION_COORDINATE: i8 = i8::MAX;
/// Degrees added before rounding a yaw down to a sixteenth of a turn.
const ROTATION_ROUNDING_DEGREES: f64 = 8.0;
/// Rotation steps in one turn.
const ROTATION_STEPS: f64 = 16.0;
/// Degrees in one turn.
const DEGREES_PER_TURN: f64 = 360.0;
/// Game ticks per step of the nether's spinning markers.
const NETHER_SPIN_TICKS: i64 = 10;
/// Factors of vanilla's nether marker spin hash.
const NETHER_SPIN_SQUARE_FACTOR: i32 = 34_187_121;
const NETHER_SPIN_LINEAR_FACTOR: i32 = 121;
const NETHER_SPIN_SHIFT: u32 = 15;
/// Yaw of banner markers, which point down.
const BANNER_ROTATION: f64 = 180.0;
/// Degrees per frame facing step.
const FRAME_ROTATION_STEP: i32 = 90;
/// Equipment slots whose map-invisibility items hide a player's marker.
const MAP_INVISIBILITY_SLOTS: [EquipmentSlot; 6] = [
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
    EquipmentSlot::Body,
    EquipmentSlot::Saddle,
];

/// Shared handle to one loaded map.
pub type SharedMapData = Arc<SyncMutex<MapItemSavedData>>;

/// One map's colors, markers, and the players it sends updates to.
///
/// Vanilla's banner and frame markers live in hash maps; Steel keeps every keyed
/// collection in insertion order so saves and packets are deterministic.
#[derive(Debug)]
pub struct MapItemSavedData {
    center_x: i32,
    center_z: i32,
    dimension: Identifier,
    /// Whether `dimension` is a nether world, whose markers spin.
    ///
    /// Vanilla compares `dimension` with `Level.NETHER`; Steel resolves the world's
    /// dimension type, as its other nether checks do.
    dimension_is_nether: bool,
    tracking_position: bool,
    unlimited_tracking: bool,
    scale: u8,
    colors: Box<[u8; MAP_COLOR_COUNT]>,
    locked: bool,
    carried_by: Vec<HoldingPlayer>,
    banner_markers: IndexMap<String, MapBanner>,
    decorations: IndexMap<String, MapDecoration>,
    frame_markers: IndexMap<String, MapFrame>,
    tracked_decoration_count: i32,
    dirty: bool,
}

/// Where an icon lands and how it turns.
struct MapDecorationLocation {
    decoration_type: MapDecorationTypeRef,
    x: i8,
    y: i8,
    rot: i8,
}

impl MapItemSavedData {
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "mirrors vanilla's private MapItemSavedData constructor"
    )]
    fn new(
        center_x: i32,
        center_z: i32,
        scale: u8,
        tracking_position: bool,
        unlimited_tracking: bool,
        locked: bool,
        dimension: Identifier,
        dimension_is_nether: bool,
    ) -> Self {
        Self {
            center_x,
            center_z,
            dimension,
            dimension_is_nether,
            tracking_position,
            unlimited_tracking,
            scale,
            colors: Box::new([0; MAP_COLOR_COUNT]),
            locked,
            carried_by: Vec::new(),
            banner_markers: IndexMap::new(),
            decorations: IndexMap::new(),
            frame_markers: IndexMap::new(),
            tracked_decoration_count: 0,
            dirty: false,
        }
    }

    /// Creates a blank map whose grid cell contains `origin`.
    #[must_use]
    pub fn create_fresh(
        origin_x: f64,
        origin_z: f64,
        scale: u8,
        tracking_position: bool,
        unlimited_tracking: bool,
        dimension: Identifier,
        dimension_is_nether: bool,
    ) -> Self {
        let size = MAP_SIZE * (1 << scale);
        let area_x = ((origin_x + f64::from(HALF_MAP_SIZE)) / f64::from(size)).floor() as i32;
        let area_z = ((origin_z + f64::from(HALF_MAP_SIZE)) / f64::from(size)).floor() as i32;
        let x = area_x * size + size / 2 - HALF_MAP_SIZE;
        let z = area_z * size + size / 2 - HALF_MAP_SIZE;
        Self::new(
            x,
            z,
            scale,
            tracking_position,
            unlimited_tracking,
            false,
            dimension,
            dimension_is_nether,
        )
    }

    /// Restores a saved map.
    pub fn from_persistent(
        persistent: PersistentMapData,
        dimension_is_nether: bool,
    ) -> io::Result<Self> {
        let dimension = persistent
            .dimension
            .parse::<Identifier>()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut data = Self::new(
            persistent.x_center,
            persistent.z_center,
            persistent.scale.clamp(0, MAX_SCALE as i8) as u8,
            persistent.tracking_position,
            persistent.unlimited_tracking,
            persistent.locked,
            dimension,
            dimension_is_nether,
        );
        if let Ok(colors) = <Box<[u8; MAP_COLOR_COUNT]>>::try_from(persistent.colors) {
            data.colors = colors;
        }
        for banner in persistent.banners {
            let banner = MapBanner::new(
                block_pos(banner.pos),
                DyeColor::from_serialized_name(&banner.color).unwrap_or(DyeColor::White),
                banner
                    .name
                    .as_deref()
                    .and_then(PersistentMapBanner::decode_name),
            );
            let id = banner.get_id();
            data.banner_markers.insert(id.clone(), banner.clone());
            data.add_decoration(
                banner.get_decoration(),
                None,
                &id,
                f64::from(banner.pos().x()),
                f64::from(banner.pos().z()),
                BANNER_ROTATION,
                banner.name().cloned(),
            );
        }
        for frame in persistent.frames {
            let frame = MapFrame::new(block_pos(frame.pos), frame.rotation, frame.entity_id);
            data.frame_markers.insert(frame.get_id(), frame);
            data.add_decoration(
                &vanilla_map_decoration_types::FRAME,
                None,
                &frame_key(frame.entity_id()),
                f64::from(frame.pos().x()),
                f64::from(frame.pos().z()),
                f64::from(frame.rotation()),
                None,
            );
        }
        Ok(data)
    }

    /// The saved form of this map.
    #[must_use]
    pub fn to_persistent(&self) -> PersistentMapData {
        PersistentMapData {
            dimension: self.dimension.to_string(),
            x_center: self.center_x,
            z_center: self.center_z,
            scale: self.scale as i8,
            colors: self.colors.to_vec(),
            tracking_position: self.tracking_position,
            unlimited_tracking: self.unlimited_tracking,
            locked: self.locked,
            banners: self
                .banner_markers
                .values()
                .map(|banner| PersistentMapBanner {
                    pos: block_pos_array(banner.pos()),
                    color: banner.color().serialized_name().to_owned(),
                    name: banner.name().map(PersistentMapBanner::encode_name),
                })
                .collect(),
            frames: self
                .frame_markers
                .values()
                .map(|frame| PersistentMapFrame {
                    pos: block_pos_array(frame.pos()),
                    rotation: frame.rotation(),
                    entity_id: frame.entity_id(),
                })
                .collect(),
        }
    }

    /// A locked copy for a cartography table: same colors and banners, no frames or viewers.
    #[must_use]
    pub fn locked(&self) -> Self {
        let mut result = Self::new(
            self.center_x,
            self.center_z,
            self.scale,
            self.tracking_position,
            self.unlimited_tracking,
            true,
            self.dimension.clone(),
            self.dimension_is_nether,
        );
        result.banner_markers.clone_from(&self.banner_markers);
        result.decorations.clone_from(&self.decorations);
        result.tracked_decoration_count = self.tracked_decoration_count;
        result.colors.copy_from_slice(self.colors.as_slice());
        result
    }

    /// A blank map one zoom level further out, covering this map's area.
    #[must_use]
    pub fn scaled(&self) -> Self {
        Self::create_fresh(
            f64::from(self.center_x),
            f64::from(self.center_z),
            (self.scale + 1).min(MAX_SCALE),
            self.tracking_position,
            self.unlimited_tracking,
            self.dimension.clone(),
            self.dimension_is_nether,
        )
    }

    /// Block x of the map center.
    #[must_use]
    pub const fn center_x(&self) -> i32 {
        self.center_x
    }

    /// Block z of the map center.
    #[must_use]
    pub const fn center_z(&self) -> i32 {
        self.center_z
    }

    /// The world key the map shows.
    #[must_use]
    pub const fn dimension(&self) -> &Identifier {
        &self.dimension
    }

    /// The zoom level; each pixel covers `1 << scale` blocks.
    #[must_use]
    pub const fn scale(&self) -> u8 {
        self.scale
    }

    /// Whether the map stopped updating its colors.
    #[must_use]
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Whether player markers are shown.
    #[must_use]
    pub const fn tracking_position(&self) -> bool {
        self.tracking_position
    }

    /// Whether markers stay on the edge however far away they are.
    #[must_use]
    pub const fn unlimited_tracking(&self) -> bool {
        self.unlimited_tracking
    }

    /// The packed colors, row by row.
    #[must_use]
    pub fn colors(&self) -> &[u8] {
        self.colors.as_slice()
    }

    /// The icons currently on the map, in vanilla's send order.
    pub fn get_decorations(&self) -> impl Iterator<Item = (&str, &MapDecoration)> {
        self.decorations
            .iter()
            .map(|(key, decoration)| (key.as_str(), decoration))
    }

    /// The banner markers on the map.
    pub fn get_banners(&self) -> impl Iterator<Item = &MapBanner> {
        self.banner_markers.values()
    }

    /// Whether more than `limit` counted markers are on the map.
    #[must_use]
    pub const fn is_tracked_count_over_limit(&self, limit: i32) -> bool {
        self.tracked_decoration_count > limit
    }

    /// Whether the map changed since it was last saved.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Marks the map as needing a save.
    pub const fn set_dirty(&mut self) {
        self.dirty = true;
    }

    pub(super) const fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// Updates markers for a player carrying `item_stack`, or viewing it in `placed_in_frame`.
    ///
    /// Vanilla iterates its holder list by index while removing from it, so the holder
    /// after a removed one is skipped that tick; Steel keeps that order.
    pub fn tick_carried_by(
        &mut self,
        ticking_player: &Arc<Player>,
        item_stack: &ItemStack,
        placed_in_frame: Option<&dyn ItemFrame>,
    ) {
        self.get_holding_player(ticking_player);

        let ticking_world = ticking_player.get_world();
        if !contains_map(ticking_player, item_stack) {
            self.remove_decoration(&ticking_player.plain_text_name());
        }

        let mut index = 0;
        while index < self.carried_by.len() {
            let holder = &self.carried_by[index];
            let other_player = holder.player();
            let other_name = holder.name().to_owned();
            let is_ticking_player = holder.is(ticking_player);
            let still_carrying = other_player.as_ref().is_some_and(|player| {
                !player.is_removed()
                    && (placed_in_frame.is_some() || contains_map(player, item_stack))
            });
            if !still_carrying {
                self.carried_by.remove(index);
                self.remove_decoration(&other_name);
            } else if let Some(player) = &other_player
                && placed_in_frame.is_none()
                && self.tracking_position
            {
                let world = player.get_world();
                if world.key == self.dimension {
                    let position = player.position();
                    self.add_decoration(
                        &vanilla_map_decoration_types::PLAYER,
                        Some(&world),
                        &other_name,
                        position.x,
                        position.z,
                        f64::from(player.rotation().0),
                        None,
                    );
                }
            }

            if !is_ticking_player
                && other_player
                    .as_deref()
                    .is_some_and(has_map_invisibility_item_equipped)
            {
                self.remove_decoration(&other_name);
            }
            index += 1;
        }

        if let Some(frame) = placed_in_frame
            && self.tracking_position
        {
            self.tick_frame_marker(frame, &ticking_world);
        }

        let Some(static_decorations) = item_stack.get(MAP_DECORATIONS) else {
            return;
        };
        for (id, entry) in static_decorations.decorations() {
            if !self.decorations.contains_key(id) {
                self.add_decoration(
                    entry.decoration_type().value(),
                    Some(&ticking_world),
                    id,
                    entry.x(),
                    entry.z(),
                    f64::from(entry.rotation()),
                    None,
                );
            }
        }
    }

    fn tick_frame_marker(&mut self, frame: &dyn ItemFrame, ticking_world: &World) {
        let pos = frame.pos();
        let rotation = frame.direction().get_2d_data_value() * FRAME_ROTATION_STEP;
        if let Some(existing) = self.frame_markers.get(&MapFrame::frame_id(pos)).copied()
            && frame.id() != existing.entity_id()
        {
            self.remove_decoration(&frame_key(existing.entity_id()));
        }

        let map_frame = MapFrame::new(pos, rotation, frame.id());
        self.add_decoration(
            &vanilla_map_decoration_types::FRAME,
            Some(ticking_world),
            &frame_key(frame.id()),
            f64::from(pos.x()),
            f64::from(pos.z()),
            f64::from(rotation),
            None,
        );
        let old_frame = self.frame_markers.insert(map_frame.get_id(), map_frame);
        if old_frame != Some(map_frame) {
            self.set_dirty();
        }
    }

    fn remove_decoration(&mut self, key: &str) {
        let decoration = self.decorations.shift_remove(key);
        if decoration.is_some_and(|decoration| decoration.decoration_type().track_count) {
            self.tracked_decoration_count -= 1;
        }
        self.set_decorations_dirty();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "keeps vanilla's addDecoration parameters explicit"
    )]
    fn add_decoration(
        &mut self,
        decoration_type: MapDecorationTypeRef,
        level: Option<&World>,
        key: &str,
        x_pos: f64,
        z_pos: f64,
        y_rot: f64,
        name: Option<TextComponent>,
    ) {
        let scaling = (1_i32 << self.scale) as f32;
        let x_delta_from_center = (x_pos - f64::from(self.center_x)) as f32 / scaling;
        let y_delta_from_center = (z_pos - f64::from(self.center_z)) as f32 / scaling;
        let Some(location) = self.calculate_decoration_location_and_type(
            decoration_type,
            level,
            y_rot,
            x_delta_from_center,
            y_delta_from_center,
        ) else {
            self.remove_decoration(key);
            return;
        };

        let new_decoration = MapDecoration::new(
            location.decoration_type,
            location.x,
            location.y,
            location.rot,
            name,
        );
        let previous = self
            .decorations
            .insert(key.to_owned(), new_decoration.clone());
        if previous.as_ref() == Some(&new_decoration) {
            return;
        }
        if previous.is_some_and(|previous| previous.decoration_type().track_count) {
            self.tracked_decoration_count -= 1;
        }
        if location.decoration_type.track_count {
            self.tracked_decoration_count += 1;
        }
        self.set_decorations_dirty();
    }

    fn calculate_decoration_location_and_type(
        &self,
        decoration_type: MapDecorationTypeRef,
        level: Option<&World>,
        y_rot: f64,
        x_delta_from_center: f32,
        y_delta_from_center: f32,
    ) -> Option<MapDecorationLocation> {
        let x = clamp_map_coordinate(x_delta_from_center);
        let y = clamp_map_coordinate(y_delta_from_center);
        if decoration_type.key == vanilla_map_decoration_types::PLAYER.key {
            let decoration_type = if is_inside_map(x_delta_from_center, y_delta_from_center) {
                decoration_type
            } else {
                self.decoration_type_for_player_outside_map(
                    x_delta_from_center,
                    y_delta_from_center,
                )?
            };
            return Some(MapDecorationLocation {
                decoration_type,
                x,
                y,
                rot: self.calculate_rotation(level, y_rot),
            });
        }

        if !is_inside_map(x_delta_from_center, y_delta_from_center) && !self.unlimited_tracking {
            return None;
        }
        Some(MapDecorationLocation {
            decoration_type,
            x,
            y,
            rot: self.calculate_rotation(level, y_rot),
        })
    }

    fn calculate_rotation(&self, level: Option<&World>, y_rot: f64) -> i8 {
        if self.dimension_is_nether
            && let Some(level) = level
        {
            let s = (level.game_time() / NETHER_SPIN_TICKS) as i32;
            let spin = s
                .wrapping_mul(s)
                .wrapping_mul(NETHER_SPIN_SQUARE_FACTOR)
                .wrapping_add(s.wrapping_mul(NETHER_SPIN_LINEAR_FACTOR));
            return ((spin >> NETHER_SPIN_SHIFT) & i32::from(ROTATION_MASK)) as i8;
        }

        let adjusted_y_rot = if y_rot < 0.0 {
            y_rot - ROTATION_ROUNDING_DEGREES
        } else {
            y_rot + ROTATION_ROUNDING_DEGREES
        };
        (adjusted_y_rot * ROTATION_STEPS / DEGREES_PER_TURN) as i32 as i8
    }

    fn decoration_type_for_player_outside_map(
        &self,
        x_delta_from_center: f32,
        y_delta_from_center: f32,
    ) -> Option<MapDecorationTypeRef> {
        let is_within_limits = x_delta_from_center.abs() < PLAYER_OFF_MAP_RANGE_LIMIT
            && y_delta_from_center.abs() < PLAYER_OFF_MAP_RANGE_LIMIT;
        if is_within_limits {
            Some(&vanilla_map_decoration_types::PLAYER_OFF_MAP)
        } else {
            self.unlimited_tracking
                .then_some(&vanilla_map_decoration_types::PLAYER_OFF_LIMITS)
        }
    }

    /// The next update for `player`, or `None` when it is not viewing this map or nothing changed.
    pub fn get_update_packet(&mut self, id: MapId, player: &Player) -> Option<CMapItemData> {
        let holder = self
            .carried_by
            .iter_mut()
            .find(|holder| holder.is(player))?;
        let color_patch = holder.take_color_patch(&self.colors);
        let decorations = holder.take_decorations_update().then(|| {
            self.decorations
                .values()
                .map(MapDecoration::to_packet_data)
                .collect()
        });
        if color_patch.is_none() && decorations.is_none() {
            return None;
        }
        Some(CMapItemData {
            map_id: id.id(),
            scale: self.scale as i8,
            locked: self.locked,
            decorations,
            color_patch,
        })
    }

    fn set_colors_dirty(&mut self, x: i32, y: i32) {
        self.set_dirty();
        for holder in &mut self.carried_by {
            holder.mark_colors_dirty(x, y);
        }
    }

    fn set_decorations_dirty(&mut self) {
        for holder in &mut self.carried_by {
            holder.mark_decorations_dirty();
        }
    }

    /// The viewer entry for `player`, created when missing.
    pub fn get_holding_player(&mut self, player: &Arc<Player>) -> &mut HoldingPlayer {
        let index = self
            .carried_by
            .iter()
            .position(|holder| holder.is(player))
            .unwrap_or_else(|| {
                self.carried_by.push(HoldingPlayer::new(player));
                self.carried_by.len() - 1
            });
        &mut self.carried_by[index]
    }

    /// Adds or removes the marker of the banner at `pos`; returns whether anything changed.
    pub fn toggle_banner(&mut self, level: &World, pos: BlockPos) -> bool {
        let x_pos = f64::from(pos.x()) + 0.5;
        let z_pos = f64::from(pos.z()) + 0.5;
        let scale = f64::from(1_i32 << self.scale);
        let xd = (x_pos - f64::from(self.center_x)) / scale;
        let yd = (z_pos - f64::from(self.center_z)) / scale;
        let half_size = f64::from(INSIDE_MAP_HALF_SIZE);
        if !(xd >= -half_size && yd >= -half_size && xd <= half_size && yd <= half_size) {
            return false;
        }
        let Some(banner) = MapBanner::from_world(level, pos) else {
            return false;
        };

        let id = banner.get_id();
        if self.banner_markers.get(&id) == Some(&banner) {
            self.banner_markers.shift_remove(&id);
            self.remove_decoration(&id);
            self.set_dirty();
            return true;
        }
        if self.is_tracked_count_over_limit(TRACKED_DECORATION_LIMIT) {
            return false;
        }
        let decoration_type = banner.get_decoration();
        let name = banner.name().cloned();
        self.banner_markers.insert(id.clone(), banner);
        self.add_decoration(
            decoration_type,
            Some(level),
            &id,
            x_pos,
            z_pos,
            BANNER_ROTATION,
            name,
        );
        self.set_dirty();
        true
    }

    /// Drops markers of banners in column (`x`, `z`) that changed or disappeared.
    pub fn check_banners(&mut self, level: &World, x: i32, z: i32) {
        let stale = self
            .banner_markers
            .iter()
            .filter(|(_, expected)| expected.pos().x() == x && expected.pos().z() == z)
            .filter(|(_, expected)| {
                MapBanner::from_world(level, expected.pos()).as_ref() != Some(*expected)
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in stale {
            self.banner_markers.shift_remove(&id);
            self.remove_decoration(&id);
            self.set_dirty();
        }
    }

    /// Forgets the frame at `pos` once it no longer shows this map.
    pub fn removed_from_frame(&mut self, pos: BlockPos, entity_id: i32) {
        self.remove_decoration(&frame_key(entity_id));
        self.frame_markers.shift_remove(&MapFrame::frame_id(pos));
        self.set_dirty();
    }

    /// Sets a pixel, returning whether it changed.
    pub fn update_color(&mut self, x: i32, y: i32, new_color: u8) -> bool {
        let Some(old_color) = color_index(x, y).map(|index| self.colors[index]) else {
            return false;
        };
        if old_color == new_color {
            return false;
        }
        self.set_color(x, y, new_color);
        true
    }

    /// Sets a pixel and queues it for viewers.
    pub fn set_color(&mut self, x: i32, y: i32, new_color: u8) {
        let Some(index) = color_index(x, y) else {
            return;
        };
        self.colors[index] = new_color;
        self.set_colors_dirty(x, y);
    }
}

/// Index of pixel (`x`, `y`), or `None` outside the map.
fn color_index(x: i32, y: i32) -> Option<usize> {
    ((0..MAP_SIZE).contains(&x) && (0..MAP_SIZE).contains(&y)).then(|| (x + y * MAP_SIZE) as usize)
}

/// Vanilla `mapMatcher`: the same map item showing the same map id.
fn contains_map(player: &Player, map_stack: &ItemStack) -> bool {
    let map_id = map_stack.get(MAP_ID);
    let inventory = player.inventory.lock();
    (0..inventory.get_container_size()).any(|slot| {
        let stack = inventory.get_item(slot);
        stack.is(map_stack.item()) && stack.get(MAP_ID) == map_id
    })
}

fn has_map_invisibility_item_equipped(player: &Player) -> bool {
    MAP_INVISIBILITY_SLOTS.into_iter().any(|slot| {
        let mut hidden = false;
        player.with_equipment_slot(slot, &mut |stack| {
            hidden = stack.item().has_tag(&ItemTag::MAP_INVISIBILITY_EQUIPMENT);
        });
        hidden
    })
}

fn is_inside_map(xd: f32, yd: f32) -> bool {
    xd >= -INSIDE_MAP_HALF_SIZE
        && yd >= -INSIDE_MAP_HALF_SIZE
        && xd <= INSIDE_MAP_HALF_SIZE
        && yd <= INSIDE_MAP_HALF_SIZE
}

fn clamp_map_coordinate(delta_from_center: f32) -> i8 {
    if delta_from_center <= -INSIDE_MAP_HALF_SIZE {
        MIN_DECORATION_COORDINATE
    } else if delta_from_center >= INSIDE_MAP_HALF_SIZE {
        MAX_DECORATION_COORDINATE
    } else {
        (f64::from(delta_from_center * HALF_PIXELS_PER_PIXEL) + 0.5) as i32 as i8
    }
}

fn frame_key(entity_id: i32) -> String {
    format!("frame-{entity_id}")
}

const fn block_pos(pos: [i32; 3]) -> BlockPos {
    BlockPos::new(pos[0], pos[1], pos[2])
}

const fn block_pos_array(pos: BlockPos) -> [i32; 3] {
    [pos.x(), pos.y(), pos.z()]
}
