//! Clientbound map item data packet.

use std::io::{Result, Write};

use steel_macros::ClientPacket;
use steel_registry::RegistryEntry as _;
use steel_registry::map_decoration_type::MapDecorationTypeRef;
use steel_registry::packets::play::C_MAP_ITEM_DATA;
use steel_utils::{codec::VarInt, serial::WriteTo};
use text_components::TextComponent;

/// Width byte vanilla writes when a map update carries no color patch.
const NO_COLOR_PATCH: u8 = 0;

/// Sends a map's decorations and/or a rectangle of its colors to one client.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Play = C_MAP_ITEM_DATA)]
pub struct CMapItemData {
    pub map_id: i32,
    pub scale: i8,
    pub locked: bool,
    /// Every decoration on the map, or `None` to keep the client's current ones.
    pub decorations: Option<Vec<MapDecorationData>>,
    pub color_patch: Option<MapColorPatch>,
}

/// One icon drawn on a map.
#[derive(Clone, Debug)]
pub struct MapDecorationData {
    pub decoration_type: MapDecorationTypeRef,
    /// Horizontal position in half-pixels from the map center.
    pub x: i8,
    /// Vertical position in half-pixels from the map center.
    pub y: i8,
    /// Rotation in sixteenths of a turn.
    pub rot: i8,
    pub name: Option<TextComponent>,
}

/// A rectangle of packed map colors, stored row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapColorPatch {
    pub start_x: u8,
    pub start_y: u8,
    pub width: u8,
    pub height: u8,
    pub map_colors: Vec<u8>,
}

impl WriteTo for CMapItemData {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        VarInt(self.map_id).write(writer)?;
        self.scale.write(writer)?;
        self.locked.write(writer)?;
        self.decorations.write(writer)?;
        // Vanilla `MapPatch.STREAM_CODEC` uses a zero width instead of an option flag.
        match &self.color_patch {
            Some(patch) => patch.write(writer),
            None => NO_COLOR_PATCH.write(writer),
        }
    }
}

impl WriteTo for MapDecorationData {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        VarInt(self.decoration_type.id() as i32).write(writer)?;
        self.x.write(writer)?;
        self.y.write(writer)?;
        self.rot.write(writer)?;
        self.name.write(writer)
    }
}

impl WriteTo for MapColorPatch {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        self.width.write(writer)?;
        self.height.write(writer)?;
        self.start_x.write(writer)?;
        self.start_y.write(writer)?;
        self.map_colors.write(writer)
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{init_vanilla_registry, vanilla_map_decoration_types};
    use steel_utils::serial::WriteTo as _;
    use text_components::TextComponent;

    use super::{CMapItemData, MapColorPatch, MapDecorationData};

    fn encode(packet: &CMapItemData) -> Vec<u8> {
        let mut bytes = Vec::new();
        packet.write(&mut bytes).expect("packet should encode");
        bytes
    }

    #[test]
    fn decorations_and_patch_use_vanilla_stream_codecs() {
        init_vanilla_registry();
        let packet = CMapItemData {
            map_id: 300,
            scale: 2,
            locked: true,
            decorations: Some(vec![MapDecorationData {
                decoration_type: &vanilla_map_decoration_types::FRAME,
                x: -3,
                y: 4,
                rot: 15,
                name: None,
            }]),
            color_patch: Some(MapColorPatch {
                start_x: 1,
                start_y: 2,
                width: 2,
                height: 1,
                map_colors: vec![7, 9],
            }),
        };

        assert_eq!(
            encode(&packet),
            vec![
                0xAC, 0x02, // map id 300
                2,    // scale
                1,    // locked
                1, 1, // present decoration list of one
                1, 0xFD, 4, 15, 0, // frame (id 1), x, y, rotation, no name
                2, 1, 1, 2, // width, height, start x, start y
                2, 7, 9, // colors
            ]
        );
    }

    #[test]
    fn absent_parts_write_an_empty_option_and_a_zero_width() {
        init_vanilla_registry();
        let name = TextComponent::plain("Base");
        let mut packet = CMapItemData {
            map_id: 0,
            scale: 0,
            locked: false,
            decorations: None,
            color_patch: None,
        };
        assert_eq!(encode(&packet), vec![0, 0, 0, 0, 0]);

        packet.decorations = Some(vec![MapDecorationData {
            decoration_type: &vanilla_map_decoration_types::PLAYER,
            x: 0,
            y: 0,
            rot: 0,
            name: Some(name.clone()),
        }]);
        let mut expected = vec![0, 0, 0, 1, 1, 0, 0, 0, 0, 1];
        name.write(&mut expected).expect("name should encode");
        expected.push(0);
        assert_eq!(encode(&packet), expected);
    }
}
