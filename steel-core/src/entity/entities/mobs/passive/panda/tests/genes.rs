//! Panda genes: names, ids, the shown personality, the spawn odds and inheritance.

use rustc_hash::FxHashMap;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;

use super::super::gene::Gene;

/// Vanilla `getRandom` draws `nextInt(16)`.
const ROLLS: u32 = 16;
/// Enough seeds for every gene and mutation to show up.
const SEEDS: u64 = 4096;
/// Odd multiplier spreading test seeds over the seed space: consecutive legacy seeds
/// start out nearly alike.
pub(super) const SEED_SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;

#[test]
fn genes_keep_their_vanilla_ids_and_names() {
    let expected = [
        (0, "normal", false),
        (1, "lazy", false),
        (2, "worried", false),
        (3, "playful", false),
        (4, "brown", true),
        (5, "weak", true),
        (6, "aggressive", false),
    ];
    for (gene, (id, name, recessive)) in Gene::ALL.into_iter().zip(expected) {
        assert_eq!(gene.id(), id);
        assert_eq!(gene.name(), name);
        assert_eq!(gene.is_recessive(), recessive);
        assert_eq!(Gene::by_id(id), gene);
        assert_eq!(Gene::by_name(name), Some(gene));
    }
    assert_eq!(Gene::by_id(7), Gene::Normal, "out of range reads as normal");
    assert_eq!(Gene::by_id(-1), Gene::Normal);
    assert_eq!(Gene::by_name("sleepy"), None);
}

#[test]
fn recessive_genes_only_show_when_both_genes_carry_them() {
    assert_eq!(
        Gene::variant_from_genes(Gene::Brown, Gene::Brown),
        Gene::Brown
    );
    assert_eq!(
        Gene::variant_from_genes(Gene::Brown, Gene::Weak),
        Gene::Normal
    );
    assert_eq!(
        Gene::variant_from_genes(Gene::Weak, Gene::Lazy),
        Gene::Normal
    );
    assert_eq!(Gene::variant_from_genes(Gene::Weak, Gene::Weak), Gene::Weak);
    // A dominant main gene always shows, whatever hides behind it.
    assert_eq!(
        Gene::variant_from_genes(Gene::Lazy, Gene::Brown),
        Gene::Lazy
    );
    assert_eq!(
        Gene::variant_from_genes(Gene::Aggressive, Gene::Weak),
        Gene::Aggressive
    );
    assert_eq!(
        Gene::variant_from_genes(Gene::Normal, Gene::Weak),
        Gene::Normal
    );
}

/// Vanilla `getRandom` maps the sixteen rolls unevenly: lazy, worried, playful and
/// aggressive one each, weak five, brown two and normal five.
#[test]
fn random_genes_follow_the_vanilla_odds() {
    let mut counts: FxHashMap<Gene, u32> = FxHashMap::default();
    for seed in (0..SEEDS).map(|seed| seed.wrapping_mul(SEED_SPREAD)) {
        let mut random = LegacyRandom::from_seed(seed);
        let mut replay = LegacyRandom::from_seed(seed);
        let gene = Gene::random(&mut random);
        let roll = replay.next_i32_bounded(ROLLS as i32);
        let expected = match roll {
            0 => Gene::Lazy,
            1 => Gene::Worried,
            2 => Gene::Playful,
            4 => Gene::Aggressive,
            3 | 5..=8 => Gene::Weak,
            9 | 10 => Gene::Brown,
            _ => Gene::Normal,
        };
        assert_eq!(gene, expected, "seed {seed} rolled {roll}");
        *counts.entry(gene).or_default() += 1;
    }
    assert_eq!(counts.len(), Gene::ALL.len(), "every gene comes up");
}
