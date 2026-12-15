//! Vanilla `BowItem`: drawn while held in use, fired on release. Skeletons fire it through
//! `RangedBowAttackGoal` instead.

use std::sync::Arc;

use steel_macros::item_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_events;
use steel_registry::stat::vanilla_stat_types;

use crate::behavior::items::projectile_weapon::{self, ProjectileWeaponItem};
use crate::behavior::{InteractionResult, ItemBehavior, ItemUseAnimation, UseItemContext};
use crate::entity::{Entity as _, LivingEntity, LivingEntityRef, SharedEntity};
use crate::world::World;

/// Vanilla `BowItem.getUseDuration`.
const USE_DURATION: i32 = 72_000;
/// Vanilla `releaseUsing`: a weaker draw fires nothing.
const MIN_RELEASE_POWER: f32 = 0.1;
/// Vanilla `releaseUsing` shoots at `pow * 3.0F` with an uncertainty of `1.0F`.
const SHOT_POWER_SCALE: f32 = 3.0;
const SHOT_UNCERTAINTY: f32 = 1.0;
/// Vanilla's shoot sound pitch: `1 / (rand * 0.4 + 1.2) + pow * 0.5`.
const SHOOT_PITCH_SPREAD: f32 = 0.4;
const SHOOT_PITCH_BASE: f32 = 1.2;
const SHOOT_PITCH_POWER_SCALE: f32 = 0.5;

/// Behavior for the bow item.
#[item_behavior]
pub struct BowItem;

impl BowItem {
    pub(crate) fn fully_drawn(remaining: i32) -> bool {
        USE_DURATION - remaining >= Self::MAX_DRAW_DURATION
    }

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

impl ProjectileWeaponItem for BowItem {
    fn supports_projectile(&self, stack: &ItemStack) -> bool {
        projectile_weapon::is_arrow(stack)
    }

    fn shoot_projectile(
        &self,
        _world: &World,
        shooter: &dyn LivingEntity,
        projectile: &SharedEntity,
        _index: usize,
        power: f32,
        uncertainty: f32,
        angle: f32,
        _target: Option<&SharedEntity>,
    ) {
        let Some(projectile) = projectile.as_projectile() else {
            return;
        };
        let (y_rot, x_rot) = shooter.rotation();
        projectile.shoot_from_rotation(shooter, x_rot, y_rot + angle, 0.0, power, uncertainty);
    }
}

impl ItemBehavior for BowItem {
    fn get_use_animation(&self, _stack: &ItemStack) -> ItemUseAnimation {
        ItemUseAnimation::Bow
    }

    fn get_use_duration(&self, _stack: &ItemStack, _user: &dyn LivingEntity) -> i32 {
        USE_DURATION
    }

    fn as_projectile_weapon_item(&self) -> Option<&dyn ProjectileWeaponItem> {
        Some(self)
    }

    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let bow = context.inv.with_item(|item| item.clone());
        let found_projectile = !context.player.get_projectile(&bow).is_empty();
        if !context.player.has_infinite_materials() && !found_projectile {
            return InteractionResult::Fail;
        }
        context.player.start_using_item(context.hand);
        InteractionResult::Consume
    }

    /// Fires what a player drew; other users fire through their own attack goals.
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
        if player.get_projectile(stack).is_empty() {
            return false;
        }
        let time_held = self.get_use_duration(stack, living) - time_left;
        let power = if let Some(server) = player.server.upgrade()
            && let Some(store) = &server.heritage
            && store.powers.tailwind(player)
        {
            1.0
        } else {
            Self::get_power_for_time(time_held)
        };
        if power < MIN_RELEASE_POWER {
            return false;
        }
        let fired = player.draw_projectiles(stack);
        if !fired.is_empty()
            && let Some(hand) = player.active_item_use_hand()
        {
            self.shoot(
                world,
                user.entity(),
                living,
                hand,
                stack,
                &fired,
                power * SHOT_POWER_SCALE,
                SHOT_UNCERTAINTY,
                (power - 1.0).abs() < f32::EPSILON,
                None,
            );
        }
        world.play_sound_at(
            &sound_events::ENTITY_ARROW_SHOOT,
            SoundSource::Players,
            player.position(),
            1.0,
            1.0 / (rand::random::<f32>() * SHOOT_PITCH_SPREAD + SHOOT_PITCH_BASE)
                + power * SHOOT_PITCH_POWER_SCALE,
            None,
        );
        player.award_stat(&vanilla_stat_types::ITEM_USED, stack.item());
        true
    }
}

#[cfg(test)]
mod tests;
