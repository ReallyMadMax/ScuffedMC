//! A sigil carries the chosen material, not an arbitrary item stack. Its source
//! is consumed when inscribed, including normal crafting remainders.
use super::{
    CUSTOM_DATA, CUSTOM_NAME, CustomData, Deserialize, ENCHANTMENT_GLINT_OVERRIDE, ItemLore,
    ItemStack, LORE, NbtCompound, Rune, Serialize, TextComponent, Wood, i,
};
use text_components::Modifier as _;
use text_components::format::Color;

const SIGIL: &str = "ancestry_sigil_v1";

#[derive(Default, Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Tier {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
    Mythic,
    Divine,
    Unique,
}

impl Tier {
    pub fn color(self) -> Color {
        match self {
            Self::Common => Color::White,
            Self::Uncommon => Color::Green,
            Self::Rare => Color::Rgb(95, 165, 255),
            Self::Epic => Color::Rgb(198, 123, 255),
            Self::Legendary => Color::Gold,
            Self::Mythic => Color::Rgb(255, 94, 153),
            Self::Divine => Color::Aqua,
            Self::Unique => Color::Rgb(255, 225, 155),
        }
    }
    pub const fn steps(self) -> u32 {
        self as u32
    }
    /// Unmodified single-element impact in health points, separate from effect scaling.
    pub(super) const fn impact_damage(self) -> f32 {
        match self {
            Self::Common => 4.,
            Self::Uncommon => 5.,
            Self::Rare => 7.,
            Self::Epic => 10.,
            Self::Legendary => 15.,
            Self::Mythic => 22.,
            Self::Divine => 24.,
            Self::Unique => 26.,
        }
    }
    pub fn scale(self) -> f64 {
        const UNIQUE_MULTIPLIER: f64 = 10.;
        UNIQUE_MULTIPLIER.powf(f64::from(self.steps()) / f64::from(Self::Unique.steps()))
    }
    pub(super) fn catalyst(stack: &ItemStack) -> Option<Self> {
        [
            (&i::EMERALD, Self::Uncommon),
            (&i::DIAMOND, Self::Rare),
            (&i::ECHO_SHARD, Self::Epic),
            (&i::GOLD_BLOCK, Self::Legendary),
            (&i::NETHERITE_INGOT, Self::Mythic),
            (&i::NETHER_STAR, Self::Divine),
            (&i::NETHERITE_BLOCK, Self::Unique),
        ]
        .into_iter()
        .find_map(|(item, tier)| stack.is(item).then_some(tier))
    }
}

#[derive(Serialize, Deserialize, Copy, Clone)]
pub(super) enum Material {
    Wood(Wood),
    Rune(Rune),
}

impl Material {
    fn raw(stack: &ItemStack) -> Option<Self> {
        Wood::read(stack)
            .map(Self::Wood)
            .or_else(|| Rune::read(stack).map(Self::Rune))
    }
    pub fn read(stack: &ItemStack) -> Option<(Self, Tier)> {
        if !stack.is(&i::PAPER) {
            return Some((Self::raw(stack)?, Tier::Common));
        }
        let raw = stack
            .get(CUSTOM_DATA)?
            .as_compound()
            .string(SIGIL)?
            .to_string();
        if raw.len() > 128 {
            return None;
        }
        serde_json::from_str(&raw).ok()
    }
}

pub(super) fn inscribe(grid: &[ItemStack]) -> Option<ItemStack> {
    let [a, catalyst, b, left, source, right, c, d, e] = grid else {
        return None;
    };
    if ![a, b, c, d, e].into_iter().all(ItemStack::is_empty)
        || !left.is(&i::AMETHYST_SHARD)
        || !right.is(&i::AMETHYST_SHARD)
    {
        return None;
    }
    // Custom illustrated sigils use named paper. Neither
    // existing sigils nor ordinary named equipment can be resold as another rune.
    let (material, tier) = if source.is(&i::PAPER) && !source.has(CUSTOM_DATA) {
        let name = source.get(CUSTOM_NAME)?.to_string();
        let rune = [
            Rune::Recoil,
            Rune::Cultivation,
            Rune::Weathercall,
            Rune::Familiar,
            Rune::Possession,
            Rune::Totem,
            Rune::Reflection,
            Rune::SecondWind,
            Rune::Periodic,
            Rune::Reservoir,
            Rune::Wellspring,
        ]
        .into_iter()
        .find(|r| r.label().eq_ignore_ascii_case(name.trim()))?;
        (
            Material::Rune(rune),
            if catalyst.is_empty() {
                Tier::Common
            } else {
                Tier::catalyst(catalyst)?
            },
        )
    } else {
        (Material::raw(source)?, Tier::catalyst(catalyst)?)
    };

    sigil(material, tier)
}
pub(super) fn sigil(material: Material, tier: Tier) -> Option<ItemStack> {
    let (label, slot) = match material {
        Material::Wood(w) => (w.label(), "Wood slot"),
        Material::Rune(r) => (r.label(), "Modifier slot"),
    };
    let detail = match material {
        Material::Rune(r @ (Rune::Reservoir | Rune::Wellspring)) => {
            let (_, base, label) = r.stat()?;
            format!("{label} +{:.2}", base * tier.scale())
        }
        Material::Rune(r) if let Some(base) = r.boost() => {
            format!("+{:.2}% linked bonus", 100. * base * tier.scale())
        }
        _ => format!("+{}% spell power", 3 * tier.steps()),
    };
    let mut tag = NbtCompound::new();
    tag.insert(SIGIL, serde_json::to_string(&(material, tier)).ok()?);
    let mut sigil = ItemStack::new(&i::PAPER);
    sigil.set(CUSTOM_DATA, CustomData::try_from_compound(tag)?);
    sigil.set(
        CUSTOM_NAME,
        TextComponent::plain(format!("{tier:?} · {label}")).color(tier.color()),
    );
    sigil.set(ENCHANTMENT_GLINT_OVERRIDE, true);
    sigil.set(
        LORE,
        ItemLore::new(vec![
            TextComponent::plain(format!("{slot} · {detail}")).color(tier.color()),
        ])
        .ok()?,
    );
    Some(sigil)
}
