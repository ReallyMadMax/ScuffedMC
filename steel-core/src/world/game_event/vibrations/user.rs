//! Vanilla `VibrationSystem.User`.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::game_events::GameEventRef;
use steel_registry::position_source::PositionSource;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_game_event_tags::GameEventTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _};
use steel_utils::{BlockPos, Identifier};

use crate::entity::Entity;
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// The owner-specific rules of a vibration system: what it hears and what a received
/// vibration does.
pub trait VibrationUser: Send + Sync {
    /// The block distance this user hears vibrations from.
    fn listener_radius(&self) -> i32;

    /// Where vibrations travel to.
    fn position_source(&self) -> &PositionSource;

    /// Whether a vibration of `event` from the block at `pos` may be heard right now.
    fn can_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        event: GameEventRef,
        context: &GameEventContext<'_>,
    ) -> bool;

    /// Handles a vibration of `event` from the block at `pos` arriving after traveling
    /// `receiving_distance` blocks.
    fn on_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        event: GameEventRef,
        source_entity: Option<&dyn Entity>,
        projectile_owner: Option<&dyn Entity>,
        receiving_distance: f32,
    );

    /// The game event tag this user listens to.
    fn listenable_events(&self) -> Identifier {
        GameEventTag::VIBRATIONS
    }

    /// Whether sneaking past this user counts for the `avoid_vibration` advancement trigger.
    fn can_trigger_avoid_vibration(&self) -> bool {
        false
    }

    /// Whether vibrations only arrive while the chunks around the listener are ticking.
    fn requires_adjacent_chunks_to_be_ticking(&self) -> bool {
        false
    }

    /// The ticks a vibration takes to travel `distance_to_destination` blocks.
    fn calculate_travel_time_in_ticks(&self, distance_to_destination: f32) -> i32 {
        distance_to_destination.floor() as i32
    }

    /// Whether `event` is a vibration this user can hear at all, before any distance or
    /// occlusion checks.
    fn is_valid_vibration(&self, event: GameEventRef, context: &GameEventContext<'_>) -> bool {
        if !REGISTRY
            .game_events
            .is_in_tag(event, &self.listenable_events())
        {
            return false;
        }

        if let Some(source_entity) = context.source_entity() {
            if source_entity.is_spectator() {
                return false;
            }

            if source_entity.is_stepping_carefully()
                && REGISTRY
                    .game_events
                    .is_in_tag(event, &GameEventTag::IGNORE_VIBRATIONS_SNEAKING)
            {
                // TODO: trigger `avoid_vibration` for a player source when
                // `can_trigger_avoid_vibration` holds, once advancement criteria triggers exist.
                return false;
            }

            if source_entity.dampens_vibrations() {
                return false;
            }
        }

        context
            .affected_state()
            .is_none_or(|state| !state.get_block().has_tag(&BlockTag::DAMPENS_VIBRATIONS))
    }

    /// Called whenever the vibration data changes, so the owner can be saved.
    fn on_data_changed(&self) {}
}
