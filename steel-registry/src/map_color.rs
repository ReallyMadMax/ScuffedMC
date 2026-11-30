//! Vanilla `MapColor`: the palette entries a block state shows on a map.
//!
//! Vanilla hardcodes this palette in `MapColor`; the per-state assignment comes
//! from the extracted block data.

/// One entry of vanilla's 64-slot map palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MapColor {
    /// Palette index, sent to clients as `id * 4 + brightness`.
    pub id: u8,
    /// Base RGB color, which clients shade by [`MapColorBrightness`].
    pub col: u32,
}

/// Number of palette slots; vanilla rejects ids outside `0..64`.
const MATERIAL_COLOR_COUNT: usize = 64;
/// Low bits of a packed color that hold the brightness id.
const BRIGHTNESS_MASK: u8 = 0b11;
/// Bits the palette id is shifted by in a packed color.
const BRIGHTNESS_BITS: u8 = 2;

impl MapColor {
    pub const NONE: Self = Self::new(0, 0);
    pub const GRASS: Self = Self::new(1, 8_368_696);
    pub const SAND: Self = Self::new(2, 16_247_203);
    pub const WOOL: Self = Self::new(3, 13_092_807);
    pub const FIRE: Self = Self::new(4, 16_711_680);
    pub const ICE: Self = Self::new(5, 10_526_975);
    pub const METAL: Self = Self::new(6, 10_987_431);
    pub const PLANT: Self = Self::new(7, 31_744);
    pub const SNOW: Self = Self::new(8, 16_777_215);
    pub const CLAY: Self = Self::new(9, 10_791_096);
    pub const DIRT: Self = Self::new(10, 9_923_917);
    pub const STONE: Self = Self::new(11, 7_368_816);
    pub const WATER: Self = Self::new(12, 4_210_943);
    pub const WOOD: Self = Self::new(13, 9_402_184);
    pub const QUARTZ: Self = Self::new(14, 16_776_437);
    pub const COLOR_ORANGE: Self = Self::new(15, 14_188_339);
    pub const COLOR_MAGENTA: Self = Self::new(16, 11_685_080);
    pub const COLOR_LIGHT_BLUE: Self = Self::new(17, 6_724_056);
    pub const COLOR_YELLOW: Self = Self::new(18, 15_066_419);
    pub const COLOR_LIGHT_GREEN: Self = Self::new(19, 8_375_321);
    pub const COLOR_PINK: Self = Self::new(20, 15_892_389);
    pub const COLOR_GRAY: Self = Self::new(21, 5_000_268);
    pub const COLOR_LIGHT_GRAY: Self = Self::new(22, 10_066_329);
    pub const COLOR_CYAN: Self = Self::new(23, 5_013_401);
    pub const COLOR_PURPLE: Self = Self::new(24, 8_339_378);
    pub const COLOR_BLUE: Self = Self::new(25, 3_361_970);
    pub const COLOR_BROWN: Self = Self::new(26, 6_704_179);
    pub const COLOR_GREEN: Self = Self::new(27, 6_717_235);
    pub const COLOR_RED: Self = Self::new(28, 10_040_115);
    pub const COLOR_BLACK: Self = Self::new(29, 1_644_825);
    pub const GOLD: Self = Self::new(30, 16_445_005);
    pub const DIAMOND: Self = Self::new(31, 6_085_589);
    pub const LAPIS: Self = Self::new(32, 4_882_687);
    pub const EMERALD: Self = Self::new(33, 55_610);
    pub const PODZOL: Self = Self::new(34, 8_476_209);
    pub const NETHER: Self = Self::new(35, 7_340_544);
    pub const TERRACOTTA_WHITE: Self = Self::new(36, 13_742_497);
    pub const TERRACOTTA_ORANGE: Self = Self::new(37, 10_441_252);
    pub const TERRACOTTA_MAGENTA: Self = Self::new(38, 9_787_244);
    pub const TERRACOTTA_LIGHT_BLUE: Self = Self::new(39, 7_367_818);
    pub const TERRACOTTA_YELLOW: Self = Self::new(40, 12_223_780);
    pub const TERRACOTTA_LIGHT_GREEN: Self = Self::new(41, 6_780_213);
    pub const TERRACOTTA_PINK: Self = Self::new(42, 10_505_550);
    pub const TERRACOTTA_GRAY: Self = Self::new(43, 3_746_083);
    pub const TERRACOTTA_LIGHT_GRAY: Self = Self::new(44, 8_874_850);
    pub const TERRACOTTA_CYAN: Self = Self::new(45, 5_725_276);
    pub const TERRACOTTA_PURPLE: Self = Self::new(46, 8_014_168);
    pub const TERRACOTTA_BLUE: Self = Self::new(47, 4_996_700);
    pub const TERRACOTTA_BROWN: Self = Self::new(48, 4_993_571);
    pub const TERRACOTTA_GREEN: Self = Self::new(49, 5_001_770);
    pub const TERRACOTTA_RED: Self = Self::new(50, 9_321_518);
    pub const TERRACOTTA_BLACK: Self = Self::new(51, 2_430_480);
    pub const CRIMSON_NYLIUM: Self = Self::new(52, 12_398_641);
    pub const CRIMSON_STEM: Self = Self::new(53, 9_715_553);
    pub const CRIMSON_HYPHAE: Self = Self::new(54, 6_035_741);
    pub const WARPED_NYLIUM: Self = Self::new(55, 1_474_182);
    pub const WARPED_STEM: Self = Self::new(56, 3_837_580);
    pub const WARPED_HYPHAE: Self = Self::new(57, 5_647_422);
    pub const WARPED_WART_BLOCK: Self = Self::new(58, 1_356_933);
    pub const DEEPSLATE: Self = Self::new(59, 6_579_300);
    pub const RAW_IRON: Self = Self::new(60, 14_200_723);
    pub const GLOW_LICHEN: Self = Self::new(61, 8_365_974);

    /// Vanilla `MATERIAL_COLORS`, indexed by id; unassigned slots hold [`Self::NONE`].
    const MATERIAL_COLORS: [Self; MATERIAL_COLOR_COUNT] = {
        let registered = [
            Self::NONE,
            Self::GRASS,
            Self::SAND,
            Self::WOOL,
            Self::FIRE,
            Self::ICE,
            Self::METAL,
            Self::PLANT,
            Self::SNOW,
            Self::CLAY,
            Self::DIRT,
            Self::STONE,
            Self::WATER,
            Self::WOOD,
            Self::QUARTZ,
            Self::COLOR_ORANGE,
            Self::COLOR_MAGENTA,
            Self::COLOR_LIGHT_BLUE,
            Self::COLOR_YELLOW,
            Self::COLOR_LIGHT_GREEN,
            Self::COLOR_PINK,
            Self::COLOR_GRAY,
            Self::COLOR_LIGHT_GRAY,
            Self::COLOR_CYAN,
            Self::COLOR_PURPLE,
            Self::COLOR_BLUE,
            Self::COLOR_BROWN,
            Self::COLOR_GREEN,
            Self::COLOR_RED,
            Self::COLOR_BLACK,
            Self::GOLD,
            Self::DIAMOND,
            Self::LAPIS,
            Self::EMERALD,
            Self::PODZOL,
            Self::NETHER,
            Self::TERRACOTTA_WHITE,
            Self::TERRACOTTA_ORANGE,
            Self::TERRACOTTA_MAGENTA,
            Self::TERRACOTTA_LIGHT_BLUE,
            Self::TERRACOTTA_YELLOW,
            Self::TERRACOTTA_LIGHT_GREEN,
            Self::TERRACOTTA_PINK,
            Self::TERRACOTTA_GRAY,
            Self::TERRACOTTA_LIGHT_GRAY,
            Self::TERRACOTTA_CYAN,
            Self::TERRACOTTA_PURPLE,
            Self::TERRACOTTA_BLUE,
            Self::TERRACOTTA_BROWN,
            Self::TERRACOTTA_GREEN,
            Self::TERRACOTTA_RED,
            Self::TERRACOTTA_BLACK,
            Self::CRIMSON_NYLIUM,
            Self::CRIMSON_STEM,
            Self::CRIMSON_HYPHAE,
            Self::WARPED_NYLIUM,
            Self::WARPED_STEM,
            Self::WARPED_HYPHAE,
            Self::WARPED_WART_BLOCK,
            Self::DEEPSLATE,
            Self::RAW_IRON,
            Self::GLOW_LICHEN,
        ];
        let mut colors = [Self::NONE; MATERIAL_COLOR_COUNT];
        let mut index = 0;
        while index < registered.len() {
            colors[registered[index].id as usize] = registered[index];
            index += 1;
        }
        colors
    };

    const fn new(id: u8, col: u32) -> Self {
        Self { id, col }
    }

    /// Returns the palette entry for `id`, or [`Self::NONE`] for an unassigned id
    /// (vanilla `byIdUnsafe`).
    #[must_use]
    pub const fn by_id(id: u8) -> Self {
        if (id as usize) < MATERIAL_COLOR_COUNT {
            Self::MATERIAL_COLORS[id as usize]
        } else {
            Self::NONE
        }
    }

    /// Returns the byte a map stores for this color at `brightness`.
    #[must_use]
    pub const fn get_packed_id(self, brightness: MapColorBrightness) -> u8 {
        self.id << BRIGHTNESS_BITS | brightness.id() & BRIGHTNESS_MASK
    }
}

/// Vanilla `MapColor.Brightness`: the shade a map pixel is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MapColorBrightness {
    Low,
    Normal,
    High,
    Lowest,
}

impl MapColorBrightness {
    /// The id packed into the low bits of a map color.
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Normal => 1,
            Self::High => 2,
            Self::Lowest => 3,
        }
    }

    /// The factor out of 255 clients scale the base color by.
    #[must_use]
    pub const fn modifier(self) -> u8 {
        match self {
            Self::Low => 180,
            Self::Normal => 220,
            Self::High => 255,
            Self::Lowest => 135,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::blocks::block_state_ext::BlockStateExt as _;
    use crate::blocks::properties::{Axis, BedPart, BlockStateProperties};
    use crate::{init_vanilla_registry, vanilla_blocks};

    use super::{MapColor, MapColorBrightness};

    #[test]
    fn packed_ids_hold_the_palette_id_above_the_brightness() {
        assert_eq!(
            MapColor::WATER.get_packed_id(MapColorBrightness::Normal),
            49
        );
        assert_eq!(
            MapColor::GLOW_LICHEN.get_packed_id(MapColorBrightness::Lowest),
            247
        );
        assert_eq!(MapColor::by_id(62), MapColor::NONE);
        assert_eq!(MapColor::by_id(u8::MAX), MapColor::NONE);
    }

    #[test]
    fn block_states_use_their_extracted_per_state_colors() {
        init_vanilla_registry();
        let upright_log = vanilla_blocks::OAK_LOG
            .default_state()
            .set_value(&BlockStateProperties::AXIS, Axis::Y);
        let sideways_log = upright_log.set_value(&BlockStateProperties::AXIS, Axis::X);
        let bed_foot = vanilla_blocks::WHITE_BED
            .default_state()
            .set_value(&BlockStateProperties::BED_PART, BedPart::Foot);
        let bed_head = bed_foot.set_value(&BlockStateProperties::BED_PART, BedPart::Head);

        assert_eq!(upright_log.get_map_color(), MapColor::WOOD);
        assert_eq!(sideways_log.get_map_color(), MapColor::PODZOL);
        assert_eq!(bed_foot.get_map_color(), MapColor::SNOW);
        assert_eq!(bed_head.get_map_color(), MapColor::WOOL);
        assert_eq!(
            vanilla_blocks::AIR.default_state().get_map_color(),
            MapColor::NONE
        );
    }
}
