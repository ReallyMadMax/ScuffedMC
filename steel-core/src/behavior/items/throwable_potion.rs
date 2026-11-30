//! Splash/lingering potion item behaviors (`SplashPotionItem`, `LingeringPotionItem`).

use std::borrow::Cow;
use std::sync::Arc;

use glam::DVec3;
use steel_macros::item_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::Direction;
use text_components::TextComponent;

use super::dynamic_name::potion_name;
use super::potion::{potion_default_instance, potion_use_on};
use super::throw_projectile::{ThrowParams, throw_item_projectile};
use super::{
    DEFAULT_DISPENSE_POWER, DEFAULT_DISPENSE_UNCERTAINTY, DispenseConfig, ProjectileItem,
    throwable_item_projectile,
};
use crate::behavior::context::{InteractionResult, UseItemContext, UseOnContext};
use crate::behavior::item::ItemBehavior;
use crate::entity::entities::{LingeringPotionEntity, SplashPotionEntity};
use crate::entity::{SharedEntity, next_entity_id};
use crate::world::World;

/// Vanilla `ThrowablePotionItem` dispenses with half the default uncertainty.
const DISPENSE_UNCERTAINTY_SCALE: f32 = 0.5;
/// Vanilla `ThrowablePotionItem` dispenses with a quarter more than the default power.
const DISPENSE_POWER_SCALE: f32 = 1.25;

/// Vanilla `ThrowablePotionItem.createDispenseConfig`.
const fn throwable_potion_dispense_config() -> DispenseConfig {
    DispenseConfig {
        uncertainty: DEFAULT_DISPENSE_UNCERTAINTY * DISPENSE_UNCERTAINTY_SCALE,
        power: DEFAULT_DISPENSE_POWER * DISPENSE_POWER_SCALE,
        ..DispenseConfig::DEFAULT
    }
}

const SPLASH_THROW: ThrowParams = ThrowParams {
    sound: &sound_events::ENTITY_SPLASH_POTION_THROW,
    sound_source: SoundSource::Players,
    sound_volume: 0.5,
    y_offset: -20.0,
    power: 0.5,
    uncertainty: 1.0,
};

const LINGERING_THROW: ThrowParams = ThrowParams {
    sound: &sound_events::ENTITY_LINGERING_POTION_THROW,
    sound_source: SoundSource::Neutral,
    ..SPLASH_THROW
};

/// Splash-potion behavior providing Vanilla's potion-content-dependent name
/// and the water default instance inherited from `PotionItem`.
#[item_behavior]
pub struct SplashPotionItem;

impl ItemBehavior for SplashPotionItem {
    fn as_projectile_item(&self) -> Option<&dyn ProjectileItem> {
        Some(self)
    }

    fn get_name<'a>(&self, stack: &'a ItemStack) -> Cow<'a, TextComponent> {
        potion_name(stack)
    }

    fn get_default_instance(&self, item: ItemRef) -> ItemStack {
        potion_default_instance(item)
    }

    fn use_on(&self, context: &mut UseOnContext) -> InteractionResult {
        potion_use_on(context)
    }

    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let world = context.world;
        throw_item_projectile(context, &SPLASH_THROW, |spawn_pos| {
            SplashPotionEntity::new(
                &vanilla_entities::SPLASH_POTION,
                next_entity_id(),
                spawn_pos,
                Arc::downgrade(world),
            )
        });
        InteractionResult::Success
    }
}

/// Lingering-potion behavior providing Vanilla's potion-content-dependent name
/// and the water default instance inherited from `PotionItem`.
#[item_behavior]
pub struct LingeringPotionItem;

impl ItemBehavior for LingeringPotionItem {
    fn as_projectile_item(&self) -> Option<&dyn ProjectileItem> {
        Some(self)
    }

    fn get_name<'a>(&self, stack: &'a ItemStack) -> Cow<'a, TextComponent> {
        potion_name(stack)
    }

    fn get_default_instance(&self, item: ItemRef) -> ItemStack {
        potion_default_instance(item)
    }

    fn use_on(&self, context: &mut UseOnContext) -> InteractionResult {
        potion_use_on(context)
    }

    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let world = context.world;
        throw_item_projectile(context, &LINGERING_THROW, |spawn_pos| {
            LingeringPotionEntity::new(
                &vanilla_entities::LINGERING_POTION,
                next_entity_id(),
                spawn_pos,
                Arc::downgrade(world),
            )
        });
        InteractionResult::Success
    }
}

impl ProjectileItem for SplashPotionItem {
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        stack: &ItemStack,
        _direction: Direction,
    ) -> SharedEntity {
        throwable_item_projectile(
            SplashPotionEntity::new(
                &vanilla_entities::SPLASH_POTION,
                next_entity_id(),
                position,
                Arc::downgrade(world),
            ),
            stack,
        )
    }

    fn dispense_config(&self) -> DispenseConfig {
        throwable_potion_dispense_config()
    }
}

impl ProjectileItem for LingeringPotionItem {
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        stack: &ItemStack,
        _direction: Direction,
    ) -> SharedEntity {
        throwable_item_projectile(
            LingeringPotionEntity::new(
                &vanilla_entities::LINGERING_POTION,
                next_entity_id(),
                position,
                Arc::downgrade(world),
            ),
            stack,
        )
    }

    fn dispense_config(&self) -> DispenseConfig {
        throwable_potion_dispense_config()
    }
}
