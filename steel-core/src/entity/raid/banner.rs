//! Vanilla `Raid.getOminousBannerInstance`: the banner raid captains wear.

use steel_registry::banner_pattern::BannerPattern;
use steel_registry::data_components::components::{Rarity, TooltipDisplay};
use steel_registry::data_components::vanilla_components::{
    BANNER_PATTERNS, ITEM_NAME, RARITY, TOOLTIP_DISPLAY,
};
use steel_registry::data_components::{BannerPatternLayer, BannerPatternLayers};
use steel_registry::item_stack::ItemStack;
use steel_registry::{DyeColor, RegistryHolder, vanilla_banner_patterns, vanilla_items};
use steel_utils::translations;
use text_components::TextComponent;

/// Vanilla `getBannerComponentPatch`'s layers, bottom first.
fn ominous_layers() -> [(&'static BannerPattern, DyeColor); 8] {
    [
        (&vanilla_banner_patterns::RHOMBUS, DyeColor::Cyan),
        (&vanilla_banner_patterns::STRIPE_BOTTOM, DyeColor::LightGray),
        (&vanilla_banner_patterns::STRIPE_CENTER, DyeColor::Gray),
        (&vanilla_banner_patterns::BORDER, DyeColor::LightGray),
        (&vanilla_banner_patterns::STRIPE_MIDDLE, DyeColor::Black),
        (
            &vanilla_banner_patterns::HALF_HORIZONTAL,
            DyeColor::LightGray,
        ),
        (&vanilla_banner_patterns::CIRCLE, DyeColor::LightGray),
        (&vanilla_banner_patterns::BORDER, DyeColor::Black),
    ]
}

/// Vanilla `Raid.getOminousBannerInstance`: a white banner with the illager pattern,
/// named "Ominous Banner", uncommon, its patterns hidden from the tooltip.
#[must_use]
pub fn ominous_banner() -> ItemStack {
    let mut banner = ItemStack::new(&vanilla_items::WHITE_BANNER);
    let layers = ominous_layers()
        .into_iter()
        .map(|(pattern, color)| BannerPatternLayer::new(RegistryHolder::reference(pattern), color))
        .collect();
    banner.set(BANNER_PATTERNS, BannerPatternLayers::new(layers));
    banner.set(
        TOOLTIP_DISPLAY,
        TooltipDisplay::DEFAULT.with_hidden(BANNER_PATTERNS, true),
    );
    banner.set(
        ITEM_NAME,
        TextComponent::translated(translations::BLOCK_MINECRAFT_OMINOUS_BANNER.msg()),
    );
    banner.set(RARITY, Rarity::Uncommon);
    banner
}

/// Vanilla `ItemStack.matches(stack, Raid.getOminousBannerInstance(...))`.
#[must_use]
pub fn is_ominous_banner(stack: &ItemStack) -> bool {
    ItemStack::matches(stack, &ominous_banner())
}

#[cfg(test)]
mod tests {
    use steel_registry::data_components::vanilla_components::BANNER_PATTERNS;
    use steel_registry::init_vanilla_registry;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::vanilla_items;

    use super::{is_ominous_banner, ominous_banner};

    #[test]
    fn the_ominous_banner_has_eight_layers_and_matches_itself() {
        init_vanilla_registry();
        let banner = ominous_banner();
        assert!(banner.is(&vanilla_items::WHITE_BANNER));
        assert_eq!(
            banner
                .get(BANNER_PATTERNS)
                .map(|layers| layers.layers().len()),
            Some(8)
        );
        assert!(is_ominous_banner(&banner));
    }

    #[test]
    fn a_plain_white_banner_is_not_ominous() {
        init_vanilla_registry();
        assert!(!is_ominous_banner(&ItemStack::new(
            &vanilla_items::WHITE_BANNER
        )));
    }
}
