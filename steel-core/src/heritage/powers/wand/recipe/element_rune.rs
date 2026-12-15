//! Element runes share catalysts and ranks with wood and modifier sigils.
use super::{
    CUSTOM_DATA, CUSTOM_NAME, CustomData, Element, ItemStack, MAX_STACK_SIZE, NbtCompound,
    TextComponent, Tier, i,
};
use text_components::Modifier as _;

const KEY: &str = "ancestry_element_v1";
const RANK: &str = "ancestry_element_rank_v1";
const LEGENDARY: usize = Tier::Legendary as usize;
const UNIQUE: usize = Tier::Unique as usize;

fn read(stack: &ItemStack) -> Option<(Element, Tier)> {
    if !stack.is(&i::PAPER) || stack.count() != 1 || stack.max_stack_size() != 1 {
        return None;
    }
    let data = stack.get(CUSTOM_DATA)?;
    let tag = data.as_compound();
    let name = tag.string(KEY)?.to_string();
    let tier = tag.string(RANK)?.to_string();
    let element = serde_json::from_value::<Element>(serde_json::Value::String(name)).ok()?;
    if element == Element::Divine {
        return None;
    }
    let rank = serde_json::from_value::<Tier>(serde_json::Value::String(tier)).ok()?;
    Some((element, rank))
}

pub(crate) fn rune_slots(stack: &ItemStack) -> usize {
    match read(stack).map(|(_, tier)| tier as usize) {
        Some(UNIQUE) => 4,
        Some(LEGENDARY..) => 2,
        _ => 1,
    }
}

pub(super) fn ingredient(stack: &ItemStack) -> Option<(Element, Tier)> {
    if let Some(element) = Element::read(stack) {
        return Some((element, Tier::Common));
    }
    read(stack)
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
    let element = Element::read(source)?;
    if element == Element::Divine {
        return None;
    }
    let tier = if catalyst.is_empty() {
        Tier::Common
    } else {
        Tier::catalyst(catalyst)?
    };
    rune(element, tier)
}
pub(super) fn rune(element: Element, tier: Tier) -> Option<ItemStack> {
    let mut tag = NbtCompound::new();
    tag.insert(KEY, element.label());
    tag.insert(RANK, format!("{tier:?}"));
    let mut rune = ItemStack::new(&i::PAPER);
    rune.set(MAX_STACK_SIZE, 1);
    rune.set(CUSTOM_DATA, CustomData::try_from_compound(tag)?);
    rune.set(
        CUSTOM_NAME,
        TextComponent::plain(format!("{tier:?} · {} Rune", element.label())).color(tier.color()),
    );
    Some(rune)
}
