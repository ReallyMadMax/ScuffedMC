//! Vanilla `PlayerDetector`: which nearby players a vault or trial spawner sees.

use glam::DVec3;
use steel_utils::BlockPos;
use steel_utils::types::GameType;
use uuid::Uuid;

use crate::entity::Entity as _;
use crate::player::Player;
use crate::world::{ClipBlockShape, ClipFluid, World};

/// Vanilla's built-in player detectors.
///
/// Players are always picked from the whole level (vanilla
/// `EntitySelector.SELECT_FROM_LEVEL`; the other selectors only serve vanilla tests).
/// The `SHEEP` detector is skipped: vanilla selects it only behind the
/// `DEBUG_TRIAL_SPAWNER_DETECTS_SHEEP_AS_PLAYERS` development flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayerDetector {
    /// Vanilla `NO_CREATIVE_PLAYERS`, used by trial spawners.
    NoCreativePlayers,
    /// Vanilla `INCLUDING_CREATIVE_PLAYERS`, used by vaults.
    IncludingCreativePlayers,
}

impl PlayerDetector {
    /// Vanilla `detect`: players whose block position is within `required_player_range`
    /// of `pos`, optionally only those with a clear view of its center.
    pub(crate) fn detect(
        self,
        world: &World,
        pos: BlockPos,
        required_player_range: f64,
        require_line_of_sight: bool,
    ) -> Vec<Uuid> {
        let center = pos.get_center();
        let mut detected = Vec::new();
        world.players.iter_players(|uuid, player| {
            let mode_allowed = match self {
                Self::NoCreativePlayers => {
                    player.game_mode() != GameType::Creative && !player.is_spectator()
                }
                Self::IncludingCreativePlayers => !player.is_spectator(),
            };
            let eligible = mode_allowed
                && player
                    .block_position()
                    .closer_than(pos, required_player_range);
            if eligible
                && (!require_line_of_sight || in_line_of_sight(world, center, eye_position(player)))
            {
                detected.push(*uuid);
            }
            true
        });
        detected
    }
}

pub(crate) fn eye_position(player: &Player) -> DVec3 {
    let position = player.position();
    DVec3::new(position.x, player.get_eye_y(), position.z)
}

/// Vanilla `inLineOfSight`: a visual clip from `dest` back to `origin` reaches the
/// origin's block or hits nothing.
pub(crate) fn in_line_of_sight(world: &World, origin: DVec3, dest: DVec3) -> bool {
    let hit = world.clip(dest, origin, ClipBlockShape::Visual, ClipFluid::None);
    hit.block_pos == BlockPos::containing(origin.x, origin.y, origin.z) || hit.miss
}
