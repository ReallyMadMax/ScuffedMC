//! Vanilla `Panda.Gene`: the panda's two genes and the personality they show.

use steel_utils::random::Random;

/// Vanilla `getRandom` rolls `nextInt(16)`: one roll each for the personalities, weak
/// below [`WEAK_ROLLS_BELOW`], brown below [`BROWN_ROLLS_BELOW`], normal above.
const RANDOM_ROLLS: i32 = 16;
const LAZY_ROLL: i32 = 0;
const WORRIED_ROLL: i32 = 1;
const PLAYFUL_ROLL: i32 = 2;
const AGGRESSIVE_ROLL: i32 = 4;
const WEAK_ROLLS_BELOW: i32 = 9;
const BROWN_ROLLS_BELOW: i32 = 11;

/// A panda gene (vanilla `Panda.Gene`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gene {
    /// No special personality.
    Normal,
    /// Lies on its back and moves slowly.
    Lazy,
    /// Avoids players and monsters and hides from thunder.
    Worried,
    /// Rolls over.
    Playful,
    /// A recessive brown coat.
    Brown,
    /// A recessive frailty: less health and frequent sneezes.
    Weak,
    /// Fights back.
    Aggressive,
}

impl Gene {
    /// All genes in id order.
    pub const ALL: [Self; 7] = [
        Self::Normal,
        Self::Lazy,
        Self::Worried,
        Self::Playful,
        Self::Brown,
        Self::Weak,
        Self::Aggressive,
    ];

    /// The gene's synced id.
    #[must_use]
    pub const fn id(self) -> i8 {
        self as i8
    }

    /// Vanilla `byId`: out-of-range ids read as [`Gene::Normal`].
    #[must_use]
    pub const fn by_id(id: i8) -> Self {
        if id < 0 || id as usize >= Self::ALL.len() {
            return Self::Normal;
        }
        Self::ALL[id as usize]
    }

    /// The gene's saved name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Lazy => "lazy",
            Self::Worried => "worried",
            Self::Playful => "playful",
            Self::Brown => "brown",
            Self::Weak => "weak",
            Self::Aggressive => "aggressive",
        }
    }

    /// Parses a saved name.
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|gene| gene.name() == name)
    }

    /// Whether the gene only shows when both genes carry it.
    #[must_use]
    pub const fn is_recessive(self) -> bool {
        matches!(self, Self::Brown | Self::Weak)
    }

    /// Vanilla `getVariantFromGenes`: the personality a panda with these genes shows.
    #[must_use]
    pub fn variant_from_genes(main_gene: Self, hidden_gene: Self) -> Self {
        if !main_gene.is_recessive() || main_gene == hidden_gene {
            main_gene
        } else {
            Self::Normal
        }
    }

    /// Vanilla `getRandom`: weak and normal genes are common, the personalities rare.
    pub fn random(random: &mut impl Random) -> Self {
        match random.next_i32_bounded(RANDOM_ROLLS) {
            LAZY_ROLL => Self::Lazy,
            WORRIED_ROLL => Self::Worried,
            PLAYFUL_ROLL => Self::Playful,
            AGGRESSIVE_ROLL => Self::Aggressive,
            roll if roll < WEAK_ROLLS_BELOW => Self::Weak,
            roll if roll < BROWN_ROLLS_BELOW => Self::Brown,
            _ => Self::Normal,
        }
    }
}
