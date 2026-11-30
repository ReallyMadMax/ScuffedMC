//! Vault block entity and its server-side state machine.

mod data;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::{BaseNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use steel_registry::RegistryExt as _;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, Direction, EnumProperty, VaultState,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::{level_events, sound_events, vanilla_block_entity_types};
use steel_utils::types::UpdateFlags;
use steel_utils::{
    BlockPos, BlockStateId, DowncastType, DowncastTypeKey, Identifier, locks::SyncMutex,
};

pub use self::data::{VaultConfig, VaultServerData, VaultSharedData};
use crate::behavior::InventoryAccess;
use crate::behavior::dispense::spawn_item;
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::entity::{Entity as _, LivingEntity as _, entity_loot_ref, living_loot_equipment};
use crate::loot::{LOOT_TABLES, LootContext};
use crate::player::Player;
use crate::world::World;

const VAULT_STATE: &EnumProperty<VaultState> = &BlockStateProperties::VAULT_STATE;
const OMINOUS: &BoolProperty = &BlockStateProperties::OMINOUS;
const CONFIG_NBT_KEY: &str = "config";
const SHARED_DATA_NBT_KEY: &str = "shared_data";
const SERVER_DATA_NBT_KEY: &str = "server_data";
/// Vanilla `VaultBlockEntity.Server.UNLOCKING_DELAY_TICKS`.
const UNLOCKING_DELAY_TICKS: i64 = 14;
/// Vanilla `DISPLAY_CYCLE_TICK_RATE`.
const DISPLAY_CYCLE_TICK_RATE: i64 = 20;
/// Vanilla `INSERT_FAIL_SOUND_BUFFER_TICKS`.
const INSERT_FAIL_SOUND_BUFFER_TICKS: i64 = 15;
/// Vanilla `VaultState.UPDATE_CONNECTED_PLAYERS_TICK_RATE`.
const UPDATE_CONNECTED_PLAYERS_TICK_RATE: i64 = 20;
/// Vanilla `VaultState.DELAY_BETWEEN_EJECTIONS_TICKS`; the last ejection waits as long.
const DELAY_BETWEEN_EJECTIONS_TICKS: i64 = 20;
/// Vanilla `VaultState.DELAY_BEFORE_FIRST_EJECTION_TICKS`.
const DELAY_BEFORE_FIRST_EJECTION_TICKS: i64 = 20;
/// Height above the vault's base where rewards appear.
const EJECTION_HEIGHT: f64 = 1.2;
/// Vanilla `DefaultDispenseItemBehavior.spawnItem` accuracy for rewards.
const EJECTION_ACCURACY: f64 = 2.0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const EJECT_PITCH_BASE: f32 = 0.8;
const EJECT_PITCH_RANGE: f32 = 0.4;
const NO_EVENT_DATA: i32 = 0;

struct VaultData {
    config: VaultConfig,
    server: VaultServerData,
    shared: VaultSharedData,
}

/// Vanilla `VaultBlockEntity`.
pub struct VaultBlockEntity {
    base: BlockEntityBase,
    data: SyncMutex<VaultData>,
}

// SAFETY: This Steel-owned key uniquely identifies `VaultBlockEntity`.
unsafe impl DowncastType for VaultBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/vault");
}

/// Vanilla `canEjectReward`.
fn can_eject_reward(config: &VaultConfig, state: VaultState) -> bool {
    !config.key_item.is_empty() && state != VaultState::Inactive
}

impl VaultBlockEntity {
    /// Creates a vault with the default trial chamber configuration.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(&vanilla_block_entity_types::VAULT, level, pos, state),
            data: SyncMutex::new(VaultData {
                config: VaultConfig::default(),
                server: VaultServerData::default(),
                shared: VaultSharedData::default(),
            }),
        }
    }

    /// Replaces the configuration.
    pub fn set_config(&self, config: VaultConfig) {
        self.data.lock().config = config;
    }

    /// The item shown inside the vault.
    #[must_use]
    pub fn display_item(&self) -> ItemStack {
        self.data.lock().shared.display_item().clone()
    }

    /// Vanilla `VaultBlockEntity.Server.tick`.
    pub fn server_tick(&self, world: &Arc<World>, pos: BlockPos, block_state: BlockStateId) {
        let current_state = block_state.get_value(VAULT_STATE);
        let game_time = world.game_time();
        if game_time % DISPLAY_CYCLE_TICK_RATE == 0 && current_state == VaultState::Active {
            self.cycle_display_item_from_loot_table(world, current_state, pos);
        }

        let resumes_at = self.data.lock().server.state_updating_resumes_at;
        if game_time >= resumes_at {
            let next = self.tick_and_get_next(current_state, world, pos);
            let next_block_state = block_state.set_value(VAULT_STATE, next);
            if block_state != next_block_state {
                self.set_vault_state(world, pos, block_state, next_block_state);
            }
        }

        let (server_dirty, shared_dirty) = {
            let mut data = self.data.lock();
            let dirty = (data.server.is_dirty, data.shared.is_dirty);
            data.server.is_dirty = false;
            data.shared.is_dirty = false;
            dirty
        };
        if server_dirty || shared_dirty {
            self.base.set_changed();
            if shared_dirty {
                world.send_block_updated(pos);
            }
        }
    }

    /// Vanilla `tryInsertKey`, consuming the key from the player's hand.
    pub fn try_insert_key(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        block_state: BlockStateId,
        player: &Player,
        inv: &InventoryAccess,
    ) {
        let vault_state = block_state.get_value(VAULT_STATE);
        let stack = inv.with_item(|item| item.clone());
        let (can_eject, valid, rewarded, loot_table, key_count) = {
            let data = self.data.lock();
            (
                can_eject_reward(&data.config, vault_state),
                data.config.is_valid_to_insert(&stack),
                data.server.has_rewarded_player(player.uuid()),
                data.config.loot_table.clone(),
                data.config.key_item.count(),
            )
        };
        if !can_eject {
            return;
        }
        if !valid {
            self.play_insert_fail_sound(world, pos, &sound_events::BLOCK_VAULT_INSERT_ITEM_FAIL);
            return;
        }
        if rewarded {
            self.play_insert_fail_sound(
                world,
                pos,
                &sound_events::BLOCK_VAULT_REJECT_REWARDED_PLAYER,
            );
            return;
        }

        let items_to_eject = resolve_items_to_eject(world, &loot_table, pos, player, &stack);
        if items_to_eject.is_empty() {
            return;
        }
        player.award_stat(&vanilla_stat_types::ITEM_USED, stack.item);
        let has_infinite_materials = player.has_infinite_materials();
        inv.with_item(|item| item.consume(key_count, has_infinite_materials));
        self.unlock(world, block_state, pos, items_to_eject);
        self.data
            .lock()
            .server
            .add_to_rewarded_players(player.uuid());
        let range = self.data.lock().config.deactivation_range;
        self.update_connected_players_within_range(world, pos, range);
    }

    /// Vanilla `cycleDisplayItemFromLootTable`.
    fn cycle_display_item_from_loot_table(
        &self,
        world: &Arc<World>,
        vault_state: VaultState,
        pos: BlockPos,
    ) {
        let table = {
            let mut data = self.data.lock();
            if !can_eject_reward(&data.config, vault_state) {
                data.shared.set_display_item(ItemStack::empty());
                return;
            }
            data.config.display_loot_table().clone()
        };
        let display_item = random_display_item(world, pos, &table);
        self.data.lock().shared.set_display_item(display_item);
    }

    /// Vanilla `VaultState.tickAndGetNext`.
    fn tick_and_get_next(
        &self,
        state: VaultState,
        world: &Arc<World>,
        pos: BlockPos,
    ) -> VaultState {
        let game_time = world.game_time();
        match state {
            VaultState::Inactive => {
                let range = self.data.lock().config.activation_range;
                self.update_state_for_connected_players(world, pos, range)
            }
            VaultState::Active => {
                let range = self.data.lock().config.deactivation_range;
                self.update_state_for_connected_players(world, pos, range)
            }
            VaultState::Unlocking => {
                self.data
                    .lock()
                    .server
                    .pause_state_updating_until(game_time + DELAY_BEFORE_FIRST_EJECTION_TICKS);
                VaultState::Ejecting
            }
            VaultState::Ejecting => {
                let ejection = {
                    let mut data = self.data.lock();
                    if data.server.items_to_eject().is_empty() {
                        data.server.mark_ejection_finished();
                        None
                    } else {
                        let progress = data.server.ejection_progress();
                        let item = data.server.pop_next_item_to_eject();
                        let next = data.server.next_item_to_eject();
                        data.shared.set_display_item(next);
                        data.server
                            .pause_state_updating_until(game_time + DELAY_BETWEEN_EJECTIONS_TICKS);
                        Some((item, progress))
                    }
                };
                let Some((item, progress)) = ejection else {
                    let range = self.data.lock().config.deactivation_range;
                    return self.update_state_for_connected_players(world, pos, range);
                };
                eject_result_item(world, pos, item, progress);
                VaultState::Ejecting
            }
        }
    }

    /// Vanilla `updateStateForConnectedPlayers`.
    fn update_state_for_connected_players(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        range: f64,
    ) -> VaultState {
        self.update_connected_players_within_range(world, pos, range);
        let mut data = self.data.lock();
        data.server
            .pause_state_updating_until(world.game_time() + UPDATE_CONNECTED_PLAYERS_TICK_RATE);
        if data.shared.has_connected_players() {
            VaultState::Active
        } else {
            VaultState::Inactive
        }
    }

    /// Vanilla `VaultSharedData.updateConnectedPlayersWithinRange`.
    fn update_connected_players_within_range(&self, world: &World, pos: BlockPos, range: f64) {
        let detector = self.data.lock().config.player_detector;
        let detected = detector.detect(world, pos, range, false);
        let mut data = self.data.lock();
        let connected = detected
            .into_iter()
            .filter(|uuid| !data.server.rewarded_players().contains(uuid))
            .collect();
        data.shared.set_connected_players(connected);
    }

    /// Vanilla `unlock`.
    fn unlock(
        &self,
        world: &Arc<World>,
        block_state: BlockStateId,
        pos: BlockPos,
        items_to_eject: Vec<ItemStack>,
    ) {
        {
            let mut data = self.data.lock();
            data.server.set_items_to_eject(items_to_eject);
            let next = data.server.next_item_to_eject();
            data.shared.set_display_item(next);
            data.server
                .pause_state_updating_until(world.game_time() + UNLOCKING_DELAY_TICKS);
        }
        self.set_vault_state(
            world,
            pos,
            block_state,
            block_state.set_value(VAULT_STATE, VaultState::Unlocking),
        );
    }

    /// Vanilla `setVaultState`.
    fn set_vault_state(
        &self,
        world: &Arc<World>,
        pos: BlockPos,
        current: BlockStateId,
        new: BlockStateId,
    ) {
        world.set_block(pos, new, UpdateFlags::UPDATE_ALL);
        let from = current.get_value(VAULT_STATE);
        let to = new.get_value(VAULT_STATE);
        Self::on_exit(from, world, pos);
        self.on_enter(to, world, pos, new.get_value(OMINOUS));
    }

    /// Vanilla `VaultState.onEnter`.
    fn on_enter(&self, state: VaultState, world: &Arc<World>, pos: BlockPos, ominous: bool) {
        match state {
            VaultState::Inactive => {
                self.data.lock().shared.set_display_item(ItemStack::empty());
                world.level_event(
                    level_events::ANIMATION_VAULT_DEACTIVATE,
                    pos,
                    i32::from(ominous),
                    None,
                );
            }
            VaultState::Active => {
                if !self.data.lock().shared.has_display_item() {
                    self.cycle_display_item_from_loot_table(world, VaultState::Active, pos);
                }
                world.level_event(
                    level_events::ANIMATION_VAULT_ACTIVATE,
                    pos,
                    i32::from(ominous),
                    None,
                );
            }
            VaultState::Unlocking => play_sound(world, pos, &sound_events::BLOCK_VAULT_INSERT_ITEM),
            VaultState::Ejecting => play_sound(world, pos, &sound_events::BLOCK_VAULT_OPEN_SHUTTER),
        }
    }

    /// Vanilla `VaultState.onExit`.
    fn on_exit(state: VaultState, world: &World, pos: BlockPos) {
        if state == VaultState::Ejecting {
            play_sound(world, pos, &sound_events::BLOCK_VAULT_CLOSE_SHUTTER);
        }
    }

    /// Vanilla `playInsertFailSound`: at most once per buffer window.
    fn play_insert_fail_sound(&self, world: &World, pos: BlockPos, sound: SoundEventRef) {
        let game_time = world.game_time();
        {
            let mut data = self.data.lock();
            if game_time < data.server.last_insert_fail_timestamp + INSERT_FAIL_SOUND_BUFFER_TICKS {
                return;
            }
            data.server.last_insert_fail_timestamp = game_time;
        }
        play_sound(world, pos, sound);
    }
}

fn play_sound(world: &World, pos: BlockPos, sound: SoundEventRef) {
    world.play_block_sound(sound, pos, SOUND_VOLUME, SOUND_PITCH, None);
}

/// Vanilla `getRandomDisplayItemFromLootTable`, drawing from the level's random.
fn random_display_item(world: &Arc<World>, pos: BlockPos, table_key: &Identifier) -> ItemStack {
    let Some(table) = LOOT_TABLES.by_key(table_key) else {
        return ItemStack::empty();
    };
    let results = world.with_loot_random(None, 0, |random| {
        let mut context = LootContext::new(random)
            .with_world(world)
            .with_origin(pos.get_center());
        table.get_random_items(&mut context)
    });
    let results = match results {
        Ok(results) => results,
        Err(error) => {
            log::warn!("Could not roll vault display item at {pos:?}: {error}");
            return ItemStack::empty();
        }
    };
    if results.is_empty() {
        return ItemStack::empty();
    }
    results
        .get(rand::random_range(0..results.len()))
        .cloned()
        .unwrap_or_else(ItemStack::empty)
}

/// Vanilla `resolveItemsToEject`, drawing from the table's random sequence.
fn resolve_items_to_eject(
    world: &Arc<World>,
    table_key: &Identifier,
    pos: BlockPos,
    player: &Player,
    inserted: &ItemStack,
) -> Vec<ItemStack> {
    let Some(table) = LOOT_TABLES.by_key(table_key) else {
        return Vec::new();
    };
    let equipment = living_loot_equipment(player);
    let results = world.with_loot_random(Some(table), 0, |random| {
        let mut context = LootContext::new(random)
            .with_world(world)
            .with_origin(pos.get_center())
            .with_luck(player.get_luck())
            .with_this_entity(entity_loot_ref(player, Some(&equipment)))
            .with_tool(inserted);
        table.get_random_items(&mut context)
    });
    results.unwrap_or_else(|error| {
        log::warn!("Could not roll vault reward at {pos:?}: {error}");
        Vec::new()
    })
}

/// Vanilla `VaultState.ejectResultItem`.
fn eject_result_item(world: &Arc<World>, pos: BlockPos, item: ItemStack, progress: f32) {
    let bottom_center = DVec3::new(
        f64::from(pos.x()) + 0.5,
        f64::from(pos.y()),
        f64::from(pos.z()) + 0.5,
    );
    spawn_item(
        world,
        item,
        EJECTION_ACCURACY,
        Direction::Up,
        bottom_center + DVec3::new(0.0, EJECTION_HEIGHT, 0.0),
    );
    world.level_event(
        level_events::ANIMATION_VAULT_EJECT_ITEM,
        pos,
        NO_EVENT_DATA,
        None,
    );
    world.play_block_sound(
        &sound_events::BLOCK_VAULT_EJECT_ITEM,
        pos,
        SOUND_VOLUME,
        EJECT_PITCH_BASE + EJECT_PITCH_RANGE * progress,
        None,
    );
}

impl BlockEntity for VaultBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        let view: NbtCompoundView<'_, '_> = nbt.into();
        let mut data = self.data.lock();
        if let Some(server) = view.compound(SERVER_DATA_NBT_KEY) {
            data.server.load(&server);
        }
        data.config = view
            .compound(CONFIG_NBT_KEY)
            .and_then(|config| VaultConfig::load(&config))
            .unwrap_or_default();
        if let Some(shared) = view.compound(SHARED_DATA_NBT_KEY) {
            data.shared.load(&shared);
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let data = self.data.lock();
        nbt.insert(CONFIG_NBT_KEY, data.config.save());
        nbt.insert(SHARED_DATA_NBT_KEY, data.shared.save());
        nbt.insert(SERVER_DATA_NBT_KEY, data.server.save());
    }

    /// Vanilla `getUpdateTag`: clients only see the shared data.
    fn get_update_tag(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        nbt.insert(SHARED_DATA_NBT_KEY, self.data.lock().shared.save());
        Some(nbt)
    }

    fn tick(&self, world: &Arc<World>) {
        self.server_tick(world, self.get_block_pos(), self.get_block_state());
    }
}
