//! Vanilla `TridentItem`: thrown, or launched with riptide, when released.

use std::sync::Arc;

use glam::DVec3;
use steel_macros::item_behavior;
use steel_math::{DEG_TO_RAD, trig};
use steel_protocol::packets::game::SoundSource;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_events;
use steel_registry::stat::vanilla_stat_types;
use steel_utils::Direction;

use crate::behavior::items::ProjectileItem;
use crate::behavior::{InteractionResult, ItemBehavior, ItemUseAnimation, UseItemContext};
use crate::enchantment_helper;
use crate::entity::entities::ThrownTridentEntity;
use crate::entity::projectile::spawn_projectile_from_rotation;
use crate::entity::{
    AbstractArrow as _, ArrowPickup, Entity as _, LivingEntity, LivingEntityRef, SharedEntity,
    next_entity_id,
};
use crate::physics::MoverType;
use crate::world::World;

/// Vanilla `THROW_THRESHOLD_TIME`: ticks a trident must be held before it acts.
pub const THROW_THRESHOLD_TIME: i32 = 10;
/// Vanilla `TridentItem.getUseDuration`.
const USE_DURATION: i32 = 72_000;
/// Vanilla `PROJECTILE_SHOOT_POWER`, thrown with an uncertainty of `1.0F`.
const PROJECTILE_SHOOT_POWER: f32 = 2.5;
const THROW_UNCERTAINTY: f32 = 1.0;
/// Vanilla `startAutoSpinAttack(20, 8.0F, itemStack)`: a riptide spin's ticks and damage.
pub const RIPTIDE_SPIN_TICKS: i32 = 20;
const RIPTIDE_SPIN_DAMAGE: f32 = 8.0;
/// Vanilla `heightDifference`: a riptide launch from the ground first lifts the player.
const RIPTIDE_GROUND_LIFT: f32 = 1.199_999_9;

/// Behavior for the trident item.
#[item_behavior]
pub struct TridentItem;

impl TridentItem {
    /// Vanilla `Projectile.spawnProjectileFromRotation(ThrownTrident::new, ...)`: throws one
    /// trident from `stack`, which a creative thrower keeps.
    fn throw(world: &Arc<World>, user: LivingEntityRef<'_>, stack: &mut ItemStack) -> bool {
        let living = user.living();
        let infinite = living.has_infinite_materials();
        let mut thrown_stack = stack.consume_and_return(1, infinite);
        let trident =
            ThrownTridentEntity::thrown_by(user.entity(), next_entity_id(), &thrown_stack);
        if infinite {
            trident.set_pickup(ArrowPickup::CreativeOnly);
        }
        let Some(trident) = spawn_projectile_from_rotation(
            world,
            living,
            &mut thrown_stack,
            0.0,
            PROJECTILE_SHOOT_POWER,
            THROW_UNCERTAINTY,
            trident,
        ) else {
            return false;
        };
        let sound =
            enchantment_helper::trident_sound(stack).unwrap_or(&sound_events::ITEM_TRIDENT_THROW);
        world.play_sound_at(
            sound,
            SoundSource::Players,
            trident.position(),
            1.0,
            1.0,
            None,
        );
        true
    }

    /// Vanilla's riptide branch of `releaseUsing`: launches the user along its view into an
    /// auto spin attack.
    fn launch(world: &Arc<World>, user: LivingEntityRef<'_>, stack: &ItemStack, strength: f32) {
        let living = user.living();
        let Some(player) = living.as_player() else {
            return;
        };
        let (y_rot, x_rot) = player.rotation();
        let xd = -trig::sin(y_rot * DEG_TO_RAD) * trig::cos(x_rot * DEG_TO_RAD);
        let yd = -trig::sin(x_rot * DEG_TO_RAD);
        let zd = trig::cos(y_rot * DEG_TO_RAD) * trig::cos(x_rot * DEG_TO_RAD);
        let scale = strength / (xd * xd + yd * yd + zd * zd).sqrt();
        player.push_impulse(DVec3::new(
            f64::from(xd * scale),
            f64::from(yd * scale),
            f64::from(zd * scale),
        ));
        player.start_auto_spin_attack(RIPTIDE_SPIN_TICKS, RIPTIDE_SPIN_DAMAGE, stack.clone());
        if player.on_ground() {
            let _ = Arc::clone(user.entity()).move_entity(
                MoverType::SelfMovement,
                DVec3::new(0.0, f64::from(RIPTIDE_GROUND_LIFT), 0.0),
            );
        }
        let sound =
            enchantment_helper::trident_sound(stack).unwrap_or(&sound_events::ITEM_TRIDENT_THROW);
        world.play_sound_at(
            sound,
            SoundSource::Players,
            player.position(),
            1.0,
            1.0,
            None,
        );
    }
}

impl ProjectileItem for TridentItem {
    /// Vanilla `asProjectile`: a dispensed trident anyone can pick up.
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        stack: &ItemStack,
        _direction: Direction,
    ) -> SharedEntity {
        let trident = ThrownTridentEntity::at_position(world, position, &stack.copy_with_count(1));
        trident.set_pickup(ArrowPickup::Allowed);
        Arc::new(trident)
    }
}

impl ItemBehavior for TridentItem {
    fn get_use_animation(&self, _stack: &ItemStack) -> ItemUseAnimation {
        ItemUseAnimation::Trident
    }

    fn as_projectile_item(&self) -> Option<&dyn ProjectileItem> {
        Some(self)
    }

    fn get_use_duration(&self, _stack: &ItemStack, _user: &dyn LivingEntity) -> i32 {
        USE_DURATION
    }

    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let trident = context.inv.with_item(|item| item.clone());
        if trident.next_damage_will_break() {
            return InteractionResult::Fail;
        }
        let riptide = enchantment_helper::trident_spin_attack_strength(
            &trident,
            context.player.entity_type(),
        );
        if riptide > 0.0 && !context.player.is_in_water_or_rain() {
            return InteractionResult::Fail;
        }
        context.player.start_using_item(context.hand);
        InteractionResult::Consume
    }

    /// Throws the trident, or launches the player with riptide in water or rain.
    fn release_using(
        &self,
        stack: &mut ItemStack,
        world: &Arc<World>,
        user: LivingEntityRef<'_>,
        time_left: i32,
    ) -> bool {
        let living = user.living();
        let Some(player) = living.as_player() else {
            return false;
        };
        if self.get_use_duration(stack, living) - time_left < THROW_THRESHOLD_TIME {
            return false;
        }
        let boosted = player.ancestry_enchanted(stack);
        let riptide = enchantment_helper::trident_spin_attack_strength(
            boosted.as_ref().unwrap_or(stack),
            player.entity_type(),
        );
        if riptide > 0.0 && (!player.is_in_water_or_rain() || player.is_passenger()) {
            return false;
        }
        if stack.next_damage_will_break() {
            return false;
        }
        player.award_stat(&vanilla_stat_types::ITEM_USED, stack.item());
        if !player.arcane_flood() {
            if let Some(mut tool) = boosted {
                tool.hurt_without_breaking(1, player.has_infinite_materials());
                stack.set_damage_value(tool.get_damage_value());
            } else {
                stack.hurt_without_breaking(1, player.has_infinite_materials());
            }
        }
        if riptide > 0.0 {
            Self::launch(world, user, stack, riptide);
            return true;
        }
        Self::throw(world, user, stack)
    }
}

#[cfg(test)]
mod tests;
