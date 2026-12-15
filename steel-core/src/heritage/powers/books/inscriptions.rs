//! During playtesting, the first successful inscription designates the held
//! piece as the caster's Heritage gear. Store the slot and its previous levels
//! on the item so switching hands or reconnecting never loses the binding.
use super::{
    Enchantment, Identifier, ItemStack, REGISTRY, RegistryExt, STORED_ENCHANTMENTS, curse, display,
    entries, items,
};
use simdnbt::owned::NbtCompound;
use steel_registry::{
    data_components::{
        CustomData,
        vanilla_components::{CUSTOM_DATA, CUSTOM_NAME},
    },
    enchantment::EnchantmentRef,
    vanilla_enchantments as e,
};
use uuid::Uuid;

const OWNER: &str = "ancestry_heritage_owner";
const MARGIN: &str = "ancestry_margin";
const PAGE: &str = "ancestry_forbidden";
const BASE: [&str; 2] = ["ancestry_first_level", "ancestry_second_level"];

fn metadata(item: &ItemStack, owner: Uuid) -> Result<NbtCompound, &'static str> {
    if item.count() != 1 || !item.is_damageable_item() || item.has(STORED_ENCHANTMENTS) {
        return Err("Hold one piece of unsocketed gear.");
    }
    let mut tag = item
        .get(CUSTOM_DATA)
        .map(CustomData::copy_tag)
        .unwrap_or_default();
    if let Some(bound) = tag.string(OWNER) {
        if bound.to_string() != owner.to_string() {
            return Err("This Heritage Item belongs to another player.");
        }
    } else {
        tag.insert(OWNER, owner.to_string());
    }
    Ok(tag)
}
fn finish(item: &mut ItemStack, tag: NbtCompound) -> Result<(), &'static str> {
    let data = CustomData::try_from_compound(tag).ok_or("Cannot save the inscription.")?;
    item.set(CUSTOM_DATA, data);
    if !item.has(CUSTOM_NAME) {
        let label = item
            .item()
            .key
            .to_string()
            .replace("minecraft:", "")
            .replace('_', " ");
        item.set(
            CUSTOM_NAME,
            text_components::TextComponent::plain(format!("Heritage · {label}")),
        );
    }
    Ok(())
}
pub(super) fn bound(item: &ItemStack) -> bool {
    item.get(CUSTOM_DATA)
        .is_some_and(|data| data.as_compound().string(OWNER).is_some())
}

// All changes are staged on the two copies and committed together by the caller.
pub(super) fn margin(
    main: &mut ItemStack,
    off: &mut ItemStack,
    owner: Uuid,
    lectern: bool,
) -> Result<(), &'static str> {
    let mut tag = metadata(main, owner)?;
    if !off.is(&items::ENCHANTED_BOOK) || off.count() != 1 {
        return Err("Put an enchanted book in your offhand.");
    }
    let previous = tag
        .string(MARGIN)
        .and_then(|s| s.to_string().parse::<Identifier>().ok());
    let mut gear = main.clone();
    let mut book = off.clone();
    if let Some(key) = &previous {
        if !lectern {
            return Err("Marginalia · aim at a lectern to exchange the rune.");
        }
        let level = gear.get_enchantment_level(key);
        if level > 0 {
            if book
                .get_enchantments_for_crafting()
                .is_some_and(|e| e.get_level(key) > 0)
            {
                return Err("Use a book without the old rune.");
            }
            gear.set_enchantments(&[(key.clone(), 0)], false);
            book.upgrade_enchantment(key.clone(), level as u32);
        }
    }
    let (key, level) = entries(off)
        .into_iter()
        .find(|(key, level)| {
            !curse(key)
                && REGISTRY.enchantments.by_key(key).is_some_and(|rune| {
                    *level <= rune.max_level
                        && rune.can_enchant(gear.item())
                        && Enchantment::is_compatible_with_existing(rune, &gear)
                })
        })
        .ok_or("No compatible extra enchantment in this book.")?;
    gear.upgrade_enchantment(key.clone(), level);
    book.set_enchantments(&[(key.clone(), 0)], false);
    if entries(&book).is_empty() {
        book.set_item(&items::BOOK.key);
        book.remove(STORED_ENCHANTMENTS);
    }
    tag.remove(MARGIN);
    tag.insert(MARGIN, key.to_string());
    finish(&mut gear, tag)?;
    *main = gear;
    *off = book;
    Ok(())
}

// Keep the order stable. The selected pair index is saved on the item.
const PAIRS: &[[EnchantmentRef; 2]] = &[
    [&e::SHARPNESS, &e::SMITE],
    [&e::SHARPNESS, &e::BANE_OF_ARTHROPODS],
    [&e::SMITE, &e::BANE_OF_ARTHROPODS],
    [&e::PROTECTION, &e::FIRE_PROTECTION],
    [&e::PROTECTION, &e::BLAST_PROTECTION],
    [&e::PROTECTION, &e::PROJECTILE_PROTECTION],
    [&e::FIRE_PROTECTION, &e::BLAST_PROTECTION],
    [&e::FIRE_PROTECTION, &e::PROJECTILE_PROTECTION],
    [&e::BLAST_PROTECTION, &e::PROJECTILE_PROTECTION],
    [&e::MENDING, &e::INFINITY],
    [&e::MULTISHOT, &e::PIERCING],
    [&e::DENSITY, &e::BREACH],
    [&e::RIPTIDE, &e::LOYALTY],
    [&e::RIPTIDE, &e::CHANNELING],
    [&e::FROST_WALKER, &e::DEPTH_STRIDER],
    [&e::FORTUNE, &e::SILK_TOUCH],
];

fn allowed(pair: [EnchantmentRef; 2], gear: &ItemStack, margin: Option<&Identifier>) -> bool {
    !Enchantment::are_compatible(pair[0], pair[1])
        && pair.iter().all(|rune| {
            if !rune.can_enchant(gear.item()) || margin == Some(&rune.key) {
                return false;
            }
            entries(gear).iter().all(|(key, _)| {
                pair.iter().any(|member| key == &member.key)
                    || REGISTRY
                        .enchantments
                        .by_key(key)
                        .is_some_and(|other| Enchantment::are_compatible(rune, other))
            })
        })
}

pub(super) fn page(
    main: &mut ItemStack,
    owner: Uuid,
    table: bool,
    star: bool,
) -> Result<(String, bool), &'static str> {
    let mut tag = metadata(main, owner)?;
    let mut gear = main.clone();
    let old = tag
        .int(PAGE)
        .and_then(|i| usize::try_from(i).ok())
        .filter(|i| *i < PAIRS.len());
    if let Some(index) = old {
        if !table {
            return Err("Forbidden Page · aim at an enchanting table to change pairs.");
        }
        for (rune, field) in PAIRS[index].iter().zip(BASE) {
            let current = gear.get_enchantment_level(&rune.key);
            let base = tag.int(field).unwrap_or(0).clamp(0, current.max(0));
            gear.set_enchantments(&[(rune.key.clone(), base as u32)], false);
        }
    }
    let margin = tag
        .string(MARGIN)
        .and_then(|s| s.to_string().parse::<Identifier>().ok());
    let start = old.map_or(0, |i| i + 1);
    let index = (start..start + PAIRS.len())
        .map(|i| i % PAIRS.len())
        .find(|i| Some(*i) != old && allowed(PAIRS[*i], &gear, margin.as_ref()))
        .ok_or("No other eligible forbidden pair for this gear.")?;
    if old.is_some() && !star {
        return Err("Changing pairs costs one Nether Star.");
    }
    tag.remove(PAGE);
    tag.insert(PAGE, index as i32);
    let pair = PAIRS[index];
    for (rune, field) in pair.iter().zip(BASE) {
        tag.remove(field);
        tag.insert(field, gear.get_enchantment_level(&rune.key));
        gear.upgrade_enchantment(rune.key.clone(), rune.max_level);
    }
    finish(&mut gear, tag)?;
    *main = gear;
    Ok((
        format!(
            "Forbidden Page · {} + {}",
            display(&pair[0].key, pair[0].max_level),
            display(&pair[1].key, pair[1].max_level)
        ),
        old.is_some(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use steel_registry::{ItemStackTemplate, init_vanilla_registry};
    fn book(rune: EnchantmentRef) -> ItemStack {
        let mut book = ItemStack::new(&items::ENCHANTED_BOOK);
        book.upgrade_enchantment(rune.key.clone(), rune.max_level);
        book
    }
    #[test]
    fn margin_survives_serialization_and_exchanges_one_rune_at_a_lectern() {
        init_vanilla_registry();
        let owner = Uuid::nil();
        let mut tool = ItemStack::new(&items::DIAMOND_PICKAXE);
        tool.upgrade_enchantment(e::FORTUNE.key.clone(), 1);
        let mut off = book(&e::EFFICIENCY);
        margin(&mut tool, &mut off, owner, false).unwrap();
        assert!(off.is(&items::BOOK));
        let mut tool = ItemStackTemplate::from_stack(&tool).unwrap().create();
        let original = tool.clone();
        let mut next = book(&e::UNBREAKING);
        assert!(margin(&mut tool, &mut next, owner, false).is_err());
        assert!(margin(&mut tool, &mut next, Uuid::from_u128(7), true).is_err());
        assert!(margin(&mut tool, &mut book(&e::SILK_TOUCH), owner, true).is_err());
        assert!(ItemStack::matches(&original, &tool));
        margin(&mut tool, &mut next, owner, true).unwrap();
        assert_eq!(entries(&next), vec![(e::EFFICIENCY.key.clone(), 5)]);
        assert_eq!(tool.get_enchantment_level(&e::FORTUNE.key), 1);
        assert_eq!(tool.get_enchantment_level(&e::UNBREAKING.key), 3);
        assert_eq!(tool.get_enchantment_level(&e::EFFICIENCY.key), 0);
    }
    #[test]
    fn forbidden_pair_rotation_restores_previous_levels_and_rejects_unpaid_changes() {
        init_vanilla_registry();
        let owner = Uuid::nil();
        let mut sword = ItemStack::new(&items::DIAMOND_SWORD);
        sword.upgrade_enchantment(e::SHARPNESS.key.clone(), 2);
        sword.upgrade_enchantment(e::UNBREAKING.key.clone(), 1);
        assert!(!page(&mut sword, owner, false, false).unwrap().1);
        let mut sword = ItemStackTemplate::from_stack(&sword).unwrap().create();
        assert_eq!(sword.get_enchantment_level(&e::SMITE.key), 5);
        let before = sword.clone();
        assert!(page(&mut sword, owner, false, true).is_err());
        assert!(page(&mut sword, owner, true, false).is_err());
        assert!(page(&mut sword, Uuid::from_u128(1), true, true).is_err());
        assert!(ItemStack::matches(&before, &sword));
        assert!(page(&mut sword, owner, true, true).unwrap().1);
        assert_eq!(sword.get_enchantment_level(&e::SMITE.key), 0);
        assert_eq!(sword.get_enchantment_level(&e::BANE_OF_ARTHROPODS.key), 5);
        assert_eq!(sword.get_enchantment_level(&e::UNBREAKING.key), 1);
        assert_eq!(
            sword.get(CUSTOM_DATA).unwrap().as_compound().int(BASE[0]),
            Some(2)
        );
        assert!(!super::super::extract(
            &mut sword,
            &mut ItemStack::new(&items::BOOK),
            false
        ));
        let mut bow = ItemStack::new(&items::BOW);
        assert!(!page(&mut bow, owner, false, false).unwrap().1);
        assert!(page(&mut bow, owner, true, true).is_err());
    }
}
