//! Vanilla `UseItemGoal`: a mob raises an item and uses it while a condition holds, as
//! a wandering trader drinks invisibility at night and milk by day.

use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_utils::types::InteractionHand;

use super::selector::{Goal, GoalControls};
use crate::entity::PathfinderMob;
use crate::entity::mob_item_use::{start_using_item, stop_using_item};
use crate::inventory::equipment::EquipmentSlot;

/// Vanilla `UseItemGoal`'s finishing-sound volume and pitch, `nextFloat() * 0.2 + 0.9`.
const FINISH_SOUND_VOLUME: f32 = 1.0;
const FINISH_SOUND_PITCH_SPREAD: f32 = 0.2;
const FINISH_SOUND_MIN_PITCH: f32 = 0.9;

/// Whether the mob should use the item now.
type CanUseSelector = Box<dyn Fn(&dyn PathfinderMob) -> bool + Send>;

pub struct UseItemGoal {
    item: ItemStack,
    finish_using_sound: Option<SoundEventRef>,
    can_use_selector: CanUseSelector,
}

impl UseItemGoal {
    #[must_use]
    pub(crate) fn new(
        item: ItemStack,
        finish_using_sound: Option<SoundEventRef>,
        can_use_selector: impl Fn(&dyn PathfinderMob) -> bool + Send + 'static,
    ) -> Self {
        Self {
            item,
            finish_using_sound,
            can_use_selector: Box::new(can_use_selector),
        }
    }
}

impl Goal for UseItemGoal {
    /// Vanilla sets no flags, so the goal never blocks others.
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        (self.can_use_selector)(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.living_base().is_using_item()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let item = self.item.clone();
        mob.with_equipment_slot_mut(EquipmentSlot::MainHand, &mut |stack| {
            *stack = item.clone();
        });
        start_using_item(mob, InteractionHand::MainHand);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        // Vanilla's `setItemSlot` ends an unfinished use as the hand empties.
        if mob.living_base().is_using_item() {
            stop_using_item(mob);
        }
        mob.with_equipment_slot_mut(EquipmentSlot::MainHand, &mut |stack| {
            *stack = ItemStack::empty();
        });
        if let Some(sound) = self.finish_using_sound {
            let pitch = rand::random::<f32>() * FINISH_SOUND_PITCH_SPREAD + FINISH_SOUND_MIN_PITCH;
            mob.play_sound(sound, FINISH_SOUND_VOLUME, pitch);
        }
    }
}
