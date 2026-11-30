//! What a fox carries in its mouth: picking things up, swapping trinkets for food,
//! spitting out what it drops, and eating its food after a while.

use std::sync::Arc;

use steel_protocol::packets::game::CTakeItemEntity;
use steel_registry::data_components::vanilla_components::{CONSUMABLE, FOOD};
use steel_registry::item_stack::ItemStack;
use steel_registry::{sound_events, vanilla_entities, vanilla_items};
use steel_utils::ChunkPos;
use steel_utils::entity_events::EntityStatus;
use steel_utils::random::Random;

use super::FoxEntity;
use crate::behavior::ITEM_BEHAVIORS;
use crate::entity::entities::ItemEntity;
use crate::entity::{
    Animal, Entity, LivingEntity, LivingEntityRef, Mob, RemovalReason, SharedEntity, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `MIN_TICKS_BEFORE_EAT`: a fox eats what it holds after this many ticks...
const MIN_TICKS_BEFORE_EAT: i32 = 600;
/// ...and in the ticks just before, munches audibly with this chance each tick.
const EATING_SOUND_AFTER_TICKS: i32 = 560;
const EATING_SOUND_CHANCE: f32 = 0.1;
/// Vanilla `spitOutItem`: a spat-out item flies from this high above the fox's feet...
const SPIT_HEIGHT: f64 = 1.0;
/// ...and can't be picked up for this many ticks.
const SPIT_PICKUP_DELAY: i32 = 40;
const SPIT_SOUND_VOLUME: f32 = 1.0;
const SPIT_SOUND_PITCH: f32 = 1.0;

/// Vanilla `populateDefaultEquipmentSlots`: one fox in this many spawns carrying
/// something...
const SPAWN_ITEM_CHANCE: f32 = 0.2;
/// ...an emerald below these odds, then an egg, a rabbit's foot or hide, wheat, leather,
/// and otherwise a feather.
const EMERALD_ODDS: f32 = 0.05;
const EGG_ODDS: f32 = 0.2;
const RABBIT_PART_ODDS: f32 = 0.4;
const WHEAT_ODDS: f32 = 0.6;
const LEATHER_ODDS: f32 = 0.8;

impl FoxEntity {
    /// What the fox holds in its mouth (its main hand).
    #[must_use]
    pub fn mouth_item(&self) -> ItemStack {
        self.equipment_in_slot(EquipmentSlot::MainHand)
    }

    /// Puts `item` in the fox's mouth.
    pub fn set_mouth_item(&self, item: ItemStack) {
        self.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, item);
    }

    pub(crate) fn ticks_since_eaten(&self) -> i32 {
        self.state.lock().ticks_since_eaten
    }

    pub(crate) fn set_ticks_since_eaten(&self, ticks: i32) {
        self.state.lock().ticks_since_eaten = ticks;
    }

    /// Vanilla `populateDefaultEquipmentSlots`: what a spawning fox may carry.
    pub(crate) fn spawn_mouth_item(random: &mut impl Random) -> Option<ItemStack> {
        if random.next_f32() >= SPAWN_ITEM_CHANCE {
            return None;
        }
        let odds = random.next_f32();
        let item = if odds < EMERALD_ODDS {
            &vanilla_items::EMERALD
        } else if odds < EGG_ODDS {
            &vanilla_items::EGG
        } else if odds < RABBIT_PART_ODDS {
            if random.next_bool() {
                &vanilla_items::RABBIT_FOOT
            } else {
                &vanilla_items::RABBIT_HIDE
            }
        } else if odds < WHEAT_ODDS {
            &vanilla_items::WHEAT
        } else if odds < LEATHER_ODDS {
            &vanilla_items::LEATHER
        } else {
            &vanilla_items::FEATHER
        };
        Some(ItemStack::new(item))
    }

    /// Whether the fox could eat `item_stack`: food it can consume.
    fn is_consumable_food(item_stack: &ItemStack) -> bool {
        item_stack.has(FOOD) && item_stack.has(CONSUMABLE)
    }

    /// Whether the fox eats `item_stack` now: food, without a target, on the ground and
    /// awake.
    fn can_eat(&self, item_stack: &ItemStack) -> bool {
        Self::is_consumable_food(item_stack)
            && self.target().is_none()
            && self.on_ground()
            && !self.is_sleeping()
    }

    /// Vanilla `canHoldItem`: anything into an empty mouth, and food in place of a trinket
    /// once the fox has had a moment since its last pick.
    pub(super) fn can_hold_in_mouth(&self, item_stack: &ItemStack) -> bool {
        let held = self.mouth_item();
        held.is_empty()
            || self.ticks_since_eaten() > 0
                && Self::is_consumable_food(item_stack)
                && !Self::is_consumable_food(&held)
    }

    /// The eating part of vanilla `Fox.aiStep`.
    pub(super) fn tick_eating(&self, entity: &SharedEntity) {
        let ticks = {
            let mut state = self.state.lock();
            state.ticks_since_eaten += 1;
            state.ticks_since_eaten
        };
        let mut mouth = self.mouth_item();
        if !self.can_eat(&mouth) {
            return;
        }
        if ticks > MIN_TICKS_BEFORE_EAT {
            let (Some(world), Some(user)) = (self.level(), LivingEntityRef::new(entity)) else {
                return;
            };
            let remaining = ITEM_BEHAVIORS
                .get_behavior(mouth.item())
                .finish_using(&mut mouth, &world, user);
            self.set_mouth_item(remaining);
            self.set_ticks_since_eaten(0);
        } else if ticks > EATING_SOUND_AFTER_TICKS && rand::random::<f32>() < EATING_SOUND_CHANCE {
            self.play_eating_sound();
            self.broadcast_entity_event(EntityStatus::FoxEat);
        }
    }

    /// Vanilla `Fox.pickUpItem`: takes one of the stack into its mouth, drops the rest and
    /// spits out what it held.
    pub(super) fn pick_up_in_mouth(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        let mut item_stack = item_entity.get_item();
        if !self.can_hold_in_mouth(&item_stack) {
            return;
        }
        let count = item_stack.count();
        if count > 1 {
            self.drop_item_stack(world, item_stack.split(count - 1));
        }
        self.spit_out_item(world, self.mouth_item());
        // TODO(advancements): vanilla `onItemPickup` fires the
        // THROWN_ITEM_PICKED_UP_BY_ENTITY criterion here.
        self.set_mouth_item(item_stack.split(1));
        self.set_guaranteed_drop(EquipmentSlot::MainHand);
        // Vanilla's `take` reports what is left of the stack, which is nothing.
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), item_stack.count()),
            None,
        );
        item_entity.set_removed(RemovalReason::Discarded);
        self.set_ticks_since_eaten(0);
    }

    /// Spits `item_stack` out in front, unpickable for a moment.
    fn spit_out_item(&self, world: &Arc<World>, item_stack: ItemStack) {
        if item_stack.is_empty() {
            return;
        }
        let look = self.look_angle();
        let position = self.position();
        let spat = Arc::new(ItemEntity::with_item(
            &vanilla_entities::ITEM,
            next_entity_id(),
            glam::DVec3::new(
                position.x + look.x,
                position.y + SPIT_HEIGHT,
                position.z + look.z,
            ),
            item_stack,
            Arc::downgrade(world),
        ));
        spat.set_pickup_delay(SPIT_PICKUP_DELAY);
        spat.set_thrower(self.uuid());
        self.play_sound(
            &sound_events::ENTITY_FOX_SPIT,
            SPIT_SOUND_VOLUME,
            SPIT_SOUND_PITCH,
        );
        if let Err(error) = world.try_add_entity(spat) {
            log::debug!("failed to add a fox's spat-out item: {error}");
        }
    }

    /// Drops `item_stack` at the fox's feet.
    fn drop_item_stack(&self, world: &Arc<World>, item_stack: ItemStack) {
        let dropped = Arc::new(ItemEntity::with_item(
            &vanilla_entities::ITEM,
            next_entity_id(),
            self.position(),
            item_stack,
            Arc::downgrade(world),
        ));
        if let Err(error) = world.try_add_entity(dropped) {
            log::debug!("failed to add a fox's dropped item: {error}");
        }
    }
}
