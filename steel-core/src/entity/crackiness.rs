//! Vanilla `Crackiness`: how cracked something looks at a remaining health or durability
//! fraction.

use steel_registry::item_stack::ItemStack;

/// Vanilla `Crackiness.Level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrackinessLevel {
    /// No cracks.
    None,
    /// The first cracks.
    Low,
    /// Heavier cracks.
    Medium,
    /// Nearly broken.
    High,
}

/// The fractions below which each crack level shows (vanilla `Crackiness`).
#[derive(Debug, Clone, Copy)]
pub struct Crackiness {
    fraction_low: f32,
    fraction_medium: f32,
    fraction_high: f32,
}

impl Crackiness {
    /// Vanilla `Crackiness.GOLEM`, by the iron golem's health fraction.
    pub const GOLEM: Self = Self::new(0.75, 0.5, 0.25);
    /// Vanilla `Crackiness.WOLF_ARMOR`, by the wolf armor's durability fraction.
    pub const WOLF_ARMOR: Self = Self::new(0.95, 0.69, 0.32);

    const fn new(fraction_low: f32, fraction_medium: f32, fraction_high: f32) -> Self {
        Self {
            fraction_low,
            fraction_medium,
            fraction_high,
        }
    }

    /// Vanilla `byDamage(damage, maxDamage)`: the crack level of an item worn down by
    /// `damage` of `max_damage`.
    #[must_use]
    pub fn by_damage(self, damage: i32, max_damage: i32) -> CrackinessLevel {
        self.by_fraction((max_damage - damage) as f32 / max_damage as f32)
    }

    /// Vanilla `byDamage(item)`: the crack level of `item`, none if it cannot be damaged.
    #[must_use]
    pub fn by_item_damage(self, item: &ItemStack) -> CrackinessLevel {
        if item.is_damageable_item() {
            self.by_damage(item.get_damage_value(), item.get_max_damage())
        } else {
            CrackinessLevel::None
        }
    }

    /// Vanilla `byFraction`: the crack level at `fraction` of full health or durability.
    #[must_use]
    pub fn by_fraction(self, fraction: f32) -> CrackinessLevel {
        if fraction < self.fraction_high {
            CrackinessLevel::High
        } else if fraction < self.fraction_medium {
            CrackinessLevel::Medium
        } else if fraction < self.fraction_low {
            CrackinessLevel::Low
        } else {
            CrackinessLevel::None
        }
    }
}
