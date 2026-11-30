//! Vanilla `WanderingTraderSpawner` and its `WanderingTraderData`: every day or so a
//! wandering trader may turn up near a random player, by preference at a village bell.
//!
//! Vanilla runs one spawner for the server's overworld with server-wide saved data.
//! Steel runs one per overworld-type world, saved with that world.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use steel_registry::RegistryEntry as _;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::dimension_type::DimensionTypeRef;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_dimension_types;
use steel_registry::{vanilla_entities, vanilla_game_rules, vanilla_poi_types};
use steel_utils::locks::SyncMutex;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::{Random, RandomSource};
use steel_utils::saved_data::{SavedDataManager, names as saved_data_names};
use steel_utils::{BlockPos, Downcast as _};

use super::WanderingTraderEntity;
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::{
    Entity as _, EntitySpawnPlacement, EntitySpawnReason, EntitySpawnRequest, LivingEntity,
    Mob as _, SharedEntity, SpawnPlacements, spawn_entity,
};
use crate::player::Player;
use crate::poi::OccupationStatus;
use crate::world::{LevelReader, World};

/// Vanilla `DEFAULT_TICK_DELAY`: the spawner wakes once a minute.
const DEFAULT_TICK_DELAY: i32 = 1200;
/// Vanilla `DEFAULT_SPAWN_DELAY`: a spawn is tried once a day.
pub const DEFAULT_SPAWN_DELAY: i32 = 24_000;
/// Vanilla `MIN_SPAWN_CHANCE`, `MAX_SPAWN_CHANCE` and `SPAWN_CHANCE_INCREASE`, in percent.
pub const MIN_SPAWN_CHANCE: i32 = 25;
const MAX_SPAWN_CHANCE: i32 = 75;
const SPAWN_CHANCE_INCREASE: i32 = 25;
const PERCENT: i32 = 100;
/// Vanilla `SPAWN_ONE_IN_X_CHANCE`.
const SPAWN_ONE_IN_X_CHANCE: i32 = 10;
/// Vanilla `NUMBER_OF_SPAWN_ATTEMPTS`.
const NUMBER_OF_SPAWN_ATTEMPTS: i32 = 10;
/// Vanilla `spawn`: how far from the player a bell or spawn spot may be.
const SPAWN_RADIUS: i32 = 48;
/// Vanilla `trader.setDespawnDelay(48000)` and `setHomeTo(referencePos, 16)`.
const TRADER_DESPAWN_DELAY: i32 = 48_000;
const TRADER_HOME_RADIUS: i32 = 16;
/// Vanilla `spawn`: how many times it tries to bring a trader llama.
const TRADER_LLAMA_ATTEMPTS: usize = 2;
/// Vanilla `spawn`: `tryToSpawnLlamaFor(level, trader, 4)`.
const TRADER_LLAMA_RADIUS: i32 = 4;
/// Vanilla `hasEnoughSpace` checks a two-by-three-by-two box from the spawn spot.
const SPACE_OFFSET: (i32, i32, i32) = (1, 2, 1);

/// Vanilla `WanderingTraderData`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WanderingTraderData {
    /// Ticks until the next spawn attempt.
    pub spawn_delay: i32,
    /// The attempt's chance, in percent.
    pub spawn_chance: i32,
}

impl Default for WanderingTraderData {
    fn default() -> Self {
        Self {
            spawn_delay: DEFAULT_SPAWN_DELAY,
            spawn_chance: MIN_SPAWN_CHANCE,
        }
    }
}

/// Vanilla `WanderingTraderSpawner`.
pub struct WanderingTraderSpawner {
    random: RandomSource,
    tick_delay: i32,
    data: WanderingTraderData,
}

impl WanderingTraderSpawner {
    /// A spawner resuming from `data`, rolling with a runtime-seeded random as vanilla's
    /// `RandomSource.create()` does.
    #[must_use]
    pub fn new(data: WanderingTraderData) -> Self {
        Self::with_random(
            data,
            RandomSource::Legacy(LegacyRandom::from_seed(rand::random())),
        )
    }

    /// A spawner rolling with `random`.
    #[must_use]
    pub const fn with_random(data: WanderingTraderData, random: RandomSource) -> Self {
        Self {
            random,
            tick_delay: DEFAULT_TICK_DELAY,
            data,
        }
    }

    /// The data to save.
    #[must_use]
    pub const fn data(&self) -> WanderingTraderData {
        self.data
    }

    /// Vanilla `CustomSpawner.tick`.
    pub fn tick(&mut self, world: &Arc<World>) {
        if !world.get_game_rule(&vanilla_game_rules::SPAWN_WANDERING_TRADERS) {
            return;
        }
        self.tick_delay -= 1;
        if self.tick_delay > 0 {
            return;
        }
        self.tick_delay = DEFAULT_TICK_DELAY;
        self.data.spawn_delay -= DEFAULT_TICK_DELAY;
        if self.data.spawn_delay > 0 {
            return;
        }
        self.data.spawn_delay = DEFAULT_SPAWN_DELAY;
        let chance_to_spawn = self.data.spawn_chance;
        self.data.spawn_chance =
            (chance_to_spawn + SPAWN_CHANCE_INCREASE).clamp(MIN_SPAWN_CHANCE, MAX_SPAWN_CHANCE);
        if self.random.next_i32_bounded(PERCENT) <= chance_to_spawn && self.spawn(world) {
            self.data.spawn_chance = MIN_SPAWN_CHANCE;
        }
    }

    /// Vanilla `spawn`: whether a trader came, or there was no one to come to.
    fn spawn(&mut self, world: &Arc<World>) -> bool {
        let Some(player) = world.random_alive_player() else {
            return true;
        };
        if self.random.next_i32_bounded(SPAWN_ONE_IN_X_CHANCE) != 0 {
            return false;
        }

        let player_pos = player.block_position();
        let meeting = &vanilla_poi_types::MEETING;
        let bell = world
            .poi_storage
            .lock()
            .get_in_range(
                &|poi_type| poi_type == meeting.id(),
                player_pos,
                SPAWN_RADIUS,
                OccupationStatus::Any,
            )
            .first()
            .map(|&(pos, _)| pos);
        let reference_pos = bell.unwrap_or(player_pos);
        let Some(spawn_pos) = self.find_spawn_position_near(world, reference_pos, SPAWN_RADIUS)
        else {
            return false;
        };
        if !Self::has_enough_space(world, spawn_pos) {
            return false;
        }
        if world
            .biome_at(spawn_pos)
            .is_some_and(|biome| biome.has_tag(&BiomeTag::WITHOUT_WANDERING_TRADER_SPAWNS))
        {
            return false;
        }

        let request = EntitySpawnRequest {
            entity_type: &vanilla_entities::WANDERING_TRADER,
            placement: EntitySpawnPlacement::Block {
                pos: spawn_pos,
                try_move_down: false,
                moved_up: false,
            },
            reason: EntitySpawnReason::Event,
            finalize_spawn: true,
            play_ambient_sound: false,
            item_stack: None,
            user_is_operator: false,
        };
        let Ok(entity) = spawn_entity(world, request) else {
            return false;
        };
        let Some(trader) = entity.downcast_ref::<WanderingTraderEntity>() else {
            return false;
        };
        for _ in 0..TRADER_LLAMA_ATTEMPTS {
            self.try_to_spawn_llama_for(world, &entity, TRADER_LLAMA_RADIUS);
        }
        trader.set_despawn_delay(TRADER_DESPAWN_DELAY);
        trader.set_wander_target(Some(reference_pos));
        trader.set_home_to(reference_pos, TRADER_HOME_RADIUS);
        true
    }

    /// Vanilla `tryToSpawnLlamaFor`: a trader llama by `trader`, on its lead.
    fn try_to_spawn_llama_for(&mut self, world: &Arc<World>, trader: &SharedEntity, radius: i32) {
        let Some(spawn_pos) = self.find_spawn_position_near(world, trader.block_position(), radius)
        else {
            return;
        };
        let request = EntitySpawnRequest {
            entity_type: &vanilla_entities::TRADER_LLAMA,
            placement: EntitySpawnPlacement::Block {
                pos: spawn_pos,
                try_move_down: false,
                moved_up: false,
            },
            reason: EntitySpawnReason::Event,
            finalize_spawn: true,
            play_ambient_sound: false,
            item_stack: None,
            user_is_operator: false,
        };
        let Ok(llama) = spawn_entity(world, request) else {
            return;
        };
        if let Some(llama) = llama.as_leashable() {
            llama.set_leashed_to(trader);
        }
    }

    /// Vanilla `findSpawnPositionNear`: the first of ten random surface columns that a
    /// wandering trader may stand in.
    fn find_spawn_position_near(
        &mut self,
        world: &Arc<World>,
        reference: BlockPos,
        radius: i32,
    ) -> Option<BlockPos> {
        let entity_type = &vanilla_entities::WANDERING_TRADER;
        let heightmap = SpawnPlacements::heightmap_type(entity_type);
        for _ in 0..NUMBER_OF_SPAWN_ATTEMPTS {
            let x = reference.x() + self.random.next_i32_bounded(radius * 2) - radius;
            let z = reference.z() + self.random.next_i32_bounded(radius * 2) - radius;
            let y = LevelReader::height_at(world, heightmap, x, z);
            let pos = BlockPos::new(x, y, z);
            if SpawnPlacements::is_spawn_position_ok(entity_type, world, pos) {
                return Some(pos);
            }
        }
        None
    }

    /// Vanilla `hasEnoughSpace`: nothing solid in the box above the spawn spot.
    fn has_enough_space(world: &World, spawn_pos: BlockPos) -> bool {
        let (dx, dy, dz) = SPACE_OFFSET;
        (0..=dx).all(|x| {
            (0..=dy).all(|y| {
                (0..=dz).all(|z| {
                    let pos = spawn_pos.offset(x, y, z);
                    let state = world.get_block_state(pos);
                    BLOCK_BEHAVIORS
                        .get_behavior(state.get_block())
                        .get_collision_shape(state, world, pos, BlockCollisionContext::empty())
                        .is_empty()
                })
            })
        })
    }
}

impl WanderingTraderSpawner {
    /// Loads the spawner of an overworld-type world; other dimensions have none.
    pub(crate) async fn load(
        saved_data: &SavedDataManager,
        dimension_type: DimensionTypeRef,
    ) -> Option<Self> {
        if dimension_type.key != vanilla_dimension_types::OVERWORLD.key {
            return None;
        }
        let data = saved_data
            .load_or_default(saved_data_names::WANDERING_TRADER)
            .await
            .unwrap_or_else(|error| {
                log::error!("Failed to load wandering trader data: {error}");
                WanderingTraderData::default()
            });
        Some(Self::new(data))
    }

    /// Saves the spawner's data, if the world has a spawner.
    pub(crate) async fn save(saved_data: &SavedDataManager, spawner: &SyncMutex<Option<Self>>) {
        let Some(data) = spawner.lock().as_ref().map(Self::data) else {
            return;
        };
        if let Err(error) = saved_data
            .save(saved_data_names::WANDERING_TRADER, &data)
            .await
        {
            log::error!("Failed to save wandering trader data: {error}");
        }
    }

    /// Ticks the world's spawner (vanilla `ServerLevel.tickCustomSpawners`).
    pub(crate) fn tick_world(world: &Arc<World>) {
        // The spawner is taken out while it ticks so spawning never holds its lock.
        let Some(mut spawner) = world.wandering_trader_spawner.lock().take() else {
            return;
        };
        spawner.tick(world);
        *world.wandering_trader_spawner.lock() = Some(spawner);
    }
}

impl World {
    /// Vanilla `ServerLevel.getRandomPlayer`: a living player picked with the world
    /// random.
    pub(crate) fn random_alive_player(&self) -> Option<Arc<Player>> {
        let mut players = Vec::new();
        self.players.iter_players(|_, player| {
            if LivingEntity::is_alive(player.as_ref()) {
                players.push(Arc::clone(player));
            }
            true
        });
        if players.is_empty() {
            return None;
        }
        let index = rand::random_range(0..players.len());
        players.into_iter().nth(index)
    }
}
