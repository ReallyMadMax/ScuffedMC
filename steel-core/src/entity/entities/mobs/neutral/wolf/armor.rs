//! Vanilla `Wolf`'s wolf armor: worn on the body slot by a grown tamed wolf, it takes the
//! damage instead of the wolf, cracks as it wears down, and mends with armadillo scutes.

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::item_stack_template::ItemStackTemplate;
use steel_registry::particle_type::{ItemParticleOption, ParticleData};
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::{sound_events, vanilla_items, vanilla_particle_types};
use steel_utils::types::InteractionHand;

use super::{WolfEntity, consume_held_item};
use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, Crackiness, Entity as _, LivingEntity as _, Mob as _, TamableAnimal as _,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::World;

/// Vanilla `ARMOR_REPAIR_UNIT`: a scute mends this fraction of the armor's durability.
const ARMOR_REPAIR_UNIT: f32 = 0.125;
/// Vanilla `actuallyHurt`'s crack particles: this many scute shards, a block up...
const CRACK_PARTICLE_COUNT: i32 = 20;
const CRACK_PARTICLE_HEIGHT: f64 = 1.0;
/// ...spread this far on each axis, at this speed.
const CRACK_PARTICLE_SPREAD: DVec3 = DVec3::new(0.2, 0.1, 0.2);
const CRACK_PARTICLE_SPEED: f64 = 0.1;

impl WolfEntity {
    /// Vanilla `getBodyArmorItem`.
    fn body_armor_item(&self) -> ItemStack {
        let mut body = ItemStack::empty();
        self.with_equipment_slot(EquipmentSlot::Body, &mut |item| {
            body = item.copy_with_count(item.count());
        });
        body
    }

    /// Vanilla `canArmorAbsorb`: wolf armor takes all damage the source does not bypass it
    /// with.
    pub(super) fn can_armor_absorb(&self, source: &DamageSource) -> bool {
        self.body_armor_item().is(&vanilla_items::WOLF_ARMOR)
            && !source.is(&DamageTypeTag::BYPASSES_WOLF_ARMOR)
    }

    /// Vanilla `actuallyHurt` with absorbing armor: the armor loses durability instead of
    /// the wolf health, and cracks audibly when it looks more worn.
    pub(super) fn absorb_with_armor(&self, world: &World, damage: f32) {
        let mut crack_before = None;
        let mut broke = false;
        let mut armor_item = &*vanilla_items::AIR;
        self.with_equipment_slot_mut(EquipmentSlot::Body, &mut |armor| {
            crack_before = Some(Crackiness::WOLF_ARMOR.by_item_damage(armor));
            armor_item = armor.item;
            broke = armor.hurt_and_break(damage.ceil() as i32, false);
        });
        if broke {
            self.on_equipped_item_broken(armor_item, EquipmentSlot::Body);
        }
        if crack_before != Some(Crackiness::WOLF_ARMOR.by_item_damage(&self.body_armor_item())) {
            self.play_sound(&sound_events::ITEM_WOLF_ARMOR_CRACK, 1.0, 1.0);
            let position = self.position();
            world.send_particles(
                ParticleData::new(
                    &vanilla_particle_types::ITEM,
                    ItemParticleOption::new(ItemStackTemplate::new(
                        &vanilla_items::ARMADILLO_SCUTE,
                    )),
                ),
                DVec3::new(position.x, position.y + CRACK_PARTICLE_HEIGHT, position.z),
                CRACK_PARTICLE_COUNT,
                CRACK_PARTICLE_SPREAD,
                CRACK_PARTICLE_SPEED,
            );
        }
    }

    /// The armor branches of vanilla `mobInteract` for a tamed wolf: its owner fits armor
    /// on a grown wolf without any, or mends a sitting wolf's worn armor with its repair
    /// material.
    pub(super) fn interact_with_armor(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
    ) -> Option<InteractionResult> {
        if !self.is_owned_by(player) {
            return None;
        }
        if self.is_equippable_in_slot(item_stack, EquipmentSlot::Body)
            && !self.is_wearing_body_armor()
            && !AgeableMob::is_baby(self)
        {
            let armor = item_stack.copy_with_count(1);
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::Body, armor.copy_with_count(1));
            self.on_equip_item(EquipmentSlot::Body, &ItemStack::empty(), &armor);
            self.set_guaranteed_drop(EquipmentSlot::Body);
            self.set_persistence_required();
            consume_held_item(player, hand);
            return Some(InteractionResult::Success);
        }

        let armor = self.body_armor_item();
        if self.is_in_sitting_pose()
            && self.is_wearing_body_armor()
            && armor.is_damaged()
            && armor.is_valid_repair_item(item_stack)
        {
            {
                let mut inventory = player.inventory.lock();
                inventory.shrink_item_in_hand(hand, 1);
            }
            self.play_sound(&sound_events::ITEM_WOLF_ARMOR_REPAIR, 1.0, 1.0);
            let repair_unit = (armor.get_max_damage() as f32 * ARMOR_REPAIR_UNIT) as i32;
            self.with_equipment_slot_mut(EquipmentSlot::Body, &mut |armor| {
                armor.set_damage_value((armor.get_damage_value() - repair_unit).max(0));
            });
            return Some(InteractionResult::Success);
        }
        None
    }
}
