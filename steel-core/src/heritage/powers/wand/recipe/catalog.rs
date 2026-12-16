//! Export the actual server item components, including editable containers.
//! The Fabric client reads these through ItemStack.CODEC using its registry context.
use super::*;
use simdnbt::owned::{BaseNbt, NbtTag};

fn element(e: Element, tier: Tier) -> ItemStack {
    if e == Element::Divine {
        assert_eq!(tier, Tier::Common);
        let mut stack = ItemStack::new(&i::GOLD_INGOT);
        let mut tag = NbtCompound::new();
        tag.insert("ancestry_element_v1", "Divine");
        stack.set(CUSTOM_DATA, CustomData::try_from_compound(tag).unwrap());
        stack.set(
            CUSTOM_NAME,
            TextComponent::plain("Divine Element").color(Color::Gold),
        );
        stack
    } else {
        element_rune::rune(e, tier).unwrap()
    }
}

fn bound(e: Element, wood: Wood, runes: &[Rune]) -> ItemStack {
    let mut grid: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    grid[0] = element(e, Tier::Common);
    grid[3] = rarity::sigil(Material::Wood(wood), Tier::Common).unwrap();
    grid[4] = ItemStack::new(&i::STICK);
    for (i, &r) in runes.iter().enumerate() {
        grid[5 + i] = rarity::sigil(Material::Rune(r), Tier::Common).unwrap();
    }
    let item = craft(&grid).unwrap();
    let spell = Spell::read(&item).unwrap();
    assert!(spell.mana() > 0 && spell.mana() <= spell.capacity());
    assert!(spell.damage() > 0. || spell.has(Rune::Mercy));
    let mut bench: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    bench[4] = item;
    let restored = unpack(&bench).unwrap();
    assert_eq!(resolve(&restored).unwrap().0, spell);
    std::mem::take(&mut bench[4])
}

#[test]
fn wand_playtest_catalog() {
    steel_registry::init_vanilla_registry();
    let mut items = Vec::new();
    for wood in [Wood::Oak, Wood::DarkOak] {
        for &e in Element::ALL {
            items.push(bound(e, wood, &[]));
        }
    }
    for modifiers in [
        vec![Rune::Channel],
        vec![Rune::Reservoir],
        vec![Rune::Wellspring],
        vec![Rune::Reservoir, Rune::Wellspring, Rune::Haste, Rune::Split],
    ] {
        items.push(bound(Element::Fire, Wood::Birch, &modifiers));
    }
    items.push(bound(
        Element::Earth,
        Wood::Cherry,
        &[Rune::Mercy, Rune::Mend],
    ));
    let mut gems = vec![];
    let mut sigils = vec![];
    for tier in [
        Tier::Common,
        Tier::Uncommon,
        Tier::Rare,
        Tier::Epic,
        Tier::Legendary,
        Tier::Mythic,
        Tier::Divine,
        Tier::Unique,
    ] {
        for &e in Element::ALL {
            if e != Element::Divine || tier == Tier::Common {
                let item = element(e, tier);
                assert_eq!(element_rune::ingredient(&item), Some((e, tier)));
                gems.push(item);
            }
        }
        for &wood in Wood::ALL {
            gems.push(rarity::sigil(Material::Wood(wood), tier).unwrap());
        }
        for &r in Rune::ALL {
            let item = rarity::sigil(Material::Rune(r), tier).unwrap();
            assert!(
                matches!(Material::read(&item),Some((Material::Rune(kind),rank)) if kind==r && rank==tier)
            );
            sigils.push(item);
        }
    }
    let mut bytes = Vec::new();
    for group in [items, gems, sigils] {
        bytes.extend_from_slice(&u32::try_from(group.len()).unwrap().to_be_bytes());
        for item in group {
            let NbtTag::Compound(data) = item.to_nbt_tag_ref() else {
                panic!("empty catalog entry")
            };
            BaseNbt::new("", data).write(&mut bytes);
        }
    }
    if let Some(path) = std::env::var_os("ANCESTRY_CATALOG_OUT") {
        std::fs::write(path, bytes).unwrap();
    }
}

#[test]
fn three_element_bindings_are_recoverable_but_cannot_be_recrafted() {
    steel_registry::init_vanilla_registry();
    let mut grid: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    grid[4] = ItemStack::new(&i::STICK);
    for (index, kind) in [Element::Fire, Element::Ice, Element::Air]
        .into_iter()
        .enumerate()
    {
        grid[index] = element(kind, Tier::Common);
    }
    assert!(craft(&grid).is_none());
    let (old, used) = resolve(&grid).unwrap();
    let mut bench: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    bench[4] = storage::bind(&grid, old.item(used).unwrap()).unwrap();
    assert!(Spell::read(&bench[4]).unwrap().over_element_limit());
    let mut recovered = unpack(&bench).unwrap();
    for index in 0..3 {
        assert!(ItemStack::matches(&grid[index], &recovered[index]));
        let removed = std::mem::take(&mut recovered[index]);
        let pair = craft(&recovered).unwrap();
        assert!(!Spell::read(&pair).unwrap().over_element_limit());
        recovered[index] = removed;
    }
    grid[0] = element(Element::Fire, Tier::Common);
    grid[1] = element(Element::Fire, Tier::Common);
    grid[2] = element(Element::Fire, Tier::Common);
    assert!(craft(&grid).is_none());
}

#[test]
fn divine_is_solo_and_old_pairs_can_be_recovered() {
    steel_registry::init_vanilla_registry();
    let mut grid: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    grid[4] = ItemStack::new(&i::STICK);
    grid[0] = element(Element::Divine, Tier::Common);
    grid[5] = rarity::sigil(Material::Rune(Rune::Sanctuary), Tier::Common).unwrap();
    assert!(craft(&grid).is_some());
    for &other in Element::ALL {
        grid[2] = element(other, Tier::Common);
        assert!(craft(&grid).is_none());
        grid.swap(0, 2);
        assert!(craft(&grid).is_none());
        grid.swap(0, 2);
    }
    let (old, used) = resolve(&grid).unwrap();
    let mut bench: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    bench[4] = storage::bind(&grid, old.item(used).unwrap()).unwrap();
    assert!(Spell::read(&bench[4]).unwrap().binding_error().is_some());
    let mut recovered = unpack(&bench).unwrap();
    assert!(ItemStack::matches(&grid[2], &recovered[2]));
    recovered[2] = ItemStack::empty();
    assert!(craft(&recovered).is_some());
}

#[test]
fn shared_tray_round_trips_eight_modifiers_and_mixed_positions() {
    steel_registry::init_vanilla_registry();
    let mut grid: [ItemStack; 9] = std::array::from_fn(|_| ItemStack::empty());
    grid[4] = ItemStack::new(&i::STICK);
    assert!(craft(&grid).is_none());
    for slot in [0, 1, 2, 3, 5, 6, 7, 8] {
        grid[slot] = rarity::sigil(
            Material::Rune(if slot == 0 {
                Rune::Channel
            } else {
                Rune::Power
            }),
            Tier::Legendary,
        )
        .unwrap();
        let wand = craft(&grid).unwrap();
        let spell = Spell::read(&wand).unwrap();
        assert!(spell.elements.is_empty() && !spell.channels());
        assert_eq!(spell.damage(), 0.);
        let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        bench[4] = wand;
        let restored = unpack(&bench).unwrap();
        assert!(
            grid.iter()
                .zip(&restored)
                .all(|(a, b)| ItemStack::matches(a, b))
        );
    }
    for slot in [8, 7, 6, 5, 3, 2, 1, 0] {
        let old = std::mem::replace(&mut grid[slot], element(Element::Fire, Tier::Common));
        let spell = Spell::read(&craft(&grid).unwrap()).unwrap();
        assert_eq!(spell.elements, [Element::Fire]);
        assert_eq!(spell.runes.len(), 7);
        grid[slot] = element(Element::Fire, Tier::Unique);
        assert!(craft(&grid).is_none());
        grid[slot] = old;
    }
}

#[test]
fn existing_four_rank_wands_and_paired_unique_models() {
    steel_registry::init_vanilla_registry();
    let wand = bound(Element::Water, Wood::Oak, &[Rune::Bounce]);
    let spell = Spell::read(&wand).unwrap();
    let mut saved = serde_json::to_value(&spell).unwrap();
    saved["tiers"].as_array_mut().unwrap().truncate(4);
    assert_eq!(serde_json::from_value::<Spell>(saved).unwrap(), spell);
    let mut grid = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    grid[4] = ItemStack::new(&i::STICK);
    grid[3] = element(Element::Water, Tier::Unique);
    grid[8] = element(Element::Fire, Tier::Unique);
    for expected in ["Water", "Fire"] {
        let pair = Spell::read(&craft(&grid).unwrap()).unwrap();
        assert_eq!(pair.familiar_model(), Some(expected));
        assert_eq!(pair.elements.len(), 2);
        grid.swap(3, 8);
    }
}
