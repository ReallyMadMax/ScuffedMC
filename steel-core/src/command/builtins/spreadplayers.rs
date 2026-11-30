//! Vanilla `/spreadplayers` command.

use std::sync::Arc;

use glam::DVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use steel_protocol::packets::game::RelativeMovement;
use steel_registry::{blocks::block_state_ext::BlockStateExt as _, vanilla_block_tags::BlockTag};
use steel_utils::{
    BlockPos, Identifier,
    java::{float_to_string, format_two_decimals},
    translations,
};
use text_components::TextComponent;

use super::super::{
    brigadier::{ArgumentType, CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument,
        literal,
    },
    registration::CommandRegistration,
};
use super::teleport::{ensure_same_domain_targets, teleport_entity};
use crate::entity::{Entity as _, SharedEntity};
use crate::portal::{TeleportPostTransition, TeleportTransition};
use crate::scoreboard::ScoreHolder;
use crate::world::World;

type Builder = CommandNodeBuilder<CommandSource, SteelCommandRuntime>;

/// Spreading gives up after this many passes over the positions.
const MAX_ITERATION_COUNT: u32 = 10_000;

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("spreadplayers"), |_| command())
}

fn command() -> Builder {
    literal("spreadplayers").then(
        argument("center", SteelArgumentType::vec2(true)).then(
            argument("spreadDistance", ArgumentType::float(0.0, f32::MAX)).then(
                argument("maxRange", ArgumentType::float(1.0, f32::MAX))
                    .then(
                        argument("respectTeams", ArgumentType::bool()).then(
                            argument("targets", SteelArgumentType::entities())
                                .executes(|context| spread_players(context, None)),
                        ),
                    )
                    .then(literal("under").then(
                        argument("maxHeight", ArgumentType::integer(i32::MIN, i32::MAX)).then(
                            argument("respectTeams", ArgumentType::bool()).then(
                                argument("targets", SteelArgumentType::entities()).executes(
                                    |context| {
                                        spread_players(context, Some(context.integer("maxHeight")?))
                                    },
                                ),
                            ),
                        ),
                    )),
            ),
        ),
    )
}

fn spread_players(
    context: &SteelCommandContext<CommandSource>,
    max_height: Option<i32>,
) -> Result<i32, CommandSyntaxError> {
    let source = context.source();
    let level = source.world();
    let center_position = context.coordinates("center")?.position(source);
    // Vanilla's `Vec2` stores floats, so the centre is narrowed before any arithmetic.
    let center = (center_position.x as f32, center_position.z as f32);
    let spread_distance = context.float("spreadDistance")?;
    let max_range = context.float("maxRange")?;
    let respect_teams = context.boolean("respectTeams")?;
    let entities = context.entities("targets")?;
    let max_height = max_height.unwrap_or_else(|| level.get_max_y() + 1);

    let min_y = level.get_min_y();
    if max_height < min_y {
        let message = translations::COMMANDS_SPREADPLAYERS_FAILED_INVALID_HEIGHT
            .message([
                TextComponent::plain(max_height.to_string()),
                TextComponent::plain(min_y.to_string()),
            ])
            .component();
        return Err(CommandSyntaxError::dynamic(message));
    }

    let team_keys = respect_teams
        .then(|| team_keys(context, &entities))
        .transpose()?;
    let position_count = team_keys.as_ref().map_or(entities.len(), |keys| {
        keys.iter().collect::<FxHashSet<_>>().len()
    });

    let bounds = Bounds {
        min_x: f64::from(center.0 - max_range),
        min_z: f64::from(center.1 - max_range),
        max_x: f64::from(center.0 + max_range),
        max_z: f64::from(center.1 + max_range),
    };
    let mut positions = create_initial_positions(position_count, &bounds);
    spread_positions(
        center,
        f64::from(spread_distance),
        level,
        &bounds,
        max_height,
        &mut positions,
        respect_teams,
    )?;
    ensure_same_domain_targets(&entities, level)?;
    let distance = set_player_positions(
        &entities,
        level,
        &positions,
        max_height,
        team_keys.as_deref(),
    );

    let success = if respect_teams {
        &translations::COMMANDS_SPREADPLAYERS_SUCCESS_TEAMS
    } else {
        &translations::COMMANDS_SPREADPLAYERS_SUCCESS_ENTITIES
    };
    let message = success
        .message([
            TextComponent::plain(positions.len().to_string()),
            TextComponent::plain(float_to_string(center.0)),
            TextComponent::plain(float_to_string(center.1)),
            TextComponent::plain(format_two_decimals(distance)),
        ])
        .component();
    source.send_success(&message, true);
    i32::try_from(positions.len())
        .map_err(|_| CommandSyntaxError::dynamic("Position count exceeds the command range"))
}

/// The team of each entity: vanilla only asks players for their team, so every other
/// entity belongs to the shared `None` team.
fn team_keys(
    context: &SteelCommandContext<CommandSource>,
    entities: &[SharedEntity],
) -> Result<Vec<Option<String>>, CommandSyntaxError> {
    let source = context.source();
    let domain = source.world().domain();
    let scoreboard = source.server().scoreboards.get(domain).ok_or_else(|| {
        CommandSyntaxError::dynamic(format!("Domain '{domain}' has no command scoreboard"))
    })?;
    Ok(entities
        .iter()
        .map(|entity| {
            entity.as_player().and_then(|player| {
                scoreboard.holder_team_name(&ScoreHolder::new(player.scoreboard_name()))
            })
        })
        .collect())
}

#[derive(Clone, Copy)]
struct Bounds {
    min_x: f64,
    min_z: f64,
    max_x: f64,
    max_z: f64,
}

#[derive(Clone, Copy, Default)]
struct Position {
    x: f64,
    z: f64,
}

impl Position {
    fn dist(self, target: Self) -> f64 {
        let dx = self.x - target.x;
        let dz = self.z - target.z;
        (dx * dx + dz * dz).sqrt()
    }

    fn length(self) -> f64 {
        (self.x * self.x + self.z * self.z).sqrt()
    }

    fn normalize(&mut self) {
        let dist = self.length();
        self.x /= dist;
        self.z /= dist;
    }

    fn move_away(&mut self, away: Self) {
        self.x -= away.x;
        self.z -= away.z;
    }

    /// Clamps into `bounds`, returning whether it moved.
    fn clamp(&mut self, bounds: &Bounds) -> bool {
        let mut changed = false;
        if self.x < bounds.min_x {
            self.x = bounds.min_x;
            changed = true;
        } else if self.x > bounds.max_x {
            self.x = bounds.max_x;
            changed = true;
        }
        if self.z < bounds.min_z {
            self.z = bounds.min_z;
            changed = true;
        } else if self.z > bounds.max_z {
            self.z = bounds.max_z;
            changed = true;
        }
        changed
    }

    /// The Y an entity stands at: on top of the highest block at or below `max_height` with two
    /// air blocks above it.
    fn spawn_y(self, level: &World, max_height: i32) -> i32 {
        let column = (floor(self.x), floor(self.z));
        let is_air = |y: i32| {
            level
                .get_block_state(BlockPos::new(column.0, y, column.1))
                .is_air()
        };
        let mut y = max_height.wrapping_add(1);
        let mut air_two_above = is_air(y);
        // Java int arithmetic wraps when `max_height` is `i32::MAX`.
        y = y.wrapping_sub(1);
        let mut air_one_above = is_air(y);
        while y > level.get_min_y() {
            y -= 1;
            let current_is_air = is_air(y);
            if !current_is_air && air_one_above && air_two_above {
                return y + 1;
            }
            air_two_above = air_one_above;
            air_one_above = current_is_air;
        }
        max_height.wrapping_add(1)
    }

    /// Steel reads unloaded columns as air, so their spawn Y is above `max_height` and they are
    /// never safe. Vanilla instead loads the chunk synchronously; game ticks must never wait
    /// for chunk loads, so ranges reaching unloaded chunks shrink to the loaded columns.
    fn is_safe(self, level: &World, max_height: i32) -> bool {
        let pos = BlockPos::new(
            floor(self.x),
            self.spawn_y(level, max_height).wrapping_sub(1),
            floor(self.z),
        );
        let block = level.get_block_state(pos).get_block();
        pos.y() < max_height
            && !block.config.liquid
            && block.has_tag(&BlockTag::ENTITIES_CAN_TELEPORT_TO)
    }

    fn randomize(&mut self, bounds: &Bounds) {
        self.x = next_double(bounds.min_x, bounds.max_x);
        self.z = next_double(bounds.min_z, bounds.max_z);
    }
}

/// Vanilla `Mth.floor`.
const fn floor(value: f64) -> i32 {
    value.floor() as i32
}

/// Vanilla `Mth.nextDouble` with Steel's runtime RNG.
fn next_double(min: f64, max: f64) -> f64 {
    if min >= max {
        min
    } else {
        rand::random::<f64>() * (max - min) + min
    }
}

fn create_initial_positions(count: usize, bounds: &Bounds) -> Vec<Position> {
    (0..count)
        .map(|_| {
            let mut position = Position::default();
            position.randomize(bounds);
            position
        })
        .collect()
}

fn spread_positions(
    center: (f32, f32),
    spread_distance: f64,
    level: &World,
    bounds: &Bounds,
    max_height: i32,
    positions: &mut [Position],
    respect_teams: bool,
) -> Result<(), CommandSyntaxError> {
    let mut has_collisions = true;
    let mut min_distance = f64::from(f32::MAX);
    let mut iteration = 0;
    while iteration < MAX_ITERATION_COUNT && has_collisions {
        has_collisions = false;
        min_distance = f64::from(f32::MAX);

        for i in 0..positions.len() {
            let mut position = positions[i];
            let mut neighbour_count = 0_u32;
            let mut average_neighbour_pos = Position::default();
            for (j, neighbour) in positions.iter().enumerate() {
                if i == j {
                    continue;
                }
                let dist = position.dist(*neighbour);
                min_distance = min_distance.min(dist);
                if dist < spread_distance {
                    neighbour_count += 1;
                    average_neighbour_pos.x += neighbour.x - position.x;
                    average_neighbour_pos.z += neighbour.z - position.z;
                }
            }

            if neighbour_count > 0 {
                average_neighbour_pos.x /= f64::from(neighbour_count);
                average_neighbour_pos.z /= f64::from(neighbour_count);
                if average_neighbour_pos.length() > 0.0 {
                    average_neighbour_pos.normalize();
                    position.move_away(average_neighbour_pos);
                } else {
                    position.randomize(bounds);
                }
                has_collisions = true;
            }

            if position.clamp(bounds) {
                has_collisions = true;
            }
            positions[i] = position;
        }

        if !has_collisions {
            for position in positions.iter_mut() {
                if !position.is_safe(level, max_height) {
                    position.randomize(bounds);
                    has_collisions = true;
                }
            }
        }
        iteration += 1;
    }

    if min_distance >= f64::from(f32::MAX) {
        min_distance = 0.0;
    }

    if iteration >= MAX_ITERATION_COUNT {
        let failure = if respect_teams {
            &translations::COMMANDS_SPREADPLAYERS_FAILED_TEAMS
        } else {
            &translations::COMMANDS_SPREADPLAYERS_FAILED_ENTITIES
        };
        let message = failure
            .message([
                TextComponent::plain(positions.len().to_string()),
                TextComponent::plain(float_to_string(center.0)),
                TextComponent::plain(float_to_string(center.1)),
                TextComponent::plain(format_two_decimals(min_distance)),
            ])
            .component();
        return Err(CommandSyntaxError::dynamic(message));
    }
    Ok(())
}

/// Teleports every entity to the block center of its position and returns the average distance
/// from each position to its nearest neighbour.
fn set_player_positions(
    entities: &[SharedEntity],
    level: &Arc<World>,
    positions: &[Position],
    max_height: i32,
    team_keys: Option<&[Option<String>]>,
) -> f64 {
    let mut average_distance = 0.0;
    let mut position_index = 0;
    let mut team_positions: FxHashMap<&Option<String>, usize> = FxHashMap::default();

    for (entity_index, entity) in entities.iter().enumerate() {
        let index = if let Some(team_keys) = team_keys {
            *team_positions
                .entry(&team_keys[entity_index])
                .or_insert_with(|| {
                    position_index += 1;
                    position_index - 1
                })
        } else {
            position_index += 1;
            position_index - 1
        };
        let position = positions[index];

        let transition = TeleportTransition {
            target_world: Arc::clone(level),
            position: BlockPos::new(
                floor(position.x),
                position.spawn_y(level, max_height),
                floor(position.z),
            )
            .get_bottom_center(),
            rotation: entity.rotation(),
            velocity: DVec3::ZERO,
            relatives: RelativeMovement::NONE,
            portal_cooldown: 0,
            as_passenger: false,
            post_transition: TeleportPostTransition::do_nothing(),
        };
        teleport_entity(entity, &transition);

        let closest = positions
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, other)| position.dist(*other))
            .fold(f64::MAX, f64::min);
        average_distance += closest;
    }

    if entities.len() < 2 {
        0.0
    } else {
        average_distance / entities.len() as f64
    }
}

#[cfg(test)]
mod tests;
