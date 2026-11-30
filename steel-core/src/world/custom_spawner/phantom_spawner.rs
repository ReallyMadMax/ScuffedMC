//! Vanilla `PhantomSpawner`.

use std::sync::Arc;

use steel_registry::vanilla_game_rules::SPAWN_PHANTOMS;
use steel_registry::{vanilla_custom_stats, vanilla_entities};
use steel_utils::random::{Random as _, RandomSource};

use super::CustomSpawner;
use crate::entity::entities::PhantomEntity;
use crate::entity::{Entity as _, EntitySpawnReason, Mob as _, next_entity_id, runtime_random};
use crate::fluid::get_fluid_state_from_block;
use crate::player::Player;
use crate::world::natural_spawner::NaturalSpawner;
use crate::world::{LevelReader as _, World};

/// Vanilla `(60 + random.nextInt(60)) * 20`: one to two minutes between attempts.
const MIN_DELAY_SECONDS: i32 = 60;
const DELAY_SPREAD_SECONDS: i32 = 60;
const TICKS_PER_SECOND: i32 = 20;
/// The sky must be this dark (vanilla `getSkyDarken() >= 5`).
const MIN_SKY_DARKEN: u8 = 5;
/// Vanilla `difficulty.isHarderThan(random.nextFloat() * 3.0F)`.
const DIFFICULTY_ROLL: f32 = 3.0;
/// Vanilla `random.nextInt(timeSinceRest) >= 72000`: three days awake.
const RESTLESS_TICKS: i32 = 72_000;
/// Phantoms spawn 20 to 34 blocks above, and up to 10 blocks aside of, the player.
const MIN_HEIGHT: i32 = 20;
const HEIGHT_SPREAD: i32 = 15;
const HORIZONTAL_OFFSET: i32 = 10;
const HORIZONTAL_SPREAD: i32 = 21;

/// Vanilla `PhantomSpawner`: at night, players who have not slept for days draw a
/// group of phantoms from the sky.
pub(crate) struct PhantomSpawner {
    next_tick: i32,
}

impl PhantomSpawner {
    pub(crate) const fn new() -> Self {
        Self { next_tick: 0 }
    }

    /// Makes the next tick an attempt, for tests.
    #[cfg(test)]
    pub(crate) const fn reset_delay(&mut self) {
        self.next_tick = 0;
    }

    /// One spawner tick.
    pub(crate) fn tick_spawner(&mut self, world: &Arc<World>, spawn_enemies: bool) {
        self.tick_with_random(world, spawn_enemies, &mut runtime_random());
    }

    fn tick_with_random(
        &mut self,
        world: &Arc<World>,
        spawn_enemies: bool,
        random: &mut RandomSource,
    ) {
        if !spawn_enemies || !world.get_game_rule(&SPAWN_PHANTOMS) {
            return;
        }
        self.next_tick -= 1;
        if self.next_tick > 0 {
            return;
        }
        self.next_tick +=
            (MIN_DELAY_SECONDS + random.next_i32_bounded(DELAY_SPREAD_SECONDS)) * TICKS_PER_SECOND;
        let has_sky_light = world.dimension_type.has_skylight;
        if world.sky_darkening() < MIN_SKY_DARKEN && has_sky_light {
            return;
        }
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            players.push(Arc::clone(player));
            true
        });
        for player in players {
            Self::try_spawn_near(world, &player, has_sky_light, random);
        }
    }

    fn try_spawn_near(
        world: &Arc<World>,
        player: &Arc<Player>,
        has_sky_light: bool,
        random: &mut RandomSource,
    ) {
        if player.is_spectator() {
            return;
        }
        let player_pos = player.block_position();
        if has_sky_light && (player_pos.y() < world.sea_level || !world.can_see_sky(player_pos)) {
            return;
        }
        let difficulty = world.get_current_difficulty_at(player_pos);
        if !difficulty.is_harder_than(random.next_f32() * DIFFICULTY_ROLL) {
            return;
        }
        let time_since_rest = player
            .custom_stat_value(&vanilla_custom_stats::TIME_SINCE_REST)
            .max(1);
        if random.next_i32_bounded(time_since_rest) < RESTLESS_TICKS {
            return;
        }
        let spawn_pos = player_pos
            .above_n(MIN_HEIGHT + random.next_i32_bounded(HEIGHT_SPREAD))
            .offset(
                -HORIZONTAL_OFFSET + random.next_i32_bounded(HORIZONTAL_SPREAD),
                0,
                -HORIZONTAL_OFFSET + random.next_i32_bounded(HORIZONTAL_SPREAD),
            );
        let state = world.get_block_state(spawn_pos);
        let fluid = get_fluid_state_from_block(state);
        if !NaturalSpawner::is_valid_empty_spawn_block(
            world.as_ref(),
            spawn_pos,
            state,
            fluid,
            &vanilla_entities::PHANTOM,
        ) {
            return;
        }
        let mut group_data = None;
        let group_size = 1 + random.next_i32_bounded(difficulty.difficulty() as i32 + 1);
        for _ in 0..group_size {
            let phantom = Arc::new(PhantomEntity::new(
                &vanilla_entities::PHANTOM,
                next_entity_id(),
                spawn_pos.get_bottom_center(),
                Arc::downgrade(world),
            ));
            phantom.snap_to(spawn_pos.get_bottom_center(), 0.0, 0.0);
            group_data =
                phantom.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, group_data);
            let _ = world.try_add_fresh_entity_with_passengers(phantom);
        }
    }
}

impl CustomSpawner for PhantomSpawner {
    fn tick(&mut self, world: &Arc<World>, spawn_enemies: bool) {
        self.tick_spawner(world, spawn_enemies);
    }
}
