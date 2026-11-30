//! Vanilla `OfferFlowerGoal`: on a bright day an iron golem now and then holds out a poppy
//! to a villager or copper golem, and a copper golem that stays close takes it.

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, vanilla_items};
use steel_utils::Downcast as _;
use steel_utils::WorldAabb;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::{CopperGolemEntity, IronGolemEntity, OFFER_FLOWER_TICKS};
use crate::entity::{Entity, PathfinderMob, SharedEntity};

/// Vanilla `OFFER_TARGET_CONTEXT`'s range.
const OFFER_TARGET_RANGE: f64 = 6.0;
/// Vanilla `getGolemBoundingBox`: the golem's box grows this much to find a recipient.
const GIFT_SEARCH_HORIZONTAL: f64 = 6.0;
const GIFT_SEARCH_VERTICAL: f64 = 2.0;
/// Vanilla `nextInt(8000)`: one tick in this many starts an offer.
const OFFER_CHANCE: i32 = 8000;
const LOOK_MAX_ROT: f32 = 30.0;

/// Vanilla `OfferFlowerGoal`; the mob must be an [`IronGolemEntity`].
pub(crate) struct OfferFlowerGoal {
    entity: Option<SharedEntity>,
    tick: i32,
}

impl OfferFlowerGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            entity: None,
            tick: 0,
        }
    }

    fn golem_bounding_box(golem: &dyn PathfinderMob) -> WorldAabb {
        golem.bounding_box().inflate_xyz(
            GIFT_SEARCH_HORIZONTAL,
            GIFT_SEARCH_VERTICAL,
            GIFT_SEARCH_HORIZONTAL,
        )
    }

    fn is_in(entity: &dyn Entity, tag: &steel_utils::Identifier) -> bool {
        REGISTRY.entity_types.is_in_tag(entity.entity_type(), tag)
    }

    /// The copper golem in reach that takes the poppy, if it has nothing on its antenna.
    fn give_flower(golem: &dyn PathfinderMob, recipient: &dyn Entity) {
        let Some(mob) = recipient.as_mob() else {
            return;
        };
        let slot = CopperGolemEntity::EQUIPMENT_SLOT_ANTENNA;
        if !Self::is_in(recipient, &EntityTypeTag::ACCEPTS_IRON_GOLEM_GIFT)
            || !mob.equipment_in_slot(slot).is_empty()
            || !Self::golem_bounding_box(golem).intersects(mob.bounding_box())
        {
            return;
        }
        mob.living_base()
            .equipment()
            .lock()
            .set(slot, ItemStack::new(&vanilla_items::POPPY));
        mob.set_guaranteed_drop(slot);
    }
}

impl Goal for OfferFlowerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        if !world.is_bright_outside() || rand::random_range(0..OFFER_CHANCE) != 0 {
            return false;
        }

        let targeting = TargetingConditions::for_non_combat().range(OFFER_TARGET_RANGE);
        self.entity = world.nearest_entity_in_aabb_matching(
            &Self::golem_bounding_box(mob),
            mob.position(),
            |entity| {
                Self::is_in(entity, &EntityTypeTag::CANDIDATE_FOR_IRON_GOLEM_GIFT)
                    && entity
                        .as_living_entity()
                        .is_some_and(|candidate| targeting.test(&world, Some(mob), candidate))
            },
        );
        self.entity.is_some()
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        self.tick > 0
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        // Vanilla `adjustedTickDelay`: this goal ticks every other tick.
        self.tick = reduced_tick_delay(OFFER_FLOWER_TICKS);
        if let Some(golem) = mob.downcast_ref::<IronGolemEntity>() {
            golem.offer_flower(true);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(golem) = mob.downcast_ref::<IronGolemEntity>() {
            golem.offer_flower(false);
        }
        if self.tick == 0
            && let Some(recipient) = self.entity.take()
        {
            Self::give_flower(mob, recipient.as_ref());
        }
        self.entity = None;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(recipient) = &self.entity {
            let position = recipient.position();
            mob.mob_base().controls().lock().look_control.set_look_at(
                DVec3::new(position.x, recipient.get_eye_y(), position.z),
                LOOK_MAX_ROT,
                LOOK_MAX_ROT,
            );
        }
        self.tick -= 1;
    }
}
