//! The first edge in each row forms one cycle. Negative edges are inferred,
//! never maintained in a second table. See tools/affinity_chart.py in the client.
use super::{Element, Rune, Spell};
use Element::*;

pub(super) const MAJOR: i32 = 30;
const DOUBLE: i32 = 2;
pub(super) const MAX_EDGE_PERCENT: i32 = MAJOR * DOUBLE;
const MINOR: i32 = 15;
pub(super) const SIGNATURE: u32 = 15;

impl Element {
    // Major win, two minor wins, signature modifier.
    pub(super) const fn affinities(self) -> (Self, [Self; 2], Rune) {
        match self {
            Water => (Fire, [Venom, Dark], Rune::Barrier),
            Fire => (Nature, [Dark, Ice], Rune::Split),
            Nature => (Earth, [Cosmic, Water], Rune::Cultivation),
            Earth => (Lightning, [Fire, Void], Rune::Mend),
            Lightning => (Air, [Cosmic, Water], Rune::Relay),
            Air => (Venom, [Fire, Nature], Rune::Swift),
            Venom => (Cosmic, [Divine, Earth], Rune::Thorns),
            Cosmic => (Divine, [Void, Light], Rune::Echo),
            Divine => (Void, [Light, Lightning], Rune::Sanctuary),
            Void => (Light, [Lightning, Air], Rune::Blink),
            Light => (Dark, [Ice, Venom], Rune::Reflection),
            Dark => (Ice, [Nature, Divine], Rune::Homing),
            Ice => (Water, [Earth, Air], Rune::Stasis),
        }
    }

    fn advantage(self, other: Self) -> i32 {
        let (major, minor, _) = self.affinities();
        if major == other {
            MAJOR
        } else if minor.contains(&other) {
            MINOR
        } else {
            0
        }
    }

    pub(super) fn matchup(self, other: Self) -> i32 {
        if self == Divine || other == Divine || self == other {
            return 0;
        }
        // Void amplifies incoming and outgoing hits independently.
        if self == Void || other == Void {
            return MAJOR;
        }
        self.advantage(other) - other.advantage(self)
    }
}

impl Spell {
    pub(super) fn edge(&self, defense: &[Element]) -> f64 {
        self.matchup_edge(defense, Element::matchup)
    }

    pub(super) fn matchup_edge(
        &self,
        defense: &[Element],
        matchup: impl Fn(Element, Element) -> i32,
    ) -> f64 {
        let pairs = self.elements.len() * defense.len();
        if pairs == 0 {
            return 0.;
        }
        let mut net = 0;
        for &attack in &self.elements {
            for &target in defense {
                net += matchup(attack, target);
            }
        }
        net *= self.affinity_multiplier(defense);
        f64::from(net) / (100. * pairs as f64)
    }

    // A doubled wand intensifies both sides of the matchup, once per duel.
    pub(super) fn affinity_multiplier(&self, defense: &[Element]) -> i32 {
        let doubled = |slots: &[Element]| matches!(slots, [a, b] if a == b);
        if doubled(&self.elements) || doubled(defense) {
            DOUBLE
        } else {
            1
        }
    }

    pub(super) fn signature(&self, rune: Rune) -> Option<Element> {
        self.elements
            .iter()
            .copied()
            .find(|e| e.affinities().2 == rune)
    }

    pub(super) fn synergy(&self, rune: Rune) -> f64 {
        if self.signature(rune).is_some() {
            1. + f64::from(SIGNATURE) / 100.
        } else {
            1.
        }
    }

    pub(super) fn relay_range(&self) -> f64 {
        super::SEEK_RADIUS * self.synergy(Rune::Relay)
    }
}
