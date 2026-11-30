//! Vanilla `CrossbowAttackMob`: a ranged mob that loads and fires a crossbow.

use steel_registry::vanilla_items;

use crate::behavior::items::CrossbowItem;
use crate::entity::{RangedAttackMob, SharedEntity, get_weapon_holding_hand};

/// Vanilla `CrossbowAttackMob`.
pub trait CrossbowAttackMob: RangedAttackMob {
    /// Vanilla `setChargingCrossbow` (synced for the charging pose).
    fn set_charging_crossbow(&self, charging: bool);

    /// Vanilla `onCrossbowAttackPerformed`.
    fn on_crossbow_attack_performed(&self);

    /// Vanilla `performCrossbowAttack`: fires the held crossbow at the target.
    fn perform_crossbow_attack(&self, entity: &SharedEntity, crossbow_power: f32)
    where
        Self: Sized,
    {
        if let Some(world) = self.level() {
            let hand = get_weapon_holding_hand(self, &vanilla_items::CROSSBOW);
            let holds_crossbow = self
                .equipment_in_slot(hand.into())
                .is(&vanilla_items::CROSSBOW);
            if holds_crossbow {
                let target = self.target();
                CrossbowItem::perform_shooting(
                    &world,
                    entity,
                    hand,
                    crossbow_power,
                    self.ranged_attack_uncertainty(&world),
                    target.as_ref(),
                );
            }
        }
        self.on_crossbow_attack_performed();
    }
}
