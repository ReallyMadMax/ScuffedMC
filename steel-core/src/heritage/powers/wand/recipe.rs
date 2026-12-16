//! Keep the item format independent of registry order and balance changes.
#[cfg(test)]
mod catalog;
mod element_rune;
mod extensions;
mod links;
mod rarity;
mod storage;
use element_rune::rune_slots;
use rarity::{Material, Tier};
use serde::{Deserialize, Serialize};
use simdnbt::owned::NbtCompound;
use steel_registry::{
    data_components::{
        CustomData,
        components::ItemLore,
        vanilla_components::{
            CUSTOM_DATA, CUSTOM_NAME, ENCHANTMENT_GLINT_OVERRIDE, LORE, MAX_STACK_SIZE,
        },
    },
    item_stack::ItemStack,
    vanilla_items as i,
};
pub(crate) use storage::unpack;
use text_components::Modifier as _;
use text_components::TextComponent;
use text_components::format::Color;

const KEY: &str = "ancestry_wand_v1";
const GEM_SEED: &str = "ancestry_gem_seed_v1";

pub(crate) fn gem_seed(stack: &ItemStack) -> Option<i32> {
    stack.get(CUSTOM_DATA)?.as_compound().int(GEM_SEED)
}

/// A cosmetic roll belongs to the result, never to the spell or its ingredients.
pub(crate) fn seed_gem(stack: &mut ItemStack, seed: impl FnOnce() -> i32) {
    let Some(spell) = Spell::read(stack) else {
        return;
    };
    if !spell.element_tiers[..spell.elements.len()].contains(&Tier::Common) {
        return;
    }
    if let Some(data) = stack.get(CUSTOM_DATA) {
        let mut tag = data.copy_tag();
        tag.insert(GEM_SEED, seed());
        if let Some(updated) = CustomData::try_from_compound(tag) {
            stack.set(CUSTOM_DATA, updated);
        }
    }
}
// Older bindings keep their original footprint until rebound at the table.
const STAFF_KEY: &str = "ancestry_staff_v1";

pub(crate) fn is_wand(stack: &ItemStack) -> bool {
    stack.is(&i::STICK)
        && stack
            .get(CUSTOM_DATA)
            .is_some_and(|data| data.as_compound().string(KEY).is_some())
}

pub(crate) fn is_staff(stack: &ItemStack) -> bool {
    stack.is(&i::STICK)
        && stack.get(CUSTOM_DATA).is_some_and(|data| {
            let tag = data.as_compound();
            tag.byte(STAFF_KEY) == Some(1) && tag.string(KEY).is_some()
        })
}

pub(crate) fn inventory_slots(stack: &ItemStack) -> usize {
    if is_staff(stack) {
        2
    } else {
        rune_slots(stack)
    }
}

// Keep the serialized arrays and all top-row positions readable for old bindings.
const ELEMENTS: usize = 3;
const MAX_BOUND_ELEMENTS: usize = 2;
const MODIFIERS: usize = WAND_CAPACITY;
// Element footprints and modifiers share two four-cell banks. The handle is separate.
const WAND_CAPACITY: usize = 8;

macro_rules! ingredients {
    ($kind:ident { $($name:ident $(=> $item:ident)? : $label:literal),+ $(,)? }) => {
        #[derive(Debug,Copy,Clone,Serialize,Deserialize,PartialEq,Eq)]
        pub(super) enum $kind { $($name),+ }
        impl $kind {
            fn read(stack:&ItemStack)->Option<Self>{
                $($(if stack.is(&i::$item){return Some(Self::$name);})?)+
                None
            }
            #[cfg(test)]
            pub(crate) const ALL:&'static [Self]=&[$(Self::$name),+];
            fn label(self)->&'static str {match self {$(Self::$name=>$label),+}}
        }
    };
}

ingredients!(Element {
 Fire=>BLAZE_POWDER:"Fire", Ice=>SNOWBALL:"Ice", Earth=>FLINT:"Earth",
 Lightning=>COPPER_INGOT:"Lightning", Cosmic=>AMETHYST_SHARD:"Cosmic",
 Dark=>INK_SAC:"Dark", Light=>GLOWSTONE_DUST:"Light", Divine=>GOLD_INGOT:"Divine",
 Water=>PRISMARINE_CRYSTALS:"Water", Air=>FEATHER:"Air", Nature=>WHEAT_SEEDS:"Nature",
 Venom=>SPIDER_EYE:"Venom",Void=>OBSIDIAN:"Void"
});
ingredients!(Wood {
 Oak=>OAK_PLANKS:"Oak · stronger spells", Birch=>BIRCH_PLANKS:"Birch · faster recovery",
 Spruce=>SPRUCE_PLANKS:"Spruce · longer range", Jungle=>JUNGLE_PLANKS:"Jungle · lasting effects",
 Acacia=>ACACIA_PLANKS:"Acacia · faster bolts", DarkOak=>DARK_OAK_PLANKS:"Dark oak · extra damage",
 Cherry=>CHERRY_PLANKS:"Cherry · healing aura", Mangrove=>MANGROVE_PLANKS:"Mangrove · wider bursts",
 PaleOak=>PALE_OAK_PLANKS:"Pale oak · seeking", Bamboo=>BAMBOO_PLANKS:"Bamboo · ricochet",
 Crimson=>CRIMSON_PLANKS:"Crimson · fire affinity", Warped=>WARPED_PLANKS:"Warped · cosmic affinity"
});
ingredients!(Rune {
 Homing=>TARGET:"Homing", Bounce=>SLIME_BALL:"Bounce", Size=>GUNPOWDER:"Size",
 Swift=>SUGAR:"Swift", Reach=>ARROW:"Reach", Power=>DIAMOND:"Power",
 Haste=>REDSTONE:"Quick cast", Lasting=>LAPIS_LAZULI:"Lasting", Fork=>QUARTZ:"Fork",
 Magnet=>IRON_INGOT:"Loot magnet", Mercy=>HONEYCOMB:"Mercy", Cleanse=>MILK_BUCKET:"Cleanse",
 Ward=>SHIELD:"Ward", Mend=>GLISTERING_MELON_SLICE:"Mend", Harvest=>BONE_MEAL:"Mining haste",
 Repel=>PISTON:"Repel", Surge=>BLAZE_ROD:"Surge", Focus=>GLOW_INK_SAC:"Focus",
 Bloom=>PHANTOM_MEMBRANE:"Bloom", Thrift=>RABBIT_FOOT:"Thrift",
 Scatter=>BREEZE_ROD:"Scatter", Sight=>COMPASS:"Trueflight", Reverse=>CHORUS_FRUIT:"Backcast",
 Stasis=>CLOCK:"Slow time", Overdrive=>FIRE_CHARGE:"Overdrive",
 Pierce=>PRISMARINE_SHARD:"Pierce", Relay=>ENDER_EYE:"Relay",
 Echo=>REPEATER:"Aftershock", Split=>FIREWORK_STAR:"Starburst",
 Dash=>WIND_CHARGE:"Dash",
 Blink=>ENDER_PEARL:"Blink",
 Ascension=>SHULKER_SHELL:"Ascension",
 Glide=>ELYTRA:"Glide",
 Grapple=>FISHING_ROD:"Grapple",
 Recoil:"Recoil",
 Exchange=>ENDER_CHEST:"Exchange",
 Recall=>RECOVERY_COMPASS:"Recall",
 Excavation=>IRON_PICKAXE:"Excavation",
 Cultivation:"Cultivation",
 Irrigation=>WATER_BUCKET:"Irrigation",
 Transmutation=>FERMENTED_SPIDER_EYE:"Transmutation",
 Smelting=>FURNACE:"Smelting",
 Illumination=>LANTERN:"Illumination",
 Absorption=>SPONGE:"Absorption",
 Weathercall:"Weathercall",
 Familiar:"Familiar",
 Sentinel=>ARMOR_STAND:"Sentinel",
 Swarm=>BEE_NEST:"Swarm",
 Decoy=>CARVED_PUMPKIN:"Decoy",
 Possession:"Possession",
 Resurrection=>TOTEM_OF_UNDYING:"Resurrection",
 Totem:"Totem",
 Inheritance=>ENCHANTED_BOOK:"Inheritance",
 Wall=>BRICK:"Wall",
 Bridge=>SCAFFOLDING:"Bridge",
 Pillar=>POINTED_DRIPSTONE:"Pillar",
 Dome=>GLASS_PANE:"Dome",
 Staircase=>STONE_STAIRS:"Staircase",
 Platform=>SMOOTH_STONE_SLAB:"Platform",
 Cage=>IRON_BARS:"Cage",
 Permanence=>NETHERITE_SCRAP:"Permanence",
 Barrier=>GLASS:"Barrier",
 Reflection:"Reflection",
 Fortification=>IRON_CHESTPLATE:"Fortification",
 Thorns=>CACTUS:"Thorns",
 Sanctuary=>GOLDEN_APPLE:"Sanctuary",
 Purification=>GHAST_TEAR:"Purification",
 Interception=>TURTLE_SCUTE:"Interception",
 SecondWind:"Second Wind",
 OnImpact=>TRIPWIRE_HOOK:"On Impact",
 OnKill=>WITHER_SKELETON_SKULL:"On Kill",
 OnDamage=>COMPARATOR:"On Damage Taken",
 CriticalHealth=>GOLDEN_CARROT:"On Critical Health",
 OnExpiration=>DEAD_BUSH:"On Expiration",
 Proximity=>SCULK_SENSOR:"Proximity",
 DelayedCast=>REDSTONE_TORCH:"Delayed Cast",
 Periodic:"Periodic", Reservoir:"Mana Reservoir", Wellspring:"Mana Wellspring",
 Channel=>END_ROD:"Channel", Lingering=>DRAGON_BREATH:"Lingering"
});

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Spell {
    pub wood: Wood,
    // A plain stick uses oak artwork without the oak bonus or a recoverable plank.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    plain: bool,
    pub elements: Vec<Element>,
    // Preserve the individual color weights. Older wands only stored the sum of ranks.
    #[serde(default)]
    pub element_slots: [usize; ELEMENTS],
    #[serde(default)]
    directed: bool,
    // Bound items retain their printed numbers until the next rebind.
    #[serde(default)]
    exponential: bool,
    pub runes: Vec<Rune>,
    #[serde(default)]
    wood_tier: Tier,
    #[serde(default)]
    element_tiers: [Tier; ELEMENTS],
    #[serde(default, deserialize_with = "read_tiers")]
    tiers: [Tier; MODIFIERS],
}

// Wands saved before the shared tray have four ranks, even with fewer runes.
fn read_tiers<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<[Tier; MODIFIERS], D::Error> {
    let saved = Vec::<Tier>::deserialize(deserializer)?;
    if saved.len() != 4 && saved.len() != MODIFIERS {
        return Err(serde::de::Error::custom("invalid modifier ranks"));
    }
    let mut tiers = [Tier::Common; MODIFIERS];
    tiers[..saved.len()].copy_from_slice(&saved);
    Ok(tiers)
}

impl Spell {
    pub(super) fn personal_guard(&self) -> bool {
        [
            Rune::Barrier,
            Rune::Fortification,
            Rune::Thorns,
            Rune::Reflection,
            Rune::Interception,
            Rune::SecondWind,
        ]
        .into_iter()
        .any(|r| self.has(r))
    }

    // Match the first Unique crystal used by GemFinish on the client.
    pub(super) fn familiar_model(&self) -> Option<&'static str> {
        self.elements.first()?;
        let unique = self
            .elements
            .iter()
            .zip(self.element_tiers)
            .find(|(e, tier)| **e != Element::Divine && *tier == Tier::Unique)
            .map(|(e, _)| *e);
        let form = unique.or_else(|| {
            (self.guard_tier(Rune::Familiar) == Tier::Unique.steps())
                .then(|| self.elements[self.left_target()])
        })?;
        // The unranked gold element shares Light's companion.
        Some(
            if form == Element::Divine {
                Element::Light
            } else {
                form
            }
            .label(),
        )
    }

    pub(super) fn familiar_health(&self) -> f64 {
        const COMMON_HP: f64 = 24.;
        const CURVE_END: f64 = 72.;
        let rank = self.element_tiers[..self.elements.len()]
            .iter()
            .map(|tier| tier.steps())
            .fold(self.guard_tier(Rune::Familiar), u32::max);
        if rank == Tier::Unique.steps() {
            return CURVE_END * 10.;
        }
        let progress = f64::from(rank) / f64::from(Tier::Unique.steps());
        (COMMON_HP * (CURVE_END / COMMON_HP).powf(progress)).round()
    }

    pub(super) fn guard_tier(&self, rune: Rune) -> u32 {
        self.runes
            .iter()
            .zip(self.tiers)
            .filter(|(kind, _)| **kind == rune)
            .map(|(_, tier)| tier.steps())
            .max()
            .unwrap_or_default()
    }

    pub fn rank(&self, r: Rune) -> u32 {
        self.runes.iter().filter(|&&x| x == r).count() as u32
    }
    pub fn has(&self, r: Rune) -> bool {
        self.runes.contains(&r)
    }
    pub fn contains(&self, e: Element) -> bool {
        self.elements.contains(&e)
    }
    fn element_steps(&self) -> u32 {
        self.element_tiers[..self.elements.len()]
            .iter()
            .map(|t| t.steps())
            .sum()
    }
    fn steps(&self) -> u32 {
        self.element_steps()
            + self.wood_tier.steps()
            + self.tiers[..self.runes.len()]
                .iter()
                .map(|t| t.steps())
                .sum::<u32>()
    }
    fn power_steps(&self) -> u32 {
        if !self.directed {
            return self.steps() - self.element_steps();
        }
        self.steps()
            - self.element_steps()
            - self
                .runes
                .iter()
                .zip(self.tiers)
                .filter(|(r, _)| r.boost().is_some())
                .map(|(_, t)| t.steps())
                .sum::<u32>()
    }
    fn scale(&self, tier: Tier) -> f64 {
        const LEGACY_STEP: f64 = 0.1;
        if self.exponential {
            tier.scale()
        } else {
            1. + LEGACY_STEP * f64::from(tier.steps())
        }
    }
    fn modifier_scale(&self, i: usize) -> f64 {
        // Reflection adds 25 percentage points per tier, up to 200% at Unique.
        let scale = if self.runes[i] == Rune::Reflection {
            1. + f64::from(self.tiers[i].steps())
        } else {
            self.scale(self.tiers[i])
        };
        scale * self.synergy(self.runes[i])
    }
    pub fn bonus(&self, r: Rune) -> f64 {
        if self.directed && r.boost().is_some() {
            return 0.;
        }
        self.runes
            .iter()
            .zip(self.tiers)
            .enumerate()
            .filter(|(_, (kind, _))| **kind == r)
            .map(|(i, _)| {
                self.modifier_scale(i)
                    * match r {
                        Rune::Echo | Rune::Split | Rune::Mend => 1. + self.incoming(i, Rune::Power),
                        Rune::Magnet => {
                            1. + self.incoming(i, Rune::Reach) + self.incoming(i, Rune::Size)
                        }
                        _ => 1.,
                    }
            })
            .sum()
    }
    pub fn wood_bonus(&self, wood: Wood) -> f64 {
        if self.wood == wood {
            self.scale(self.wood_tier)
        } else {
            0.
        }
    }
    pub fn extra_bolts(&self) -> u32 {
        self.rank(Rune::Fork) + 2 * self.rank(Rune::Scatter)
    }
    pub fn speed(&self) -> f64 {
        let base = 1.25 + 0.55 * (self.bonus(Rune::Swift) + self.wood_bonus(Wood::Acacia));
        let slow = if self.has(Rune::Stasis) { 0.5 } else { 1. };
        base * slow * (1. + 0.25 * self.bonus(Rune::Sight) + 0.5 * self.bonus(Rune::Reverse))
    }
    fn staff(&self) -> bool {
        matches!(
            self.wood,
            Wood::DarkOak | Wood::Mangrove | Wood::Crimson | Wood::Warped
        )
    }
    pub(super) fn capacity(&self) -> u32 {
        let base = if self.staff() {
            super::mana::STAFF_CAP
        } else {
            super::mana::CAP
        };
        base + self.stat(Rune::Reservoir).round() as u32
    }
    pub(super) fn regen(&self) -> u32 {
        super::mana::BASE_RATE + self.stat(Rune::Wellspring).round() as u32
    }
    // Timed triggers and summoning retain their normal activation and recovery.
    pub(super) fn channels(&self) -> bool {
        !self.elements.is_empty()
            && self.has(Rune::Channel)
            && !self.has(Rune::Familiar)
            && !self
                .runes
                .iter()
                .any(|r| r.trigger() && *r != Rune::OnImpact)
    }
    pub fn mana(&self) -> u32 {
        const BASE: u32 = 6;
        const ELEMENT: u32 = 5;
        const MODIFIER: u32 = 6;
        const EXTRA_BOLT: u32 = 4;
        let cost = BASE
            + ELEMENT * self.elements.len() as u32
            + MODIFIER * self.runes.len() as u32
            + EXTRA_BOLT * self.rank(Rune::Fork)
            + 6 * (self.rank(Rune::Scatter)
                + self.rank(Rune::Split)
                + self.rank(Rune::Echo)
                + self.rank(Rune::Overdrive))
            + self.steps();
        let adjusted = (f64::from(cost) * (1. - 0.25 * self.bonus(Rune::Thrift))).ceil() as u32;
        let normal = adjusted.clamp(1, super::mana::CAP);
        if self.channels() {
            normal.div_ceil(5).max(3)
        } else {
            normal
        }
    }
    fn range_factor(&self) -> f32 {
        if self.has(Rune::Surge) { 0.75 } else { 1. }
    }
    pub fn power(&self) -> f32 {
        let base = 1.
            + 0.35 * self.bonus(Rune::Power) as f32
            + match self.wood {
                Wood::Oak if !self.plain => 0.15,
                Wood::Crimson if self.contains(Element::Fire) => 0.6,
                Wood::Warped if self.contains(Element::Cosmic) => 0.6,
                _ => 0.,
            } * self.scale(self.wood_tier) as f32;
        base * (1. + 0.03 * self.power_steps() as f32)
            * (1. + 0.35 * self.bonus(Rune::Overdrive) as f32)
    }
    pub(super) fn element_scale(&self, index: usize) -> f64 {
        self.element_tiers[index].scale()
    }
    pub fn damage(&self) -> f32 {
        (0..self.elements.len())
            .map(|i| self.element_damage(i))
            .sum()
    }
    fn base_damage(&self, index: usize) -> f32 {
        if self.has(Rune::Mercy) {
            return 0.;
        }
        // Each element supplies its own tier damage. Two runes share a 4/3
        // multiplier before directional links, including duplicate elements.
        let pairing = if self.elements.len() == 2 {
            4. / 3.
        } else {
            1.
        };
        let damage = self.element_tiers[index].impact_damage();
        let base = damage * pairing
            + 2. * self.wood_bonus(Wood::DarkOak) as f32 * self.element_scale(index) as f32;
        let bloom = if self.has(Rune::Bloom) { 0.75 } else { 1. };
        base * self.power() * (1. + 0.5 * self.bonus(Rune::Surge) as f32) * bloom
            / (1. + 0.3 * self.extra_bolts() as f32)
    }
    pub fn radius(&self) -> f64 {
        (0..self.elements.len())
            .map(|i| self.element_radius(i))
            .fold(self.base_radius(), f64::max)
    }
    pub(crate) fn base_radius(&self) -> f64 {
        self.radius_before_size() * (1. + self.size_bonus())
    }
    fn radius_before_size(&self) -> f64 {
        let focus = if self.has(Rune::Focus) { 0.75 } else { 1. };
        (2.5 + 1.25 * (self.bonus(Rune::Size) + self.wood_bonus(Wood::Mangrove)))
            * (1. + 0.5 * self.bonus(Rune::Bloom))
            * focus
    }
    pub fn range(&self) -> f64 {
        // A channel has one path, regardless of which socket follows Reach.
        // Count each arrow once, even beside Swift or Focus.
        if self.channels() {
            let reach = self
                .runes
                .iter()
                .enumerate()
                .filter(|(_, r)| **r == Rune::Reach)
                .map(|(i, _)| self.modifier_scale(i))
                .sum::<f64>();
            return self.beam_range(reach);
        }
        (24. + 12. * (self.bonus(Rune::Reach) + self.wood_bonus(Wood::Spruce)))
            * (1. + 0.5 * self.bonus(Rune::Focus))
            * f64::from(self.range_factor())
            * self.factor(Rune::Swift, Rune::Reach)
            * self.factor(Rune::Focus, Rune::Reach)
    }
    fn beam_range(&self, reach: f64) -> f64 {
        ((24. + 12. * (reach + self.wood_bonus(Wood::Spruce)))
            * (1. + 0.5 * self.bonus(Rune::Focus))
            * f64::from(self.range_factor()))
        .min(super::FX_RADIUS)
    }
    pub(super) fn familiar_count(&self) -> usize {
        let high = self
            .runes
            .iter()
            .zip(self.tiers)
            .filter(|(r, t)| **r == Rune::Familiar && t.steps() >= Tier::Divine.steps())
            .count();
        if high >= 2 { 2 } else { 1 }
    }

    fn summon_base(kind: Rune) -> u64 {
        const FAMILIAR_SECONDS: u64 = 30;
        const ALLY_SECONDS: u64 = 20;
        (if kind == Rune::Familiar {
            FAMILIAR_SECONDS
        } else {
            ALLY_SECONDS
        }) * super::SECOND
    }

    pub(super) fn summon_ticks(&self, kind: Rune) -> u64 {
        const MAX_LIFETIME: u64 = 60 * super::SECOND;
        let base = Self::summon_base(kind);
        (base as f64 * self.factor(kind, Rune::Lasting))
            .round()
            .min(MAX_LIFETIME as f64) as u64
    }

    pub fn recovery(&self) -> u64 {
        if self.channels() {
            return super::SECOND / 5;
        }
        const SUMMON_DOWNTIME: u64 = 15 * super::SECOND;
        let cost = 16
            + 6 * self.elements.len() as u64
            + 4 * self.runes.len() as u64
            + 6 * u64::from(self.rank(Rune::Fork));
        let reduction =
            (10. * self.bonus(Rune::Haste) + 6. * self.wood_bonus(Wood::Birch)).round() as u64;
        let ticks = if self.has(Rune::Familiar) {
            self.summon_ticks(Rune::Familiar) + SUMMON_DOWNTIME
        } else {
            cost.saturating_sub(reduction).max(8)
        };
        if self.has(Rune::Thrift) {
            (ticks * 5).div_ceil(4)
        } else {
            ticks
        }
    }
    pub fn read(stack: &ItemStack) -> Option<Self> {
        if !stack.is(&i::STICK) || stack.count() != 1 {
            return None;
        }
        let raw = stack
            .get(CUSTOM_DATA)?
            .as_compound()
            .string(KEY)?
            .to_string();
        if raw.len() > 1024 {
            return None;
        }
        let spell: Self = serde_json::from_str(&raw).ok()?;
        spell.valid().then_some(spell)
    }
    pub(super) fn over_element_limit(&self) -> bool {
        self.elements.len() > MAX_BOUND_ELEMENTS
    }

    pub(super) fn binding_error(&self) -> Option<&'static str> {
        if self.elements.len() > 1 && self.contains(Element::Divine) {
            return Some("Divine must be the only element. Edit this wand at the bench.");
        }
        self.over_element_limit()
            .then_some("Two elements maximum. Remove one at the wand bench.")
    }

    fn valid(&self) -> bool {
        (!self.elements.is_empty() || !self.runes.is_empty())
            && self.elements.len() <= ELEMENTS
            && self.runes.len() <= MODIFIERS
            && self.elements.len() + self.runes.len() <= WAND_CAPACITY
    }
    fn item(&self, used_slots: usize) -> Option<ItemStack> {
        let mut tag = NbtCompound::new();
        tag.insert(KEY, serde_json::to_string(self).ok()?);
        tag.insert(super::mana::COST_KEY, self.mana() as i32);
        tag.insert(super::mana::MAX_KEY, self.capacity() as i32);
        tag.insert(super::mana::RATE_KEY, self.regen() as i32);
        let staff = self.staff();
        if staff {
            tag.insert(STAFF_KEY, 1_i8);
        }
        let links = self.links();
        if !links.is_empty() {
            tag.insert("ancestry_links_v1", serde_json::to_string(&links).ok()?);
        }
        let mut wand = ItemStack::new(&i::STICK);
        wand.set(CUSTOM_DATA, CustomData::try_from_compound(tag)?);
        wand.set(MAX_STACK_SIZE, 1);
        wand.set(ENCHANTMENT_GLINT_OVERRIDE, true);
        let name = self
            .elements
            .iter()
            .map(|e| e.label())
            .collect::<Vec<_>>()
            .join(" + ");
        let name = if name.is_empty() { "Unbound" } else { &name };
        let form = if staff { "Staff" } else { "Wand" };
        wand.set(
            CUSTOM_NAME,
            TextComponent::plain(format!("{name} {form}")).color(self.wood_tier.color()),
        );
        let mut lines = vec![
            TextComponent::plain(format!(
                "{:?} · {}",
                self.wood_tier,
                if self.plain {
                    "Plain handle"
                } else {
                    self.wood.label()
                }
            ))
            .color(self.wood_tier.color()),
        ];
        if staff {
            lines
                .push(TextComponent::plain("Uses two adjacent inventory slots").color(Color::Gold));
        }
        lines.push(
            TextComponent::plain(format!("{used_slots}/{WAND_CAPACITY} wand slots"))
                .color(Color::Aqua),
        );
        for (index, (r, tier)) in self.runes.iter().zip(self.tiers).enumerate() {
            let scale = self.modifier_scale(index);
            let detail = match r {
                Rune::Channel if self.elements.is_empty() => " · Requires an element".into(),
                Rune::Channel if self.channels() => {
                    format!(
                        " · Hold use or wand key · {} mana/pulse · {:.1} blocks",
                        self.mana(),
                        self.range()
                    )
                }
                Rune::Channel => " · Single activation with familiar or timed trigger".into(),
                Rune::Surge => format!(" +{:.0}% damage / −25% range", 50. * scale),
                Rune::Focus => format!(" +{:.0}% range / −25% radius", 50. * scale),
                Rune::Bloom => format!(" +{:.0}% radius / −25% damage", 50. * scale),
                Rune::Thrift if 0.25 * scale >= 1. => " 1 mana / +25% recovery".into(),
                Rune::Thrift => format!(" −{:.1}% mana / +25% recovery", 25. * scale),
                Rune::Scatter => " +2 bolts / wide spread".into(),
                Rune::Sight => format!(" +{:.0}% speed / tight spread", 25. * scale),
                Rune::Reverse => format!(" rear shot / +{:.0}% speed", 50. * scale),
                Rune::Stasis => format!(" +{:.0}% duration / half speed", 50. * scale),
                Rune::Overdrive => format!(" +{:.1}% power / +6 extra mana", 35. * scale),
                Rune::Pierce => " pass through one target".into(),
                Rune::Relay => format!(" jump within {:.1} blocks", self.relay_range()),
                Rune::Echo => " repeat burst after 0.6s".into(),
                Rune::Split => " release three sparks".into(),
                _ if let Some((_, _, label)) = r.stat() => {
                    format!(" · {label} {:.2}", self.stat_at(index))
                }
                _ => links
                    .iter()
                    .find(|l| l.source == index)
                    .map_or_else(String::new, |l| {
                        let target = l.to;
                        if l.stat.is_empty() || l.before == l.after {
                            format!(" → {target} (inactive)")
                        } else {
                            format!(" → {target} · {} {} → {}", l.stat, l.before, l.after)
                        }
                    }),
            };
            let affinity = self.signature(*r).map_or_else(String::new, |e| {
                format!(" · {} +{}%", e.label(), super::affinity::SIGNATURE)
            });
            lines.push(
                TextComponent::plain(format!("{tier:?} · {}{detail}{affinity}", r.label()))
                    .color(tier.color()),
            );
        }
        lines.push(
            TextComponent::plain(format!(
                "{} mana · {} maximum · +{}/s · +{}% shared power",
                self.mana(),
                self.capacity(),
                self.regen(),
                3 * self.power_steps()
            ))
            .color(Color::Aqua),
        );
        if self.elements.is_empty() {
            lines.push(TextComponent::plain("No element · Add an element to cast"));
        } else {
            lines.push(TextComponent::plain(format!(
                "{:.1} damage · {:.1} radius · {:.1} range",
                self.damage(),
                self.radius(),
                self.range()
            )));
            lines.push(TextComponent::plain(format!(
                "{:.2}s recovery · Crouch to self-cast",
                self.recovery() as f64 / super::SECOND as f64
            )));
            for kind in [
                Rune::Familiar,
                Rune::Swarm,
                Rune::Sentinel,
                Rune::Resurrection,
            ] {
                if self.has(kind) {
                    let pair = if kind == Rune::Familiar && self.familiar_count() == 2 {
                        " ×2"
                    } else {
                        ""
                    };
                    lines.push(
                        TextComponent::plain(format!(
                            "{}{pair} · {:.2}s lifetime",
                            kind.label(),
                            self.summon_ticks(kind) as f64 / super::SECOND as f64
                        ))
                        .color(Color::Aqua),
                    );
                }
            }
        }
        wand.set(LORE, ItemLore::new(lines).ok()?);
        Some(wand)
    }
}

pub(crate) fn craft(grid: &[ItemStack]) -> Option<ItemStack> {
    if !grid.get(4)?.is(&i::STICK)
        && let Some(sigil) = element_rune::inscribe(grid).or_else(|| rarity::inscribe(grid))
    {
        return Some(sigil);
    }
    let (spell, used_slots) = resolve(grid)?;
    // resolve also validates legacy contents for unpacking, which must stay lossless.
    if spell.binding_error().is_some() {
        return None;
    }
    storage::bind(grid, spell.item(used_slots)?)
}

fn resolve(grid: &[ItemStack]) -> Option<(Spell, usize)> {
    if grid.len() != 9 {
        return None;
    }
    let handle = &grid[4];
    if is_wand(handle) {
        return None;
    }
    // Legacy bindings stored a plank beside the center stick. Only an actual
    // wood ingredient reserves that cell. All other outer cells are shared.
    let legacy =
        handle.is(&i::STICK) && matches!(Material::read(&grid[3]), Some((Material::Wood(_), _)));
    let plain = handle.is(&i::STICK) && !legacy;
    let (wood, wood_tier) = if plain {
        (Wood::Oak, Tier::Common)
    } else {
        let (Material::Wood(wood), tier) = Material::read(if legacy { &grid[3] } else { handle })?
        else {
            return None;
        };
        (wood, tier)
    };
    let mut tiers = [Tier::Common; MODIFIERS];
    let mut runes = Vec::new();
    let mut elements = Vec::new();
    let mut element_tiers = [Tier::Common; ELEMENTS];
    let mut element_slots = [0; ELEMENTS];
    let mut used_slots = 0;
    for (index, stack) in grid.iter().enumerate() {
        if index == 4 || legacy && index == 3 || stack.is_empty() {
            continue;
        }
        if let Some((element, rank)) = element_rune::ingredient(stack) {
            let footprint = rune_slots(stack);
            *element_slots.get_mut(elements.len())? = footprint;
            element_tiers[elements.len()] = rank;
            used_slots += footprint;
            elements.push(element);
        } else {
            let (Material::Rune(rune), tier) = Material::read(stack)? else {
                return None;
            };
            tiers[runes.len()] = tier;
            runes.push(rune);
            used_slots += 1;
        }
        if used_slots > WAND_CAPACITY {
            return None;
        }
    }
    let spell = Spell {
        directed: true,
        exponential: true,
        wood,
        plain,
        wood_tier,
        tiers,
        runes,
        elements,
        element_slots,
        element_tiers,
    };
    if !spell.valid() {
        return None;
    }
    Some((spell, used_slots))
}
