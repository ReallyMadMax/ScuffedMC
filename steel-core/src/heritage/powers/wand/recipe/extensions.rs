use super::{Rune, Spell};
use Rune::*;

impl Rune {
    pub(crate) fn stat(self) -> Option<(Rune, f64, &'static str)> {
        Some(match self {
            Dash => (Reach, 6.0, "Distance"),
            Blink => (Reach, 8.0, "Distance"),
            Ascension => (Reach, 8.0, "Height"),
            Glide => (Lasting, 6.0, "Seconds"),
            Grapple => (Reach, 12.0, "Pull range"),
            Recoil => (Power, 1.1, "Impulse"),
            Exchange => (Reach, 4.0, "Search radius"),
            Recall => (Lasting, 5.0, "Seconds"),
            Excavation => (Size, 1.5, "Radius"),
            Cultivation => (Size, 3.0, "Radius"),
            Irrigation => (Size, 4.0, "Radius"),
            Transmutation => (Size, 2.0, "Radius"),
            Smelting => (Size, 2.0, "Radius"),
            Illumination => (Lasting, 30.0, "Seconds"),
            Absorption => (Size, 3.0, "Radius"),
            Weathercall => (Size, 5.0, "Radius"),
            Familiar => (Power, 3.0, "Damage"),
            Sentinel => (Power, 4.0, "Damage"),
            Swarm => (Power, 3.0, "Spirits"),
            Decoy => (Lasting, 8.0, "Seconds"),
            Possession => (Lasting, 8.0, "Seconds"),
            Resurrection => (Power, 4.0, "Damage"),
            Totem => (Size, 4.0, "Radius"),
            Wall => (Size, 5.0, "Width"),
            Bridge => (Reach, 8.0, "Length"),
            Pillar => (Reach, 5.0, "Height"),
            Dome => (Size, 3.0, "Radius"),
            Staircase => (Reach, 5.0, "Steps"),
            Platform => (Size, 3.0, "Width"),
            Cage => (Lasting, 6.0, "Seconds"),
            Reservoir => (Power, 40., "Extra mana"),
            Wellspring => (Power, 5., "Extra mana/s"),
            Barrier => (Power, 6.0, "Absorption"),
            Reflection => (Power, 25.0, "Reflected %"),
            Fortification => (Power, 15.0, "Reduction %"),
            Thorns => (Power, 20.0, "Returned %"),
            Lingering => (Lasting, 4.0, "Seconds"),
            Sanctuary => (Lasting, 6.0, "Seconds"),
            Purification => (Power, 1.0, "Cleanses per 3s"),
            Interception => (Power, 1.0, "Charges"),
            SecondWind => (Power, 20.0, "Heal %"),
            Proximity => (Size, 4.0, "Radius"),
            Periodic => (Power, 1.0, "Pulses per 3s"),
            _ => return None,
        })
    }
    pub(crate) fn trigger(self) -> bool {
        matches!(
            self,
            OnImpact
                | OnKill
                | OnDamage
                | CriticalHealth
                | OnExpiration
                | Proximity
                | DelayedCast
                | Periodic
        )
    }
}

impl Spell {
    pub(crate) fn stat_at(&self, i: usize) -> f64 {
        let Some((source, base, _)) = self.runes[i].stat() else {
            return 0.;
        };
        base * self.modifier_scale(i) * (1. + self.incoming(i, source))
    }
    pub(crate) fn stat(&self, r: Rune) -> f64 {
        self.runes
            .iter()
            .enumerate()
            .filter(|(_, kind)| **kind == r)
            .map(|(i, _)| self.stat_at(i))
            .sum()
    }
}
