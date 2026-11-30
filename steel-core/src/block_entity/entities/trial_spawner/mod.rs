//! Vanilla `TrialSpawnerBlockEntity` and the `TrialSpawner` logic it runs.

mod config;
mod detection;
mod spawning;
mod state;
mod state_data;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use simdnbt::borrow::{BaseNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, EnumProperty, TrialSpawnerState,
};
use steel_registry::data_components::components::EntityData;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::spawn_data::SpawnData;
use steel_registry::trial_spawner::TrialSpawnerConfigValue;
use steel_registry::vanilla_block_entity_types;
use steel_utils::nbt::merge_nbt_compounds;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex};

pub use self::config::TrialSpawnerFullConfig;
use self::state_data::TrialSpawnerStateData;
use crate::block_entity::entities::Spawner;
use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::world::World;

const STATE: &EnumProperty<TrialSpawnerState> = &BlockStateProperties::TRIAL_SPAWNER_STATE;
const OMINOUS: &BoolProperty = &BlockStateProperties::OMINOUS;

/// Vanilla `TrialSpawner.FlameParticle`, sent as level event data so clients pick the
/// spawn particle.
#[derive(Clone, Copy)]
enum FlameParticle {
    Normal,
    Ominous,
}

impl FlameParticle {
    const fn of(ominous: bool) -> Self {
        if ominous { Self::Ominous } else { Self::Normal }
    }

    const fn encode(self) -> i32 {
        self as i32
    }
}

/// Vanilla `TrialSpawner`'s mutable state.
#[derive(Default)]
struct TrialSpawner {
    config: TrialSpawnerFullConfig,
    data: TrialSpawnerStateData,
    is_ominous: bool,
}

impl TrialSpawner {
    const fn active_config(&self) -> &TrialSpawnerConfigValue {
        self.config.config(self.is_ominous)
    }
}

/// Vanilla `TrialSpawnerBlockEntity`, together with the `TrialSpawner` it owns.
///
/// Vanilla's `TrialSpawner` reaches the block through `StateAccessor`, which only this
/// block entity implements, so Steel keeps both in one type. Players are detected with
/// `PlayerDetector.NO_CREATIVE_PLAYERS`. World calls never run under the spawner lock.
pub struct TrialSpawnerBlockEntity {
    base: BlockEntityBase,
    spawner: SyncMutex<TrialSpawner>,
}

// SAFETY: This Steel-owned key uniquely identifies `TrialSpawnerBlockEntity`.
unsafe impl DowncastType for TrialSpawnerBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/trial_spawner");
}

impl TrialSpawnerBlockEntity {
    /// Creates a trial spawner with vanilla's default configs.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(
                &vanilla_block_entity_types::TRIAL_SPAWNER,
                level,
                pos,
                state,
            ),
            spawner: SyncMutex::new(TrialSpawner::default()),
        }
    }

    /// The normal and ominous configs and trial timing.
    #[must_use]
    pub fn config(&self) -> TrialSpawnerFullConfig {
        self.spawner.lock().config.clone()
    }

    /// Whether the last tick ran the ominous config.
    #[must_use]
    pub fn is_ominous(&self) -> bool {
        self.spawner.lock().is_ominous
    }

    /// Vanilla `StateAccessor.getState`.
    #[must_use]
    pub fn trial_state(&self) -> TrialSpawnerState {
        self.get_block_state().get_value(STATE)
    }

    /// Vanilla `StateAccessor.setState`.
    fn set_state(&self, world: &Arc<World>, state: TrialSpawnerState) {
        self.set_changed();
        world.set_block(
            self.get_block_pos(),
            self.get_block_state().set_value(STATE, state),
            UpdateFlags::UPDATE_ALL,
        );
    }

    /// Vanilla `StateAccessor.markUpdated`: saves and resends the client data.
    fn mark_updated(&self, world: &World) {
        self.set_changed();
        world.send_block_updated(self.get_block_pos());
    }

    /// Vanilla `overrideEntityToSpawn`, followed by the `setChanged` of `setEntityId`.
    ///
    /// Vanilla's `SpawnEggItem` resends the block itself; Steel's spawn egg leaves that to
    /// the spawner, as for normal spawners.
    fn override_entity_to_spawn(&self, spawn_data: &SpawnData) {
        let Some(world) = self.get_level() else {
            log::error!(
                "Expected a level for the trial spawner at {:?}",
                self.get_block_pos()
            );
            return;
        };
        {
            let mut spawner = self.spawner.lock();
            spawner.data.reset();
            spawner.config = spawner.config.override_entity(spawn_data);
        }
        self.set_state(&world, TrialSpawnerState::Inactive);
        self.mark_updated(&world);
    }
}

impl Spawner for TrialSpawnerBlockEntity {
    fn set_entity_id(&self, entity_type: EntityTypeRef) {
        let mut entity = NbtCompound::new();
        entity.insert("id", entity_type.key.to_string());
        self.override_entity_to_spawn(&SpawnData::new(entity));
    }

    fn set_entity_data(&self, entity_data: &EntityData) {
        let mut entity = NbtCompound::new();
        entity.insert("id", entity_data.entity_type().key.to_string());
        merge_nbt_compounds(&mut entity, entity_data.data().as_compound());
        self.override_entity_to_spawn(&SpawnData {
            entity_to_spawn: entity,
            ..SpawnData::default()
        });
    }
}

impl BlockEntity for TrialSpawnerBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    /// Vanilla also marks the spawner updated when it loads into a live level; Steel only
    /// loads block entities before they join the level.
    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        let view: NbtCompoundView<'_, '_> = nbt.into();
        let mut spawner = self.spawner.lock();
        spawner.data.load(&view);
        spawner.config = TrialSpawnerFullConfig::load(&view);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let spawner = self.spawner.lock();
        spawner.data.save(nbt);
        spawner.config.save(nbt);
    }

    fn get_update_tag(&self) -> Option<NbtCompound> {
        let state = self.trial_state();
        Some(self.spawner.lock().data.update_tag(state))
    }

    fn as_spawner(&self) -> Option<&dyn Spawner> {
        Some(self)
    }

    fn tick(&self, world: &Arc<World>) {
        let ominous = self.get_block_state().get_value(OMINOUS);
        self.tick_server(world, self.get_block_pos(), ominous);
    }
}
