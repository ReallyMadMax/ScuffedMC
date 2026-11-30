//! Vanilla `KineticWeapon` behavior: a raised spear that, while held up, hurts,
//! knocks back or dismounts whatever its wielder runs into, harder the faster it
//! closes in. Players and mobs share this path.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::components::{KineticWeapon, KineticWeaponCondition};
use steel_registry::data_components::vanilla_components::KINETIC_WEAPON;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_attributes;
use steel_utils::entity_events::EntityStatus;
use steel_utils::types::InteractionHand;

use crate::behavior::{ITEM_BEHAVIORS, ItemBehavior};
use crate::entity::attack_range::{
    StabAttack, attack_range_with, get_hit_entities_along, piercing_can_hit_entity,
};
use crate::entity::{Entity, LivingEntityRef, PartEntity, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{ClipBlockShape, World};

/// [`motion`] reports speed in blocks per second.
const TICKS_PER_SECOND: f64 = 20.0;
/// Players meet a kinetic weapon's speed thresholds in full.
const PLAYER_ACTION_FACTOR: f64 = 1.0;
/// Mobs only need a fifth of the thresholds (vanilla `0.2F`, widened to double).
const MOB_ACTION_FACTOR: f64 = 0.2_f32 as f64;

/// Vanilla `KineticWeapon.getMotion`: an entity's speed in blocks per second. A riding
/// mob moves with its root vehicle; a riding player's known speed already follows it.
#[must_use]
pub(crate) fn motion(entity: &dyn Entity) -> DVec3 {
    let root_vehicle = if entity.as_player().is_none() && entity.is_passenger() {
        entity.root_vehicle()
    } else {
        None
    };
    let known_speed = root_vehicle.map_or_else(|| entity.known_speed(), |root| root.known_speed());
    known_speed * TICKS_PER_SECOND
}

/// Vanilla `KineticWeapon.makeSound`: the sound of raising the weapon.
pub(crate) fn make_sound(weapon: &KineticWeapon, causer: &dyn Entity) {
    let (Some(sound), Some(world)) = (weapon.sound(), causer.level()) else {
        return;
    };
    world.play_sound_holder_at(
        sound,
        causer.sound_source(),
        causer.position(),
        1.0,
        1.0,
        Some(causer.id()),
    );
}

/// Vanilla `ItemStack.onUseTick` on the server: a kinetic weapon charges instead of
/// running the item's own use tick.
///
/// A charge hit can wear or break the weapon in its slot, so `item` (the caller's copy,
/// written back afterwards) is refreshed from the slot.
pub(crate) fn on_use_tick(
    world: &Arc<World>,
    user: LivingEntityRef<'_>,
    item: &mut ItemStack,
    hand: InteractionHand,
    remaining_ticks: i32,
    behavior: &dyn ItemBehavior,
) {
    let Some(weapon) = item.get(KINETIC_WEAPON).cloned() else {
        behavior.on_use_tick(world, user, item, remaining_ticks);
        return;
    };
    let slot = EquipmentSlot::from(hand);
    damage_entities(&weapon, item, remaining_ticks, user, slot, world);
    user.living().with_equipment_slot(slot, &mut |stack| {
        *item = stack.clone();
    });
}

/// Vanilla `KineticWeapon.damageEntities`: hits every entity in reach that the
/// weapon has not hit within its contact cooldown, when the charge is fast enough.
pub(crate) fn damage_entities(
    weapon: &KineticWeapon,
    stack: &ItemStack,
    ticks_remaining: i32,
    user: LivingEntityRef<'_>,
    slot: EquipmentSlot,
    world: &World,
) {
    let living = user.living();
    let use_duration = ITEM_BEHAVIORS
        .get_behavior(stack.item())
        .get_use_duration(stack, living);
    let ticks_used = use_duration - ticks_remaining;
    if ticks_used < weapon.delay_ticks() {
        return;
    }
    let ticks_used = ticks_used - weapon.delay_ticks();
    let look = living.look_angle();
    let attacker_speed = look.dot(motion(living));
    let action_factor = if living.as_player().is_some() {
        PLAYER_ACTION_FACTOR
    } else {
        MOB_ACTION_FACTOR
    };
    let range = attack_range_with(living, stack);
    // Vanilla throws without an `attack_damage` attribute; every spear wielder has one.
    let base_mob_damage = living
        .attributes()
        .lock()
        .get_base_value(vanilla_attributes::ATTACK_DAMAGE)
        .unwrap_or(vanilla_attributes::ATTACK_DAMAGE.default_value);
    let passes = |condition: Option<&KineticWeaponCondition>, relative_speed: f64| {
        condition.is_some_and(|condition| {
            condition.test(ticks_used, attacker_speed, relative_speed, action_factor)
        })
    };

    let game_time = world.game_time();
    let hits = get_hit_entities_along(world, living, &range, ClipBlockShape::Collider, |entity| {
        piercing_can_hit_entity(living, entity)
    });
    let mut affected = false;
    for hit in hits {
        let other = hit
            .entity
            .as_part_entity()
            .and_then(PartEntity::parent)
            .unwrap_or(hit.entity);
        let living_base = living.living_base();
        if living_base.was_recently_stabbed(other.id(), game_time, weapon.contact_cooldown_ticks())
        {
            continue;
        }
        living_base.remember_stabbed_entity(other.id(), game_time);
        let target_speed = look.dot(motion(other.as_ref()));
        let relative_speed = (attacker_speed - target_speed).max(0.0);
        let dismounts = passes(weapon.dismount_conditions(), relative_speed);
        let deals_knockback = passes(weapon.knockback_conditions(), relative_speed);
        let deals_damage = passes(weapon.damage_conditions(), relative_speed);
        if !(dismounts || deals_knockback || deals_damage) {
            continue;
        }
        let speed_bonus = (relative_speed * f64::from(weapon.damage_multiplier())).floor() as i32;
        let stab = StabAttack {
            slot,
            base_damage: base_mob_damage as f32 + speed_bonus as f32,
            deals_damage,
            deals_knockback,
            dismounts,
        };
        affected |= stab_attack(user, world, &other, stab);
    }

    if affected {
        living.broadcast_entity_event(EntityStatus::KineticHit);
        // TODO(advancements): vanilla triggers `spear_mobs` for a player with the
        // number of living entities this charge has hit.
    }
}

/// Dispatches vanilla `LivingEntity.stabAttack` to the player or mob override. Only
/// players and mobs ever use items, so no other living entity charges.
fn stab_attack(
    user: LivingEntityRef<'_>,
    world: &World,
    target: &SharedEntity,
    stab: StabAttack,
) -> bool {
    let living = user.living();
    if living.as_player().is_some() {
        return world
            .players
            .get_by_entity_id(living.id())
            .is_some_and(|player| player.stab_attack(target, stab));
    }
    living
        .as_mob()
        .is_some_and(|mob| mob.stab_attack(user.entity(), world, target, stab))
}
