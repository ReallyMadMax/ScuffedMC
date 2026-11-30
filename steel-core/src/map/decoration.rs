//! Map icons and the markers that place them.

use std::ptr;

use steel_protocol::packets::game::MapDecorationData;
use steel_registry::DyeColor;
use steel_registry::map_decoration_type::MapDecorationTypeRef;
use steel_registry::vanilla_map_decoration_types;
use steel_utils::{BlockPos, Downcast as _};
use text_components::TextComponent;

use crate::block_entity::entities::BannerBlockEntity;
use crate::nameable::Nameable as _;
use crate::world::World;

/// Mask applied to decoration rotations, which count sixteenths of a turn.
pub(super) const ROTATION_MASK: i8 = 15;

/// Vanilla `MapDecoration`: one icon, in half-pixels from the map center.
#[derive(Debug, Clone)]
pub struct MapDecoration {
    decoration_type: MapDecorationTypeRef,
    x: i8,
    y: i8,
    rot: i8,
    name: Option<TextComponent>,
}

impl PartialEq for MapDecoration {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self.decoration_type, other.decoration_type)
            && self.x == other.x
            && self.y == other.y
            && self.rot == other.rot
            && self.name == other.name
    }
}

impl MapDecoration {
    /// Creates a decoration; the rotation wraps into one turn.
    #[must_use]
    pub const fn new(
        decoration_type: MapDecorationTypeRef,
        x: i8,
        y: i8,
        rot: i8,
        name: Option<TextComponent>,
    ) -> Self {
        Self {
            decoration_type,
            x,
            y,
            rot: rot & ROTATION_MASK,
            name,
        }
    }

    /// The registered icon type.
    #[must_use]
    pub const fn decoration_type(&self) -> MapDecorationTypeRef {
        self.decoration_type
    }

    /// Horizontal position in half-pixels from the map center.
    #[must_use]
    pub const fn x(&self) -> i8 {
        self.x
    }

    /// Vertical position in half-pixels from the map center.
    #[must_use]
    pub const fn y(&self) -> i8 {
        self.y
    }

    /// Rotation in sixteenths of a turn.
    #[must_use]
    pub const fn rot(&self) -> i8 {
        self.rot
    }

    /// The label shown under the icon.
    #[must_use]
    pub const fn name(&self) -> Option<&TextComponent> {
        self.name.as_ref()
    }

    pub(super) fn to_packet_data(&self) -> MapDecorationData {
        MapDecorationData {
            decoration_type: self.decoration_type,
            x: self.x,
            y: self.y,
            rot: self.rot,
            name: self.name.clone(),
        }
    }
}

/// Vanilla `MapBanner`: a banner a player marked on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapBanner {
    pos: BlockPos,
    color: DyeColor,
    name: Option<TextComponent>,
}

impl MapBanner {
    /// Creates a banner marker.
    #[must_use]
    pub const fn new(pos: BlockPos, color: DyeColor, name: Option<TextComponent>) -> Self {
        Self { pos, color, name }
    }

    /// Reads the banner at `pos`, or `None` when there is no banner block entity there.
    #[must_use]
    pub fn from_world(world: &World, pos: BlockPos) -> Option<Self> {
        let block_entity = world.get_block_entity(pos)?;
        let banner = block_entity.downcast_ref::<BannerBlockEntity>()?;
        Some(Self::new(
            pos,
            banner.get_base_color(),
            banner.custom_name(),
        ))
    }

    /// The banner block position.
    #[must_use]
    pub const fn pos(&self) -> BlockPos {
        self.pos
    }

    /// The banner's base color.
    #[must_use]
    pub const fn color(&self) -> DyeColor {
        self.color
    }

    /// The banner's custom name.
    #[must_use]
    pub const fn name(&self) -> Option<&TextComponent> {
        self.name.as_ref()
    }

    /// The icon for this banner's color.
    #[must_use]
    pub const fn get_decoration(&self) -> MapDecorationTypeRef {
        match self.color {
            DyeColor::White => &vanilla_map_decoration_types::BANNER_WHITE,
            DyeColor::Orange => &vanilla_map_decoration_types::BANNER_ORANGE,
            DyeColor::Magenta => &vanilla_map_decoration_types::BANNER_MAGENTA,
            DyeColor::LightBlue => &vanilla_map_decoration_types::BANNER_LIGHT_BLUE,
            DyeColor::Yellow => &vanilla_map_decoration_types::BANNER_YELLOW,
            DyeColor::Lime => &vanilla_map_decoration_types::BANNER_LIME,
            DyeColor::Pink => &vanilla_map_decoration_types::BANNER_PINK,
            DyeColor::Gray => &vanilla_map_decoration_types::BANNER_GRAY,
            DyeColor::LightGray => &vanilla_map_decoration_types::BANNER_LIGHT_GRAY,
            DyeColor::Cyan => &vanilla_map_decoration_types::BANNER_CYAN,
            DyeColor::Purple => &vanilla_map_decoration_types::BANNER_PURPLE,
            DyeColor::Blue => &vanilla_map_decoration_types::BANNER_BLUE,
            DyeColor::Brown => &vanilla_map_decoration_types::BANNER_BROWN,
            DyeColor::Green => &vanilla_map_decoration_types::BANNER_GREEN,
            DyeColor::Red => &vanilla_map_decoration_types::BANNER_RED,
            DyeColor::Black => &vanilla_map_decoration_types::BANNER_BLACK,
        }
    }

    /// The key of this banner's marker and decoration.
    #[must_use]
    pub fn get_id(&self) -> String {
        format!("banner-{},{},{}", self.pos.x(), self.pos.y(), self.pos.z())
    }
}

/// Vanilla `MapFrame`: an item frame showing the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapFrame {
    pos: BlockPos,
    rotation: i32,
    entity_id: i32,
}

impl MapFrame {
    /// Creates a frame marker.
    #[must_use]
    pub const fn new(pos: BlockPos, rotation: i32, entity_id: i32) -> Self {
        Self {
            pos,
            rotation,
            entity_id,
        }
    }

    /// The block position the frame hangs in.
    #[must_use]
    pub const fn pos(&self) -> BlockPos {
        self.pos
    }

    /// The frame facing in degrees.
    #[must_use]
    pub const fn rotation(&self) -> i32 {
        self.rotation
    }

    /// The frame's session entity id.
    #[must_use]
    pub const fn entity_id(&self) -> i32 {
        self.entity_id
    }

    /// The key of this frame's marker.
    #[must_use]
    pub fn get_id(&self) -> String {
        Self::frame_id(self.pos)
    }

    /// The marker key of a frame at `pos`.
    #[must_use]
    pub fn frame_id(pos: BlockPos) -> String {
        format!("frame-{},{},{}", pos.x(), pos.y(), pos.z())
    }
}
