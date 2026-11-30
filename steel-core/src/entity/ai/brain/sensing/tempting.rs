use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_attributes;

use super::Sensor;
use crate::entity::ai::brain::memory::{self, MemoryKey, PlayerHandle};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::{FrogAi, NautilusAi};
use crate::entity::{Entity, LivingEntity, PathfinderMob};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::World;

/// Whether an item stack tempts the body.
pub type Temptation = fn(&dyn PathfinderMob, &ItemStack) -> bool;

/// Remembers the closest player holding an item that tempts the body
/// (vanilla `TemptingSensor`).
pub struct TemptingSensor {
    temptations: Temptation,
}

impl TemptingSensor {
    /// A sensor tempting its body with stacks matching `temptations`.
    #[must_use]
    pub const fn new(temptations: Temptation) -> Self {
        Self { temptations }
    }

    /// Tempts animals with their food, and nothing else (vanilla `TemptingSensor.forAnimal`).
    #[must_use]
    pub const fn for_animal() -> Self {
        Self::new(|mob, item_stack| {
            mob.as_animal()
                .is_some_and(|animal| animal.is_food(item_stack))
        })
    }

    fn player_holding_temptation(&self, mob: &dyn PathfinderMob, player: &Player) -> bool {
        [EquipmentSlot::MainHand, EquipmentSlot::OffHand]
            .into_iter()
            .any(|slot| {
                let mut tempted = false;
                player.with_equipment_slot(slot, &mut |item_stack| {
                    tempted = (self.temptations)(mob, item_stack);
                });
                tempted
            })
    }
}

impl<E: PathfinderMob> Sensor<E> for TemptingSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![memory::TEMPTING_PLAYER.key()]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &E) {
        let tempt_range = body
            .attributes()
            .lock()
            .required_value(vanilla_attributes::TEMPT_RANGE);
        let targeting = TargetingConditions::for_non_combat()
            .ignore_line_of_sight()
            .range(tempt_range);
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            if !player.is_spectator()
                && targeting.test(world, Some(body), player.as_ref())
                && self.player_holding_temptation(body, player)
                && !body.has_passenger(player.as_ref())
            {
                players.push(PlayerHandle::new(Arc::clone(player)));
            }
            true
        });
        let position = body.position();
        players.sort_by(|left, right| {
            left.distance_to_sqr(position)
                .total_cmp(&right.distance_to_sqr(position))
        });

        body.living_base()
            .brain()
            .set_memory_or_erase(&memory::TEMPTING_PLAYER, players.into_iter().next());
    }
}

/// Vanilla `SensorType.FROG_TEMPTATIONS`: tempted by `FrogAi.getTemptations`.
pub(super) fn frog_temptations<E: PathfinderMob>() -> Box<dyn Sensor<E>> {
    Box::new(TemptingSensor::new(|_mob, item_stack| {
        FrogAi::is_temptation(item_stack)
    }))
}

/// Vanilla `SensorType.NAUTILUS_TEMPTATIONS`: tempted by `NautilusAi.getTemptations`.
pub(super) fn nautilus_temptations<E: PathfinderMob>() -> Box<dyn Sensor<E>> {
    Box::new(TemptingSensor::new(|_mob, item_stack| {
        NautilusAi::is_temptation(item_stack)
    }))
}

/// Vanilla `SensorType.FOOD_TEMPTATIONS`: tempted by the animal's food.
pub(super) fn food_temptations<E: PathfinderMob>() -> Box<dyn Sensor<E>> {
    Box::new(TemptingSensor::for_animal())
}
