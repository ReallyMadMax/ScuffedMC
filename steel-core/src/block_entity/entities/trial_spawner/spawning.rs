//! What a trial spawner creates: its mobs, rewards, display entity, and the ominous
//! item spawners it drops on players.

use std::cell::RefCell;
use std::sync::Arc;

use glam::DVec3;
use steel_math::DEGREE_360;
use steel_registry::RegistryExt as _;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::Direction;
use steel_registry::item_stack::ItemStack;
use steel_registry::spawn_data::SpawnData;
use steel_registry::{level_events, sound_events, vanilla_game_events};
use steel_utils::random::{Random, RandomSource};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, Identifier, PackedBlockPos};
use uuid::Uuid;

use super::state_data::DispensingItem;
use super::{FlameParticle, TrialSpawnerBlockEntity};
use crate::behavior::dispense::spawn_item;
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::block_entity::entities::{
    CustomSpawnRulesExt as _, choose_weighted, configured_or_random_position,
    entity_type_from_owned_nbt, equip_from_table, level_random,
};
use crate::block_entity::player_detector::in_line_of_sight;
use crate::entity::entities::OminousItemSpawnerEntity;
use crate::entity::{
    Entity, EntitySpawnReason, SharedEntity, SpawnPlacements, load_display_entity_recursive_owned,
    load_entity_recursive_owned,
};
use crate::loot::{LOOT_TABLES, LootContext};
use crate::physics::{WorldCollisionProvider, has_collision};
use crate::player::Player;
use crate::world::game_event::GameEventContext;
use crate::world::{ClipBlockShape, ClipFluid, World};

/// Height above the spawner's base where rewards appear.
const EJECTION_HEIGHT: f64 = 1.2;
/// Vanilla `DefaultDispenseItemBehavior.spawnItem` accuracy for rewards.
const EJECTION_ACCURACY: f64 = 2.0;
const NO_EVENT_DATA: i32 = 0;
/// Item spawners appear at least this far above the target's head.
const ITEM_SPAWNER_MIN_HEAD_CLEARANCE: f32 = 2.0;
/// Exclusive bound of the random extra height of an item spawner above its target.
const ITEM_SPAWNER_EXTRA_HEIGHT_BOUND: i32 = 4;
const ITEM_SPAWNER_SOUND_VOLUME: f32 = 1.0;
const ITEM_SPAWNER_PITCH_BASE: f32 = 1.0;
const ITEM_SPAWNER_PITCH_SPREAD: f32 = 0.2;
/// Vanilla `lowResolutionPosition` cell width, in blocks.
const DISPENSING_CELL_WIDTH: f32 = 30.0;
/// Vanilla `lowResolutionPosition` cell height, in blocks.
const DISPENSING_CELL_HEIGHT: f32 = 20.0;

/// Vanilla `lowResolutionPosition`: the world seed offset by a coarse grid cell, so
/// nearby spawners drop the same items.
fn low_resolution_position(world: &World, pos: BlockPos) -> i64 {
    let cell = BlockPos::new(
        (pos.x() as f32 / DISPENSING_CELL_WIDTH).floor() as i32,
        (pos.y() as f32 / DISPENSING_CELL_HEIGHT).floor() as i32,
        (pos.z() as f32 / DISPENSING_CELL_WIDTH).floor() as i32,
    );
    world
        .seed()
        .wrapping_add(PackedBlockPos::from(cell).as_raw())
}

/// Vanilla `TrialSpawnerState.calculatePositionAbove`: the block center under the first
/// visual obstacle above `entity`, unless that spot is solid.
fn calculate_position_above<R: Random>(
    world: &World,
    entity: &dyn Entity,
    random: &mut R,
) -> Option<DVec3> {
    let entity_pos = entity.position();
    let lift = entity.base().dimensions().height
        + ITEM_SPAWNER_MIN_HEAD_CLEARANCE
        + random.next_i32_bounded(ITEM_SPAWNER_EXTRA_HEIGHT_BOUND) as f32;
    let try_spawn_pos = entity_pos + DVec3::new(0.0, f64::from(lift), 0.0);
    let hit = world.clip(
        entity_pos,
        try_spawn_pos,
        ClipBlockShape::Visual,
        ClipFluid::None,
    );
    let down = hit.block_pos.get_center() - DVec3::Y;
    let block_pos_down = BlockPos::containing(down.x, down.y, down.z);
    let state = world.get_block_state(block_pos_down);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .get_collision_shape(state, world, block_pos_down, BlockCollisionContext::empty())
        .is_empty()
        .then_some(down)
}

/// Vanilla `selectEntityToSpawnItemAbove`: a coin flip between the trial's mobs and its
/// players, then a random one of them.
fn select_entity_to_spawn_item_above<R: Random>(
    world: &World,
    nearby_players: Vec<Arc<Player>>,
    mob_ids: &[Uuid],
    center: DVec3,
    range_sqr: f64,
    random: &mut R,
) -> Option<SharedEntity> {
    let mut eligible: Vec<SharedEntity> = if random.next_bool() {
        mob_ids
            .iter()
            .filter_map(|id| world.get_entity_by_uuid(id))
            .filter(|mob| mob.is_alive() && mob.distance_to_sqr(center) <= range_sqr)
            .collect()
    } else {
        nearby_players
            .into_iter()
            .map(|player| -> SharedEntity { player })
            .collect()
    };
    match eligible.len() {
        0 => None,
        1 => eligible.pop(),
        len => {
            let index = random.next_i32_bounded(i32::try_from(len).unwrap_or(i32::MAX));
            Some(eligible.swap_remove(index as usize))
        }
    }
}

impl TrialSpawnerBlockEntity {
    /// Vanilla `getOrCreateNextSpawnData` without the returned value: picks the next
    /// spawn data from the active config if none is pending.
    fn ensure_next_spawn_data<R: Random>(&self, world: &World, random: &mut R) {
        let created = {
            let mut spawner = self.spawner.lock();
            if spawner.data.next_spawn_data.is_some() {
                false
            } else {
                let potentials = &spawner.active_config().spawn_potentials;
                let picked = choose_weighted(potentials, |entry| entry.weight, random)
                    .map_or_default(|index| potentials[index].data.clone());
                spawner.data.next_spawn_data = Some(picked);
                true
            }
        };
        if created {
            self.mark_updated(world);
        }
    }

    /// Vanilla `getOrCreateNextSpawnData`.
    fn get_or_create_next_spawn_data<R: Random>(&self, world: &World, random: &mut R) -> SpawnData {
        self.ensure_next_spawn_data(world, random);
        self.spawner
            .lock()
            .data
            .next_spawn_data
            .clone()
            .unwrap_or_default()
    }

    /// Vanilla `hasMobToSpawn`.
    pub(super) fn has_mob_to_spawn<R: Random>(&self, world: &World, random: &mut R) -> bool {
        self.ensure_next_spawn_data(world, random);
        let spawner = self.spawner.lock();
        spawner
            .data
            .next_spawn_data
            .as_ref()
            .is_some_and(SpawnData::has_entity_id)
            || spawner
                .active_config()
                .spawn_potentials
                .iter()
                .any(|potential| potential.weight > 0)
    }

    /// Vanilla `getOrCreateDisplayEntity`: whether the next spawn data creates an entity.
    /// Vanilla's display entity skips the peaceful check and keeps no world id.
    pub(super) fn get_or_create_display_entity(&self, world: &Arc<World>) -> bool {
        if self.spawner.lock().data.display_entity.is_some() {
            return true;
        }
        let entity_to_spawn = self
            .get_or_create_next_spawn_data(world, &mut level_random())
            .entity_to_spawn;
        if entity_to_spawn.string("id").is_none() {
            return false;
        }
        let Some(loaded) = load_display_entity_recursive_owned(
            world,
            &entity_to_spawn,
            EntitySpawnReason::TrialSpawner,
        ) else {
            return false;
        };
        self.spawner.lock().data.display_entity = Some(loaded.root);
        true
    }

    /// Vanilla `TrialSpawner.spawnMob`: the spawned mob's UUID, or `None` when this
    /// attempt fails.
    pub(super) fn spawn_mob(
        &self,
        world: &Arc<World>,
        spawner_pos: BlockPos,
        random: &mut RandomSource,
    ) -> Option<Uuid> {
        let spawn_data = self.get_or_create_next_spawn_data(world, random);
        let entity_type = entity_type_from_owned_nbt(&spawn_data.entity_to_spawn)?;
        let spawn_range = self.spawner.lock().active_config().spawn_range;
        let spawn_pos = configured_or_random_position(
            &spawn_data.entity_to_spawn,
            spawner_pos,
            spawn_range,
            random,
        );
        let spawn_box = entity_type.spawn_aabb(spawn_pos.x, spawn_pos.y, spawn_pos.z);
        if has_collision(&WorldCollisionProvider::new(world), spawn_box) {
            return None;
        }
        if !in_line_of_sight(world, spawner_pos.get_center(), spawn_pos) {
            return None;
        }

        let spawn_block_pos = BlockPos::containing(spawn_pos.x, spawn_pos.y, spawn_pos.z);
        if !SpawnPlacements::check_spawn_rules(
            entity_type,
            world,
            EntitySpawnReason::TrialSpawner,
            spawn_block_pos,
            random,
        ) {
            return None;
        }
        if let Some(rules) = spawn_data.custom_spawn_rules
            && !rules.is_valid_position(world, spawn_block_pos)
        {
            return None;
        }

        // Vanilla's post-load hook snaps every entity of the tree, passengers included,
        // each to its own yaw roll.
        let yaw_random = RefCell::new(random);
        let loaded = load_entity_recursive_owned(
            world,
            &spawn_data.entity_to_spawn,
            EntitySpawnReason::TrialSpawner,
            |entity| {
                let yaw = yaw_random.borrow_mut().next_f32() * DEGREE_360;
                entity.snap_to(spawn_pos, yaw, 0.0);
            },
        )?;
        let entity = &loaded.root;
        if let Some(mob) = entity.as_mob() {
            if !mob.check_spawn_obstruction(world) {
                return None;
            }
            let has_no_configuration =
                spawn_data.entity_to_spawn.len() == 1 && spawn_data.has_entity_id();
            if has_no_configuration {
                let difficulty = world.get_current_difficulty_at(entity.block_position());
                let _ =
                    mob.finalize_spawn(world, difficulty, EntitySpawnReason::TrialSpawner, None);
            }
            mob.set_persistence_required();
            if let Some(equipment) = &spawn_data.equipment
                && let Err(error) = equip_from_table(world, mob, equipment)
            {
                log::error!("Failed to generate trial spawner equipment: {error}");
            }
        }

        world
            .try_add_fresh_entity_with_passengers(Arc::clone(entity))
            .ok()?;
        let flame = FlameParticle::of(self.is_ominous()).encode();
        world.level_event(
            level_events::PARTICLES_TRIAL_SPAWNER_SPAWN,
            spawner_pos,
            flame,
            None,
        );
        world.level_event(
            level_events::PARTICLES_TRIAL_SPAWNER_SPAWN_MOB_AT,
            spawn_block_pos,
            flame,
            None,
        );
        world.game_event(
            &vanilla_game_events::ENTITY_PLACE,
            spawn_block_pos,
            &GameEventContext::new(Some(entity.as_ref()), None),
        );
        Some(entity.uuid())
    }

    /// Vanilla `TrialSpawner.ejectReward`: one roll of `table_key` out of the top.
    pub(super) fn eject_reward(world: &Arc<World>, pos: BlockPos, table_key: &Identifier) {
        let Some(table) = LOOT_TABLES.by_key(table_key) else {
            return;
        };
        let drops = world.with_loot_random(Some(table), 0, |random| {
            let mut context = LootContext::new(random).with_world(world);
            table.get_random_items(&mut context)
        });
        let drops = match drops {
            Ok(drops) => drops,
            Err(error) => {
                log::warn!("Could not roll trial spawner reward at {pos:?}: {error}");
                return;
            }
        };
        if drops.is_empty() {
            return;
        }
        let top = pos.get_bottom_center() + DVec3::new(0.0, EJECTION_HEIGHT, 0.0);
        for item in drops {
            spawn_item(world, item, EJECTION_ACCURACY, Direction::Up, top);
        }
        world.level_event(
            level_events::ANIMATION_TRIAL_SPAWNER_EJECT_ITEM,
            pos,
            NO_EVENT_DATA,
            None,
        );
    }

    /// Vanilla `getDispensingItems` followed by `getRandom`: a random ominous item, rolling
    /// and caching the position-seeded item list first.
    fn random_dispensing_item<R: Random>(
        &self,
        world: &World,
        pos: BlockPos,
        random: &mut R,
    ) -> ItemStack {
        let table_key = {
            let spawner = self.spawner.lock();
            if let Some(items) = &spawner.data.dispensing {
                return choose_weighted(items, |entry| entry.weight, random)
                    .map_or_else(ItemStack::empty, |index| items[index].item.clone());
            }
            spawner.active_config().items_to_drop_when_ominous.clone()
        };
        let Some(table) = LOOT_TABLES.by_key(&table_key) else {
            return ItemStack::empty();
        };
        let seed = low_resolution_position(world, pos);
        let drops = world.with_loot_random(Some(table), seed, |loot_random| {
            let mut context = LootContext::new(loot_random).with_world(world);
            table.get_random_items(&mut context)
        });
        let drops = match drops {
            Ok(drops) => drops,
            Err(error) => {
                log::warn!("Could not roll trial spawner ominous items at {pos:?}: {error}");
                return ItemStack::empty();
            }
        };
        if drops.is_empty() {
            return ItemStack::empty();
        }
        let items: Vec<DispensingItem> = drops
            .iter()
            .map(|drop| DispensingItem {
                item: drop.copy_with_count(1),
                weight: drop.count(),
            })
            .collect();
        let item = choose_weighted(&items, |entry| entry.weight, random)
            .map_or_else(ItemStack::empty, |index| items[index].item.clone());
        self.spawner.lock().data.dispensing = Some(items);
        item
    }

    /// Vanilla `TrialSpawnerState.spawnOminousOminousItemSpawner`.
    pub(super) fn spawn_ominous_item_spawner<R: Random>(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        random: &mut R,
    ) {
        let item = self.random_dispensing_item(world, pos, random);
        if item.is_empty() {
            return;
        }
        let game_time = world.game_time();
        if game_time < self.spawner.lock().data.cooldown_ends_at {
            return;
        }
        let Some(spawn_pos) = self.calculate_position_to_spawn_spawner(world, pos, random) else {
            return;
        };
        let item_spawner = OminousItemSpawnerEntity::create(world, item);
        let (yaw, pitch) = item_spawner.rotation();
        item_spawner.snap_to(spawn_pos, yaw, pitch);
        if let Err(error) = world.try_add_entity(Arc::new(item_spawner)) {
            log::debug!("failed to spawn ominous item spawner: {error}");
        }
        let pitch = (random.next_f32() - random.next_f32()) * ITEM_SPAWNER_PITCH_SPREAD
            + ITEM_SPAWNER_PITCH_BASE;
        world.play_block_sound(
            &sound_events::BLOCK_TRIAL_SPAWNER_SPAWN_ITEM_BEGIN,
            BlockPos::containing(spawn_pos.x, spawn_pos.y, spawn_pos.z),
            ITEM_SPAWNER_SOUND_VOLUME,
            pitch,
            None,
        );
        let mut spawner = self.spawner.lock();
        spawner.data.cooldown_ends_at =
            game_time + spawner.config.ominous.value().ticks_between_item_spawners();
    }

    /// Vanilla `TrialSpawnerState.calculatePositionToSpawnSpawner`.
    fn calculate_position_to_spawn_spawner<R: Random>(
        &self,
        world: &World,
        pos: BlockPos,
        random: &mut R,
    ) -> Option<DVec3> {
        let (detected_players, current_mobs, range) = {
            let spawner = self.spawner.lock();
            (
                spawner.data.detected_players.clone(),
                spawner.data.current_mobs.clone(),
                spawner.config.required_player_range,
            )
        };
        let center = pos.get_center();
        let range_sqr = f64::from(range * range);
        let nearby_players: Vec<Arc<Player>> = detected_players
            .iter()
            .filter_map(|uuid| world.players.get_by_uuid(uuid))
            .filter(|player| {
                player.game_mode() != GameType::Creative
                    && !player.is_spectator()
                    && player.is_alive()
                    && player.distance_to_sqr(center) <= range_sqr
            })
            .collect();
        if nearby_players.is_empty() {
            return None;
        }
        let entity = select_entity_to_spawn_item_above(
            world,
            nearby_players,
            &current_mobs,
            center,
            range_sqr,
            random,
        )?;
        calculate_position_above(world, entity.as_ref(), random)
    }
}
