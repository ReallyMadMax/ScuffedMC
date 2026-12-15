//! The first edge in each row forms one cycle. Negative edges are inferred,
//! never maintained in a second table. See tools/affinity_chart.py in the client.
use super::{Element, Rune, Spell};
use Element::*;

pub(super) const MAJOR: i32 = 30;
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
        if self == Divine || other == Divine {
            return 0;
        }
        self.advantage(other) - other.advantage(self)
    }
}

impl Spell {
    // Every occupied socket gets one vote. Sum in integer percent before
    // dividing so opposing matchups cancel exactly, including repeated stones.
    pub(super) fn edge(&self, defense: &[Element]) -> f64 {
        let pairs = self.elements.len() * defense.len();
        if pairs == 0 {
            return 0.;
        }
        let net: i32 = self
            .elements
            .iter()
            .flat_map(|&a| defense.iter().map(move |&b| a.matchup(b)))
            .sum();
        f64::from(net) / (100. * pairs as f64)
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
