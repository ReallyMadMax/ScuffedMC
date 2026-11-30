//! Vanilla `BowItem`: held in use while drawn; skeletons fire it through
//! `RangedBowAttackGoal`.
//!
//! TODO(bow): port the player's `use` / `releaseUsing` path (`ProjectileWeaponItem.draw`
//! with infinity and multishot, `shoot`, the shoot sound and the used stat).

use steel_macros::item_behavior;
use steel_registry::item_stack::ItemStack;

use crate::behavior::{ItemBehavior, ItemUseAnimation};
use crate::entity::LivingEntity;

/// Vanilla `BowItem.getUseDuration`.
const USE_DURATION: i32 = 72_000;

/// Behavior for the bow item.
#[item_behavior]
pub struct BowItem;

impl BowItem {
    /// Vanilla `BowItem.MAX_DRAW_DURATION`: ticks of drawing for full power.
    pub const MAX_DRAW_DURATION: i32 = 20;

    /// Vanilla `BowItem.getPowerForTime`: the draw power after `time_held` ticks, easing
    /// up to 1 at [`Self::MAX_DRAW_DURATION`].
    #[must_use]
    pub fn get_power_for_time(time_held: i32) -> f32 {
        let pow = time_held as f32 / Self::MAX_DRAW_DURATION as f32;
        ((pow * pow + pow * 2.0) / 3.0).min(1.0)
    }
}

impl ItemBehavior for BowItem {
    fn get_use_animation(&self, _stack: &ItemStack) -> ItemUseAnimation {
        ItemUseAnimation::Bow
    }

    fn get_use_duration(&self, _stack: &ItemStack, _user: &dyn LivingEntity) -> i32 {
        USE_DURATION
    }
}

#[cfg(test)]
mod tests {
    use super::BowItem;

    #[test]
    fn bow_power_eases_up_to_full_draw() {
        assert!(BowItem::get_power_for_time(0).abs() < f32::EPSILON);
        assert!((BowItem::get_power_for_time(10) - 1.25 / 3.0).abs() < 1.0e-6);
        assert!((BowItem::get_power_for_time(20) - 1.0).abs() < f32::EPSILON);
        assert!((BowItem::get_power_for_time(60) - 1.0).abs() < f32::EPSILON);
    }
}
