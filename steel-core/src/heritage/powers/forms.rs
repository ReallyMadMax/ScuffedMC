use super::{Cast, Fighter, LivingEntity, Player};
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use steel_registry::vanilla_attributes;
use steel_utils::Identifier;

const TITAN: Identifier = Identifier::new_static("steel", "ancestry_titan");

impl Cast {
    pub(super) fn begin_form(&self, p: &Player) {
        if (self.class, self.id) == (Fighter, 26) {
            p.attributes().lock().set_modifier(
                vanilla_attributes::SCALE,
                AttributeModifier {
                    id: TITAN,
                    amount: 2.,
                    operation: AttributeModifierOperation::AddValue,
                },
                false,
            );
            p.refresh_dirty_attributes();
        }
    }
    pub(super) fn end_form(&self, p: &Player) {
        if (self.class, self.id) == (Fighter, 26) {
            super::titan::return_to_entry(p);
            p.attributes()
                .lock()
                .remove_modifier(vanilla_attributes::SCALE, &TITAN);
            p.refresh_dirty_attributes();
        }
    }
}
