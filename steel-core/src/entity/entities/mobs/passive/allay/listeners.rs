//! The allay's game event listeners: vanilla `Allay.VibrationUser`, which hears note
//! blocks, and `Allay.JukeboxListener`, which starts and stops its dance.

use std::ptr;
use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::game_events::GameEventRef;
use steel_registry::position_source::{EntityPositionSource, PositionSource};
use steel_registry::vanilla_game_event_tags::GameEventTag;
use steel_registry::{vanilla_game_events, vanilla_position_source_types};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, Downcast as _, Identifier};

use super::{AllayAi, AllayEntity, MAX_NOTEBLOCK_DISTANCE};
use crate::entity::ai::brain::memory;
use crate::entity::{Entity, LivingEntity, Mob};
use crate::world::World;
use crate::world::game_event::vibrations::{VibrationData, VibrationSystem, VibrationUser};
use crate::world::game_event::{GameEventContext, GameEventListener, PositionSourceExt as _};

/// Vanilla `VibrationUser.VIBRATION_EVENT_LISTENER_RANGE`, in blocks.
const VIBRATION_EVENT_LISTENER_RANGE: i32 = 16;

/// The allay's position source: its eyes.
fn eye_position_source(allay_id: i32, eye_height: f32) -> PositionSource {
    PositionSource::new(
        &vanilla_position_source_types::ENTITY,
        EntityPositionSource::new(allay_id, eye_height),
    )
}

/// Resolves the allay a listener belongs to.
fn find_allay(world: &World, allay_id: i32) -> Option<Arc<dyn Entity>> {
    world
        .get_entity_by_id(allay_id)
        .filter(|entity| entity.downcast_ref::<AllayEntity>().is_some())
}

/// The allay's vibration state and rules (vanilla's `vibrationData` and `VibrationUser`).
///
/// The user resolves its allay through the world by entity id, the way the allay's
/// entity position source does.
pub(super) struct AllayVibrations {
    data: SyncMutex<VibrationData>,
    user: AllayVibrationUser,
}

impl AllayVibrations {
    pub(super) fn new(allay_id: i32, eye_height: f32) -> Self {
        Self {
            data: SyncMutex::new(VibrationData::default()),
            user: AllayVibrationUser {
                allay_id,
                position_source: eye_position_source(allay_id, eye_height),
            },
        }
    }
}

impl VibrationSystem for AllayVibrations {
    fn vibration_data(&self) -> &SyncMutex<VibrationData> {
        &self.data
    }

    fn vibration_user(&self) -> &dyn VibrationUser {
        &self.user
    }
}

struct AllayVibrationUser {
    allay_id: i32,
    position_source: PositionSource,
}

impl VibrationUser for AllayVibrationUser {
    fn listener_radius(&self) -> i32 {
        VIBRATION_EVENT_LISTENER_RANGE
    }

    fn position_source(&self) -> &PositionSource {
        &self.position_source
    }

    /// Before it likes a note block it hears any; afterwards only that one.
    fn can_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        _event: GameEventRef,
        _context: &GameEventContext<'_>,
    ) -> bool {
        let Some(entity) = find_allay(world, self.allay_id) else {
            return false;
        };
        let Some(allay) = entity.downcast_ref::<AllayEntity>() else {
            return false;
        };
        if allay.is_no_ai() {
            return false;
        }

        let Some(liked_noteblock) = allay
            .living_base()
            .brain()
            .get_memory(&memory::LIKED_NOTEBLOCK_POSITION)
        else {
            return true;
        };
        AllayAi::is_close_enough(
            &liked_noteblock,
            world,
            allay.block_position(),
            MAX_NOTEBLOCK_DISTANCE,
        ) && liked_noteblock.pos == pos
    }

    fn on_receive_vibration(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        event: GameEventRef,
        _source_entity: Option<&dyn Entity>,
        _projectile_owner: Option<&dyn Entity>,
        _receiving_distance: f32,
    ) {
        if !ptr::eq(event, &raw const vanilla_game_events::NOTE_BLOCK_PLAY) {
            return;
        }
        if let Some(entity) = find_allay(world, self.allay_id)
            && let Some(allay) = entity.downcast_ref::<AllayEntity>()
        {
            AllayAi::hear_noteblock(allay, world, pos);
        }
    }

    fn listenable_events(&self) -> Identifier {
        GameEventTag::ALLAY_CAN_LISTEN
    }
}

/// Starts the allay's dance when a jukebox near it plays, and stops it when that one
/// stops (vanilla `Allay.JukeboxListener`).
pub(super) struct AllayJukeboxListener {
    allay_id: i32,
    world: Weak<World>,
    position_source: PositionSource,
    listener_radius: i32,
}

impl AllayJukeboxListener {
    /// Hears jukeboxes as far as vanilla `GameEvent.JUKEBOX_PLAY` reaches.
    pub(super) fn new(allay_id: i32, eye_height: f32, world: Weak<World>) -> Self {
        Self {
            allay_id,
            world,
            position_source: eye_position_source(allay_id, eye_height),
            listener_radius: vanilla_game_events::JUKEBOX_PLAY.notification_radius,
        }
    }
}

impl GameEventListener for AllayJukeboxListener {
    fn listener_pos(&self) -> Option<DVec3> {
        let world = self.world.upgrade()?;
        self.position_source.get_position(&world)
    }

    fn listener_radius(&self) -> i32 {
        self.listener_radius
    }

    fn handle_game_event(
        &self,
        world: &Arc<World>,
        event: GameEventRef,
        _context: &GameEventContext<'_>,
        source_pos: DVec3,
    ) -> bool {
        let is_playing = if ptr::eq(event, &raw const vanilla_game_events::JUKEBOX_PLAY) {
            true
        } else if ptr::eq(event, &raw const vanilla_game_events::JUKEBOX_STOP_PLAY) {
            false
        } else {
            return false;
        };
        if let Some(entity) = find_allay(world, self.allay_id)
            && let Some(allay) = entity.downcast_ref::<AllayEntity>()
        {
            allay.set_jukebox_playing(BlockPos::from(source_pos), is_playing);
        }
        true
    }
}
