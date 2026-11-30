//! Vanilla `TropicalFish.Variant`: a pattern and two colors, packed into one int.

use steel_registry::DyeColor;
use steel_registry::entity_variant::TropicalFishPattern;
use steel_utils::random::Random;

/// Bits of the packed variant holding the pattern's packed id.
const PATTERN_MASK: i32 = 0xFFFF;
/// Bits each packed color takes.
const COLOR_MASK: i32 = 0xFF;
const BASE_COLOR_SHIFT: i32 = 16;
const PATTERN_COLOR_SHIFT: i32 = 24;
/// Vanilla `TropicalFish.finalizeSpawn`: this share of spawn groups take a common variant
/// and school; the rest are lone fish of a random variant.
const COMMON_VARIANT_CHANCE: f32 = 0.9;

/// A tropical fish's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TropicalFishVariant {
    /// The body shape and its markings.
    pub pattern: TropicalFishPattern,
    /// The body color.
    pub base_color: DyeColor,
    /// The markings' color.
    pub pattern_color: DyeColor,
}

impl TropicalFishVariant {
    /// Vanilla `TropicalFish.DEFAULT_VARIANT`.
    pub const DEFAULT: Self = Self::new(TropicalFishPattern::Kob, DyeColor::White, DyeColor::White);

    /// Vanilla `TropicalFish.COMMON_VARIANTS`, in vanilla's order: index `i` is named by the
    /// `entity.minecraft.tropical_fish.predefined.<i>` translation.
    pub const COMMON_VARIANTS: [Self; 22] = [
        Self::new(
            TropicalFishPattern::Stripey,
            DyeColor::Orange,
            DyeColor::Gray,
        ),
        Self::new(TropicalFishPattern::Flopper, DyeColor::Gray, DyeColor::Gray),
        Self::new(TropicalFishPattern::Flopper, DyeColor::Gray, DyeColor::Blue),
        Self::new(
            TropicalFishPattern::Clayfish,
            DyeColor::White,
            DyeColor::Gray,
        ),
        Self::new(
            TropicalFishPattern::Sunstreak,
            DyeColor::Blue,
            DyeColor::Gray,
        ),
        Self::new(TropicalFishPattern::Kob, DyeColor::Orange, DyeColor::White),
        Self::new(
            TropicalFishPattern::Spotty,
            DyeColor::Pink,
            DyeColor::LightBlue,
        ),
        Self::new(
            TropicalFishPattern::Blockfish,
            DyeColor::Purple,
            DyeColor::Yellow,
        ),
        Self::new(
            TropicalFishPattern::Clayfish,
            DyeColor::White,
            DyeColor::Red,
        ),
        Self::new(
            TropicalFishPattern::Spotty,
            DyeColor::White,
            DyeColor::Yellow,
        ),
        Self::new(
            TropicalFishPattern::Glitter,
            DyeColor::White,
            DyeColor::Gray,
        ),
        Self::new(
            TropicalFishPattern::Clayfish,
            DyeColor::White,
            DyeColor::Orange,
        ),
        Self::new(TropicalFishPattern::Dasher, DyeColor::Cyan, DyeColor::Pink),
        Self::new(
            TropicalFishPattern::Brinely,
            DyeColor::Lime,
            DyeColor::LightBlue,
        ),
        Self::new(TropicalFishPattern::Betty, DyeColor::Red, DyeColor::White),
        Self::new(TropicalFishPattern::Snooper, DyeColor::Gray, DyeColor::Red),
        Self::new(
            TropicalFishPattern::Blockfish,
            DyeColor::Red,
            DyeColor::White,
        ),
        Self::new(
            TropicalFishPattern::Flopper,
            DyeColor::White,
            DyeColor::Yellow,
        ),
        Self::new(TropicalFishPattern::Kob, DyeColor::Red, DyeColor::White),
        Self::new(
            TropicalFishPattern::Sunstreak,
            DyeColor::Gray,
            DyeColor::White,
        ),
        Self::new(
            TropicalFishPattern::Dasher,
            DyeColor::Cyan,
            DyeColor::Yellow,
        ),
        Self::new(
            TropicalFishPattern::Flopper,
            DyeColor::Yellow,
            DyeColor::Yellow,
        ),
    ];

    /// A variant of `pattern` in the two colors.
    #[must_use]
    pub const fn new(
        pattern: TropicalFishPattern,
        base_color: DyeColor,
        pattern_color: DyeColor,
    ) -> Self {
        Self {
            pattern,
            base_color,
            pattern_color,
        }
    }

    /// Vanilla `TropicalFish.packVariant`.
    #[must_use]
    pub const fn packed_id(self) -> i32 {
        (self.pattern.id() & PATTERN_MASK)
            | (self.base_color.id() & COLOR_MASK) << BASE_COLOR_SHIFT
            | (self.pattern_color.id() & COLOR_MASK) << PATTERN_COLOR_SHIFT
    }

    /// Vanilla `Variant(int)`: unknown patterns and colors fall back to kob and white.
    #[must_use]
    pub const fn from_packed_id(packed_id: i32) -> Self {
        Self::new(
            TropicalFishPattern::by_id(packed_id & PATTERN_MASK),
            DyeColor::by_id(packed_id >> BASE_COLOR_SHIFT & COLOR_MASK),
            DyeColor::by_id(packed_id >> PATTERN_COLOR_SHIFT & COLOR_MASK),
        )
    }

    /// This variant with another pattern (vanilla `setPattern`).
    #[must_use]
    pub const fn with_pattern(self, pattern: TropicalFishPattern) -> Self {
        Self::new(pattern, self.base_color, self.pattern_color)
    }

    /// This variant with another body color (vanilla `setBaseColor`).
    #[must_use]
    pub const fn with_base_color(self, base_color: DyeColor) -> Self {
        Self::new(self.pattern, base_color, self.pattern_color)
    }

    /// This variant with another markings color (vanilla `setPatternColor`).
    #[must_use]
    pub const fn with_pattern_color(self, pattern_color: DyeColor) -> Self {
        Self::new(self.pattern, self.base_color, pattern_color)
    }

    /// Vanilla `TropicalFish.finalizeSpawn` for a fish without a group's variant: usually a
    /// common variant the rest of the group shares, otherwise a lone fish of any look.
    /// Returns the variant and whether it schools.
    pub(crate) fn roll_spawn_variant(random: &mut impl Random) -> (Self, bool) {
        if random.next_f32() < COMMON_VARIANT_CHANCE {
            let index = random.next_i32_bounded(Self::COMMON_VARIANTS.len() as i32) as usize;
            return (Self::COMMON_VARIANTS[index], true);
        }
        let pattern = TropicalFishPattern::VALUES
            [random.next_i32_bounded(TropicalFishPattern::VALUES.len() as i32) as usize];
        let base_color =
            DyeColor::VALUES[random.next_i32_bounded(DyeColor::VALUES.len() as i32) as usize];
        let pattern_color =
            DyeColor::VALUES[random.next_i32_bounded(DyeColor::VALUES.len() as i32) as usize];
        (Self::new(pattern, base_color, pattern_color), false)
    }
}

impl Default for TropicalFishVariant {
    fn default() -> Self {
        Self::DEFAULT
    }
}
