//! Wind charge item behavior.

use std::sync::Arc;

use glam::DVec3;
use steel_macros::item_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::item_stack::ItemStack;
use steel_registry::{level_events, sound_events, vanilla_entities};
use steel_utils::Direction;

use super::throw_projectile::{ThrowParams, throw_projectile};
use super::{DispenseConfig, ProjectileItem, charge_direction, charge_dispense_config};
use crate::behavior::context::{InteractionResult, UseItemContext};
use crate::behavior::item::ItemBehavior;
use crate::entity::entities::WindChargeEntity;
use crate::entity::spawn_projectile_from_rotation;
use crate::entity::{Entity as _, Projectile as _, SharedEntity, next_entity_id};
use crate::player::Player;
use crate::world::World;

/// Sound, shoot power and spread used when throwing a wind charge.
const THROW: ThrowParams = ThrowParams {
    sound: &sound_events::ENTITY_WIND_CHARGE_THROW,
    sound_source: SoundSource::Neutral,
    sound_volume: 0.5,
    y_offset: 0.0,
    power: 1.5,
    uncertainty: 1.0,
};

/// Behavior for the wind charge item.
#[item_behavior(class = "WindChargeItem")]
pub struct WindChargeItem;

impl ItemBehavior for WindChargeItem {
    fn as_projectile_item(&self) -> Option<&dyn ProjectileItem> {
        Some(self)
    }

    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        throw_projectile(context, &THROW, |world, player, thrown_item| {
            let position = player.position();
            let wind_charge = WindChargeEntity::new(
                &vanilla_entities::WIND_CHARGE,
                next_entity_id(),
                DVec3::new(position.x, player.get_eye_y(), position.z),
                Arc::downgrade(world),
            );
            let owner: SharedEntity = Arc::<Player>::clone(player);
            wind_charge.set_owner_entity(Some(&owner));
            spawn_projectile_from_rotation(
                world,
                player.as_ref(),
                thrown_item,
                THROW.y_offset,
                THROW.power,
                THROW.uncertainty,
                wind_charge,
            )
        });
        InteractionResult::Success
    }
}

impl ProjectileItem for WindChargeItem {
    fn as_projectile(
        &self,
        world: &Arc<World>,
        position: DVec3,
        _stack: &ItemStack,
        direction: Direction,
    ) -> SharedEntity {
        let wind_charge = WindChargeEntity::new(
            &vanilla_entities::WIND_CHARGE,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        );
        wind_charge.set_velocity(charge_direction(direction));
        wind_charge.mark_velocity_sync();
        Arc::new(wind_charge)
    }

    fn dispense_config(&self) -> DispenseConfig {
        charge_dispense_config(level_events::SOUND_WIND_CHARGE_SHOOT)
    }
}
