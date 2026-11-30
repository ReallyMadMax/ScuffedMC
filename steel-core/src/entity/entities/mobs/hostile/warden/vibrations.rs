//! Vanilla `Warden.VibrationUser`: the warden hears the vibrations it can target.

use std::sync::Arc;

use steel_registry::game_events::GameEventRef;
use steel_registry::position_source::{EntityPositionSource, PositionSource};
use steel_registry::vanilla_game_event_tags::GameEventTag;
use steel_registry::vanilla_position_source_types;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, Downcast as _, Identifier};

use super::WardenEntity;
use crate::entity::ai::brain::memory;
use crate::entity::{Entity, LivingEntity as _, Mob as _, SharedEntity};
use crate::world::World;
use crate::world::game_event::GameEventContext;
use crate::world::game_event::vibrations::{VibrationData, VibrationSystem, VibrationUser};

/// Vanilla `VibrationUser.GAME_EVENT_LISTENER_RANGE`, in blocks.
const GAME_EVENT_LISTENER_RANGE: i32 = 16;

/// Resolves the warden a listener belongs to.
fn find_warden(world: &World, warden_id: i32) -> Option<SharedEntity> {
    world
        .get_entity_by_id(warden_id)
        .filter(|entity| entity.downcast_ref::<WardenEntity>().is_some())
}

/// The warden's vibration state and rules (vanilla's `vibrationData` and `VibrationUser`).
///
/// The user resolves its warden through the world by entity id, the way the warden's
/// entity position source does.
pub(super) struct WardenVibrations {
    data: SyncMutex<VibrationData>,
    user: WardenVibrationUser,
}

impl WardenVibrations {
    pub(super) fn new(warden_id: i32, eye_height: f32) -> Self {
        Self {
            data: SyncMutex::new(VibrationData::default()),
            user: WardenVibrationUser {
                warden_id,
                position_source: PositionSource::new(
                    &vanilla_position_source_types::ENTITY,
                    EntityPositionSource::new(warden_id, eye_height),
                ),
            },
        }
    }
}

impl VibrationSystem for WardenVibrations {
    fn vibration_data(&self) -> &SyncMutex<VibrationData> {
        &self.data
    }

    fn vibration_user(&self) -> &dyn VibrationUser {
        &self.user
    }
}

struct WardenVibrationUser {
    warden_id: i32,
    position_source: PositionSource,
}

impl VibrationUser for WardenVibrationUser {
    fn listener_radius(&self) -> i32 {
        GAME_EVENT_LISTENER_RANGE
    }

    fn position_source(&self) -> &PositionSource {
        &self.position_source
    }

    fn listenable_events(&self) -> Identifier {
        GameEventTag::WARDEN_CAN_LISTEN
    }

    fn can_trigger_avoid_vibration(&self) -> bool {
        true
    }

    fn can_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        _event: GameEventRef,
        context: &GameEventContext<'_>,
    ) -> bool {
        let Some(entity) = find_warden(world, self.warden_id) else {
            return false;
        };
        let Some(warden) = entity.downcast_ref::<WardenEntity>() else {
            return false;
        };
        let can_hear = !warden.is_no_ai()
            && !warden.is_dead_or_dying()
            && !warden
                .living_base()
                .brain()
                .has_memory_value(&memory::VIBRATION_COOLDOWN)
            && !warden.is_digging_or_emerging()
            && world.is_block_within_world_border(pos);
        can_hear
            && !context.source_entity().is_some_and(|source| {
                source.as_living_entity().is_some() && !warden.can_target_entity(source)
            })
    }

    fn on_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        _event: GameEventRef,
        source_entity: Option<&dyn Entity>,
        projectile_owner: Option<&dyn Entity>,
        _receiving_distance: f32,
    ) {
        let Some(entity) = find_warden(world, self.warden_id) else {
            return;
        };
        let Some(warden) = entity.downcast_ref::<WardenEntity>() else {
            return;
        };
        let shared = |entity: Option<&dyn Entity>| {
            entity.and_then(|entity| world.get_entity_by_id(entity.id()))
        };
        warden.on_receive_vibration(world, pos, shared(source_entity), shared(projectile_owner));
    }
}
