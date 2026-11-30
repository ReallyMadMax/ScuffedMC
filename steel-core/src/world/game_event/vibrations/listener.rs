//! Vanilla `VibrationSystem.Listener`.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::game_events::GameEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, Direction};

use super::{VibrationData, VibrationInfo, VibrationSystem};
use crate::world::World;
use crate::world::game_event::{GameEventContext, GameEventListener, PositionSourceExt as _};

/// How far occlusion rays start from the vibration's block center, toward each face.
const OCCLUSION_RAY_NUDGE: f32 = 1.0e-5;

/// The game event listener of a [`VibrationSystem`]: queues the vibrations it hears as
/// candidates for the system's selector.
pub struct VibrationListener {
    system: Weak<dyn VibrationSystem>,
    level: Weak<World>,
}

impl VibrationListener {
    /// Creates the listener of `system`, which lives in `level`.
    #[must_use]
    pub const fn new(system: Weak<dyn VibrationSystem>, level: Weak<World>) -> Self {
        Self { system, level }
    }

    /// Queues a vibration of `event` from `origin` without the hearing checks.
    pub fn force_schedule_vibration(
        &self,
        world: &World,
        event: GameEventRef,
        context: &GameEventContext<'_>,
        origin: DVec3,
    ) {
        let Some(system) = self.system.upgrade() else {
            return;
        };
        let Some(destination) = system
            .vibration_user()
            .position_source()
            .get_position(world)
        else {
            return;
        };
        Self::schedule_vibration(
            world,
            system.vibration_data(),
            event,
            context,
            origin,
            destination,
        );
    }

    fn schedule_vibration(
        world: &World,
        data: &SyncMutex<VibrationData>,
        event: GameEventRef,
        context: &GameEventContext<'_>,
        origin: DVec3,
        destination: DVec3,
    ) {
        let vibration = VibrationInfo::new(
            world,
            event,
            origin.distance(destination) as f32,
            origin,
            context.source_entity(),
        );
        data.lock()
            .selection_strategy_mut()
            .add_candidate(vibration, world.game_time());
    }

    /// The distance between two block positions, as the receiving distance of a vibration.
    #[must_use]
    pub fn distance_between_in_blocks(origin: BlockPos, destination: BlockPos) -> f32 {
        (origin.0.as_dvec3() - destination.0.as_dvec3()).length() as f32
    }

    /// Whether blocks in `occludes_vibration_signals` cut every path from the vibration's
    /// block to the listener's block.
    fn is_occluded(world: &World, origin: DVec3, destination: DVec3) -> bool {
        let from = BlockPos::from(origin).get_center();
        let to = BlockPos::from(destination).get_center();

        for direction in Direction::ALL {
            let nudged_source =
                from + direction.offset_vec().as_dvec3() * f64::from(OCCLUSION_RAY_NUDGE);
            if world
                .is_block_in_line(nudged_source, to, |state| {
                    state
                        .get_block()
                        .has_tag(&BlockTag::OCCLUDES_VIBRATION_SIGNALS)
                })
                .is_miss()
            {
                return false;
            }
        }

        true
    }
}

impl GameEventListener for VibrationListener {
    fn listener_pos(&self) -> Option<DVec3> {
        let system = self.system.upgrade()?;
        let world = self.level.upgrade()?;
        system
            .vibration_user()
            .position_source()
            .get_position(&world)
    }

    fn listener_radius(&self) -> i32 {
        self.system
            .upgrade()
            .map_or(0, |system| system.vibration_user().listener_radius())
    }

    fn handle_game_event(
        &self,
        world: &Arc<World>,
        event: GameEventRef,
        context: &GameEventContext<'_>,
        source_pos: DVec3,
    ) -> bool {
        let Some(system) = self.system.upgrade() else {
            return false;
        };
        let data = system.vibration_data();
        let user = system.vibration_user();
        if data.lock().current_vibration().is_some() {
            return false;
        }

        if !user.is_valid_vibration(event, context) {
            return false;
        }

        let Some(destination) = user.position_source().get_position(world) else {
            return false;
        };

        if !user.can_receive_vibration(world, BlockPos::from(source_pos), event, context) {
            return false;
        }

        if Self::is_occluded(world, source_pos, destination) {
            return false;
        }

        Self::schedule_vibration(world, data, event, context, source_pos, destination);
        true
    }
}
