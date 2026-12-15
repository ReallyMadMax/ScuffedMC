//! Vanilla `BoatItem`: places a boat or raft where the player looks.

use std::sync::Arc;

use steel_macros::item_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::vanilla_game_events;

use crate::behavior::item_utils::get_player_pov_hit_result;
use crate::behavior::{InteractionResult, ItemBehavior, UseItemContext};
use crate::entity::{Entity as _, apply_item_stack_components, create_entity_instance};
use crate::world::game_event::GameEventContext;
use crate::world::{ClipFluid, ServerLevelAccessor as _};

/// Vanilla `BoatItem.use`: the reach searched for entities the player stands inside.
const ENTITY_SEARCH_RANGE: f64 = 5.0;
const ENTITY_SEARCH_INFLATE: f64 = 1.0;

/// Item behavior for boats and rafts.
#[item_behavior(class = "BoatItem")]
pub struct BoatItem {
    #[json_arg(vanilla_entities, json = "entity_type")]
    entity_type: EntityTypeRef,
}

impl BoatItem {
    /// Creates a boat item that places `entity_type`.
    #[must_use]
    pub const fn new(entity_type: EntityTypeRef) -> Self {
        Self { entity_type }
    }
}

impl ItemBehavior for BoatItem {
    /// Places the boat on the block or fluid the player looks at, facing their way, unless
    /// the player's eyes are inside something pickable or the boat would not fit.
    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        let world = context.world;
        let player = context.player;
        let hit = get_player_pov_hit_result(world, player, ClipFluid::Any);
        if hit.miss {
            return InteractionResult::Pass;
        }

        let (yaw, pitch) = player.rotation();
        let view = player.calculate_view_vector(pitch, yaw);
        let area = player
            .bounding_box()
            .expand_towards(view * ENTITY_SEARCH_RANGE)
            .inflate(ENTITY_SEARCH_INFLATE);
        let position = player.position();
        let eyes = glam::DVec3::new(position.x, player.get_eye_y(), position.z);
        let id = player.id();
        let eyes_inside = world
            .get_entities_in_aabb_matching(&area, |entity| {
                entity.id() != id && !entity.is_spectator() && entity.is_pickable()
            })
            .iter()
            .any(|entity| {
                entity
                    .bounding_box()
                    .inflate(f64::from(entity.pick_radius()))
                    .contains(eyes)
            });
        if eyes_inside {
            return InteractionResult::Pass;
        }

        let stack = context.inv.with_item(|item| item.clone());
        let Ok(boat) = create_entity_instance(world, self.entity_type, hit.location) else {
            return InteractionResult::Fail;
        };
        if apply_item_stack_components(&boat, &stack, player.is_operator()).is_err() {
            return InteractionResult::Fail;
        }
        boat.set_rotation((yaw, boat.rotation().1));
        if !world.no_collision(boat.bounding_box()) {
            return InteractionResult::Fail;
        }
        if let Err(error) = world.try_add_entity(Arc::clone(&boat)) {
            log::warn!("failed to place {}: {error}", self.entity_type.key);
            return InteractionResult::Fail;
        }
        world.game_event_at(
            &vanilla_game_events::ENTITY_PLACE,
            hit.location,
            &GameEventContext::new(Some(player.as_ref()), None),
        );
        let infinite = player.has_infinite_materials();
        context
            .inv
            .with_item(|item: &mut ItemStack| item.consume_one(infinite));
        player.award_stat(&vanilla_stat_types::ITEM_USED, stack.item());
        InteractionResult::Success
    }
}

#[cfg(test)]
mod tests;
