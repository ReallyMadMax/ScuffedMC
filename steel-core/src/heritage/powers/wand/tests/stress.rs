use super::*;
use steel_registry::data_components::{
    CustomData,
    vanilla_components::{CUSTOM_DATA, MAX_STACK_SIZE},
};

const IMPACT: [f32; 8] = [4., 5., 7., 10., 15., 22., 24., 26.];
const RANKS: [&str; 8] = [
    "Common",
    "Uncommon",
    "Rare",
    "Epic",
    "Legendary",
    "Mythic",
    "Divine",
    "Unique",
];

fn sigil(kind: &str, name: &str, tier: &str) -> ItemStack {
    let mut tag = simdnbt::owned::NbtCompound::new();
    tag.insert(
        "ancestry_sigil_v1",
        format!(r#"[{{"{kind}":"{name}"}},"{tier}"]"#),
    );
    let mut item = ItemStack::new(&i::PAPER);
    item.set(CUSTOM_DATA, CustomData::try_from_compound(tag).unwrap());
    item
}

fn stone(e: Element, rank: &str) -> ItemStack {
    if e == Element::Divine {
        return ItemStack::new(&i::GOLD_INGOT);
    }
    let mut tag = simdnbt::owned::NbtCompound::new();
    tag.insert("ancestry_element_v1", format!("{e:?}"));
    tag.insert("ancestry_element_rank_v1", rank);
    let mut item = ItemStack::new(&i::PAPER);
    item.set(MAX_STACK_SIZE, 1);
    item.set(CUSTOM_DATA, CustomData::try_from_compound(tag).unwrap());
    item
}

fn check(s: &Spell) {
    for stat in [
        s.range(),
        s.radius(),
        s.speed(),
        s.damage() as f64,
        s.power() as f64,
    ] {
        assert!(stat.is_finite() && stat >= 0., "{s:?}");
    }
    assert!((1..=mana::CAP).contains(&s.mana()));
    if s.channels() {
        assert_eq!(s.recovery(), SECOND / 5);
    } else {
        assert!(s.recovery() >= 8);
    }
}

#[test]
fn neutral_impact_damage_tracks_tiers_and_pair_bonus() {
    init_vanilla_registry();
    let mut input = grid();
    input[3] = ItemStack::new(&i::BIRCH_PLANKS);
    for &element in Element::ALL {
        for (&rank, hp) in RANKS.iter().zip(IMPACT) {
            input[0] = ItemStack::empty();
            input[1] = stone(element, rank);
            let read = |items: &[ItemStack]| Spell::read(&craft(items).unwrap()).unwrap();
            let single = read(&input);
            if element == Element::Divine {
                assert_eq!(single.damage(), 4.);
                break;
            }
            assert_eq!(single.damage(), hp, "{element:?} {rank}");
            input[0] = stone(element, rank);
            assert!((read(&input).damage() - hp * 4. / 3.).abs() < 1e-5);
            input[0] = stone(Element::Ice, "Common");
            assert!((read(&input).damage() - (hp + 4.) * 2. / 3.).abs() < 1e-5);
        }
    }
}

#[test]
fn element_power_is_local_and_survives_rebinding() {
    init_vanilla_registry();
    let mut input = grid();
    input[0] = stone(Element::Fire, "Common");
    let common = Spell::read(&craft(&input).unwrap()).unwrap();
    for (n, rank) in RANKS.iter().enumerate() {
        input[0] = stone(Element::Fire, rank);
        let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        bench[4] = craft(&input).unwrap();
        let spell = Spell::read(&craft(&unpack(&bench).unwrap()).unwrap()).unwrap();
        let scale = 10_f64.powf(n as f64 / 7.);
        let ratio = spell.element_damage(0) / common.element_damage(0);
        assert!((ratio - IMPACT[n] / IMPACT[0]).abs() < 1e-5);
        assert_eq!(
            spell.element_ticks(0, 160),
            (common.element_ticks(0, 160) as f64 * scale) as i32
        );
        assert_eq!(spell.element_ticks(1, 160), common.element_ticks(1, 160));
        assert_eq!(spell.element_damage(1), common.element_damage(1));
        assert_eq!(spell.mana(), common.mana() + n as u32);
    }
}

#[test]
fn every_scaled_modifier_stat_uses_its_rank_curve() {
    init_vanilla_registry();
    for &r in Rune::ALL {
        let Some((_, base, _)) = r.stat() else {
            continue;
        };
        let mut input = grid();
        for (n, rank) in RANKS.iter().enumerate() {
            input[5] = sigil("Rune", &format!("{r:?}"), rank);
            let s = Spell::read(&craft(&input).unwrap()).unwrap();
            let expected = if r == Rune::Reflection {
                25. * (n + 1) as f64
            } else {
                base * 10_f64.powf(n as f64 / 7.)
            };
            assert!((s.stat(r) - expected).abs() < 1e-6, "{r:?} {rank}");
        }
    }
}

// Exercise real bindings, packets, block edits, effect scheduling and impact resolution.
// Run separately from the fast suite so the fixture has a stable tick and memory budget.
#[test]
#[ignore = "headless world soak"]
fn element_modifier_world_matrix() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_matrix");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Matrix", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    let at = DVec3::new(8., 64., 8.);
    p.teleport_to(at).unwrap();
    let mut input = grid();
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    let mut count = 0;
    let book = Wands::default();
    for (n, rank) in RANKS.iter().enumerate() {
        for (j, &e) in Element::ALL.iter().enumerate() {
            input[1] = stone(e, rank);
            for (k, &r) in Rune::ALL.iter().enumerate() {
                let wood = Wood::ALL[(k + n + j) % Wood::ALL.len()];
                input[3] = sigil("Wood", &format!("{wood:?}"), rank);
                input[5] = sigil("Rune", &format!("{r:?}"), rank);
                bench[4] = craft(&input).unwrap();
                let s = Arc::new(Spell::read(&bench[4]).unwrap());
                assert_eq!(s.runes, [r]);
                assert_eq!(s.elements, [e]);
                assert_eq!(s.wood, wood);
                assert!(unpack(&bench).is_some());
                check(&s);
                let now = count * 20000 + 1;
                book.resolve(&p, &s, at + DVec3::Z, None, DVec3::Z, now);
                book.tick(now + 1);
                book.tick(now + 19000);
                book.reset(p.uuid());
                assert!(p.position().is_finite());
                count += 1;
            }
        }
        eprintln!("{rank}: {count} world resolutions");
    }
}

#[test]
#[ignore = "ordered recipes"]
fn ordered_elements_and_unique_modifier_pairs() {
    init_vanilla_registry();
    let mut input = grid();
    let mut count = 0;
    for &a in Element::ALL {
        input[0] = stone(a, "Epic");
        for &b in Element::ALL {
            input[1] = stone(b, "Epic");
            input[2] = ItemStack::empty();
            for c in std::iter::once(None).chain(Element::ALL.iter().copied().map(Some)) {
                if let Some(c) = c {
                    input[2] = stone(c, "Epic");
                    assert!(craft(&input).is_none());
                    continue;
                }
                if a == Element::Divine || b == Element::Divine {
                    assert!(craft(&input).is_none());
                    continue;
                }
                input[3] = sigil("Wood", "Mangrove", "Unique");
                for (slot, r) in ["Scatter", "Fork", "Echo", "Split"].iter().enumerate() {
                    input[slot + 5] = sigil("Rune", r, "Unique");
                }
                let s = Spell::read(&craft(&input).unwrap()).unwrap();
                check(&s);
                assert_eq!(s.elements.len(), 2);
                assert_eq!(s.extra_bolts(), 3);
                count += 1;
            }
        }
    }
    eprintln!("{count} ordered pairs and all third elements rejected");
    input = grid();
    // A four-cell Unique plus one Common leaves space for exactly three modifiers.
    input[0] = stone(Element::Ice, "Common");
    input[1] = stone(Element::Fire, "Unique");
    input[3] = sigil("Wood", "Crimson", "Unique");
    input[8] = sigil("Rune", "Power", "Unique");
    for &a in Rune::ALL {
        input[5] = sigil("Rune", &format!("{a:?}"), "Unique");
        for &b in Rune::ALL {
            input[6] = sigil("Rune", &format!("{b:?}"), "Unique");
            let s = Spell::read(&craft(&input).unwrap()).unwrap();
            check(&s);
            assert_eq!(s.runes, [a, b, Rune::Power]);
            input[7] = sigil("Rune", "Split", "Unique");
            assert!(craft(&input).is_none());
            input[7] = ItemStack::empty();
        }
    }
}

// All four sockets fit beside two one-cell runes. Reuse their bound layout
// so this checks ordering and numeric resolution without reserializing 41M items.
#[test]
#[ignore = "exhaustive four-modifier stat sweep"]
fn four_modifier_orders() {
    init_vanilla_registry();
    let mut input = grid();
    input[0] = stone(Element::Water, "Epic");
    input[1] = stone(Element::Lightning, "Epic");
    input[3] = sigil("Wood", "Mangrove", "Unique");
    for slot in &mut input[5..] {
        *slot = sigil("Rune", "Power", "Unique");
    }
    let wand = craft(&input).unwrap();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(12);
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let mut spell = Spell::read(&wand).unwrap();
            scope.spawn(move || {
                for &a in Rune::ALL.iter().skip(worker).step_by(workers) {
                    for &b in Rune::ALL {
                        for &c in Rune::ALL {
                            for &d in Rune::ALL {
                                spell.runes.copy_from_slice(&[a, b, c, d]);
                                check(&spell);
                                for i in 0..4 {
                                    assert!(spell.stat_at(i).is_finite());
                                }
                            }
                        }
                    }
                }
            });
        }
    });
}
