use std::{
    mem,
    sync::{Arc, Weak},
};

use simdnbt::ToNbtTag;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::data_components::vanilla_components::{
    CONTAINER, CONTAINER_LOOT, SeededContainerLoot,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::{RegistryExt, block_entity_type::BlockEntityTypeRef};
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex};

use crate::block_entity::{BlockEntityBase, ImplicitComponentGetter, RandomizableContainer};
use crate::entity::{LivingEntity, entity_loot_ref, living_loot_equipment};
use crate::inventory::container::{Container, load_all_items};
use crate::inventory::lock::{ContainerRef, SharedContainer};
use crate::loot::{GeneratedLoot, LOOT_TABLES, LootContext, LootError, LootResult};
use crate::player::Player;
use crate::world::World;

/// Slot rules a randomizable container layers over plain storage, for vanilla
/// subclasses that override `canPlaceItem` or `setItem`.
pub(crate) trait RandomizableSlotRules: Send + Sync + 'static {
    /// Key of the inventory type that carries these rules.
    const INVENTORY_KEY: DowncastTypeKey;

    /// Vanilla `canPlaceItem`.
    fn can_place_item(&self, _items: &[ItemStack], _slot: usize, _stack: &ItemStack) -> bool {
        true
    }

    /// Runs at the start of vanilla `setItem`, before `slot` is overwritten.
    fn before_set_item(&mut self, _items: &[ItemStack], _slot: usize) {}
}

/// Vanilla `RandomizableContainerBlockEntity` without slot overrides.
impl RandomizableSlotRules for () {
    const INVENTORY_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:container/randomizable");
}

/// Shared inventory, pending loot, and persistence for randomizable block containers.
pub(crate) struct RandomizableContainerStorage<R: RandomizableSlotRules = ()> {
    pub(crate) base: Arc<BlockEntityBase>,
    pub(crate) container: Arc<SyncMutex<RandomizableContainerInventory<R>>>,
    pub(crate) container_ref: ContainerRef,
}

pub(crate) struct RandomizableContainerInventory<R: RandomizableSlotRules = ()> {
    items: Vec<ItemStack>,
    loot_table: Option<SeededContainerLoot>,
    generation: u64,
    unpacking: bool,
    rules: R,
}

// SAFETY: Each `RandomizableSlotRules` implementation owns a unique key, so the key
// identifies exactly one instantiation of this inventory.
unsafe impl<R: RandomizableSlotRules> DowncastType for RandomizableContainerInventory<R> {
    const TYPE_KEY: DowncastTypeKey = R::INVENTORY_KEY;
}

impl<R: RandomizableSlotRules> RandomizableContainerStorage<R> {
    /// Creates independent inventory storage owned by one concrete block entity.
    #[must_use]
    pub(crate) fn new(
        entity_type: BlockEntityTypeRef,
        slots: usize,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> Self
    where
        R: Default,
    {
        Self::with_rules(entity_type, slots, level, pos, state, R::default())
    }

    /// Creates storage whose inventory applies `rules`.
    #[must_use]
    pub(crate) fn with_rules(
        entity_type: BlockEntityTypeRef,
        slots: usize,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
        rules: R,
    ) -> Self {
        let base = Arc::new(BlockEntityBase::new(entity_type, level, pos, state));
        let container = Arc::new(SyncMutex::new(RandomizableContainerInventory {
            items: vec![ItemStack::empty(); slots],
            loot_table: None,
            generation: 0,
            unpacking: false,
            rules,
        }));
        let shared_container: SharedContainer =
            Arc::<SyncMutex<RandomizableContainerInventory<R>>>::clone(&container);
        let loot_base = Arc::clone(&base);
        let loot_container = Arc::clone(&container);
        Self {
            container_ref: ContainerRef::owned_by_block_entity(shared_container, Arc::clone(&base))
                .with_access_callback(Arc::new(move || {
                    Self::unpack(&loot_base, &loot_container, None)
                })),
            base,
            container,
        }
    }

    pub(crate) fn pre_remove_side_effects(&self, pos: BlockPos) {
        if let Err(error) = self.unpack_loot_table(None) {
            log::error!("Could not unpack container loot at {pos:?} before removal: {error}");
            return;
        }
        let items = {
            let mut container = self.container.lock();
            let slots = container.items.len();
            mem::replace(&mut container.items, vec![ItemStack::empty(); slots])
        };
        let Some(world) = self.base.level() else {
            return;
        };
        for item in items {
            world.drop_item_stack(pos, item);
        }
    }

    pub(crate) fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        if self.try_load_loot_table(nbt) {
            return;
        }
        let nbt_view: NbtCompoundView<'_, '_> = nbt.into();
        load_all_items(nbt_view, &mut self.container.lock().items);
    }

    /// Vanilla `RandomizableContainer.tryLoadLootTable`: clears the inventory, then loads a
    /// pending loot table, returning whether one was present.
    pub(crate) fn try_load_loot_table(&self, nbt: &BorrowedNbtCompound<'_>) -> bool {
        let nbt_view: NbtCompoundView<'_, '_> = nbt.into();
        let mut container = self.container.lock();
        container.items.fill(ItemStack::empty());
        container.generation = container.generation.wrapping_add(1);
        container.unpacking = false;
        container.loot_table = nbt_view
            .string("LootTable")
            .and_then(|key| match key.to_string().parse() {
                Ok(key) => Some(key),
                Err(error) => {
                    log::warn!("Invalid container LootTable: {error}");
                    None
                }
            })
            .map(|key| {
                let seed = nbt_view
                    .get("LootTableSeed")
                    .and_then(|tag| {
                        tag.long()
                            .or_else(|| tag.int().map(i64::from))
                            .or_else(|| tag.short().map(i64::from))
                            .or_else(|| tag.byte().map(i64::from))
                            .or_else(|| tag.float().map(|value| value as i64))
                            .or_else(|| tag.double().map(|value| value.floor() as i64))
                    })
                    .unwrap_or(0);
                SeededContainerLoot::new(key, seed)
            });
        container.loot_table.is_some()
    }

    pub(crate) fn save_additional(&self, nbt: &mut NbtCompound) {
        if self.try_save_loot_table(nbt) {
            return;
        }
        // Save items to NBT (only non-empty slots)
        let container = self.container.lock();
        let mut items: Vec<NbtCompound> = Vec::new();
        for (slot, item) in container.items.iter().enumerate() {
            if !item.is_empty() {
                // Use ItemStack's ToNbtTag implementation for proper component serialization
                if let NbtTag::Compound(mut item_nbt) = item.clone().to_nbt_tag() {
                    item_nbt.insert("Slot", slot as i8);
                    items.push(item_nbt);
                }
            }
        }
        nbt.insert("Items", NbtList::Compound(items));
    }

    /// Vanilla `RandomizableContainer.trySaveLootTable`: saves a pending loot table,
    /// returning whether one was present.
    pub(crate) fn try_save_loot_table(&self, nbt: &mut NbtCompound) -> bool {
        let container = self.container.lock();
        let Some(loot) = &container.loot_table else {
            return false;
        };
        nbt.insert("LootTable", loot.loot_table().to_string());
        if loot.seed() != 0 {
            nbt.insert("LootTableSeed", loot.seed());
        }
        true
    }

    /// Runs `f` on the stored items without unpacking loot.
    pub(crate) fn with_items<T>(&self, f: impl FnOnce(&mut [ItemStack]) -> T) -> T {
        f(&mut self.container.lock().items)
    }

    pub(crate) fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        let mut container = self.container.lock();
        if let Some(contents) = components.get(CONTAINER) {
            container.items.fill(ItemStack::empty());
            for (slot, template) in contents
                .items()
                .iter()
                .take(container.items.len())
                .enumerate()
            {
                if let Some(template) = template {
                    container.items[slot] = template.create();
                }
            }
        }
        if let Some(loot) = components.get(CONTAINER_LOOT) {
            container.loot_table = Some(loot);
            container.generation = container.generation.wrapping_add(1);
            container.unpacking = false;
        }
    }
}

impl<R: RandomizableSlotRules> RandomizableContainer for RandomizableContainerStorage<R> {
    fn loot_table(&self) -> Option<SeededContainerLoot> {
        self.container.lock().loot_table.clone()
    }

    fn set_loot_table(&self, loot: Option<SeededContainerLoot>) {
        let mut container = self.container.lock();
        container.loot_table = loot;
        container.generation = container.generation.wrapping_add(1);
        container.unpacking = false;
    }

    fn unpack_loot_table(&self, player: Option<&Player>) -> LootResult<()> {
        Self::unpack(&self.base, &self.container, player)
    }
}

impl<R: RandomizableSlotRules> RandomizableContainerStorage<R> {
    fn unpack(
        base: &BlockEntityBase,
        storage: &SyncMutex<RandomizableContainerInventory<R>>,
        player: Option<&Player>,
    ) -> LootResult<()> {
        let Some(world) = base.level() else {
            return Ok(());
        };
        let (loot, generation) = {
            let mut container = storage.lock();
            let Some(loot) = container.loot_table.clone() else {
                return Ok(());
            };
            if container.unpacking {
                // TODO: Coordinate concurrent access with vanilla-compatible
                // ordering. This error currently reaches comparator zero fallbacks.
                return Err(LootError::ContainerChanged);
            }
            container.unpacking = true;
            container.generation = container.generation.wrapping_add(1);
            (loot, container.generation)
        };
        let result = {
            let table = LOOT_TABLES.by_key(loot.loot_table());
            let equipment = player.map(living_loot_equipment);
            world.with_loot_random(table, loot.seed(), |random| {
                let mut context = LootContext::new(random)
                    .with_world(&world)
                    .with_origin(base.pos().get_center());
                if let Some(player) = player {
                    // TODO: Trigger GENERATE_LOOT once advancement criteria exist.
                    context = context
                        .with_luck(player.get_luck())
                        .with_this_entity(entity_loot_ref(player, equipment.as_ref()));
                }
                let generated = match table {
                    Some(table) => table.generate_for_container(&mut context)?,
                    None => GeneratedLoot::new(Vec::new(), context.rng),
                };
                let mut container = storage.lock();
                if container.generation != generation {
                    return Err(LootError::ContainerChanged);
                }
                container.loot_table = None;
                generated.fill(&mut *container);
                Ok(())
            })
        };
        {
            let mut container = storage.lock();
            if container.generation == generation {
                container.unpacking = false;
            }
        }
        if result.is_ok() {
            base.set_changed();
        }
        result
    }
}

impl<R: RandomizableSlotRules> Container for RandomizableContainerInventory<R> {
    fn items(&self) -> &[ItemStack] {
        &self.items
    }

    fn items_mut(&mut self) -> &mut [ItemStack] {
        &mut self.items
    }

    fn can_place_item(&self, slot: usize, stack: &ItemStack) -> bool {
        self.rules.can_place_item(&self.items, slot, stack)
    }

    fn set_item(&mut self, slot: usize, mut stack: ItemStack) {
        self.rules.before_set_item(&self.items, slot);
        if slot < self.items.len() {
            let max_stack_size = self.get_max_stack_size_for_item(&stack);
            if !stack.is_empty() && stack.count() > max_stack_size {
                stack.set_count(max_stack_size);
            }
            self.items[slot] = stack;
        }
    }

    fn set_changed(&mut self) {}
}
