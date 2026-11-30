//! Hopper block entity.
//!
//! Mirrors vanilla `HopperBlockEntity`: a five-slot randomizable container that
//! pushes one item into the container it faces and pulls one item from above,
//! then waits [`MOVE_ITEM_SPEED`] ticks. The transfer algorithm lives in
//! [`transfer`]; this module owns the block entity's state and persistence.

mod transfer;

use simdnbt::borrow::{BaseNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use std::sync::{Arc, Weak};
use steel_registry::{
    data_components::vanilla_components::SeededContainerLoot, vanilla_block_entity_types,
};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{
    BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex, translations,
};
use text_components::TextComponent;

use crate::{
    block_entity::{
        BlockEntity, BlockEntityBase, ImplicitComponentGetter, RandomizableContainer,
        container_properties::ContainerProperties,
        randomizable_container::RandomizableContainerStorage,
    },
    entity::Entity as _,
    inventory::lock::ContainerRef,
    loot::LootResult,
    nameable::Nameable,
    player::Player,
    world::World,
};

pub(crate) use transfer::{add_item_to_container_at, entity_inside, with_container_at};

/// Number of slots in a hopper (vanilla `HOPPER_CONTAINER_SIZE`).
pub const HOPPER_SLOTS: usize = 5;

/// Ticks a hopper waits after moving an item (vanilla `MOVE_ITEM_SPEED`).
pub const MOVE_ITEM_SPEED: i32 = 8;

/// Cooldown value meaning "never ticked" (vanilla `NO_COOLDOWN_TIME`).
const NO_COOLDOWN_TIME: i32 = -1;

/// NBT key for the persisted transfer cooldown.
const TRANSFER_COOLDOWN_KEY: &str = "TransferCooldown";

/// Mutable transfer timing, kept apart from the item storage lock.
#[derive(Clone, Copy, Debug)]
struct HopperTiming {
    /// Ticks until the next transfer; vanilla `cooldownTime`.
    cooldown_time: i32,
    /// Game time of the last `pushItemsTick`; vanilla `tickedGameTime`.
    ticked_game_time: i64,
}

/// A hopper's inventory, lazy loot storage and transfer timing.
pub struct HopperBlockEntity {
    storage: RandomizableContainerStorage,
    properties: ContainerProperties,
    timing: SyncMutex<HopperTiming>,
}

// SAFETY: This Steel-owned key uniquely identifies `HopperBlockEntity`.
unsafe impl DowncastType for HopperBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/hopper");
}

impl HopperBlockEntity {
    /// Creates a hopper with empty inventory storage and no cooldown.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            storage: RandomizableContainerStorage::new(
                &vanilla_block_entity_types::HOPPER,
                HOPPER_SLOTS,
                level,
                pos,
                state,
            ),
            properties: ContainerProperties::default(),
            timing: SyncMutex::new(HopperTiming {
                cooldown_time: NO_COOLDOWN_TIME,
                ticked_game_time: 0,
            }),
        }
    }

    /// Checks the lock and the spectator restriction on unopened loot.
    pub(crate) fn can_open(&self, player: &Player) -> bool {
        (!player.is_spectator() || self.loot_table().is_none()) && self.properties.can_open(player)
    }

    /// Vanilla `isOnCooldown`.
    fn is_on_cooldown(&self) -> bool {
        self.timing.lock().cooldown_time > 0
    }

    /// Vanilla `isOnCustomCooldown`: a cooldown longer than a normal transfer.
    fn is_on_custom_cooldown(&self) -> bool {
        self.timing.lock().cooldown_time > MOVE_ITEM_SPEED
    }

    /// Vanilla `setCooldown`.
    fn set_cooldown(&self, time: i32) {
        self.timing.lock().cooldown_time = time;
    }

    /// Game time of this hopper's last tick.
    fn ticked_game_time(&self) -> i64 {
        self.timing.lock().ticked_game_time
    }

    /// The hopper's own container capability.
    pub(crate) const fn hopper_container(&self) -> &ContainerRef {
        &self.storage.container_ref
    }
}

impl BlockEntity for HopperBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.storage.base
    }

    /// Vanilla `HopperBlockEntity.pushItemsTick`, registered by `HopperBlock.getTicker`.
    fn tick(&self, world: &Arc<World>) {
        let on_cooldown = {
            let mut timing = self.timing.lock();
            timing.cooldown_time -= 1;
            timing.ticked_game_time = world.game_time();
            timing.cooldown_time > 0
        };
        if !on_cooldown {
            self.set_cooldown(0);
            transfer::try_move_items(
                world,
                self.get_block_pos(),
                self.get_block_state(),
                self,
                transfer::PullSource::Above,
            );
        }
    }

    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        self.properties.load(nbt);
        self.storage.load_additional(nbt);
        let view: NbtCompoundView<'_, '_> = nbt.into();
        self.set_cooldown(
            view.int_value(TRANSFER_COOLDOWN_KEY)
                .unwrap_or(NO_COOLDOWN_TIME),
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.properties.save(nbt);
        self.storage.save_additional(nbt);
        nbt.insert(TRANSFER_COOLDOWN_KEY, self.timing.lock().cooldown_time);
    }

    fn pre_remove_side_effects(&self, pos: BlockPos, _state: BlockStateId) {
        self.storage.pre_remove_side_effects(pos);
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        self.properties.apply_components(components);
        self.storage.apply_implicit_components(components);
    }

    fn container_ref(&self) -> Option<ContainerRef> {
        Some(self.storage.container_ref.clone())
    }

    fn as_nameable(&self) -> Option<&dyn Nameable> {
        Some(self)
    }

    fn as_randomizable_container(&self) -> Option<&dyn RandomizableContainer> {
        Some(self)
    }
}

impl RandomizableContainer for HopperBlockEntity {
    fn loot_table(&self) -> Option<SeededContainerLoot> {
        self.storage.loot_table()
    }

    fn set_loot_table(&self, loot: Option<SeededContainerLoot>) {
        self.storage.set_loot_table(loot);
    }

    fn unpack_loot_table(&self, player: Option<&Player>) -> LootResult<()> {
        self.storage.unpack_loot_table(player)
    }
}

impl Nameable for HopperBlockEntity {
    fn custom_name(&self) -> Option<TextComponent> {
        self.properties.custom_name()
    }

    fn name(&self) -> TextComponent {
        self.properties
            .custom_name()
            .unwrap_or_else(|| translations::CONTAINER_HOPPER.msg().component())
    }
}
