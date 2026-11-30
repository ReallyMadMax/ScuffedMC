//! Dispenser and dropper block entities.
use std::sync::Weak;

use simdnbt::{borrow::BaseNbtCompound, owned::NbtCompound};
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::{
    data_components::vanilla_components::SeededContainerLoot, item_stack::ItemStack,
    vanilla_block_entity_types,
};
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, translations};
use text_components::TextComponent;

use crate::{
    block_entity::{
        BlockEntity, BlockEntityBase, ImplicitComponentGetter, RandomizableContainer,
        container_properties::ContainerProperties,
        randomizable_container::RandomizableContainerStorage,
    },
    entity::Entity as _,
    inventory::lock::{ContainerLockGuard, ContainerRef},
    loot::LootResult,
    nameable::Nameable,
    player::Player,
    world::World,
};

/// Vanilla `DispenserBlockEntity.CONTAINER_SIZE`.
pub const DISPENSER_SLOTS: usize = 9;

/// Vanilla block entity class this entity behaves as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DispenserVariant {
    /// `DispenserBlockEntity`.
    Dispenser,
    /// `DropperBlockEntity`: only its default name differs.
    Dropper,
}

/// Vanilla `DispenserBlockEntity` and its `DropperBlockEntity` subclass.
pub struct DispenserBlockEntity {
    storage: RandomizableContainerStorage,
    properties: ContainerProperties,
    variant: DispenserVariant,
}

// SAFETY: This Steel-owned key uniquely identifies `DispenserBlockEntity`.
unsafe impl DowncastType for DispenserBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/dispenser");
}

impl DispenserBlockEntity {
    /// Creates a dispenser.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self::with_variant(
            &vanilla_block_entity_types::DISPENSER,
            DispenserVariant::Dispenser,
            level,
            pos,
            state,
        )
    }

    /// Creates a dropper (vanilla `DropperBlockEntity`).
    #[must_use]
    pub fn new_dropper(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self::with_variant(
            &vanilla_block_entity_types::DROPPER,
            DispenserVariant::Dropper,
            level,
            pos,
            state,
        )
    }

    fn with_variant(
        block_entity_type: BlockEntityTypeRef,
        variant: DispenserVariant,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> Self {
        Self {
            storage: RandomizableContainerStorage::new(
                block_entity_type,
                DISPENSER_SLOTS,
                level,
                pos,
                state,
            ),
            properties: ContainerProperties::default(),
            variant,
        }
    }

    /// Whether this is a dropper's block entity (vanilla `instanceof DropperBlockEntity`).
    #[must_use]
    pub fn is_dropper(&self) -> bool {
        self.variant == DispenserVariant::Dropper
    }

    /// Checks the lock and the spectator restriction on unopened loot.
    pub(crate) fn can_open(&self, player: &Player) -> bool {
        (!player.is_spectator() || self.loot_table().is_none()) && self.properties.can_open(player)
    }

    /// The dispenser's inventory.
    #[must_use]
    pub fn container(&self) -> ContainerRef {
        self.storage.container_ref.clone()
    }

    /// Vanilla `getRandomSlot`: unpacks loot, then picks a uniformly random non-empty slot.
    ///
    /// Live dispensing uses Steel's runtime RNG with vanilla's reservoir sampling odds.
    pub fn get_random_slot(&self) -> LootResult<Option<usize>> {
        self.unpack_loot_table(None)?;
        let guard = ContainerLockGuard::lock_all(&[&self.storage.container_ref])?;
        let Some(container) = guard.get(self.storage.container_ref.container_id()) else {
            return Ok(None);
        };
        let mut replace_slot = None;
        let mut replace_odds = 1_u32;
        for slot in 0..container.get_container_size() {
            if !container.get_item(slot).is_empty() {
                if rand::random_range(0..replace_odds) == 0 {
                    replace_slot = Some(slot);
                }
                replace_odds += 1;
            }
        }
        Ok(replace_slot)
    }

    /// Vanilla `insertItem`: merges `stack` into the inventory, returning what did not fit.
    #[must_use]
    pub fn insert_item(&self, mut stack: ItemStack) -> ItemStack {
        let container_ref = &self.storage.container_ref;
        let id = container_ref.container_id();
        let Ok(mut guard) = ContainerLockGuard::lock_all(&[container_ref]) else {
            return stack;
        };
        for slot in 0..DISPENSER_SLOTS {
            let Some(container) = guard.get(id) else {
                return stack;
            };
            let max_stack_size = container.get_max_stack_size_for_item(&stack);
            let target = container.get_item(slot).clone();
            if target.is_empty() || ItemStack::is_same_item_same_components(&stack, &target) {
                let transfer = stack.count().min(max_stack_size - target.count());
                if transfer > 0 {
                    if target.is_empty() {
                        let moved = stack.split(transfer);
                        guard.set_item(id, slot, moved);
                    } else if let Some(container) = guard.get_mut(id) {
                        stack.shrink(transfer);
                        container.get_item_mut(slot).grow(transfer);
                    }
                }
                if stack.is_empty() {
                    break;
                }
            }
        }
        stack
    }
}

impl BlockEntity for DispenserBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.storage.base
    }

    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        self.properties.load(nbt);
        self.storage.load_additional(nbt);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.properties.save(nbt);
        self.storage.save_additional(nbt);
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

impl RandomizableContainer for DispenserBlockEntity {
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

impl Nameable for DispenserBlockEntity {
    fn custom_name(&self) -> Option<TextComponent> {
        self.properties.custom_name()
    }

    fn name(&self) -> TextComponent {
        self.properties.custom_name().unwrap_or_else(|| {
            match self.variant {
                DispenserVariant::Dispenser => &translations::CONTAINER_DISPENSER,
                DispenserVariant::Dropper => &translations::CONTAINER_DROPPER,
            }
            .msg()
            .component()
        })
    }
}
